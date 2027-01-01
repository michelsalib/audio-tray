//! Explorer integration: the pair of controls drawn inside the taskbar itself.
//!
//! `InitializeXamlDiagnosticsEx` loads `audio_tray_tap.dll` into `explorer.exe`, where it decorates
//! our `Shell_NotifyIcon` entry (registered unconditionally by `crate::tray`). Optional by contract:
//! every error here means "the plain icon carries on alone", never fatal. See
//! `crates/taskbar-tap/FINDINGS.md`.
//!
//! Taking the strip down is a revert in place, never an unload; the DLL stays loaded and inert.
//! Revert triggers: quit → [`revert`]; killed → the TAP's watch on the `pid=` owner; Explorer
//! restart → nothing to revert, [`apply_at_restart`] re-injects; `--taskbar-revert` → [`revert`].
//! A relaunch hands the loaded TAP the new owner ([`offer_handover`]); Explorer is restarted only
//! for a TAP from another build or one that does not answer. XAML Diagnostics is single-consumer
//! (TranslucentTB, Windhawk use the same endpoint).

use std::path::PathBuf;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use tap_proto::{
    key, CONTROL_CLASS as TAP_CONTROL_CLASS, ENDPOINT_NAME, GLYPH_ROUND_EARBUDS, GLYPH_WIRELESS_EARBUDS, HANDOVER_ACCEPTED, HANDOVER_DECLINED,
    HANDOVER_MAGIC, TAP_DLL, WM_TAP_RESTYLE, WM_TAP_REVERT,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, PostMessageW};
use windows_core::{GUID, HRESULT, PCSTR, PCWSTR};

use crate::config::Config;

pub use tap_proto::{WM_MUSIC_PROGRESS, WM_TASKBAR_ACTION, WM_TASKBAR_RESTARTED, WM_TASKBAR_SCROLL};

#[cfg(feature = "dev")]
use tap_proto::RECEIVER_CLASS as RECEIVER_CLASS_NAME;

/// The TAP's class id, matched by the DLL's `DllGetClassObject`.
const CLSID_TAP: GUID = GUID::from_u128(tap_proto::CLSID_TAP);

type InitializeXamlDiagnosticsEx = unsafe extern "system" fn(
    end_point_name: PCWSTR,
    pid: u32,
    wsz_dll_xaml_diagnostics: PCWSTR,
    wsz_tap_dll_name: PCWSTR,
    tap_clsid: GUID,
    wsz_initialization_data: PCWSTR,
) -> HRESULT;

/// Path to the TAP, if it shipped with this build.
fn tap_path() -> Result<PathBuf> {
    let dir = std::env::current_exe()?
        .parent()
        .context("exe has no parent directory")?
        .to_path_buf();
    let dll = dir.join(TAP_DLL);
    if !dll.is_file() {
        bail!("{TAP_DLL} not found next to the exe");
    }
    Ok(dll)
}

/// Shell process and time of the last successful injection, to suppress a duplicate.
static LAST_INJECTED: Mutex<Option<(u32, Instant)>> = Mutex::new(None);

/// Whether a strip of ours is currently up, as far as we know. See [`strip_is_up`].
static STRIP_UP: AtomicBool = AtomicBool::new(false);

/// Whether the strip is up and so owns left clicks on our tray icon (the shell also delivers a
/// segment click as a tray-icon click). Optimistic — it tracks our injections and reverts only —
/// so the icon's right click stays live regardless.
pub fn strip_is_up() -> bool {
    STRIP_UP.load(SeqCst)
}

/// Inject the TAP into the shell's Explorer. Best-effort by contract: every error
/// means "no strip this time", and the message says why.
fn enable(icons: StripIcons, config: &Config) -> Result<()> {
    // Cleared first so any failure leaves it false.
    STRIP_UP.store(false, SeqCst);
    let dll = tap_path()?;
    let pid = shell_pid()?;
    inject(pid, &dll, icons, config)?;
    if let Ok(mut last) = LAST_INJECTED.lock() {
        *last = Some((pid, Instant::now()));
    }
    STRIP_UP.store(true, SeqCst);
    // The initialization data had to leave the tile out: hand the TAP the whole of it by
    // WM_COPYDATA (no cap) once it is up, as a handover from its own owner.
    if TRIMMED.swap(false, SeqCst) {
        let config = config.clone();
        std::thread::spawn(move || {
            for _ in 0..10 {
                std::thread::sleep(Duration::from_millis(500));
                if offer_handover(icons, std::process::id(), &config).is_ok() {
                    return;
                }
            }
            eprintln!("taskbar: could not hand the TAP the tile it was injected without");
        });
    }
    Ok(())
}

/// Set when the injection's initialization data went without the tile (see [`init_data`]).
static TRIMMED: AtomicBool = AtomicBool::new(false);

/// Whether we injected into this same Explorer a moment ago.
fn just_injected(pid: u32) -> bool {
    /// Covers "started as the shell came up"; short enough not to block a deliberate re-inject.
    const WINDOW: Duration = Duration::from_secs(10);

    LAST_INJECTED
        .lock()
        .ok()
        .and_then(|last| *last)
        .is_some_and(|(was, at)| was == pid && at.elapsed() < WINDOW)
}

/// Ask the injected TAP to undo its changes in place (it stays loaded). `owner_pid` 0 is
/// unconditional; otherwise the TAP ignores it once another process owns the strip. Best-effort.
pub fn revert(owner_pid: u32) {
    // Unconditionally: the plain icon's clicks matter again from here on.
    STRIP_UP.store(false, SeqCst);
    *PROGRESS_REPORTED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = (0, 0);
    if let Some(e) = post_to_taps(WM_TAP_REVERT, owner_pid as usize) {
        eprintln!("taskbar: could not ask for a revert ({e})");
    }
}

/// (control window, reported window) last posted by [`report_progress_window`]. Cleared by
/// [`revert`]: the TAP forgets the window when it reverts, so it must be told again.
static PROGRESS_REPORTED: Mutex<(isize, isize)> = Mutex::new((0, 0));

/// Tell the TAP which window carries our taskbar progress bar (`None`: none), so its revert can
/// clear exactly that window when this process dies. Posted only on change (per TAP instance).
/// Best-effort.
pub fn report_progress_window(hwnd: Option<HWND>) {
    let Some(control) = control_window() else {
        return;
    };
    let reported = hwnd.map_or(0, |hwnd| hwnd.0 as isize);
    let mut last = PROGRESS_REPORTED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last == (control.0 as isize, reported) {
        return;
    }
    let posted = unsafe {
        PostMessageW(Some(control), tap_proto::WM_TAP_PROGRESS_WINDOW, WPARAM(reported as usize), LPARAM(0))
    };
    if posted.is_ok() {
        *last = (control.0 as isize, reported);
    }
}

/// Post `message` to every TAP control window (one per taskbar). Posted, not sent: never block on
/// Explorer's UI thread. The last failure, if any did.
fn post_to_taps(message: u32, wparam: usize) -> Option<windows_core::Error> {
    let mut failed = None;
    for control in crate::win::windows_by_class(TAP_CONTROL_CLASS) {
        if let Err(e) = unsafe { PostMessageW(Some(control), message, WPARAM(wparam), LPARAM(0)) } {
            failed = Some(e);
        }
    }
    failed
}

/// A notification went to the bell's list (its banner flew into it): the TAP rings the bell.
pub fn ring_bell() {
    post_to_taps(tap_proto::WM_TAP_BELL_RING, 0);
}

/// Tell the TAP which of the calendar's cards is open (`tap_proto::OPEN_*`): it lights that button
/// and keeps the clock's and the bell's tooltips off the panel meanwhile.
pub fn notify_panel(open: usize) {
    post_to_taps(tap_proto::WM_TAP_PANEL, open);
}

/// Tell the TAP the now-playing state file changed, so it re-reads it instead of polling the
/// file. Best-effort: the TAP still re-checks the file on a slow timer.
pub fn notify_music_changed() {
    post_to_taps(tap_proto::WM_TAP_MUSIC_CHANGED, 0);
}

/// The TAP's last `WM_TASKBAR_STATUS` (`tap_proto::STATUS_*` bits).
static STATUS: AtomicUsize = AtomicUsize::new(0);

pub fn set_status(bits: usize) {
    if STATUS.swap(bits, SeqCst) != bits {
        if bits == 0 {
            println!("taskbar: TAP status 0x0");
        } else {
            eprintln!("taskbar: TAP status 0x{bits:x}");
        }
    }
}

/// A one-line note for the flyout when part of the taskbar integration is not working; `None`
/// when all is well. Pure on the status bits, for testing.
pub fn status_notice(bits: usize) -> Option<&'static str> {
    if bits & tap_proto::STATUS_SHAPE_CHANGED != 0 {
        Some(crate::lang::tr("Taskbar buttons partly unavailable on this Windows build", "Boutons de la barre des tâches en partie indisponibles sur cette version de Windows"))
    } else if bits & tap_proto::STATUS_NO_STRIP != 0 {
        Some(crate::lang::tr("Taskbar buttons could not be placed", "Impossible de placer les boutons dans la barre des tâches"))
    } else if bits & tap_proto::STATUS_REORDER_FAILED != 0 {
        Some(crate::lang::tr("Could not move the tray icons next to wifi", "Impossible de placer les icônes à côté du Wi-Fi"))
    } else {
        None
    }
}

/// [`status_notice`] for the current status.
pub fn current_notice() -> Option<&'static str> {
    status_notice(STATUS.load(SeqCst))
}

/// The injected TAP's control window, if there is one.
fn control_window() -> Option<HWND> {
    window_by_class(TAP_CONTROL_CLASS)
}

/// A top-level window with this exact class name, in any process. `EnumWindows`, because
/// `FindWindow` does not find these windows across processes.
fn window_by_class(class_name: &str) -> Option<HWND> {
    let mut found = None;
    crate::win::enum_windows(|hwnd| {
        if crate::win::class_name(hwnd) == class_name {
            found = Some(hwnd);
        }
        found.is_none()
    });
    found
}

/// The process owning the desktop window: the Explorer hosting the taskbar.
fn shell_pid() -> Result<u32> {
    let hwnd = unsafe { GetShellWindow() };
    if hwnd.0.is_null() {
        bail!("no shell window — Explorer is not running");
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        bail!("could not resolve the shell process id");
    }
    Ok(pid)
}

fn inject(pid: u32, dll: &std::path::Path, icons: StripIcons, config: &Config) -> Result<()> {
    // No import library for the system XAML runtime: resolve dynamically.
    let xaml = crate::win::wide("Windows.UI.Xaml.dll");
    let module = unsafe { LoadLibraryW(PCWSTR(xaml.as_ptr())) }.context("load Windows.UI.Xaml.dll")?;
    let symbol = unsafe { GetProcAddress(module, PCSTR(c"InitializeXamlDiagnosticsEx".as_ptr().cast())) }
        .context("Windows.UI.Xaml.dll does not export InitializeXamlDiagnosticsEx")?;
    // SAFETY: the export has this signature (documented, `xamlOM.h`).
    let initialize: InitializeXamlDiagnosticsEx = unsafe { std::mem::transmute(symbol) };

    // Both DLL parameters get the TAP's own path, matching the known-good C++ TAPs.
    let endpoint = crate::win::wide(ENDPOINT_NAME);
    let path = crate::win::wide(&dll.to_string_lossy());
    let init_data = crate::win::wide(&init_data(icons, std::process::id(), Payload::Injection, config));

    let hr = unsafe {
        initialize(
            PCWSTR(endpoint.as_ptr()),
            pid,
            PCWSTR(path.as_ptr()),
            PCWSTR(path.as_ptr()),
            CLSID_TAP,
            PCWSTR(init_data.as_ptr()),
        )
    };
    if hr.is_err() {
        // Name the likeliest cause: another consumer holds the endpoint.
        bail!(
            "InitializeXamlDiagnosticsEx failed: 0x{:08x} ({}). \
             The {ENDPOINT_NAME} endpoint takes one consumer at a time — if \
             TranslucentTB, Windhawk or another taskbar tool is running, that is \
             the first thing to rule out.",
            hr.0,
            windows_core::Error::from(hr).message()
        );
    }
    Ok(())
}

/// What the strip should draw right now: the current devices' icons, resolved through
/// [`crate::config::Config::icon_of`] like every other surface's (earbuds via [`strip_glyph`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StripIcons {
    pub output: char,
    pub input: char,
    pub output_muted: bool,
    pub input_muted: bool,
    /// An app holds the microphone open (red dot; see [`crate::audio::mic`]). Independent of
    /// `input_muted`, as Windows' own indicator is.
    pub input_recording: bool,
}

/// Fallbacks for when the devices cannot be resolved: Volume and Microphone.
impl Default for StripIcons {
    fn default() -> Self {
        Self {
            output: '\u{E767}',
            input: '\u{E720}',
            output_muted: false,
            input_muted: false,
            input_recording: false,
        }
    }
}

/// The codepoint the strip should carry for an icon: `IconId::glyph`, except the hand-drawn earbuds
/// map to marker codepoints so the TAP draws the real shape instead of the headphone fallback.
pub fn strip_glyph(icon: crate::icons::IconId) -> char {
    use crate::icons::IconId;
    match icon {
        IconId::WirelessEarbuds => GLYPH_WIRELESS_EARBUDS,
        IconId::RoundEarbuds => GLYPH_ROUND_EARBUDS,
        other => other.glyph(),
    }
}

/// Alpha applied to the accent fill, as hex: half, to match the weight of the shell's own buttons.
const PILL_ALPHA: &str = "80";

/// The `key=value;` init payload for the TAP, read once in `SetSite` (or on a handover), from the
/// tray's `config`. [`key::TOOLTIP`] is matched as a substring of our icon's accessible name
/// ([`crate::tray::TRAY_MARKER`] is the stable part); [`key::PID`] is the owner the TAP watches and
/// reverts on exit; [`key::HIDE_VOLUME`]/[`key::HIDE_MIC`] collapse Windows' own indicators;
/// [`key::TILE`] names the app button for the music tile (empty = off); [`key::VER`]/[`key::TAP`]/
/// [`key::HWND`] identify the build and receiver for [`offer_handover`].
fn init_data(icons: StripIcons, owner_pid: u32, payload: Payload, config: &Config) -> String {
    let [r, g, b] = crate::theme::accent_rgb();
    let buttons = config.strip.enabled;
    let tile = if config.tile_shown() { config.music.tile.clone() } else { String::new() };
    // A cover-only tile: just the cover's width (the TAP drops the text column and its gap).
    let strip = match config.music.tile_style {
        crate::config::TileStyle::Cover => COVER_ONLY_WIDTH,
        _ => FULL_WIDTH,
    };
    let tap = tap_path().map(|path| path.display().to_string()).unwrap_or_default();
    let flag = |on: bool| u8::from(on).to_string();
    let pairs = [
        (key::TOOLTIP, crate::tray::TRAY_MARKER.to_string()),
        (key::OUT, format!("{:04X}", icons.output as u32)),
        (key::IN, format!("{:04X}", icons.input as u32)),
        (key::OUT_MUTED, flag(icons.output_muted)),
        (key::IN_MUTED, flag(icons.input_muted)),
        (key::IN_RECORDING, flag(icons.input_recording)),
        (key::ACCENT, format!("{r:02X}{g:02X}{b:02X}")),
        (key::ALPHA, PILL_ALPHA.to_string()),
        // Windows' own icons are only hidden, and the tray only reordered, for our buttons.
        (key::HIDE_VOLUME, flag(buttons && config.strip.hide_windows_volume)),
        (key::HIDE_MIC, flag(buttons && config.strip.hide_windows_mic)),
        (key::REORDER, flag(buttons && config.strip.next_to_wifi)),
        (key::TILE, tile),
        (key::PID, owner_pid.to_string()),
        (key::VER, env!("CARGO_PKG_VERSION").to_string()),
        (key::PROTO, tap_proto::PROTOCOL.to_string()),
        (key::HWND, RECEIVER.load(SeqCst).to_string()),
    ];
    // Only when they differ from the TAP's defaults (buttons on, the full tile width): the
    // initialization data arrives empty past roughly 256 characters, so every key costs.
    let mut pairs = pairs.to_vec();
    if !buttons {
        pairs.push((key::BUTTONS, "0".to_string()));
    }
    // Not tied to the buttons: the strip does not replace the layout indicator. Off is the default.
    if config.strip.hide_windows_language {
        pairs.push((key::HIDE_LANGUAGE, "1".to_string()));
    }
    // The clock's clicks open our calendar, or the bell's our notifications, instead of the
    // shell's (the TAP splits the button either way; the hook takes only the parts that are ours).
    // Off is the default; the bell alone leaves the clock's own taps to the shell.
    if config.calendar.enabled {
        pairs.push((key::CLOCK, tap_proto::CLOCK_CALENDAR.to_string()));
    } else if config.calendar.bell {
        pairs.push((key::CLOCK, tap_proto::CLOCK_BELL_ONLY.to_string()));
    }
    // Windows' battery icon's clicks open our batteries (on a laptop, asked for, and injected anyway).
    if config.uses_windows_battery_icon() {
        pairs.push((key::BATTERY, "1".to_string()));
    }
    if config.uses_windows_network_icon() {
        pairs.push((key::NETWORK, "1".to_string()));
    }
    // The DLL path only matters to a handover's compatibility check, which comes by WM_COPYDATA
    // (no length cap); the injection's initialization data cannot spare its 70-odd characters.
    if payload == Payload::Handover {
        pairs.push((key::TAP, tap));
    }
    // A fresh TAP starts at the full width, so an injection names only the cover width; a TAP
    // taking a handover keeps the width it last had, so a handover always names it.
    if strip != FULL_WIDTH || payload == Payload::Handover {
        pairs.push((key::STRIP, strip.to_string()));
    }
    let data = tap_proto::encode_init(pairs.clone());
    if payload == Payload::Injection && data.len() > INIT_DATA_BUDGET {
        // Past the budget it all arrives empty: the user-named tile is what grows, so it goes,
        // and follows by handover once the TAP is up (see [`enable`]).
        println!("taskbar: the TAP's init data is {} characters; the tile follows by handover", data.len());
        TRIMMED.store(true, SeqCst);
        pairs.retain(|(name, _)| *name != key::TILE);
        return tap_proto::encode_init(pairs);
    }
    data
}

/// Which way the init data travels: as `InitializeXamlDiagnosticsEx`'s initialization data
/// (capped, see [`INIT_DATA_BUDGET`]) or by `WM_COPYDATA` on a handover (uncapped).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Payload {
    Injection,
    Handover,
}

/// Where `InitializeXamlDiagnosticsEx`'s initialization data stops arriving: measured on
/// 26300, a 256-character payload came through and a 273-character one arrived as "".
const INIT_DATA_BUDGET: usize = 256;

/// The music tile's content width for [`crate::config::TileStyle::Cover`]: the cover and its pad.
const COVER_ONLY_WIDTH: u32 = 28;
/// The full tile's content width: the TAP's own default (`music::layout::STRIP_WIDTH`).
const FULL_WIDTH: u32 = 150;

/// Whether the last injection asked for the audio buttons ([`key::BUTTONS`]).
static BUTTONS_WANTED: AtomicBool = AtomicBool::new(true);

/// Whether our audio buttons are on the taskbar: injected, and asked for. With only the music
/// tile, the notification icon is the plain one and its clicks are ours again.
pub fn buttons_up() -> bool {
    strip_is_up() && BUTTONS_WANTED.load(SeqCst)
}

/// Our receiver window, for the [`key::HWND`] key. Set by [`create_receiver`].
static RECEIVER: AtomicIsize = AtomicIsize::new(0);

/// `WM_COPYDATA` `data`, tagged `magic`, to one TAP control window, with `wparam` (the sender's
/// window, or 0), waiting at most `wait_ms` (a wedged shell must not hang the tray). The TAP's
/// answer; `None` when it did not answer.
fn copy_data(control: HWND, magic: usize, data: &str, wparam: usize, wait_ms: u32) -> Option<usize> {
    use windows::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_COPYDATA};

    let payload = crate::win::wide(data);
    let copy = COPYDATASTRUCT {
        dwData: magic,
        cbData: (payload.len() * 2) as u32,
        lpData: payload.as_ptr() as *mut core::ffi::c_void,
    };
    let mut result = 0usize;
    // `WM_COPYDATA` must be sent, not posted.
    let sent = unsafe {
        SendMessageTimeoutW(control, WM_COPYDATA, WPARAM(wparam), LPARAM(&copy as *const COPYDATASTRUCT as isize), SMTO_ABORTIFHUNG, wait_ms, Some(&mut result))
    };
    (sent.0 != 0).then_some(result)
}

/// Hand every TAP loaded in Explorer a fresh init payload naming `owner_pid` as owner. A TAP from
/// this exact build adopts it (no Explorer restart needed); `Err` says why none did.
fn offer_handover(icons: StripIcons, owner_pid: u32, config: &Config) -> Result<()> {
    let payload = init_data(icons, owner_pid, Payload::Handover, config);
    let mut why = Vec::new();
    for control in crate::win::windows_by_class(TAP_CONTROL_CLASS) {
        match copy_data(control, HANDOVER_MAGIC, &payload, RECEIVER.load(SeqCst) as usize, 3_000).map(|result| result as isize) {
            None => why.push("did not answer".to_string()),
            Some(HANDOVER_ACCEPTED) => return Ok(()),
            Some(HANDOVER_DECLINED) => why.push("is from another build".to_string()),
            Some(_) => why.push("predates the handover".to_string()),
        }
    }
    if why.is_empty() {
        bail!("no TAP is loaded");
    }
    bail!("the loaded TAP {}", why.join(", "))
}

/// Make `child_pid` the owner of the strip before this process exits, so the TAP's owner watch
/// does not revert it when we go. For `tray::restart_app`; the child then offers its own handover.
pub fn transfer_owner(child_pid: u32, icons: StripIcons, config: &Config) {
    match offer_handover(icons, child_pid, config) {
        Ok(()) => println!("taskbar: strip handed to pid {child_pid}"),
        Err(e) => eprintln!("taskbar: could not hand the strip to pid {child_pid} ({e:#}); it will be redrawn"),
    }
}

/// Tell an injected TAP the devices changed (codepoint plus flag bits in each message param).
/// Returns whether it was actually posted: the control window appears only after the TAP's first
/// tree callback, and the caller must not remember an unsent restyle as sent.
#[must_use]
pub fn restyle(icons: StripIcons) -> bool {
    let Some(control) = control_window() else {
        return false;
    };
    // The codepoint plus a flag bit each; recording is only ever set for the input.
    let pack = |glyph: char, muted: bool, recording: bool| {
        glyph as usize | if muted { tap_proto::RESTYLE_MUTED } else { 0 } | if recording { tap_proto::RESTYLE_RECORDING } else { 0 }
    };
    let posted = unsafe {
        PostMessageW(
            Some(control),
            WM_TAP_RESTYLE,
            WPARAM(pack(icons.output, icons.output_muted, false)),
            LPARAM(pack(icons.input, icons.input_muted, icons.input_recording) as isize),
        )
    };
    if let Err(e) = posted {
        eprintln!("taskbar: could not restyle the strip ({e})");
        return false;
    }
    true
}

/// What the user did on the injected strip. The TAP only reports; all decisions are made here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    CycleOutput,
    CycleInput,
    OpenPanel,
    /// A click on the taskbar clock.
    OpenCalendar,
    /// A click on the bell beside it.
    OpenNotifications,
    /// A click on Windows' battery icon.
    OpenBatteries,
    /// A click on Windows' network icon.
    OpenNetwork,
    /// Music transport. Codes 10+, deliberately far from the audio ones on the same window.
    MusicPrevious,
    MusicPlayPause,
    MusicNext,
}

impl Action {
    /// Decode an explicit wire code from `tap_proto`.
    pub fn from_code(code: usize) -> Option<Self> {
        match code {
            tap_proto::ACTION_CYCLE_OUTPUT => Some(Self::CycleOutput),
            tap_proto::ACTION_CYCLE_INPUT => Some(Self::CycleInput),
            tap_proto::ACTION_OPEN_PANEL => Some(Self::OpenPanel),
            tap_proto::ACTION_OPEN_CALENDAR => Some(Self::OpenCalendar),
            tap_proto::ACTION_OPEN_NOTIFICATIONS => Some(Self::OpenNotifications),
            tap_proto::ACTION_OPEN_BATTERIES => Some(Self::OpenBatteries),
            tap_proto::ACTION_OPEN_NETWORK => Some(Self::OpenNetwork),
            tap_proto::ACTION_MUSIC_PREVIOUS => Some(Self::MusicPrevious),
            tap_proto::ACTION_MUSIC_PLAY_PAUSE => Some(Self::MusicPlayPause),
            tap_proto::ACTION_MUSIC_NEXT => Some(Self::MusicNext),
            _ => None,
        }
    }

    /// The same codes in the other direction, for [`post_action`].
    #[cfg(feature = "dev")]
    fn code(self) -> usize {
        match self {
            Self::CycleOutput => tap_proto::ACTION_CYCLE_OUTPUT,
            Self::CycleInput => tap_proto::ACTION_CYCLE_INPUT,
            Self::OpenPanel => tap_proto::ACTION_OPEN_PANEL,
            Self::OpenCalendar => tap_proto::ACTION_OPEN_CALENDAR,
            Self::OpenNotifications => tap_proto::ACTION_OPEN_NOTIFICATIONS,
            Self::OpenBatteries => tap_proto::ACTION_OPEN_BATTERIES,
            Self::OpenNetwork => tap_proto::ACTION_OPEN_NETWORK,
            Self::MusicPrevious => tap_proto::ACTION_MUSIC_PREVIOUS,
            Self::MusicPlayPause => tap_proto::ACTION_MUSIC_PLAY_PAUSE,
            Self::MusicNext => tap_proto::ACTION_MUSIC_NEXT,
        }
    }
}

/// Dev: post the gesture the strip would have sent to a running tray (taskbar clicks cannot be
/// synthesised). Exercises everything from [`WM_TASKBAR_ACTION`] inward, not the TAP's half.
#[cfg(feature = "dev")]
pub fn post_action(action: Action) -> Result<()> {
    let receiver = window_by_class(RECEIVER_CLASS_NAME)
        .context("no receiver window — audio-tray is not running")?;
    unsafe { PostMessageW(Some(receiver), WM_TASKBAR_ACTION, WPARAM(action.code()), LPARAM(0)) }
        .context("post the action to the tray")
}

/// Dev: post the scroll the TAP would send for `notches` (fractional allowed, as from a touchpad).
#[cfg(feature = "dev")]
pub fn post_scroll(flow: crate::audio::Flow, notches: f32) -> Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;

    let receiver = window_by_class(RECEIVER_CLASS_NAME)
        .context("no receiver window — audio-tray is not running")?;
    let delta = (notches * WHEEL_DELTA as f32).round() as i32;
    unsafe {
        PostMessageW(
            Some(receiver),
            WM_TASKBAR_SCROLL,
            WPARAM(flow_code(flow)),
            LPARAM(delta as isize),
        )
    }
    .context("post the scroll to the tray")
}

/// Post a progress-bar value (`None` clears) to the tray thread, whose STA owns `ITaskbarList3`
/// (the music feed runs on an MTA).
pub fn post_progress(fraction: Option<f64>, playing: bool) -> Result<()> {
    let receiver = receiver().context("no receiver window — the tray is not up")?;
    // `wParam`: the fraction in `PROGRESS_SCALE`ths, or `PROGRESS_NONE` to clear.
    let step = match fraction {
        Some(fraction) => (fraction.clamp(0.0, 1.0) * PROGRESS_SCALE as f64).round() as usize,
        None => PROGRESS_NONE,
    };
    unsafe {
        PostMessageW(
            Some(receiver),
            WM_MUSIC_PROGRESS,
            WPARAM(step),
            LPARAM(isize::from(playing)),
        )
    }
    .context("post the progress to the tray")
}

/// Apply a [`WM_MUSIC_PROGRESS`] payload on the tray's STA. Clears instead while the strip is down
/// (after `--taskbar-revert` the feed keeps polling).
pub fn apply_progress(step: usize, playing: bool) {
    let fraction = (step != PROGRESS_NONE).then(|| step as f64 / PROGRESS_SCALE as f64);
    if fraction.is_some() && !strip_is_up() {
        clear_player_progress();
        return;
    }
    if let Err(err) = crate::music::player::set_player_progress(fraction, playing) {
        // Routine when the player closes; logged only when there was something to draw.
        if fraction.is_some() {
            eprintln!("music: could not set the progress bar: {err:#}");
        }
    }
}

/// Take the progress bar off the player's window, ignoring the "no player" case.
pub fn clear_player_progress() {
    let _ = crate::music::player::set_player_progress(None, false);
}

/// Denominator for the progress fraction carried in [`WM_MUSIC_PROGRESS`]'s `wParam`.
const PROGRESS_SCALE: usize = 1000;

/// `wParam` value meaning "clear the bar" — outside the `0..=PROGRESS_SCALE` range a fraction uses.
const PROGRESS_NONE: usize = usize::MAX;

/// Or-ed into a [`WM_TASKBAR_SCROLL`] flow code by the wheel hook for a mouse wheel's scroll (see
/// [`crate::win::touchpad_delta`]); the TAP's scrolls reach it only where the hook passed them on.
pub const SCROLL_FROM_WHEEL: usize = 0x100;

/// Wire code for a direction in [`WM_TASKBAR_SCROLL`]'s `wParam`.
pub fn flow_code(flow: crate::audio::Flow) -> usize {
    match flow {
        crate::audio::Flow::Output => tap_proto::FLOW_OUTPUT,
        crate::audio::Flow::Input => tap_proto::FLOW_INPUT,
    }
}

/// The other direction of [`flow_code`]; anything unrecognised reads as output.
pub fn flow_from_code(code: usize) -> crate::audio::Flow {
    match code {
        tap_proto::FLOW_INPUT => crate::audio::Flow::Input,
        _ => crate::audio::Flow::Output,
    }
}

/// The shell's "the taskbar is back" broadcast, registered once.
pub fn taskbar_created_message() -> u32 {
    use std::sync::OnceLock;
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| unsafe {
        windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(windows::core::w!(
            "TaskbarCreated"
        ))
    })
}

/// Creates the hidden window the TAP posts to, with the tray's window procedure. Top-level, not
/// message-only: the TAP finds it with `EnumWindows`, which skips message-only windows.
pub fn create_receiver(proc: windows::Win32::UI::WindowsAndMessaging::WNDPROC) -> Result<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW;
    let class = windows_core::HSTRING::from(tap_proto::RECEIVER_CLASS);
    let class = PCWSTR(class.as_ptr());
    let hwnd = crate::win::create_popup(class, class, proc, WS_EX_TOOLWINDOW, (0, 0, 0, 0))
        .context("create the taskbar IPC receiver window")?;
    RECEIVER.store(hwnd.0 as isize, SeqCst);
    Ok(hwnd)
}

/// This process's receiver window, once [`create_receiver`] has run.
pub fn receiver() -> Option<HWND> {
    let raw = RECEIVER.load(SeqCst);
    (raw != 0).then_some(HWND(raw as *mut core::ffi::c_void))
}

/// Whether this process has already restarted Explorer to repair the strip. One restart per
/// process, shared by both triggers: the failures can be permanent, and a loop would be worse.
static HEALED: AtomicBool = AtomicBool::new(false);

/// Restart Explorer for a clean injection, at most once per process; returns whether started. On a
/// worker thread: the tray thread must keep pumping to receive the *sent* `TaskbarCreated`.
fn heal_explorer(reason: &str) -> bool {
    if HEALED.swap(true, SeqCst) {
        eprintln!("taskbar: {reason}, but Explorer has been restarted once already — leaving it");
        return false;
    }
    eprintln!("taskbar: {reason} — asking to restart Explorer for a clean injection");
    std::thread::spawn(|| {
        if !confirm_explorer_restart() {
            println!("taskbar: Explorer restart declined — using the plain tray icon until the next sign-in");
            return;
        }
        if let Err(e) = restart_explorer() {
            eprintln!("taskbar: could not restart Explorer ({e:#})");
        }
    });
    true
}

/// Asks before restarting Explorer: it closes every File Explorer window. Blocks (its own thread).
fn confirm_explorer_restart() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    };
    let text = crate::win::wide(
        "Audio Tray needs to restart Windows Explorer to put its buttons on the taskbar.\n\n\
         Open File Explorer windows will close. Restart Explorer now?\n\n\
         (No keeps the plain tray icon until you next sign in.)",
    );
    let title = crate::win::wide("Audio Tray");
    let answer = unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            PCWSTR(title.as_ptr()),
            MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    answer == IDYES
}

/// Whether a TAP from an earlier audio-tray is already loaded in this Explorer, detected by its
/// control window (owned by `explorer.exe`, so it outlives that audio-tray).
fn tap_already_present() -> bool {
    control_window().is_some()
}

/// The longest [`wait_for_taskbar`] waits: a sign-in on a slow disk takes its time.
const TASKBAR_WAIT: Duration = Duration::from_secs(120);
/// After waiting, how long Explorer gets to finish laying its taskbar out before the injection.
const TASKBAR_SETTLE: Duration = Duration::from_secs(2);

/// Whether Explorer's taskbar has its XAML up: the composition bridge `Shell_TrayWnd` hosts it in.
fn taskbar_ready() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
    if unsafe { GetShellWindow() }.0.is_null() {
        return false;
    }
    let Some(tray) = window_by_class("Shell_TrayWnd") else { return false };
    let bridge = windows::core::w!("Windows.UI.Composition.DesktopWindowContentBridge");
    unsafe { FindWindowExW(Some(tray), None, bridge, PCWSTR::null()) }.is_ok()
}

/// Wait for Explorer's taskbar (see [`taskbar_ready`]). Started at sign-in by the logon task,
/// audio-tray is often up before Explorer is, and injecting then would fail and ask to restart it.
fn wait_for_taskbar() {
    if taskbar_ready() {
        return;
    }
    println!("taskbar: waiting for Explorer's taskbar");
    let start = Instant::now();
    while !taskbar_ready() {
        if start.elapsed() > TASKBAR_WAIT {
            eprintln!("taskbar: still no taskbar after {}s, trying anyway", TASKBAR_WAIT.as_secs());
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(TASKBAR_SETTLE);
    println!("taskbar: Explorer's taskbar is up after {:.1}s", start.elapsed().as_secs_f32());
}

/// Attempts, and the gap between them, before an injection failure is treated as real: at
/// sign-in audio-tray can beat Explorer's XAML runtime, and that must not trigger a restart.
const ENABLE_TRIES: u32 = 3;
const ENABLE_GAP: Duration = Duration::from_millis(750);

/// [`enable`], retried — see [`ENABLE_TRIES`].
fn enable_with_retries(icons: StripIcons, config: &Config) -> Result<()> {
    let mut last = None;
    for attempt in 1..=ENABLE_TRIES {
        match enable(icons, config) {
            Ok(()) => return Ok(()),
            Err(e) => {
                if attempt < ENABLE_TRIES {
                    eprintln!("taskbar: injection attempt {attempt} failed ({e:#}); retrying");
                    std::thread::sleep(ENABLE_GAP);
                }
                last = Some(e);
            }
        }
    }
    Err(last.expect("the loop runs at least once"))
}

/// Put the strip up at startup, as `config` asks. Never fatal; restarts Explorer (see
/// [`heal_explorer`]) only when a loaded TAP refuses the handover or injection keeps failing.
pub fn apply_at_startup(icons: StripIcons, config: &Config) {
    BUTTONS_WANTED.store(config.strip.enabled, SeqCst);
    wait_for_taskbar();
    // Never inject beside a loaded TAP (its owner watch can undo ours): hand it over, or restart
    // Explorer for another build's TAP (which also lets `place_staged_tap` finish an update).
    if tap_already_present() {
        match offer_handover(icons, std::process::id(), config) {
            Ok(()) => {
                STRIP_UP.store(true, SeqCst);
                println!("taskbar: controls handed over to the TAP already in Explorer");
                return;
            }
            Err(e) => {
                if heal_explorer(&format!("{e:#}")) {
                    return;
                }
            }
        }
    }
    match enable_with_retries(icons, config) {
        Ok(()) => println!("taskbar: controls enabled"),
        Err(e) => {
            eprintln!("taskbar: integration unavailable, using the plain tray icon ({e:#})");
            // Not from `apply_at_restart`: never restart Explorer right after the user did.
            heal_explorer("the injection failed");
        }
    }
}

/// Re-inject after Explorer restarted (the TAP died with it). Tray thread; failure leaves the plain icon.
pub fn apply_at_restart(icons: StripIcons, config: &Config) {
    // `TaskbarCreated` can land right after our own startup injection. Not "is a TAP loaded":
    // after a revert it still is, and that test would refuse a legitimate re-injection.
    if shell_pid().is_ok_and(just_injected) {
        return;
    }
    BUTTONS_WANTED.store(config.strip.enabled, SeqCst);
    match enable(icons, config) {
        Ok(()) => println!("taskbar: Explorer restarted — controls re-injected"),
        Err(e) => eprintln!("taskbar: Explorer restarted, re-injection failed ({e:#})"),
    }
}

/// The shell's private "Exit Explorer" command (Ctrl+Shift+right-click menu). Counts as deliberate,
/// so `AutoRestartShell` does not relaunch; [`restart_explorer`] does.
const WM_SHELL_EXIT: u32 = 0x5B4;

/// How long the polite request gets before termination. Short: with our TAP loaded Explorer
/// ignores it entirely, and without one it exits in under a second.
const SHELL_EXIT_WAIT_MS: u32 = 2_500;

/// Restart `explorer.exe`, placing a staged TAP in between. Blocks for seconds: keep it off a
/// thread that pumps messages. The strip comes back via `TaskbarCreated` → [`apply_at_restart`].
pub fn restart_explorer() -> Result<()> {
    use windows::Win32::Storage::FileSystem::SYNCHRONIZE;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_TERMINATE};

    let pid = shell_pid()?;
    // A handle, opened before asking, so a recycled pid cannot fool the wait. `SYNCHRONIZE` is the
    // generic bit, re-wrapped as a process right.
    let access = PROCESS_ACCESS_RIGHTS(SYNCHRONIZE.0) | PROCESS_TERMINATE;
    let shell = unsafe { OpenProcess(access, false, pid) }.context("open the shell process")?;

    // Every path below ends with this Explorer (and the strip) gone.
    STRIP_UP.store(false, SeqCst);

    let outcome = exit_and_relaunch_shell(shell);
    let _ = unsafe { windows::Win32::Foundation::CloseHandle(shell) };
    outcome
}

/// The body of [`restart_explorer`], split out so the process handle is closed on every path.
fn exit_and_relaunch_shell(shell: windows::Win32::Foundation::HANDLE) -> Result<()> {
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::System::Threading::{TerminateProcess, WaitForSingleObject};

    // Ask nicely first, so Explorer saves its state.
    let asked = match window_by_class("Shell_TrayWnd") {
        Some(tray) => unsafe { PostMessageW(Some(tray), WM_SHELL_EXIT, WPARAM(0), LPARAM(0)) }
            .inspect_err(|e| eprintln!("taskbar: could not ask Explorer to exit ({e})"))
            .is_ok(),
        None => {
            eprintln!("taskbar: no Shell_TrayWnd to ask for an exit");
            false
        }
    };

    let gone = |ms: u32| unsafe { WaitForSingleObject(shell, ms) } == WAIT_OBJECT_0;
    let mut terminated = false;
    if !asked || !gone(SHELL_EXIT_WAIT_MS) {
        // The usual path when our TAP is loaded (and `WM_SHELL_EXIT` is undocumented anyway).
        println!("taskbar: Explorer did not exit on request — terminating it instead");
        unsafe { TerminateProcess(shell, 1) }.context("terminate the shell process")?;
        terminated = true;
        if !gone(SHELL_EXIT_WAIT_MS) {
            bail!("the shell process would not exit");
        }
    }

    // Must be here: the only moment no Explorer holds the DLL, before re-injection loads it again.
    crate::update::place_staged_tap();

    // Launching explorer.exe beside a live shell opens a file window, so wait briefly in case one
    // restarts itself (in practice none does, so keep this short).
    let budget = Duration::from_millis(if terminated { 1_500 } else { 500 });
    if wait_for_shell(budget) {
        println!("taskbar: Explorer restarted itself");
        return Ok(());
    }
    // Detached from our streams: the shell outlives us and would hold a console or file open.
    let mut shell = std::process::Command::new("explorer.exe");
    shell
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Every program the shell starts inherits its environment, so it must not be ours: started
    // from a VS Code terminal we carry `ELECTRON_RUN_AS_NODE=1`, which made every Electron app
    // launched from the taskbar quit at once; and any snapshot of ours is stale once an installer
    // has changed PATH. Fall back to ours only if the fresh one cannot be built.
    match fresh_user_environment() {
        Some(environment) => {
            shell.env_clear().envs(environment);
        }
        None => eprintln!("taskbar: no fresh user environment — Explorer inherits ours"),
    }
    shell.spawn().context("launch explorer.exe")?;
    println!("taskbar: Explorer restarted");
    Ok(())
}

/// The user's environment as Windows builds it at sign-in (registry, user profile), without
/// anything this process inherited or set.
fn fresh_user_environment() -> Option<Vec<(String, String)>> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut block: *mut core::ffi::c_void = core::ptr::null_mut();
        let built = CreateEnvironmentBlock(&mut block, Some(token), false);
        let _ = CloseHandle(token);
        built.ok()?;
        let environment = parse_environment_block(block as *const u16);
        let _ = DestroyEnvironmentBlock(block);
        Some(environment)
    }
}

/// Reads a `name=value\0…\0\0` UTF-16 environment block. Drive-current-directory entries (`=C:=…`)
/// are skipped: they are not variables, and `Command::env` cannot set them.
///
/// # Safety
/// `block` must point at a well-formed block (double-NUL terminated).
unsafe fn parse_environment_block(block: *const u16) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut at = block;
    loop {
        let mut len = 0usize;
        while *at.add(len) != 0 {
            len += 1;
        }
        if len == 0 {
            break;
        }
        let entry = String::from_utf16_lossy(std::slice::from_raw_parts(at, len));
        if let Some((name, value)) = entry.split_once('=').filter(|(name, _)| !name.is_empty()) {
            entries.push((name.to_string(), value.to_string()));
        }
        at = at.add(len + 1);
    }
    entries
}

/// Whether a shell is up, waiting up to `budget` for one to appear.
fn wait_for_shell(budget: Duration) -> bool {
    const POLL: Duration = Duration::from_millis(100);
    let deadline = Instant::now() + budget;
    loop {
        if !unsafe { GetShellWindow() }.0.is_null() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(POLL);
    }
}

/// How the taskbar clock reads, for the TAP (see `tap_proto::CLOCK_MAGIC`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClockText {
    /// A `GetTimeFormatEx` pattern; empty: the locale's short time.
    pub time: String,
    /// A `GetDateFormatEx` pattern; empty: the locale's short date; `-`: hidden.
    pub date: String,
    pub one_line: bool,
    /// How many notifications wait in Audio Tray's list (0: none).
    pub badge: u32,
    /// The badge drawn for it (`calendar::view::badge`): the PNG, its width in DIPs and the DPI it
    /// was drawn for. Without one, the TAP puts an emoji dot and the count before the time.
    pub badge_image: Option<crate::calendar::Badge>,
    /// Windows keeps notifications quiet (Do not disturb, a focus session): the bell is crossed.
    pub quiet: bool,
    /// Anything waits in Audio Tray's list: the bell is filled (else not, whatever the shell
    /// thinks is new: it counts as seen only what its own centre showed). `None`: the bell is the
    /// shell's, its fill too.
    pub waiting: Option<bool>,
}

/// An app-drawn badge picture's three init-data pairs: the PNG, its width in DIPs, its pixels per
/// DIP; empty values without one.
fn badge_pairs(badge: Option<&crate::calendar::Badge>) -> [(&'static str, String); 3] {
    [
        (key::BADGE_IMAGE, badge.map(|b| b.0.clone()).unwrap_or_default()),
        (key::BADGE_WIDTH, badge.map(|b| b.1.to_string()).unwrap_or_default()),
        (key::BADGE_SCALE, badge.map(|b| (b.2 as f32 / 96.0).to_string()).unwrap_or_default()),
    ]
}

/// Tell the loaded TAP how the clock reads. `false` when no TAP took it.
pub fn send_clock(text: &ClockText) -> bool {
    let flag = |on: bool| u8::from(on).to_string();
    let pairs = [
        (key::TIME, text.time.clone()),
        (key::DATE, text.date.clone()),
        (key::ONE_LINE, flag(text.one_line)),
        (key::BADGE, text.badge.to_string()),
        (key::QUIET, flag(text.quiet)),
        (key::WAITING, text.waiting.map_or_else(String::new, flag)),
    ];
    let data = tap_proto::encode_init(pairs.into_iter().chain(badge_pairs(text.badge_image.as_ref())));
    send_data(tap_proto::CLOCK_MAGIC, &data)
}

/// What Windows' battery icon says, for the TAP (see `tap_proto::BATTERY_MAGIC`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatteryLook {
    /// Its tooltip, a line each; empty: the shell's own.
    pub tip: String,
    /// A dot at its upper right (a device runs low): the PNG, its width in DIPs, the DPI it was
    /// drawn for.
    pub dot: Option<crate::calendar::Badge>,
}

/// Tell the loaded TAP what the battery icon says. `false` when no TAP took it.
pub fn send_battery(look: &BatteryLook) -> bool {
    let data = tap_proto::encode_init(std::iter::once((key::TIP, look.tip.clone())).chain(badge_pairs(look.dot.as_ref())));
    send_data(tap_proto::BATTERY_MAGIC, &data)
}

/// Tell the loaded TAP how the icons look (`tap_proto::LOOK_MAGIC`'s pairs). `false` when none took it.
pub fn send_look(data: &str) -> bool {
    send_data(tap_proto::LOOK_MAGIC, data)
}

/// Tell the loaded TAP the output's volume, for a look that draws it. `false` without a TAP.
pub fn send_level(level: usize) -> bool {
    !crate::win::windows_by_class(TAP_CONTROL_CLASS).is_empty() && post_to_taps(tap_proto::WM_TAP_LEVEL, level).is_none()
}

/// Hand the clock back to the shell: the TAP stops writing it and undoes what it changed.
pub fn release_clock() -> bool {
    send_data(tap_proto::CLOCK_MAGIC, &tap_proto::encode_init([(key::RELEASE, "1".to_string())]))
}

/// How long the tray waits on a busy Explorer for each message (the clock's, the battery's): a refusal
/// is retried later, so the tray thread is not held for long.
const SEND_WAIT_MS: u32 = 200;

/// `data` to every loaded TAP by `WM_COPYDATA`, tagged `magic`. `true` if one took it.
fn send_data(magic: usize, data: &str) -> bool {
    let mut taken = false;
    for control in crate::win::windows_by_class(TAP_CONTROL_CLASS) {
        taken |= copy_data(control, magic, data, 0, SEND_WAIT_MS) == Some(1);
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::{fresh_user_environment, parse_environment_block, status_notice};

    #[test]
    fn an_environment_block_parses_and_skips_drive_directories() {
        let block: Vec<u16> = "=C:=C:\\work\0PATH=C:\\bin;D:\\x\0A=b=c\0\0".encode_utf16().collect();
        let parsed = unsafe { parse_environment_block(block.as_ptr()) };
        assert_eq!(
            parsed,
            vec![("PATH".to_string(), "C:\\bin;D:\\x".to_string()), ("A".to_string(), "b=c".to_string())]
        );
    }

    /// What broke Orca: a variable this process carries must not reach the relaunched shell.
    #[test]
    fn the_shell_environment_does_not_inherit_ours() {
        std::env::set_var("AUDIO_TRAY_TEST_LEAK", "1");
        let fresh = fresh_user_environment().expect("CreateEnvironmentBlock");
        assert!(fresh.iter().all(|(name, _)| name != "AUDIO_TRAY_TEST_LEAK"));
        // A real user environment, not an empty one.
        assert!(fresh.iter().any(|(name, _)| name.eq_ignore_ascii_case("USERPROFILE")));
        assert!(fresh.iter().any(|(name, _)| name.eq_ignore_ascii_case("PATH")));
    }

    #[test]
    fn a_healthy_tap_shows_no_notice_and_the_worst_problem_wins() {
        assert_eq!(status_notice(0), None);
        assert!(status_notice(tap_proto::STATUS_REORDER_FAILED).is_some());
        let all = tap_proto::STATUS_NO_STRIP | tap_proto::STATUS_REORDER_FAILED | tap_proto::STATUS_SHAPE_CHANGED;
        assert_eq!(status_notice(all), status_notice(tap_proto::STATUS_SHAPE_CHANGED));
    }
}
