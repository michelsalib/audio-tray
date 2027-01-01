//! Wi-Fi and Bluetooth, for the network card: the two radios ([`radios`]), the networks in range
//! and joining one ([`wifi`]), the paired Bluetooth devices ([`bluetooth`]), and whether there is
//! internet behind it all.
//!
//! One thread asks Windows and carries out what the card asks, by message. It follows Windows only
//! while the card is open ([`open`], [`close`]): Windows tells it of changes then (WLAN
//! notifications, a device watcher, the radios' and the connection's events), nothing polls. Closed,
//! it lets go of everything and sleeps; a network being joined is seen through first, so a profile
//! made for a password that proved wrong is not left behind.
//!
//! Listing the networks in range is a use of the PC's location to Windows, which then shows its arrow in
//! the taskbar: they are looked for only once asked ([`list`]), until the card closes. The name of the
//! network joined comes from the connection itself, which is none.
//!
//! A password typed in the card goes to Windows' own profile and nowhere else: never logged, never
//! kept here.

mod bluetooth;
mod radios;
mod wifi;

pub use bluetooth::Device;
pub use radios::Power;
pub use wifi::{password_fits, Network, Security};

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Networking::Connectivity::{ConnectionProfile, NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

/// How long a burst of changes settles before everything is read again.
const BURST: Duration = Duration::from_millis(250);
/// A join Windows never answered is given up on after this.
const JOIN_LIMIT: Duration = Duration::from_secs(40);
/// A Bluetooth device asked to connect (or to let go) that has not by then will not.
const AUDIO_LIMIT: Duration = Duration::from_secs(10);

/// Is there internet behind the connection?
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Internet {
    #[default]
    None,
    /// A sign-in page stands in front of it (a hotel's, a train's).
    SignIn,
    Yes,
}

/// What the card shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Everything was read once.
    pub loaded: bool,
    /// The radios; `None`: this PC has no such one.
    pub wifi: Option<Power>,
    pub bluetooth: Option<Power>,
    /// The Wi-Fi network joined, by its connection's name: known without listing any.
    pub wireless: Option<String>,
    /// The networks in range were asked for.
    pub listed: bool,
    /// The networks in range (once asked for), the connected one first.
    pub networks: Vec<Network>,
    /// Windows keeps the networks from apps: location access is off.
    pub denied: bool,
    /// The network being joined, by its name.
    pub joining: Option<String>,
    /// The one that could not be joined last, and why.
    pub failed: Option<(String, Failed)>,
    /// A cable's connection, by its name.
    pub wired: Option<String>,
    pub internet: Internet,
    /// The paired Bluetooth devices, connected first.
    pub devices: Vec<Device>,
    /// The Bluetooth device being connected or let go of, by its container.
    pub busy: Option<String>,
    /// What Windows refused last, and how many times it has: a new count is news to say.
    pub trouble: (u32, Trouble),
}

/// Why a network was not joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    /// It did not answer, or not to that password.
    Join,
    /// Windows keeps a profile of that name which no longer fits it (its security changed): no
    /// password typed here would do, only Windows' own list can sort it out.
    Stale,
}

/// Something asked that Windows did not do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trouble {
    /// A radio would not switch.
    #[default]
    Radio,
    /// A Bluetooth device would not connect (or let go).
    Device,
}

impl State {
    fn refused(&mut self, what: Trouble) {
        self.trouble = (self.trouble.0 + 1, what);
    }
}

/// One of the two radios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Radio {
    Wifi,
    Bluetooth,
}

enum Ask {
    Open,
    Close,
    /// Windows says something changed.
    Changed,
    /// Windows is done joining a network: its name, and whether it worked.
    Joined(String, bool),
    Power(Radio, bool),
    /// List the networks in range from now on.
    List,
    Scan,
    /// Join a network, with a password for one not known yet.
    Join(Network, Option<String>),
    Leave,
    /// Connect (or let go of) a Bluetooth audio device, by its container.
    Audio(String, bool),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// What the card shows now (as last read while it was open).
pub fn state() -> State {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

fn update(f: impl FnOnce(&mut State)) {
    {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let state = state.get_or_insert_with(State::default);
        let before = state.clone();
        f(state);
        if *state == before {
            return;
        }
    }
    crate::calendar::panel_data_changed();
}

pub fn open() {
    // The networks listed the last time are not this time's.
    if let Some(s) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.listed = false;
        s.networks.clear();
    }
    ask(Ask::Open);
}

pub fn close() {
    if WORKER.get().is_some() {
        ask(Ask::Close);
    }
}

pub fn power(radio: Radio, on: bool) {
    ask(Ask::Power(radio, on));
}

/// List the networks in range, until the card closes.
pub fn list() {
    ask(Ask::List);
}

/// Look for networks again, if they are listed.
pub fn scan() {
    ask(Ask::Scan);
}

/// Join `network`: with its saved profile, or as a new one (`password` for a secured one).
pub fn join(network: &Network, password: Option<String>) {
    // At once: how the last try went, read while this one waits its turn, would pass for its own.
    if let Some(s) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.failed.take_if(|(failed, _)| *failed == network.ssid);
    }
    ask(Ask::Join(network.clone(), password));
}

/// Leave the network connected now.
pub fn leave() {
    ask(Ask::Leave);
}

/// Connect the Bluetooth audio device `container`, or let go of it.
pub fn connect_audio(container: &str, on: bool) {
    ask(Ask::Audio(container.to_string(), on));
}

static WORKER: OnceLock<Option<Mutex<Sender<Ask>>>> = OnceLock::new();

fn ask(what: Ask) {
    let worker = WORKER.get_or_init(|| {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::Builder::new().name("network".into()).spawn(move || serve(&receive)).ok().map(|_| Mutex::new(send))
    });
    if let Some(worker) = worker {
        let _ = worker.lock().unwrap_or_else(|e| e.into_inner()).send(what);
    }
}

/// Windows' callbacks (on its threads) all come down to this.
fn changed() {
    ask(Ask::Changed);
}

/// What is held while the card is open.
struct Following {
    radios: radios::Radios,
    wifi: Option<wifi::Wifi>,
    /// The networks in range were asked for (see [`list`]).
    listed: bool,
    _devices: Option<bluetooth::Watch>,
    _status: Option<StatusWatch>,
}

impl Following {
    fn start() -> Self {
        Following {
            radios: radios::Radios::find(),
            wifi: wifi::Wifi::open().map_err(|e| eprintln!("network: no Wi-Fi service ({e:#})")).ok(),
            listed: false,
            _devices: bluetooth::Watch::start().map_err(|e| eprintln!("network: cannot watch the Bluetooth devices ({e:#})")).ok(),
            _status: StatusWatch::start(),
        }
    }

    /// Look for networks, when they are listed.
    fn scan(&self) {
        if let Some(w) = self.wifi.as_ref().filter(|_| self.listed) {
            w.scan();
        }
    }

    /// Read everything again.
    fn read(&self) {
        let wifi = self.radios.power(Radio::Wifi);
        let bluetooth = self.radios.power(Radio::Bluetooth);
        let (networks, denied) = match (&self.wifi, wifi) {
            (Some(w), Some(Power::On)) if self.listed => match w.networks() {
                Ok(list) => (list, false),
                Err(wifi::Refused::Location) => (Vec::new(), true),
                Err(wifi::Refused::Other(code)) => {
                    eprintln!("network: the networks could not be listed (error {code})");
                    (Vec::new(), false)
                }
            },
            _ => (Vec::new(), false),
        };
        let devices = if bluetooth == Some(Power::On) { bluetooth::devices() } else { Vec::new() };
        let (wired, wireless, internet) = connection();
        update(|s| {
            s.loaded = true;
            s.wifi = wifi;
            s.bluetooth = bluetooth;
            s.wireless = wireless;
            s.listed = self.listed;
            s.networks = networks;
            s.denied = denied;
            s.devices = devices;
            s.wired = wired;
            s.internet = internet;
        });
    }
}

/// A network being joined.
struct Joining {
    ssid: String,
    since: Instant,
    /// Its profile was made for this: gone again if it does not work.
    made: bool,
}

/// A Bluetooth device asked to connect, or to let go: Windows says at once that it is trying, and
/// only the device's own state says that it worked.
struct Switching {
    container: String,
    on: bool,
    since: Instant,
}

impl Switching {
    /// Done, given up on (and said), or `false`: still on its way.
    fn settled(&self) -> bool {
        let there = state().devices.iter().any(|d| d.container == self.container && d.connected == self.on);
        if !there && self.since.elapsed() < AUDIO_LIMIT {
            return false;
        }
        update(|s| {
            s.busy = None;
            if !there {
                s.refused(Trouble::Device);
            }
        });
        true
    }
}

/// The thread: asleep while the card is closed.
fn serve(asks: &Receiver<Ask>) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut following: Option<Following> = None;
    let mut joining: Option<Joining> = None;
    let mut switching: Option<Switching> = None;
    let mut open = false;
    let mut read_due: Option<Instant> = None;
    loop {
        // Until the next thing to do on its own: a settled burst to read, a join or a device to give up on.
        let limit = [read_due, joining.as_ref().map(|j| j.since + JOIN_LIMIT), switching.as_ref().map(|s| s.since + AUDIO_LIMIT)].into_iter().flatten().min();
        let got = match limit {
            Some(at) => asks.recv_timeout(at.saturating_duration_since(Instant::now())),
            None => asks.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match got {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if joining.as_ref().is_some_and(|j| j.since.elapsed() >= JOIN_LIMIT) {
                    finish(following.as_ref(), &mut joining, false);
                }
                // Its time up: judged on a fresh reading.
                if read_due.is_some_and(|at| at <= Instant::now()) || switching.as_ref().is_some_and(|s| s.since.elapsed() >= AUDIO_LIMIT) {
                    read_due = None;
                    if let Some(f) = following.as_ref().filter(|_| open) {
                        f.read();
                    }
                }
            }
            Ok(Ask::Open) => {
                open = true;
                update(|s| s.failed = None);
                let f = following.get_or_insert_with(Following::start);
                f.listed = false;
                f.read();
            }
            Ok(Ask::List) => {
                if let Some(f) = following.as_mut().filter(|_| open) {
                    f.listed = true;
                    f.read();
                    f.scan();
                }
            }
            Ok(Ask::Close) => open = false,
            Ok(Ask::Changed) => {
                read_due.get_or_insert_with(|| Instant::now() + BURST);
            }
            Ok(Ask::Joined(ssid, worked)) => {
                if joining.as_ref().is_some_and(|j| j.ssid == ssid) {
                    finish(following.as_ref(), &mut joining, worked);
                }
                read_due.get_or_insert_with(|| Instant::now() + BURST);
            }
            Ok(Ask::Power(radio, on)) => {
                if let Some(f) = &following {
                    if let Err(e) = f.radios.set(radio, on) {
                        eprintln!("network: could not turn {radio:?} {} ({e:#})", if on { "on" } else { "off" });
                        update(|s| s.refused(Trouble::Radio));
                    }
                    f.read();
                    if on && radio == Radio::Wifi {
                        f.scan();
                    }
                }
            }
            Ok(Ask::Scan) => {
                if let Some(f) = &following {
                    f.scan();
                }
            }
            Ok(Ask::Join(asked, password)) => {
                let Some(w) = following.as_ref().and_then(|f| f.wifi.as_ref()) else { continue };
                // One at a time: the one before is given up on, its profile with it.
                if joining.is_some() {
                    finish(following.as_ref(), &mut joining, false);
                }
                // As last read; as the card had it when the last scan missed it.
                let network = state().networks.into_iter().find(|n| n.ssid == asked.ssid).unwrap_or(asked);
                let joined = w.join(&network, password.as_deref());
                let ssid = network.ssid;
                match joined {
                    Ok(made) => {
                        update(|s| {
                            s.joining = Some(ssid.clone());
                            s.failed = None;
                        });
                        joining = Some(Joining { ssid, since: Instant::now(), made });
                    }
                    Err(e) => {
                        eprintln!("network: could not start joining ({e:#})");
                        let why = if e.is::<wifi::NameTaken>() { Failed::Stale } else { Failed::Join };
                        update(|s| s.failed = Some((ssid, why)));
                    }
                }
            }
            Ok(Ask::Leave) => {
                if let Some(w) = following.as_ref().and_then(|f| f.wifi.as_ref()) {
                    w.leave();
                }
            }
            Ok(Ask::Audio(container, on)) => {
                update(|s| s.busy = Some(container.clone()));
                if let Err(e) = bluetooth::connect_audio(&container, on) {
                    eprintln!("network: the Bluetooth device would not {} ({e:#})", if on { "connect" } else { "disconnect" });
                    update(|s| {
                        s.busy = None;
                        s.refused(Trouble::Device);
                    });
                    switching = None;
                } else {
                    switching = Some(Switching { container, on, since: Instant::now() });
                }
                if let Some(f) = following.as_ref().filter(|_| open) {
                    f.read();
                }
            }
        }
        if !open && switching.take().is_some() {
            update(|s| s.busy = None);
        }
        if switching.as_ref().is_some_and(Switching::settled) {
            switching = None;
        }
        if !open && joining.is_none() {
            following = None;
            read_due = None;
        }
    }
}

/// The join is over: a profile made for it that did not work goes.
fn finish(following: Option<&Following>, joining: &mut Option<Joining>, worked: bool) {
    let Some(j) = joining.take() else { return };
    if j.made && !worked {
        if let Some(w) = following.and_then(|f| f.wifi.as_ref()) {
            w.forget(&j.ssid);
        }
    }
    update(|s| {
        s.joining = None;
        s.failed = (!worked).then_some((j.ssid, Failed::Join));
    });
}

/// Hears Windows say the connection changed (internet reached, a sign-in page, a cable).
struct StatusWatch(i64);

impl StatusWatch {
    fn start() -> Option<Self> {
        let handler = NetworkStatusChangedEventHandler::new(|_| {
            changed();
            Ok(())
        });
        NetworkInformation::NetworkStatusChanged(&handler).ok().map(StatusWatch)
    }
}

impl Drop for StatusWatch {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.0);
    }
}

/// The cable's connection and the Wi-Fi's, those that are up, by their names; and whether there is internet.
fn connection() -> (Option<String>, Option<String>, Internet) {
    /// `IF_TYPE_ETHERNET_CSMACD`.
    const ETHERNET: u32 = 6;
    let profile = NetworkInformation::GetInternetConnectionProfile().ok();
    let internet = match profile.as_ref().and_then(|p| p.GetNetworkConnectivityLevel().ok()) {
        Some(NetworkConnectivityLevel::InternetAccess) => Internet::Yes,
        Some(NetworkConnectivityLevel::ConstrainedInternetAccess) => Internet::SignIn,
        _ => Internet::None,
    };
    // The one the internet goes through only: virtual switches are Ethernet too, and always up.
    let wired = profile
        .filter(|p| p.NetworkAdapter().and_then(|a| a.IanaInterfaceType()).is_ok_and(|t| t == ETHERNET))
        .and_then(|p| p.ProfileName().ok())
        .map(|n| n.to_string());
    let up = |p: &ConnectionProfile| {
        p.IsWlanConnectionProfile().unwrap_or(false) && p.GetNetworkConnectivityLevel().is_ok_and(|l| l != NetworkConnectivityLevel::None)
    };
    let wireless = NetworkInformation::GetConnectionProfiles().ok().and_then(|all| all.into_iter().find(up)).and_then(|p| p.ProfileName().ok()).map(|n| n.to_string());
    (wired, wireless, internet)
}

/// `--network`: what the card would show, read once; nothing is changed.
#[cfg(feature = "dev")]
pub fn probe() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let begun = Instant::now();
    let mut following = Following::start();
    following.listed = true;
    println!("ready in {:?}", begun.elapsed());
    let begun = Instant::now();
    following.read();
    let s = state();
    println!("read in {:?}", begun.elapsed());
    println!("wifi {:?}, bluetooth {:?}, wireless {:?}, wired {:?}, internet {:?}, location refused: {}", s.wifi, s.bluetooth, s.wireless, s.wired, s.internet, s.denied);
    for n in &s.networks {
        println!("  {:>3}%  {:<10} {}{}{}", n.signal, format!("{:?}", n.security), n.ssid, if n.saved { "  [saved]" } else { "" }, if n.connected { "  [connected]" } else { "" });
    }
    for d in &s.devices {
        println!("  {:<28} {:<9?} connected: {:<5} audio: {:<5} {}", d.name, d.kind, d.connected, d.audio, d.container);
    }
}
