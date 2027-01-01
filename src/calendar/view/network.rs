//! The network's card's state: what [`crate::network`] last read, the network opened in the list
//! and the password being typed for it. The networks keep their places while the card is open (a
//! scan reorders them by signal under the pointer otherwise): the connected one leads, the others
//! stay where they were first seen.

use super::editor::Editor;
use super::{close, editor, scene, words, After, Hit, Panel, View};
use crate::network::{self, Failed, Internet, Network, Power, Radio, State, Trouble};

/// The networks listed before "Show all".
const SHOWN: usize = 5;

/// The card's own state, gone when the panel closes (a password typed with it).
#[derive(Default)]
pub(super) struct Net {
    state: State,
    /// Every network is listed.
    all: bool,
    /// The network opened in the list.
    open: Option<Opened>,
    /// Joined with a password just now: opened again if that failed.
    tried: Option<String>,
}

struct Opened {
    ssid: String,
    /// What is typed (a new secured network's).
    password: Editor,
    /// The eye: shown as typed.
    shown: bool,
}

impl Opened {
    fn new(ssid: &str) -> Self {
        Opened { ssid: ssid.into(), password: Editor::default(), shown: false }
    }
}

/// What a network opened in the list offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Offer {
    Connect,
    Disconnect,
    Password,
    /// Windows' own list: a company's sign-in, or a saved password that no longer works.
    Windows,
}

fn offer(n: &Network, failed: Option<Failed>) -> Offer {
    if n.connected {
        Offer::Disconnect
    } else if failed == Some(Failed::Stale) {
        Offer::Windows
    } else if n.saved {
        if failed.is_some() { Offer::Windows } else { Offer::Connect }
    } else if n.security.takes_password() {
        Offer::Password
    } else if n.security.locked() {
        Offer::Windows
    } else {
        Offer::Connect
    }
}

/// `new` in the places `old` had them: connected first, then as before, then what just came. `keep`
/// (the network opened, the one being joined) stay through a scan that missed them.
fn in_place(old: &[Network], new: Vec<Network>, keep: &[&str]) -> Vec<Network> {
    let place = |ssid: &str| old.iter().position(|n| n.ssid == ssid).unwrap_or(usize::MAX);
    let mut list = new;
    for kept in old.iter().filter(|n| keep.contains(&n.ssid.as_str())) {
        if !list.iter().any(|n| n.ssid == kept.ssid) {
            let mut kept = kept.clone();
            kept.connected = false;
            list.push(kept);
        }
    }
    // Stable: what just came keeps the order it was given (by signal).
    list.sort_by_key(|n| (!n.connected, place(&n.ssid)));
    list
}

fn signal_glyph(signal: u8) -> char {
    match signal {
        0..=24 => '\u{E872}',
        25..=49 => '\u{E873}',
        50..=74 => '\u{E874}',
        _ => '\u{E701}',
    }
}

impl Net {
    /// What was read just now. `Some`: Windows refused something, to say.
    pub(super) fn follow(&mut self) -> Option<&'static str> {
        self.take(network::state())
    }

    fn take(&mut self, mut new: State) -> Option<&'static str> {
        let t = words::words();
        let on = new.wifi == Some(Power::On);
        let listed = std::mem::take(&mut new.networks);
        // The one being joined, or that could not be, too: how it went is said on its line.
        let keep = [self.open.as_ref().map(|o| &o.ssid), self.tried.as_ref(), new.joining.as_ref(), new.failed.as_ref().map(|(ssid, _)| ssid)];
        let keep: Vec<&str> = keep.into_iter().flatten().filter(|_| on).map(String::as_str).collect();
        new.networks = in_place(&self.state.networks, listed, &keep);
        let trouble = (self.state.loaded && new.trouble.0 != self.state.trouble.0).then_some(match new.trouble.1 {
            Trouble::Radio => t.net_radio_refused,
            Trouble::Device => t.net_failed,
        });
        self.state = new;
        // Opened, and joined since (or gone with the radio): nothing left to do there.
        if let Some(open) = &self.open {
            if !self.state.networks.iter().any(|n| n.ssid == open.ssid) || self.state.joining.as_ref() == Some(&open.ssid) {
                self.open = None;
            }
        }
        // A password that did not work: asked again. Once its profile is gone, not before.
        if let Some(tried) = self.tried.clone() {
            let network = self.state.networks.iter().find(|n| n.ssid == tried);
            if network.is_some_and(|n| n.connected) {
                self.tried = None;
            } else if self.state.failed.as_ref().is_some_and(|(ssid, _)| *ssid == tried) && network.is_some_and(|n| !n.saved) {
                self.tried = None;
                self.open.get_or_insert_with(|| Opened::new(&tried));
            }
        }
        trouble
    }

    /// The networks' names in the order listed: what the targets' places mean.
    pub(super) fn order(&self) -> Vec<String> {
        self.state.networks.iter().map(|n| n.ssid.clone()).chain(self.state.devices.iter().map(|d| d.container.clone())).collect()
    }

    fn failed(&self, n: &Network) -> Option<Failed> {
        self.state.failed.as_ref().filter(|(ssid, _)| *ssid == n.ssid).map(|(_, why)| *why)
    }

    /// The password box with the keyboard, if one is open.
    pub(super) fn password(&mut self) -> Option<&mut Editor> {
        let open = self.open.as_mut()?;
        let n = self.state.networks.iter().find(|n| n.ssid == open.ssid)?;
        let failed = self.state.failed.as_ref().filter(|(ssid, _)| *ssid == n.ssid).map(|(_, why)| *why);
        (offer(n, failed) == Offer::Password).then_some(&mut open.password)
    }

    /// Close the network opened; `false` when none was.
    pub(super) fn close_row(&mut self) -> bool {
        self.open.take().is_some()
    }

    /// How a connection stands, in words.
    fn standing(&self) -> &'static str {
        let t = words::words();
        match self.state.internet {
            Internet::Yes => t.net_connected,
            Internet::SignIn => t.net_needs_sign_in,
            Internet::None => t.net_no_internet,
        }
    }

    /// The card, for the scene; `battery`: a device's level, by its container.
    pub(super) fn card(&self, battery: impl Fn(&str) -> Option<(u8, crate::batteries::Tone)>) -> scene::NetCard {
        let t = words::words();
        let s = &self.state;
        let tile = |power: Option<Power>, doing: Option<String>| {
            power.map(|p| scene::RadioTile {
                on: p == Power::On,
                blocked: p == Power::Blocked,
                status: match p {
                    Power::On => doing.unwrap_or_else(|| t.net_on.into()),
                    Power::Off => t.net_off.into(),
                    Power::Blocked => t.net_blocked.into(),
                },
            })
        };
        let joined = s.networks.iter().find(|n| n.connected).map(|n| n.ssid.clone()).or_else(|| s.wireless.clone());
        let connected: Vec<&str> = s.devices.iter().filter(|d| d.connected).map(|d| d.name.as_str()).collect();
        let devices_doing = match connected[..] {
            [] => None,
            [one] => Some(one.to_string()),
            _ => Some((t.net_count)(connected.len())),
        };
        let row = |n: &Network| {
            let joining = s.joining.as_ref() == Some(&n.ssid);
            let failed = self.failed(n);
            let what = offer(n, failed);
            let status = if joining {
                t.net_connecting
            } else if n.connected {
                // With a cable in, the internet is through that: nothing known of this one's.
                if s.wired.is_some() { t.net_connected } else { self.standing() }
            } else if failed.is_some() {
                if what == Offer::Password { t.net_check_password } else { t.net_failed }
            } else if n.saved {
                t.net_saved
            } else if !n.security.locked() && n.security != network::Security::Enhanced {
                t.net_open
            } else {
                ""
            };
            let open = self.open.as_ref().filter(|o| o.ssid == n.ssid && !joining).map(|o| match what {
                Offer::Password => scene::NetOpen::Password {
                    editor: if o.shown { o.password.clone() } else { o.password.masked() },
                    shown: o.shown,
                    ready: network::password_fits(o.password.text()),
                },
                Offer::Connect => scene::NetOpen::Button { label: t.net_connect.into(), accent: true },
                Offer::Disconnect => scene::NetOpen::Button { label: t.net_disconnect.into(), accent: false },
                Offer::Windows => scene::NetOpen::Button { label: t.net_in_windows.into(), accent: false },
            });
            scene::NetRow { glyph: signal_glyph(n.signal), locked: n.security.locked(), name: n.ssid.clone(), status: status.into(), urgent: joining || failed.is_some(), connected: n.connected, open }
        };
        // The network opened stays listed when another takes a place before it: its box has the keyboard.
        let opened = self.open.as_ref().and_then(|o| s.networks.iter().position(|n| n.ssid == o.ssid)).map_or(0, |i| i + 1);
        let listed = if self.all { usize::MAX } else { SHOWN.max(opened) };
        scene::NetCard {
            loaded: s.loaded,
            internet: match (joined.is_some(), s.wired.is_some()) {
                (false, _) => String::new(),
                // With a cable in, the internet is through that.
                (true, true) => t.net_connected.into(),
                (true, false) => self.standing().into(),
            },
            wifi: tile(s.wifi, joined),
            bluetooth: tile(s.bluetooth, devices_doing),
            wired: s.wired.clone().map(|name| (name, self.standing().to_string())),
            sign_in: s.internet == Internet::SignIn,
            unasked: !s.listed,
            denied: s.denied,
            networks: s.networks.iter().take(listed).map(row).collect(),
            more: (s.networks.len() > listed).then(|| (t.net_all)(s.networks.len())),
            devices: s
                .devices
                .iter()
                .map(|d| {
                    let busy = s.busy.as_ref() == Some(&d.container);
                    let level = battery(&d.container).filter(|_| d.connected);
                    let status = match (busy, d.connected, level.map(|(level, _)| (t.percent)(level))) {
                        (true, _, _) => "…".to_string(),
                        (_, true, Some(level)) => level,
                        (_, true, None) => t.net_connected.to_string(),
                        // Without a button, why: Windows lets apps connect audio devices only.
                        _ if d.audio => t.bt_away.to_string(),
                        _ if d.kind == crate::hub::BatteryKind::Phone => t.bt_from_phone.to_string(),
                        _ => t.bt_by_itself.to_string(),
                    };
                    let label = if d.connected { t.net_disconnect } else { t.net_connect };
                    scene::BtRow { glyph: d.kind.glyph(), name: d.name.clone(), status, connected: d.connected, level, button: (d.audio && !busy).then(|| label.to_string()) }
                })
                .collect(),
        }
    }
}

/// Close the panel, then open `page` in Windows.
fn windows(page: &'static str) -> Option<After> {
    Some(Box::new(move || {
        close();
        crate::win::shell_open(page, None);
    }))
}

impl View {
    /// What another thread reads for the cards moved.
    pub(super) fn data_moved(&mut self) {
        match self.panel {
            Panel::Batteries => self.displays = self.read_displays(),
            Panel::Audio => return self.audio_devices_moved(),
            Panel::Network => {
                let before = self.net.order();
                let trouble = self.net.follow();
                if self.net.order() != before {
                    // Targets name a line by its place, which has moved.
                    let placed = |h: &Option<Hit>| matches!(h, Some(Hit::NetRow(_) | Hit::NetAct(_) | Hit::NetDevice(_)));
                    if placed(&self.pressed) {
                        self.pressed = None;
                    }
                    if placed(&self.focus) {
                        self.focus = None;
                    }
                }
                if self.net.password().is_some() {
                    editor::wake_caret(self.hwnd);
                }
                if let Some(word) = trouble {
                    self.say(word);
                }
            }
            _ => return,
        }
        self.relayout();
    }

    /// A click on one of the network card's targets.
    pub(super) fn act_on_network(&mut self, hit: Hit) -> Option<After> {
        let switch = |radio, power: Option<Power>| network::power(radio, power != Some(Power::On));
        match hit {
            Hit::NetWifi => switch(Radio::Wifi, self.net.state.wifi),
            Hit::NetBluetooth => switch(Radio::Bluetooth, self.net.state.bluetooth),
            Hit::NetRow(i) => {
                let ssid = self.net.state.networks.get(i)?.ssid.clone();
                let was = self.net.open.take().is_some_and(|o| o.ssid == ssid);
                if !was && self.net.state.joining.as_ref() != Some(&ssid) {
                    self.net.open = Some(Opened::new(&ssid));
                    if self.net.password().is_some() {
                        editor::wake_caret(self.hwnd);
                    }
                    self.relayout();
                    // Opened under the fold: scrolled to.
                    if let Some(r) = self.scene.order.iter().find(|(_, h)| matches!(h, Hit::NetAct(_) | Hit::NetField)).map(|(r, _)| *r) {
                        self.reveal_focus(r);
                    }
                }
            }
            Hit::NetAct(i) => {
                let n = self.net.state.networks.get(i)?.clone();
                match offer(&n, self.net.failed(&n)) {
                    Offer::Connect => network::join(&n, None),
                    Offer::Disconnect => network::leave(),
                    Offer::Windows => return windows("ms-availablenetworks:"),
                    Offer::Password => return self.join_with_password(),
                }
                self.net.open = None;
            }
            Hit::NetReveal => {
                let open = self.net.open.as_mut()?;
                open.shown = !open.shown;
            }
            Hit::NetList => network::list(),
            Hit::NetAll => self.net.all = true,
            Hit::NetDevice(i) => {
                let d = self.net.state.devices.get(i)?;
                network::connect_audio(&d.container, !d.connected);
            }
            Hit::NetAdd => return windows("ms-settings:bluetooth"),
            // What Windows itself opens for a sign-in page: any page over plain HTTP, which the
            // network answers with its own.
            Hit::NetSignIn => return windows("http://www.msftconnecttest.com/redirect"),
            Hit::NetLocation => return windows("ms-settings:privacy-location"),
            Hit::QuickSettings => {
                return Some(Box::new(|| {
                    close();
                    crate::win::open_quick_settings();
                }))
            }
            _ => {}
        }
        self.relayout();
        None
    }

    /// The password typed goes with its network, when it can be one.
    pub(super) fn join_with_password(&mut self) -> Option<After> {
        let open = self.net.open.take()?;
        match self.net.state.networks.iter().find(|n| n.ssid == open.ssid) {
            Some(n) if network::password_fits(open.password.text()) => {
                network::join(n, Some(open.password.text().to_string()));
                self.net.tried = Some(open.ssid);
            }
            _ => self.net.open = Some(open),
        }
        self.relayout();
        None
    }

    /// The network opened is let go of (Escape); `false` when none was.
    pub(super) fn close_network_row(&mut self) -> bool {
        self.panel == Panel::Network && self.net.close_row()
    }
}

/// Dev: a card of made-up networks and devices, one of them opened with a password half typed; or
/// (not `listed`) as it opens, before the networks are asked for.
#[cfg(feature = "dev")]
pub(super) fn sample(listed: bool) -> Net {
    use crate::hub::BatteryKind;
    use crate::network::{Device, Security};
    let device = |name: &str, kind, connected, audio| Device { container: name.into(), name: name.into(), kind, connected, audio };
    let mut net = Net::default();
    net.take(State {
        loaded: true,
        wifi: Some(Power::On),
        bluetooth: Some(Power::On),
        internet: Internet::Yes,
        wireless: Some("Home".into()),
        listed,
        networks: if !listed { Vec::new() } else { vec![
            Network::sample("Home", 90, true, true, Security::Wpa3),
            Network::sample("Office", 70, true, false, Security::Other),
            Network::sample("Neighbour with quite a long network name", 45, false, false, Security::Wpa2),
            Network::sample("Café", 30, false, false, Security::Open),
            Network::sample("Far away", 10, false, false, Security::Wpa2),
            Network::sample("Sixth", 10, false, false, Security::Wpa2),
        ] },
        devices: vec![
            device("Headset", BatteryKind::Headset, true, true),
            device("Mouse", BatteryKind::Mouse, true, false),
            device("Earbuds", BatteryKind::Headset, false, true),
            device("Phone", BatteryKind::Phone, false, false),
            device("Keyboard", BatteryKind::Keyboard, false, false),
        ],
        ..Default::default()
    });
    let mut open = Opened::new("Neighbour with quite a long network name");
    open.password = Editor::new("hunter2222".into());
    net.open = listed.then_some(open);
    net
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Security;

    fn net(name: &str, saved: bool, connected: bool, security: Security) -> Network {
        Network::sample(name, 60, saved, connected, security)
    }

    fn state(networks: Vec<Network>) -> State {
        State { loaded: true, wifi: Some(Power::On), networks, internet: Internet::Yes, ..Default::default() }
    }

    fn names(n: &Net) -> Vec<&str> {
        n.state.networks.iter().map(|n| n.ssid.as_str()).collect()
    }

    #[test]
    fn networks_keep_their_places_while_the_card_is_open() {
        let mut n = Net::default();
        let w = |name: &str, on: bool| net(name, false, on, Security::Wpa2);
        n.take(state(vec![w("a", false), w("b", false), w("c", false)]));
        n.take(state(vec![w("c", false), w("d", false), w("a", false), w("b", false)]));
        assert_eq!(names(&n), ["a", "b", "c", "d"]);
        n.take(state(vec![w("b", true), w("a", false), w("d", false)]));
        assert_eq!(names(&n), ["b", "a", "d"], "the connected one leads, one out of range goes");
    }

    #[test]
    fn a_scan_that_misses_the_opened_network_does_not_take_the_password_box_away() {
        let mut n = Net::default();
        n.take(state(vec![net("a", false, false, Security::Wpa2)]));
        n.open = Some(Opened::new("a"));
        n.password().unwrap().char('x');
        n.take(state(Vec::new()));
        assert_eq!(n.password().map(|e| e.text().to_string()), Some("x".into()));
        n.take(State { wifi: Some(Power::Off), ..state(Vec::new()) });
        assert!(n.open.is_none(), "with the radio off there is nothing to join");
    }

    #[test]
    fn a_password_that_failed_is_asked_again_once_its_profile_is_gone() {
        let mut n = Net { tried: Some("a".into()), ..Default::default() };
        let failed = |saved| State { failed: Some(("a".into(), Failed::Join)), ..state(vec![net("a", saved, false, Security::Wpa3)]) };
        n.take(failed(true));
        assert!(n.open.is_none());
        n.take(failed(false));
        assert!(n.password().is_some_and(|p| p.is_empty()));
        assert_eq!(n.card(|_| None).networks[0].status, words::words().net_check_password);
    }

    #[test]
    fn a_network_being_joined_stays_listed_through_a_scan_that_misses_it() {
        let mut n = Net::default();
        n.take(state(vec![net("a", false, false, Security::Wpa2)]));
        n.tried = Some("a".into());
        n.take(State { joining: Some("a".into()), ..state(Vec::new()) });
        assert_eq!(n.card(|_| None).networks[0].status, words::words().net_connecting);
        n.take(State { failed: Some(("a".into(), Failed::Join)), ..state(Vec::new()) });
        assert!(n.password().is_some(), "asked again");
        assert_eq!(n.card(|_| None).networks[0].status, words::words().net_check_password);
    }

    #[test]
    fn the_network_joined_is_named_before_any_is_listed() {
        let mut n = Net::default();
        n.take(State { wireless: Some("a".into()), ..state(Vec::new()) });
        let card = n.card(|_| None);
        assert!(card.unasked && card.networks.is_empty());
        assert_eq!((card.wifi.unwrap().status.as_str(), card.internet.as_str()), ("a", words::words().net_connected));
    }

    #[test]
    fn what_a_network_offers() {
        const NO: Option<Failed> = None;
        for (n, failed, want) in [
            (net("on", true, true, Security::Wpa2), NO, Offer::Disconnect),
            (net("saved", true, false, Security::Wpa2), NO, Offer::Connect),
            (net("saved work", true, false, Security::Other), NO, Offer::Connect),
            (net("changed", true, false, Security::Wpa2), Some(Failed::Join), Offer::Windows),
            (net("wrong password", false, false, Security::Wpa2), Some(Failed::Join), Offer::Password),
            (net("kept under its old security", false, false, Security::Wpa3), Some(Failed::Stale), Offer::Windows),
            (net("new", false, false, Security::Wpa3), NO, Offer::Password),
            (net("work", false, false, Security::Other), NO, Offer::Windows),
            (net("cafe", false, false, Security::Open), NO, Offer::Connect),
        ] {
            assert_eq!(offer(&n, failed), want, "{}", n.ssid);
        }
    }

    #[test]
    fn a_password_is_drawn_as_dots_until_shown() {
        let mut n = Net::default();
        n.take(state(vec![net("a", false, false, Security::Wpa2)]));
        n.open = Some(Opened::new("a"));
        for c in "hunter22".chars() {
            n.password().unwrap().char(c);
        }
        let drawn = |n: &Net| match n.card(|_| None).networks[0].open.clone() {
            Some(scene::NetOpen::Password { editor, ready, .. }) => (editor.text().to_string(), ready),
            other => panic!("{other:?}"),
        };
        assert_eq!(drawn(&n), ("•".repeat(8), true));
        n.open.as_mut().unwrap().shown = true;
        assert_eq!(drawn(&n).0, "hunter22");
    }

    #[test]
    fn only_the_first_networks_are_listed_until_all_are_asked_for() {
        let mut n = Net::default();
        n.take(state((0..9).map(|i| net(&format!("n{i}"), false, false, Security::Wpa2)).collect()));
        let card = n.card(|_| None);
        assert_eq!((card.networks.len(), card.more.is_some()), (SHOWN, true));
        n.all = true;
        let card = n.card(|_| None);
        assert_eq!((card.networks.len(), card.more), (9, None));
    }

    #[test]
    fn the_network_opened_stays_listed_when_another_joins_before_it() {
        let all = |on: usize| state((0..9).map(|i| net(&format!("n{i}"), false, i == on, Security::Wpa2)).collect());
        let mut n = Net::default();
        n.take(all(9));
        n.open = Some(Opened::new("n4"));
        n.take(all(7));
        assert!(n.password().is_some());
        let card = n.card(|_| None);
        assert!(card.networks.iter().any(|row| row.name == "n4" && row.open.is_some()), "the box with the keyboard is drawn");
        assert!(card.more.is_some());
    }
}
