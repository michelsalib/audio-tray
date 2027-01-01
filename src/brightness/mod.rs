//! The displays' brightness, for the batteries' card: the built-in screen's through WMI
//! (`WmiMonitorBrightness`, what Windows' own slider moves), an external monitor's through DDC/CI
//! (its VCP feature 0x10), for those that answer.
//!
//! Everything slow (WMI, a monitor's I²C line: tens of milliseconds a call) runs on one thread,
//! asked by message. It follows the displays only while the card is open ([`open`], [`close`]):
//! closed, it holds nothing and sleeps. Windows gives no cheap word of a change made elsewhere (the
//! keyboard's keys), so the built-in screen is read again every [`FOLLOW`] while the card shows it.
//!
//! The same thread dims them at night ([`night`]), looking at the clock every [`NIGHT_TICK`] while that
//! is asked for.

mod night;

pub use night::Night;

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use windows::core::{w, BOOL, BSTR, PCWSTR};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitor, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply, QueryDisplayConfig, SetVCPFeature, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
    DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, PHYSICAL_MONITOR,
    QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
    WBEM_FLAG_RETURN_WBEM_COMPLETE,
};

/// How often the built-in screen's level is read again while the card is open.
const FOLLOW: Duration = Duration::from_secs(1);
/// After a level is set, the screen is on its way there: a reading meanwhile would pull the slider back.
const SETTLE: Duration = Duration::from_millis(1500);
/// How often the clock is looked at while the displays dim at night.
const NIGHT_TICK: Duration = Duration::from_secs(60);
/// How often a display that did not go back in the morning is looked for (it may be gone for good), and
/// at night one that was not there in the evening.
const LATE_TICK: Duration = Duration::from_secs(600);
/// VCP feature 0x10: a monitor's luminance.
const VCP_LUMINANCE: u8 = 0x10;

/// A display whose brightness can be set.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// Which it is, the same from one run to the next: its level from before the night is kept under it.
    pub id: String,
    /// The monitor's own name; empty for the built-in screen (the card has a word for it).
    pub name: String,
    pub internal: bool,
    /// 0..=100.
    pub level: u8,
}

enum Ask {
    Open,
    Close,
    Set(String, u8),
    Night(Option<Night>),
}

/// What the card shows.
struct Known {
    displays: Vec<Display>,
    /// When a level was last set from the card: a reading begun before it is out of date.
    set_at: Option<Instant>,
}

static KNOWN: Mutex<Known> = Mutex::new(Known { displays: Vec::new(), set_at: None });

fn known() -> std::sync::MutexGuard<'static, Known> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The displays found, the built-in screen first; empty until the first reading.
pub fn displays() -> Vec<Display> {
    known().displays.clone()
}

/// The card opened: find the displays, and follow them until [`close`].
pub fn open() {
    ask(Ask::Open);
}

pub fn close() {
    ask(Ask::Close);
}

/// Set display `id` to `level`: shown at once, sent when the display has taken the one before (a
/// drag asks for far more than a monitor's line carries, so only the latest goes).
pub fn set(id: &str, level: u8) {
    let level = level.min(100);
    {
        let mut known = known();
        known.set_at = Some(Instant::now());
        if let Some(d) = known.displays.iter_mut().find(|d| d.id == id) {
            d.level = level;
        }
    }
    ask(Ask::Set(id.to_string(), level));
}

/// Dim the displays at night, or no longer (what is dimmed now goes back).
pub fn follow_night(night: Option<Night>) {
    ask(Ask::Night(night));
}

fn ask(what: Ask) {
    static WORKER: OnceLock<Option<Mutex<Sender<Ask>>>> = OnceLock::new();
    // Nothing to undo when nothing was ever asked, nor left dimmed by a run before.
    let idle = match what {
        Ask::Close => true,
        Ask::Night(None) => night::load().is_none(),
        _ => false,
    };
    if idle && WORKER.get().is_none() {
        return;
    }
    let worker = WORKER.get_or_init(|| {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("brightness".into()).spawn(move || serve(&receive)).ok().map(|_| Mutex::new(send))
    });
    if let Some(worker) = worker {
        let _ = worker.lock().unwrap_or_else(|e| e.into_inner()).send(what);
    }
}

/// The thread: asleep while the card is closed (but for a look at the clock, with a night to dim for).
fn serve(asks: &Receiver<Ask>) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut screens: Option<Screens> = None;
    let mut night: Option<Night> = None;
    let mut dimmed = night::load();
    // Not at once: started in the night, `night` is unknown until asked ([`Ask::Night`], which looks at the
    // clock itself), and what is dimmed would be put back, then dimmed again.
    let mut night_at = Instant::now();
    let mut late: Option<(Instant, bool)> = None;
    loop {
        // No longer asked for, what is still dimmed is to go back all the same.
        let watching = night.is_some() || dimmed.is_some();
        let wait = match &screens {
            Some(s) if s.internal.is_some() => Some(FOLLOW),
            _ => watching.then_some(NIGHT_TICK),
        };
        let first = match wait {
            Some(wait) => match asks.recv_timeout(wait) {
                Ok(ask) => Some(ask),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match asks.recv() {
                Ok(ask) => Some(ask),
                Err(_) => return,
            },
        };
        if watching && night_at.elapsed() >= NIGHT_TICK {
            night_at = Instant::now();
            follow_clock(night, &mut dimmed, &mut late, screens.as_ref());
        }
        let Some(first) = first else {
            // On its way to a level just set, the screen says nothing worth showing.
            if known().set_at.is_none_or(|at| at.elapsed() > SETTLE) {
                let begun = Instant::now();
                if let Some(level) = screens.as_ref().and_then(Screens::read_internal) {
                    note(INTERNAL, level, begun);
                }
            }
            continue;
        };
        // Everything waiting, each display's latest level only.
        let mut wanted: Vec<(String, u8)> = Vec::new();
        for ask in std::iter::once(first).chain(asks.try_iter()) {
            match ask {
                Ask::Open => {
                    let begun = Instant::now();
                    let found = Screens::find();
                    publish(found.read(), begun);
                    screens = Some(found);
                }
                Ask::Close => {
                    // A level let go of as the card closed still goes.
                    apply(screens.as_ref(), &std::mem::take(&mut wanted));
                    screens = None;
                }
                Ask::Set(id, level) => {
                    wanted.retain(|(w, _)| *w != id);
                    wanted.push((id, level));
                }
                Ask::Night(asked) => {
                    night = asked;
                    night_at = Instant::now();
                    late = None;
                    follow_clock(night, &mut dimmed, &mut late, screens.as_ref());
                }
            }
        }
        if !wanted.is_empty() {
            apply(screens.as_ref(), &wanted);
        }
    }
}

/// The clock moved on: evening dims the displays, morning puts them back; `late`: when the displays not
/// there for it were last looked for, and whether that was at night.
fn follow_clock(night: Option<Night>, dimmed: &mut Option<night::Dimmed>, late: &mut Option<(Instant, bool)>, open: Option<&Screens>) {
    let tonight = night.and_then(|n| Some((n.now()?, n.level)));
    let due = night::due(tonight, dimmed.as_ref());
    match (tonight, due) {
        (Some(_), true) => {}
        (None, false) => return,
        // Done, but for a display that was asleep or not plugged in.
        _ if late.is_some_and(|(at, dark)| dark == tonight.is_some() && at.elapsed() < LATE_TICK) => return,
        _ => {}
    }
    if tonight.is_some() {
        *late = Some((Instant::now(), true));
    }
    let found;
    let screens = match open {
        Some(open) => open,
        None => {
            found = Screens::find();
            &found
        }
    };
    let now: Vec<(String, u8)> = screens.read().into_iter().map(|d| (d.id, d.level)).collect();
    if now.is_empty() {
        // The lid closed, or every monitor asleep: at the next look.
        return;
    }
    let (set, mut kept) = night::plan(tonight, dimmed.as_ref(), &now);
    if (tonight.is_some() && due) || !set.is_empty() {
        println!("brightness: {} {} display(s)", if tonight.is_some() { "night, dimming" } else { "back from the night," }, set.len());
    }
    // Kept first: stopped half-way, the next run still knows the levels from before.
    if kept.is_some() && kept != *dimmed {
        night::save(kept.as_ref());
    }
    let mut missed = false;
    for (id, level) in &set {
        let from = now.iter().find(|(n, _)| n == id).map_or(*level, |(_, at)| *at);
        let begun = Instant::now();
        match screens.glide(id, from, *level) {
            Ok(()) => note(id, *level, begun),
            Err(e) => {
                eprintln!("brightness: could not bring {id} to {level} ({e:#})");
                // Tried again at a later look, evening or morning, from wherever it stopped.
                if kept.is_none() {
                    kept = dimmed.as_ref().map(|d| night::Dimmed { before: Vec::new(), ..d.clone() });
                }
                if let Some(d) = kept.as_mut() {
                    d.missed(id, *level, screens.level(id).unwrap_or(from));
                    missed = true;
                }
            }
        }
    }
    if tonight.is_none() || missed {
        night::save(kept.as_ref());
    }
    if tonight.is_none() {
        *late = kept.is_some().then(|| (Instant::now(), false));
    }
    *dimmed = kept;
}

fn apply(screens: Option<&Screens>, wanted: &[(String, u8)]) {
    let Some(screens) = screens else { return };
    for (id, level) in wanted {
        if let Err(e) = screens.set(id, *level) {
            eprintln!("brightness: could not set {id} to {level} ({e:#})");
            // Not where the slider says: back to where the display is.
            let begun = Instant::now();
            if let Some(level) = screens.level(id) {
                note(id, level, begun);
            }
        }
    }
}

/// New readings, taken from `begun` on: the card follows when they changed. A level set since stays.
fn publish(mut found: Vec<Display>, begun: Instant) {
    {
        let mut known = known();
        if known.set_at.is_some_and(|at| at >= begun) {
            for d in &mut found {
                if let Some(set) = known.displays.iter().find(|k| k.id == d.id) {
                    d.level = set.level;
                }
            }
        }
        if known.displays == found {
            return;
        }
        known.displays = found;
    }
    crate::calendar::panel_data_changed();
}

/// Display `id` read (or put) at `level`, from `begun` on.
fn note(id: &str, level: u8, begun: Instant) {
    let mut now = displays();
    if let Some(d) = now.iter_mut().find(|d| d.id == id) {
        d.level = level;
    }
    publish(now, begun);
}

/// The built-in screen's id.
const INTERNAL: &str = "internal";

/// The displays held open while the card is.
struct Screens {
    internal: Option<Wmi>,
    monitors: Vec<Monitor>,
}

/// An external monitor that answered: its DDC/CI handle, and what its full luminance is.
struct Monitor {
    id: String,
    name: String,
    handle: HANDLE,
    max: u32,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = unsafe { DestroyPhysicalMonitor(self.handle) };
    }
}

impl Monitor {
    fn read(&self) -> Option<(u32, u32)> {
        vcp_luminance(self.handle)
    }
}

/// A monitor's luminance and its maximum; `None` when it does not answer (no DDC/CI, or off in its
/// menu). Asked twice: the first message after a pause is often lost.
fn vcp_luminance(handle: HANDLE) -> Option<(u32, u32)> {
    for _ in 0..2 {
        let (mut now, mut max) = (0u32, 0u32);
        if unsafe { GetVCPFeatureAndVCPFeatureReply(handle, VCP_LUMINANCE, None, &mut now, Some(&mut max)) } != 0 && max > 0 {
            return Some((now, max));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

impl Screens {
    fn find() -> Self {
        // A desktop has no such class instance: nothing to say about it.
        let internal = Wmi::connect().ok().filter(|w| w.read().is_ok());
        Screens { internal, monitors: monitors() }
    }

    fn read_internal(&self) -> Option<u8> {
        self.internal.as_ref()?.read().ok()
    }

    fn read(&self) -> Vec<Display> {
        let mut found = Vec::new();
        if let Some(level) = self.read_internal() {
            found.push(Display { id: INTERNAL.into(), name: String::new(), internal: true, level });
        }
        for m in &self.monitors {
            if let Some((now, max)) = m.read() {
                found.push(Display { id: m.id.clone(), name: m.name.clone(), internal: false, level: percent(now, max) });
            }
        }
        found
    }

    /// Display `id`'s level now.
    fn level(&self, id: &str) -> Option<u8> {
        if id == INTERNAL {
            return self.read_internal();
        }
        self.monitors.iter().find(|m| m.id == id)?.read().map(|(now, max)| percent(now, max))
    }

    /// Bring display `id` from one level to another: the built-in screen over a second or so, a monitor
    /// (slow to answer, and which keeps each level it is given) at once.
    fn glide(&self, id: &str, from: u8, to: u8) -> Result<()> {
        const STEPS: i32 = 20;
        if id == INTERNAL {
            for step in 1..STEPS {
                self.set(id, (from as i32 + (to as i32 - from as i32) * step / STEPS) as u8)?;
                std::thread::sleep(Duration::from_millis(40));
            }
        }
        self.set(id, to)
    }

    fn set(&self, id: &str, level: u8) -> Result<()> {
        if id == INTERNAL {
            return self.internal.as_ref().context("no built-in screen")?.set(level);
        }
        let m = self.monitors.iter().find(|m| m.id == id).context("the monitor is gone")?;
        // Twice, as for a reading: the first message after a pause is often lost.
        for _ in 0..2 {
            let taken = unsafe { SetVCPFeature(m.handle, VCP_LUMINANCE, from_percent(level, m.max)) } != 0;
            // What DDC/CI asks between two commands.
            std::thread::sleep(Duration::from_millis(50));
            if taken {
                return Ok(());
            }
        }
        bail!("the monitor did not take it")
    }
}

/// `now` of `max`, in percent, and back.
fn percent(now: u32, max: u32) -> u8 {
    ((now.min(max) as u64 * 100 + max as u64 / 2) / max.max(1) as u64) as u8
}

fn from_percent(level: u8, max: u32) -> u32 {
    ((level.min(100) as u64 * max as u64 + 50) / 100) as u32
}

/// The external monitors that answer over DDC/CI.
fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn visit(handle: HMONITOR, _: HDC, _: *mut RECT, into: LPARAM) -> BOOL {
        unsafe { &mut *(into.0 as *mut Vec<HMONITOR>) }.push(handle);
        true.into()
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(visit), LPARAM(&mut handles as *mut _ as isize)) };
    let targets = targets();
    let mut found = Vec::new();
    for handle in handles {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !unsafe { GetMonitorInfoW(handle, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
            continue;
        }
        let source = crate::win::from_wide(&info.szDevice);
        // Duplicated screens share a source: several targets, in the order of its physical monitors.
        let here: Vec<&Target> = targets.iter().filter(|t| t.source == source).collect();
        if !here.is_empty() && here.iter().all(|t| t.internal) {
            continue;
        }
        let mut count = 0u32;
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(handle, &mut count) }.is_err() || count == 0 {
            continue;
        }
        let mut physical = vec![PHYSICAL_MONITOR::default(); count as usize];
        if unsafe { GetPhysicalMonitorsFromHMONITOR(handle, &mut physical) }.is_err() {
            continue;
        }
        for (i, p) in physical.iter().enumerate() {
            // Copied out: the structure is packed.
            let (handle, description) = (p.hPhysicalMonitor, p.szPhysicalMonitorDescription);
            // Held from here on, so one that does not answer is let go of.
            let target = here.get(i);
            // By the monitor itself: Windows numbers its sources anew as screens come and go.
            let id = target.map(|t| t.path.clone()).filter(|p| !p.is_empty()).unwrap_or_else(|| format!("{source}/{i}"));
            let mut monitor = Monitor { id, name: String::new(), handle, max: 0 };
            if target.is_some_and(|t| t.internal) {
                continue;
            }
            let Some((_, max)) = vcp_luminance(handle) else { continue };
            monitor.max = max;
            monitor.name = target.map(|t| t.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| crate::win::from_wide(&description));
            found.push(monitor);
        }
    }
    found
}

/// An active screen: the GDI source showing on it, its device path, its name, whether it is built in.
struct Target {
    source: String,
    path: String,
    name: String,
    internal: bool,
}

fn targets() -> Vec<Target> {
    let (mut paths, mut modes) = (0u32, 0u32);
    if unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) }.is_err() {
        return Vec::new();
    }
    let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    if unsafe { QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), None) }.is_err() {
        return Vec::new();
    }
    path.truncate(paths as usize);
    path.iter()
        .filter_map(|p| {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: p.targetInfo.adapterId,
                    id: p.targetInfo.id,
                },
                ..Default::default()
            };
            let ok = unsafe { DisplayConfigGetDeviceInfo(&mut source.header) == 0 && DisplayConfigGetDeviceInfo(&mut target.header) == 0 };
            ok.then(|| Target {
                source: crate::win::from_wide(&source.viewGdiDeviceName),
                path: crate::win::from_wide(&target.monitorDevicePath),
                name: crate::win::from_wide(&target.monitorFriendlyDeviceName),
                internal: [
                    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL,
                    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED,
                    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED,
                    DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS,
                ]
                .contains(&target.outputTechnology),
            })
        })
        .collect()
}

/// The built-in screen, over WMI (`root\wmi`).
struct Wmi {
    services: IWbemServices,
}

impl Wmi {
    fn connect() -> Result<Self> {
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).context("WbemLocator")?;
            let none = BSTR::new();
            let services = locator.ConnectServer(&BSTR::from(r"ROOT\WMI"), &none, &none, &none, 0, &none, None).context("ConnectServer")?;
            blanket(&services)?;
            Ok(Wmi { services })
        }
    }

    /// The active instance of `class` (the built-in screen's; there is one).
    fn active(&self, class: &str) -> Result<IWbemClassObject> {
        let query = BSTR::from(format!("SELECT * FROM {class} WHERE Active=TRUE"));
        unsafe {
            let rows: IEnumWbemClassObject =
                self.services.ExecQuery(&BSTR::from("WQL"), &query, WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None).context("ExecQuery")?;
            blanket(&rows)?;
            let mut row = [None];
            let mut got = 0u32;
            // A few seconds at most: WMI can be busy.
            rows.Next(3000, &mut row, &mut got).ok().context("Next")?;
            row[0].take().with_context(|| format!("no active {class}"))
        }
    }

    fn read(&self) -> Result<u8> {
        let level = get(&self.active("WmiMonitorBrightness")?, w!("CurrentBrightness"))?;
        Ok(u32::try_from(&level).context("CurrentBrightness")?.min(100) as u8)
    }

    fn set(&self, level: u8) -> Result<()> {
        let path = BSTR::try_from(&get(&self.active("WmiMonitorBrightnessMethods")?, w!("__PATH"))?).context("__PATH")?;
        unsafe {
            let mut class = None;
            self.services.GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None).context("GetObject")?;
            let mut signature = None;
            let mut out = None;
            class.context("no class")?.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, &mut out).context("GetMethod")?;
            let input = signature.context("no signature")?.SpawnInstance(0).context("SpawnInstance")?;
            input.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0).context("Timeout")?;
            input.Put(w!("Brightness"), 0, &VARIANT::from(level), 0).context("Brightness")?;
            self.services.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, &input, None, None).context("ExecMethod")
        }
    }
}

fn get(object: &IWbemClassObject, name: PCWSTR) -> Result<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { object.Get(name, 0, &mut value, None, None) }?;
    Ok(value)
}

/// WMI answers only a caller it may impersonate. Set on the interface called through, itself: a
/// blanket is per proxy, and one cast to `IUnknown` is another.
fn blanket(proxy: impl windows::core::Param<windows::core::IUnknown>) -> Result<()> {
    /// `RPC_C_AUTHN_WINNT`, `RPC_C_AUTHZ_NONE`.
    const NTLM: u32 = 10;
    const NO_AUTHZ: u32 = 0;
    unsafe { CoSetProxyBlanket(proxy, NTLM, NO_AUTHZ, None, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE) }.context("CoSetProxyBlanket")
}

/// `--brightness [id level]`: the displays and their levels, then one set (`night` for the id: dimmed
/// to the level, then put back).
#[cfg(feature = "dev")]
pub fn probe(set: Option<(&str, u8)>) -> Result<()> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    for t in targets() {
        println!("screen {:?} on {} (built in: {})", t.name, t.source, t.internal);
    }
    match Wmi::connect().and_then(|w| w.read()) {
        Ok(level) => println!("built in: {level}%"),
        Err(e) => println!("built in: none ({e:#})"),
    }
    let begun = Instant::now();
    let screens = Screens::find();
    for d in screens.read() {
        println!("{:<20} {:>3}%  {}", d.id, d.level, d.name);
    }
    println!("read in {:?}", begun.elapsed());
    if let Some(("night", level)) = set {
        // The evening then the morning, on the displays as they are; nothing kept in the file.
        let levels = |s: &Screens| s.read().into_iter().map(|d| (d.id, d.level)).collect::<Vec<_>>();
        let (down, kept) = night::plan(Some((0, level)), None, &levels(&screens));
        for (id, to) in &down {
            screens.glide(id, screens.level(id).unwrap_or(*to), *to)?;
        }
        println!("night: {:?}", levels(&screens));
        std::thread::sleep(Duration::from_secs(1));
        for (id, to) in &night::plan(None, kept.as_ref(), &levels(&screens)).0 {
            screens.glide(id, level, *to)?;
        }
        println!("morning: {:?}", levels(&screens));
    } else if let Some((id, level)) = set {
        let begun = Instant::now();
        screens.set(id, level)?;
        println!("set in {:?}; reads {:?}", begun.elapsed(), screens.read());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{from_percent, percent};

    /// A monitor's own scale is not always 0..100: every percent comes back as itself on one at
    /// least as fine.
    #[test]
    fn levels_survive_a_monitors_own_scale() {
        for max in [100, 120, 255, 1000] {
            for level in 0..=100u8 {
                assert_eq!(percent(from_percent(level, max), max), level, "{level}% of {max}");
            }
        }
        assert_eq!(percent(300, 100), 100, "past its own maximum");
        assert_eq!(percent(5, 0), 0, "no maximum: no division by it");
    }
}
