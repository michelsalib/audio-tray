//! The user's settings, stored as TOML under `%APPDATA%\AudioTray\config.toml` (its secrets in the
//! Credential Manager, [`crate::secrets`]): each part of the app has its section. A file written by an
//! older version is brought forward as it is read ([`Config::migrate`]).

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::icons::IconId;

/// Unknown sections (e.g. a legacy `[taskbar]`) must be ignored, not rejected: a failed
/// parse falls back to defaults and loses the user's icon choices.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// endpoint id string -> chosen built-in icon
    pub icons: HashMap<String, IconId>,
    /// The YouTube Music half of the app — see [`crate::music`].
    pub music: Music,
    /// What the taskbar buttons change in Windows' own tray — see [`crate::taskbar`]. Not called
    /// `[taskbar]`: a legacy section of that name may still sit in old files with other keys.
    pub strip: Strip,
    /// The floating edge pill — see [`crate::pill`].
    pub pill: Pill,
    /// The Discord integration: its local RPC as the user's own application, and the Vencord
    /// plugin's pipe.
    pub discord: Discord,
    /// The Teams integration: Teams' local third-party app API.
    pub teams: Teams,
    /// Every tab playing media, through the browser extension in `integrations/browser`.
    pub browser: Browser,
    /// MPC-HC's session: followed, or left out.
    pub mpc: Mpc,
    /// A keyboard layout per physical keyboard — see [`crate::keyboards`].
    pub keyboards: Keyboards,
    /// Battery levels of wireless devices — see [`crate::batteries`].
    pub batteries: Batteries,
    /// Wi-Fi and Bluetooth, from Windows' network icon — see [`crate::network`].
    pub network: Network,
    /// How the progress and volume bars move — see [`Motion`].
    pub motion: Motion,
    /// The calendar that replaces the taskbar clock's — see [`crate::calendar`].
    pub calendar: Calendar,
    /// How the taskbar clock reads.
    pub clock: Clock,
}

/// The calendar: a click on the taskbar clock opens Audio Tray's, with the events of the accounts
/// signed in here (each through an app registration of the user's own) and of calendar links.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Calendar {
    /// Replace the taskbar clock's calendar.
    pub enabled: bool,
    /// The Google Cloud OAuth client (a desktop app) the Google account signs in through.
    pub google_client_id: Option<String>,
    /// Its secret, kept in the Credential Manager like [`Discord::client_secret`].
    #[serde(skip_serializing)]
    pub google_client_secret: Option<String>,
    /// The Microsoft Entra app registration the Microsoft account signs in through.
    pub microsoft_client_id: Option<String>,
    /// Which accounts it takes: `common` (any), `organizations`, `consumers` or a tenant id.
    pub microsoft_tenant: String,
    /// Calendar links (ICS), kept in the Credential Manager: an address reads the calendar.
    #[serde(skip_serializing)]
    pub links: Vec<crate::calendar::Link>,
    /// Minutes before an event a notification reminds of it; 0: no reminders.
    pub remind_minutes: u32,
    /// The focus timer's length, in minutes.
    pub focus_minutes: u32,
    /// Do not disturb (a Windows focus session) during calendar events…
    pub quiet_in_meetings: bool,
    /// …and during calls (Teams, Discord, or an app holding the microphone in a meeting).
    pub quiet_in_calls: bool,
    pub week_numbers: bool,
    pub layout: CalendarLayout,
    /// The agenda's rows, at most.
    pub rows: u8,
    /// The week's first day, Monday 0 to Sunday 6; `None`: the locale's.
    pub first_weekday: Option<u8>,
    /// Calendars left out, by key ([`crate::calendar::Calendar::key`]).
    pub hidden: Vec<String>,
    /// Colours chosen for calendars, by key: `#RRGGBB`.
    pub colors: std::collections::BTreeMap<String, String>,
    /// Win+Alt+D opens this calendar, Win+N the notifications.
    pub shortcut: bool,
    /// The bell beside the clock opens Audio Tray's notifications (Windows' own otherwise), with
    /// or without the calendar on the clock.
    pub bell: bool,
    /// Before [`Calendar::bell`]: the bell was Audio Tray's when this and [`Calendar::enabled`]
    /// both were. Read from older files only, to bring them forward ([`Config::migrate`]).
    #[serde(skip_serializing)]
    notifications: Option<bool>,
    /// Audio Tray shows every notification itself: Windows' banners are turned off (and given back
    /// when this is off or the app quits), and its own show above the bell.
    pub take_over: bool,
    /// What a middle click on the bell does.
    pub bell_middle_click: BellMiddleClick,
    /// Windows' additional clocks under the date.
    pub world_clocks: bool,
    /// The calendar opens on the day view (its header's Day/Month switch, as last left).
    pub day_view: bool,
    /// How Audio Tray's banners look.
    pub banner_look: BannerLook,
}

/// How a banner's card looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BannerLook {
    /// As Windows' notification centre draws one: a card over acrylic in Windows' frame, its
    /// app's colour washed in from the left.
    #[default]
    Windows,
    /// The glance's look: the whole card a solid block of its app's colour, no frame, its words
    /// white or near black by that colour's lightness.
    Solid,
    /// Solid and frameless too, on its app's colour mixed deep into the theme's ground: full colour
    /// only on its picture, its first button and its time line.
    Deep,
}

impl BannerLook {
    pub const ALL: [BannerLook; 3] = [BannerLook::Windows, BannerLook::Solid, BannerLook::Deep];
}

/// A middle click on the bell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BellMiddleClick {
    /// Switch Do not disturb on or off.
    #[default]
    DoNotDisturb,
    /// Clear every notification.
    ClearAll,
    /// Nothing: the click is Windows'.
    Nothing,
}

/// How the calendar is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarLayout {
    #[default]
    Comfortable,
    /// Shorter days in the month.
    Compact,
    /// No month: the agenda alone, a day at a time.
    AgendaOnly,
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            enabled: false,
            google_client_id: None,
            google_client_secret: None,
            microsoft_client_id: None,
            microsoft_tenant: "common".into(),
            links: Vec::new(),
            remind_minutes: 5,
            focus_minutes: 25,
            quiet_in_meetings: false,
            quiet_in_calls: false,
            week_numbers: false,
            layout: CalendarLayout::Comfortable,
            rows: 5,
            first_weekday: None,
            hidden: Vec::new(),
            colors: Default::default(),
            shortcut: true,
            bell: false,
            notifications: None,
            take_over: false,
            bell_middle_click: BellMiddleClick::DoNotDisturb,
            world_clocks: true,
            day_view: false,
            banner_look: BannerLook::Windows,
        }
    }
}

/// How the taskbar clock reads (drawn by the TAP once anything differs from Windows' own).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clock {
    pub seconds: bool,
    /// The day's short name before the date.
    pub weekday: bool,
    /// Time and date on one line.
    pub one_line: bool,
    pub hide_date: bool,
    /// Your own `GetTimeFormatEx` pattern (`HH:mm`), over the above; empty: none.
    pub time_pattern: String,
    /// Your own `GetDateFormatEx` pattern (`ddd d MMM`); empty: none.
    pub date_pattern: String,
    /// Windows' unread notifications, counted after the date.
    pub unread: bool,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            seconds: false,
            weekday: false,
            one_line: false,
            hide_date: false,
            time_pattern: String::new(),
            date_pattern: String::new(),
            unread: true,
        }
    }
}

impl Clock {
    /// Whether the format itself differs from Windows'.
    pub fn styled(&self) -> bool {
        self.seconds || self.weekday || self.one_line || self.hide_date || !self.time_pattern.is_empty() || !self.date_pattern.is_empty()
    }
}

impl Calendar {
    /// What a fetch needs.
    pub fn setup(&self) -> crate::calendar::Setup {
        crate::calendar::Setup {
            google_id: self.google_client_id.clone(),
            google_secret: self.google_client_secret.clone(),
            microsoft_id: self.microsoft_client_id.clone(),
            tenant: self.microsoft_tenant.clone(),
            links: self.links.clone(),
        }
    }
}

/// How the bars move, each on its own: the pill's progress ring, the card's track bar, and the
/// volume sliders (the flyout's and the scroll readout's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Motion {
    pub ring: MotionStyle,
    pub bar: MotionStyle,
    pub volume: MotionStyle,
    /// The waves' colour (the Google and Samsung styles of the ring and the bar).
    pub colour: WaveColour,
}

/// A bar's style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MotionStyle {
    /// Flat bars that jump to their value, as before.
    None,
    /// Android's media player: a progress line that ripples while playing and settles flat on
    /// pause; thick volume tracks with a slim handle that spring to each level.
    #[default]
    Google,
    /// Samsung's media player: translucent waves of several lengths and shades overlapping on the
    /// played part, ending at a glowing knob; capsule volume sliders that stretch at their ends.
    Samsung,
}

impl MotionStyle {
    pub const ALL: [MotionStyle; 3] = [MotionStyle::None, MotionStyle::Google, MotionStyle::Samsung];
}

/// What colour the waves are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WaveColour {
    /// The Windows accent, as the rest of the app.
    #[default]
    Accent,
    /// The cover's own colour, made vivid; the accent when there is no cover.
    Cover,
}

impl Motion {
    /// [`Motion::default`], as a constant (the motion in use starts as it).
    pub const DEFAULT: Motion = Motion { ring: MotionStyle::Google, bar: MotionStyle::Google, volume: MotionStyle::Google, colour: WaveColour::Accent };
}

static MOTION: std::sync::Mutex<Motion> = std::sync::Mutex::new(Motion::DEFAULT);

/// The motion settings in use, for the surfaces that draw bars on their own threads.
pub fn motion() -> Motion {
    *MOTION.lock().unwrap_or_else(|e| e.into_inner())
}

/// Use `motion` from now on.
pub fn set_motion(motion: Motion) {
    *MOTION.lock().unwrap_or_else(|e| e.into_inner()) = motion;
}

static BANNER_LOOK: std::sync::Mutex<BannerLook> = std::sync::Mutex::new(BannerLook::Windows);

/// The banners' look in use (their windows read it as each one comes).
pub fn banner_look() -> BannerLook {
    *BANNER_LOOK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Use `look` for the banners from now on.
pub fn set_banner_look(look: BannerLook) {
    *BANNER_LOOK.lock().unwrap_or_else(|e| e.into_inner()) = look;
}

/// The network panel: Wi-Fi and Bluetooth.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network {
    /// A click on Windows' network icon opens it, in place of Quick Settings (a button away in the
    /// panel, and still Win+A). Off unless asked for: it takes the way in to what else is there.
    pub taskbar_icon: bool,
}

/// The battery levels of keyboards, mice, headsets and the like, and where they show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Batteries {
    /// Follow the levels at all.
    pub enabled: bool,
    /// A section in the flyout listing each device.
    pub flyout: bool,
    /// The levels under the tray icon's tooltip.
    pub tooltip: bool,
    /// A Windows notification when one goes low.
    pub toast: bool,
    /// Low is at or under this (%).
    pub low_at: u8,
    /// The levels live at a battery icon, not in the audio panel nor on the pill: on a PC with a
    /// battery, Windows' own (its click opens Audio Tray's batteries, its tooltip lists them, a dot
    /// while one runs low); on a desktop, Audio Tray's own icon.
    pub taskbar_icon: bool,
    /// How Audio Tray's own battery icon draws the devices: bars or rings.
    pub icon_style: BatteryIconStyle,
    /// Audio Tray's own battery icon paints a good level in the Windows accent, not green.
    pub icon_accent: bool,
    /// The displays' brightness sets from the batteries' card.
    pub brightness: bool,
    /// Dim the displays at night: to `night_level` (%) from the hour `night_from`, and back at `night_to`.
    pub night_dim: bool,
    pub night_level: u8,
    pub night_from: u8,
    pub night_to: u8,
}

impl Default for Batteries {
    fn default() -> Self {
        Self { enabled: true, flyout: true, tooltip: true, toast: true, low_at: 20, taskbar_icon: true, icon_style: BatteryIconStyle::Bars, icon_accent: false, brightness: true, night_dim: false, night_level: 40, night_from: 21, night_to: 7 }
    }
}

impl Batteries {
    /// The low-battery thresholds offered in Settings.
    pub const LOW_LEVELS: [u8; 4] = [10, 15, 20, 30];
    /// The night's levels and hours offered there.
    pub const NIGHT_LEVELS: [u8; 4] = [20, 30, 40, 60];
    pub const NIGHT_FROM: [u8; 4] = [20, 21, 22, 23];
    pub const NIGHT_TO: [u8; 4] = [6, 7, 8, 9];

    /// The night the displays dim for, when asked for.
    pub fn night(&self) -> Option<crate::brightness::Night> {
        self.night_dim.then(|| crate::brightness::Night { level: self.night_level.min(100), from: self.night_from.min(23), to: self.night_to.min(23) })
    }

    /// The level the hub warns at; 0 when nothing would show a warning.
    pub fn warn_at(&self) -> u8 {
        if self.enabled && self.toast {
            self.low_at.min(100)
        } else {
            0
        }
    }
}

/// Switching the keyboard layout by which keyboard is typed on. Off by default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keyboards {
    pub enabled: bool,
    /// Confirm each switch in a small banner over the bell.
    pub show_readout: bool,
    /// One per keyboard; a keyboard not listed switches nothing.
    pub assigned: Vec<AssignedKeyboard>,
}

impl Default for Keyboards {
    fn default() -> Self {
        Self { enabled: false, show_readout: true, assigned: Vec::new() }
    }
}

/// A keyboard and the layout it types in.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AssignedKeyboard {
    /// Its Raw Input interface path, stable across reconnects (the session's handle is not).
    pub device_path: String,
    /// The same keyboard's other connections (its cable, its receiver, Bluetooth): each is another
    /// interface path, and nothing in the paths says they are one keyboard.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more_paths: Vec<String>,
    /// What the user calls it.
    pub name: String,
    /// The full layout handle, in hex (`0409040C`): never only the language. A layout uninstalled
    /// since leaves the entry inert, not broken.
    pub hkl: String,
}

impl AssignedKeyboard {
    /// Every interface path it types through, the first one first.
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.device_path.as_str()).chain(self.more_paths.iter().map(String::as_str))
    }

    pub fn has(&self, path: &str) -> bool {
        self.paths().any(|known| known.eq_ignore_ascii_case(path))
    }

    /// Forget its `at`th path, in [`Self::paths`]' order. The last one stays.
    pub fn remove_path(&mut self, at: usize) {
        if self.more_paths.is_empty() {
            return;
        }
        if at == 0 {
            self.device_path = self.more_paths.remove(0);
        } else if at <= self.more_paths.len() {
            self.more_paths.remove(at - 1);
        }
    }

    pub fn hkl(&self) -> Option<u64> {
        let digits = self.hkl.trim().trim_start_matches("0x").trim_start_matches("0X");
        u64::from_str_radix(digits, 16).ok()
    }
}

/// The floating pill on a screen's edge.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Pill {
    pub enabled: bool,
    /// Which edge of the screen it hugs.
    pub edge: PillEdge,
    /// Where along that edge: its start (the top, or the left of the top edge), middle or end.
    pub align: PillAlign,
    /// The display, by its device name (`\\.\DISPLAY2`). `None`, or a display no longer
    /// connected, is the one at the chosen edge of the desktop (see [`crate::pill`]).
    pub monitor: Option<String>,
    /// The red "is listening" banner when an app records outside a known call: one of Audio Tray's
    /// banners, never the pill's (kept here for old config files).
    pub listening_alerts: bool,
    /// How much the pill shows at rest; hovering the edge always opens the full card, and warnings
    /// and alerts always show in full.
    pub size: PillSize,
    /// A new song shows its title for a moment, as a device change does.
    pub announce_tracks: bool,
    /// Where the pill was placed on each set of displays, so plugging a desk's screens back puts
    /// it back; the fields above are the place in use. See [`Pill::remember`].
    pub places: Vec<PillPlace>,
}

/// A place chosen for the pill while one set of displays was connected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PillPlace {
    /// The displays connected, by their stable ids ([`crate::win::Monitor::id`]), sorted.
    pub displays: Vec<String>,
    pub edge: PillEdge,
    pub align: PillAlign,
    /// The display it was on, by its stable id; `None` for automatic.
    pub monitor: Option<String>,
}

/// Sets of displays remembered: more than anyone's desks; the oldest goes first.
const MAX_PLACES: usize = 12;

impl Pill {
    /// Keep the place in use for the displays connected now: `monitors` as [`crate::win::monitors`]
    /// lists them, `(stable id, device name)`.
    pub fn remember(&mut self, monitors: &[(String, String)]) {
        let displays = setup(monitors);
        if displays.is_empty() {
            return;
        }
        let monitor = self.monitor.as_ref().and_then(|name| monitors.iter().find(|(_, n)| n == name)).map(|(id, _)| id.clone());
        self.places.retain(|p| p.displays != displays);
        self.places.push(PillPlace { displays, edge: self.edge, align: self.align, monitor });
        let extra = self.places.len().saturating_sub(MAX_PLACES);
        self.places.drain(..extra);
    }

    /// Put the pill where it was last placed on the displays connected now; on displays never
    /// placed on, where it was last placed anywhere, on the same screen if it is still here.
    /// `false` when that is where it is already, or nothing was ever placed.
    pub fn recall(&mut self, monitors: &[(String, String)]) -> bool {
        let displays = setup(monitors);
        let Some(place) = self.places.iter().find(|p| p.displays == displays).or(self.places.last()) else {
            return false;
        };
        // Its display by today's device name, which Windows hands out afresh as screens come and go.
        let monitor = place.monitor.as_ref().and_then(|id| monitors.iter().find(|(i, _)| i == id)).map(|(_, name)| name.clone());
        let next = (place.edge, place.align, monitor);
        if (self.edge, self.align, &self.monitor) == (next.0, next.1, &next.2) {
            return false;
        }
        (self.edge, self.align, self.monitor) = next;
        true
    }
}

/// A set of displays' key: their stable ids, sorted.
fn setup(monitors: &[(String, String)]) -> Vec<String> {
    let mut ids: Vec<String> = monitors.iter().map(|(id, _)| id.clone()).collect();
    ids.sort();
    ids
}

/// How much the pill shows at rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillSize {
    /// Only the sliver.
    Hidden,
    /// The same column at about half the size: small covers and rings, small device icons.
    Small,
    /// Covers with progress rings, LIVE badges, device buttons.
    #[default]
    Big,
}

/// The screen edge the pill hugs. Not the bottom: that is the taskbar's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillEdge {
    #[default]
    Left,
    Right,
    Top,
}

impl PillEdge {
    /// The pill runs down the edge (a column), not along the top (a row).
    pub fn vertical(self) -> bool {
        self != PillEdge::Top
    }
}

/// Where along its edge the pill sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PillAlign {
    Start,
    #[default]
    Center,
    End,
}

impl Default for Pill {
    fn default() -> Self {
        Self {
            enabled: true,
            edge: PillEdge::Left,
            align: PillAlign::Center,
            monitor: None,
            listening_alerts: true,
            size: PillSize::Big,
            announce_tracks: false,
            places: Vec::new(),
        }
    }
}

/// How Audio Tray's icons on the taskbar look: the audio buttons, and Windows' network, battery, clock
/// and bell while they are Audio Tray's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskbarStyle {
    /// Windows' own white icons, the audio buttons on an accent pill.
    #[default]
    Classic,
    /// Each says how things stand: the volume, the lowest battery, how many wait, the day, the next
    /// meeting.
    Live,
}

impl TaskbarStyle {
    pub const ALL: [TaskbarStyle; 2] = [TaskbarStyle::Classic, TaskbarStyle::Live];
}

/// How Audio Tray's own battery icon (a PC without a battery) draws the devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BatteryIconStyle {
    /// A bar per device, stacked.
    #[default]
    Bars,
    /// A bar per device standing up, side by side, filled from the bottom.
    Columns,
    /// A ring per device, nested, filled clockwise from the top.
    Rings,
    /// A bubble per device, filled from the bottom like a glass.
    Bubbles,
    /// One battery filled to the lowest level, a dot per device under it.
    Battery,
    /// The lowest level in figures, a dot per device under it.
    Number,
}

impl BatteryIconStyle {
    /// In Settings' order: a mark per device, then the lowest one.
    pub const ALL: [BatteryIconStyle; 6] = [BatteryIconStyle::Bars, BatteryIconStyle::Columns, BatteryIconStyle::Rings, BatteryIconStyle::Bubbles, BatteryIconStyle::Battery, BatteryIconStyle::Number];
}

/// How the music tile draws into the player's taskbar button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TileStyle {
    /// The button stays the shell's.
    #[default]
    Off,
    /// The cover, with the shell's progress bar under it.
    Cover,
    /// The cover, the title and artist, and the progress bar.
    Full,
}

/// Discord: through its local RPC when `client_id` and `client_secret` name your application,
/// and through `\\.\pipe\audio-tray`, which the Vencord plugin in `integrations/vencord` connects to.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Discord {
    pub enabled: bool,
    /// Your own Discord application (discord.com/developers), for Discord's local RPC: its voice
    /// scopes are granted to the application's owner and testers. Without them, only the Vencord
    /// plugin's pipe is served.
    pub client_id: Option<String>,
    /// Kept in the Credential Manager ([`crate::secrets`]), never written here; read from an
    /// older file once, and moved on the next save.
    #[serde(skip_serializing)]
    pub client_secret: Option<String>,
}

impl Default for Discord {
    fn default() -> Self {
        Self { enabled: true, client_id: None, client_secret: None }
    }
}

/// MPC-HC, followed through its own Windows media controls ([`crate::integrations::mpc`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Mpc {
    /// Off: its session is left out, whatever MPC-HC shares.
    pub enabled: bool,
}

impl Default for Mpc {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// The browser extension's native messaging host is registered (per user) while this is on.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Browser {
    pub enabled: bool,
    /// Follow every tab that plays, or only those of `sites`.
    pub every_site: bool,
    /// The sites followed when not every one is, by the keys of
    /// [`crate::integrations::browser::SITES`] ("youtube", "twitch").
    pub sites: Vec<String>,
}

impl Default for Browser {
    fn default() -> Self {
        Self { enabled: true, every_site: true, sites: vec!["youtube".into(), "twitch".into()] }
    }
}

/// Teams' local API must also be turned on in Teams (Settings > Privacy > Manage API); the first
/// connection asks for approval inside Teams, which then hands over the `token` (kept in the
/// Credential Manager).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Teams {
    pub enabled: bool,
    /// Kept in the Credential Manager, like [`Discord::client_secret`].
    #[serde(skip_serializing)]
    pub token: Option<String>,
}

/// Switches for each edit the taskbar integration makes to the shell. Injecting at all is opt-in
/// (`enabled`); once on, every edit is on by default, and turning one off is also the way to rule
/// it out when the taskbar misbehaves.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Strip {
    /// Draw the buttons into the taskbar by injecting into Explorer. Off: a plain tray icon.
    pub enabled: bool,
    /// How they look, and Windows' icons that are Audio Tray's.
    pub style: TaskbarStyle,
    /// Move the notification icons (our buttons among them) between the keyboard-layout indicator
    /// and wifi. Off: they stay where Windows puts them.
    pub next_to_wifi: bool,
    /// Hide Windows' volume icon, which the output button duplicates.
    pub hide_windows_volume: bool,
    /// Hide Windows' "microphone in use" icon, which the input button's red dot replaces.
    pub hide_windows_mic: bool,
    /// Hide Windows' keyboard-layout indicator ("FRA"). Off by default: unlike the two above it is
    /// not replaced by anything; Win+Space still switches. Needs the TAP (any of [`Config::injects`]' parts).
    pub hide_windows_language: bool,
    /// What a middle click on the output or input button does (a left click opens the panel).
    pub middle_click: MiddleClick,
    /// Win+Ctrl+V (Windows' shortcut for its sound output) opens the audio panel.
    pub shortcut: bool,
    /// Before 0.28: what a left click did (`"switch"`, `"mute"`, `"panel"`) and whether switching
    /// stopped on a muted last device. Read once into [`Strip::middle_click`] ([`Config::migrate`]),
    /// never written back.
    #[serde(default, skip_serializing)]
    left_click: Option<String>,
    #[serde(default, skip_serializing)]
    mute_in_cycle: Option<bool>,
}

impl Default for Strip {
    fn default() -> Self {
        Self {
            enabled: false,
            style: TaskbarStyle::Classic,
            next_to_wifi: true,
            hide_windows_volume: true,
            hide_windows_mic: true,
            hide_windows_language: false,
            middle_click: MiddleClick::SwitchMute,
            shortcut: true,
            left_click: None,
            mute_in_cycle: None,
        }
    }
}

/// A middle click on a taskbar audio button. (A left click opens the panel, a right click too.)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MiddleClick {
    /// Mute or unmute that flow's default device.
    Mute,
    /// Step that flow to its next device, wrapping from the last to the first.
    Switch,
    /// The same, with one muted stop on the last device before the wrap.
    #[default]
    SwitchMute,
}

/// Following YouTube Music and drawing it into the taskbar. On by default: it does nothing
/// without a YouTube Music media session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Music {
    /// Follow the player at all. `false` turns the whole feature off, progress bar included.
    pub enabled: bool,
    /// Draw the strip into this app's own taskbar button, matched on its name. Empty means no
    /// strip; the feed and the progress bar still work.
    pub tile: String,
    /// What the tile shows. Drawing it injects into Explorer, so it is opt-in.
    pub tile_style: TileStyle,
    /// Pin the SMTC app id instead of guessing it (`--music-probe` prints it). Required for a
    /// plain browser tab, which is never followed otherwise; see [`crate::music::session`].
    pub app_id: Option<String>,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            enabled: true,
            tile: "YouTube Music".to_string(),
            tile_style: TileStyle::Off,
            app_id: None,
        }
    }
}

impl Config {
    /// Whether anything is drawn into the taskbar (the audio buttons, the music tile, the calendar on
    /// the clock, the bell, a clock styled its own way), which is what injecting into Explorer is for.
    pub fn injects(&self) -> bool {
        self.strip.enabled || self.tile_shown() || self.calendar.enabled || self.calendar.bell || self.clock.styled()
    }

    /// Windows' battery icon is the batteries' home: asked for, this PC has a battery (and so the
    /// icon), and Explorer is injected anyway (the battery alone never brings the TAP in).
    pub fn uses_windows_battery_icon(&self) -> bool {
        let b = &self.batteries;
        b.enabled && b.taskbar_icon && crate::batteries::presence() == crate::batteries::Presence::Battery && self.injects()
    }

    /// Windows' network icon opens the network panel: asked for, and Explorer is injected anyway (it
    /// alone never brings the TAP in).
    pub fn uses_windows_network_icon(&self) -> bool {
        self.network.taskbar_icon && self.injects()
    }

    /// Audio Tray's own battery icon is the batteries' home: asked for, on a PC Windows gives no
    /// battery icon.
    pub fn uses_own_battery_icon(&self) -> bool {
        let b = &self.batteries;
        b.enabled && b.taskbar_icon && crate::batteries::presence() == crate::batteries::Presence::NoBattery
    }

    /// The levels show in the audio surfaces (the panel's section, the audio icon's tooltip) as each
    /// is switched: they do while no battery icon is their home.
    pub fn levels_in_audio(&self) -> bool {
        self.batteries.enabled && !self.uses_windows_battery_icon() && !self.uses_own_battery_icon()
    }

    /// Whether the music tile is drawn.
    pub fn tile_shown(&self) -> bool {
        self.music.enabled && self.music.tile_style != TileStyle::Off && !self.music.tile.is_empty()
    }
    /// `%APPDATA%\AudioTray\config.toml`.
    pub fn path() -> Result<PathBuf> {
        let dirs = directories::ProjectDirs::from("", "", "AudioTray")
            .context("resolve %APPDATA% config directory")?;
        Ok(dirs.config_dir().join("config.toml"))
    }

    /// Load config, falling back to defaults if it is missing or unreadable — a bad config file
    /// must never prevent the tray from starting.
    pub fn load() -> Self {
        let mut config = match Self::path() {
            Ok(path) => Self::load_from(&path),
            Err(e) => {
                eprintln!("config: using defaults ({e:#})");
                Self::default()
            }
        };
        config.read_secrets();
        config
    }

    /// The secrets, from the Credential Manager. Older files kept the Discord secret and the Teams
    /// token in plain text: one still there wins until the next [`Config::save`] moves it.
    fn read_secrets(&mut self) {
        if self.discord.client_secret.is_none() {
            self.discord.client_secret = crate::secrets::get(crate::secrets::DISCORD_SECRET);
        }
        if self.teams.token.is_none() {
            self.teams.token = crate::secrets::get(crate::secrets::TEAMS_TOKEN);
        }
        self.calendar.google_client_secret = crate::secrets::get(crate::secrets::CALENDAR_GOOGLE_SECRET);
        self.calendar.links = crate::secrets::get(crate::secrets::CALENDAR_LINKS)
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
    }

    /// A file that does not parse is renamed to `config.toml.bad` (replacing an older one) rather
    /// than left for the next [`Config::save`] to overwrite: the user's icon choices are in it.
    fn load_from(path: &std::path::Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                eprintln!("config: could not read {} ({e}); using defaults", path.display());
                return Self::default();
            }
        };
        match Self::parse(&text) {
            Ok(config) => config,
            Err(e) => {
                let bad = path.with_extension("toml.bad");
                match std::fs::rename(path, &bad) {
                    Ok(()) => eprintln!("config: {} is invalid ({e}); kept it as {} and using defaults", path.display(), bad.display()),
                    Err(err) => eprintln!("config: {} is invalid ({e}) and could not be set aside ({err}); using defaults", path.display()),
                }
                Self::default()
            }
        }
    }

    /// Parse a config file, bringing one written by an older version forward.
    fn parse(text: &str) -> std::result::Result<Self, toml::de::Error> {
        let raw: toml::Table = toml::from_str(text)?;
        let mut config: Self = raw.clone().try_into()?;
        config.migrate(&raw);
        Ok(config)
    }

    /// Bring forward what an older version wrote, as `raw` holds it. Each step reads keys only an
    /// older file has (or lacks): on a file this version wrote, none does anything.
    fn migrate(&mut self, raw: &toml::Table) {
        let has = |section: &str, key: &str| raw.get(section).and_then(|s| s.get(key)).is_some();
        // Versions before these switches drew the buttons and the tile whenever they ran, and every
        // version since writes the keys: a file without them is an upgrade, which keeps both.
        if !has("strip", "enabled") {
            self.strip.enabled = true;
        }
        if !has("music", "tile_style") && !self.music.tile.is_empty() {
            self.music.tile_style = TileStyle::Full;
        }
        // Before 0.28, the left click's choice: it became the middle click's (a left click opens the
        // panel now).
        let strip = &mut self.strip;
        if strip.left_click.is_some() || strip.mute_in_cycle.is_some() {
            strip.middle_click = match (strip.left_click.take().as_deref(), strip.mute_in_cycle.take()) {
                (Some("mute"), _) => MiddleClick::Mute,
                (_, Some(false)) => MiddleClick::Switch,
                _ => MiddleClick::SwitchMute,
            };
        }
        // Before the bell had its own switch, it was Audio Tray's only with the calendar on (its
        // notifications on by default): it stays as it was.
        let notifications = self.calendar.notifications.take();
        if !has("calendar", "bell") {
            self.calendar.bell = self.calendar.enabled && notifications.unwrap_or(true);
        }
    }

    pub fn save(&self) -> Result<()> {
        crate::secrets::set(crate::secrets::DISCORD_SECRET, self.discord.client_secret.as_deref());
        crate::secrets::set(crate::secrets::TEAMS_TOKEN, self.teams.token.as_deref());
        crate::secrets::set(crate::secrets::CALENDAR_GOOGLE_SECRET, self.calendar.google_client_secret.as_deref());
        let links = (!self.calendar.links.is_empty()).then(|| serde_json::to_string(&self.calendar.links).ok()).flatten();
        crate::secrets::set(crate::secrets::CALENDAR_LINKS, links.as_deref());
        let path = Self::path()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create {}", parent.display()))?;
        }
        let text = toml::to_string_pretty(self).context("serialize config")?;
        std::fs::write(&path, text).with_context(|| format!("write {}", path.display()))?;
        Ok(())
    }

    /// User-assigned icon for a device, if any (overrides `default_icon`).
    pub fn icon_for(&self, device_id: &str) -> Option<IconId> {
        self.icons.get(device_id).copied()
    }

    /// The icon to draw for a device: the user's choice, else the form-factor default.
    /// Every surface (tray, strip, flyout) must resolve icons through this.
    pub fn icon_of(&self, device: &crate::audio::Device) -> IconId {
        self.icon_for(&device.id.0).unwrap_or_else(|| {
            crate::icons::default_icon(device.form_factor, &device.friendly_name)
        })
    }

    pub fn set_icon(&mut self, device_id: String, icon: IconId) {
        self.icons.insert(device_id, icon);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TOML wants plain values before tables; a misplaced field fails `save()` at runtime.
    #[test]
    fn round_trips_through_toml() {
        let mut cfg = Config::default();
        cfg.set_icon("{0.0.0.00000000}.{abc}".into(), IconId::Speakers);

        let text = toml::to_string_pretty(&cfg).expect("serialize");
        let back: Config = toml::from_str(&text).expect("deserialize");

        assert_eq!(back.icon_for("{0.0.0.00000000}.{abc}"), Some(IconId::Speakers));
    }

    #[test]
    fn every_taskbar_style_is_kept_and_a_config_without_one_is_classic() {
        for style in TaskbarStyle::ALL {
            let mut cfg = Config::default();
            cfg.strip.style = style;
            let back: Config = toml::from_str(&toml::to_string_pretty(&cfg).expect("serialize")).expect("deserialize");
            assert_eq!(back.strip.style, style);
        }
        let before: Config = toml::from_str("[strip]\n").expect("deserialize");
        assert_eq!(before.strip.style, TaskbarStyle::Classic);
    }

    #[test]
    fn a_corrupt_config_is_set_aside_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("audio-tray-config-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[icons
this is not toml").unwrap();

        let cfg = Config::load_from(&path);
        assert!(cfg.icons.is_empty(), "defaults");
        assert!(!path.exists(), "the bad file is moved out of the way");
        let bad = std::fs::read_to_string(dir.join("config.toml.bad")).unwrap();
        assert!(bad.contains("not toml"), "and kept intact");
        // Missing is plain defaults, with nothing renamed.
        assert!(Config::load_from(&path).icons.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_old_left_click_becomes_the_middle_click() {
        let middle = |strip: &str| Config::parse(&format!("[strip]\nenabled = true\n{strip}")).unwrap().strip.middle_click;
        assert_eq!(middle("left_click = \"switch\"\nmute_in_cycle = true"), MiddleClick::SwitchMute);
        assert_eq!(middle("left_click = \"switch\"\nmute_in_cycle = false"), MiddleClick::Switch);
        assert_eq!(middle("left_click = \"mute\"\nmute_in_cycle = true"), MiddleClick::Mute);
        assert_eq!(middle("left_click = \"panel\""), MiddleClick::SwitchMute, "the panel is the left click's now");
        assert_eq!(middle("middle_click = \"mute\""), MiddleClick::Mute);
        // Written back without the old keys.
        let text = toml::to_string_pretty(&Config::parse("[strip]\nleft_click = \"mute\"").unwrap()).unwrap();
        assert!(text.contains("middle_click = \"mute\"") && !text.contains("left_click") && !text.contains("mute_in_cycle"));
    }

    #[test]
    fn the_bell_stays_as_it_was_when_it_stands_alone() {
        let bell = |text: &str| Config::parse(text).unwrap().calendar.bell;
        // It was Audio Tray's only with the calendar on (its notifications on by default).
        assert!(bell("[calendar]\nenabled = true\n"));
        assert!(!bell("[calendar]\nenabled = true\nnotifications = false\n"));
        assert!(!bell("[calendar]\nenabled = false\nnotifications = true\n"));
        assert!(!bell(""), "off on a fresh install");
        // Chosen since, it stays; and the old key is not written back.
        assert!(bell("[calendar]\nenabled = false\nbell = true\n"));
        let text = toml::to_string_pretty(&Config::parse("[calendar]\nenabled = true\nnotifications = true\n").unwrap()).unwrap();
        assert!(text.contains("bell = true") && !text.contains("notifications ="));
    }

    #[test]
    fn an_upgrade_keeps_the_taskbar_buttons_and_the_tile() {
        let old = "[music]\nenabled = true\ntile = \"YouTube Music\"\n\n[strip]\nnext_to_wifi = true\n";
        let cfg = Config::parse(old).expect("parse");
        assert!(cfg.strip.enabled, "older versions always drew the buttons");
        assert_eq!(cfg.music.tile_style, TileStyle::Full);
        let chosen = "[music]\ntile = \"YouTube Music\"\ntile_style = \"off\"\n\n[strip]\nenabled = false\n";
        let cfg = Config::parse(chosen).expect("parse");
        assert!(!cfg.strip.enabled, "a choice made in Settings stays");
        assert_eq!(cfg.music.tile_style, TileStyle::Off);
    }

    #[test]
    fn the_pill_stays_where_it_was_unless_placed() {
        let cfg = Config::parse("[pill]\nsize = \"small\"\n").expect("parse");
        assert_eq!((cfg.pill.edge, cfg.pill.align, cfg.pill.monitor), (PillEdge::Left, PillAlign::Center, None));
        let mut placed = Config::default();
        placed.pill.edge = PillEdge::Top;
        placed.pill.align = PillAlign::End;
        placed.pill.monitor = Some(r"\\.\DISPLAY2".into());
        let back: Config = toml::from_str(&toml::to_string_pretty(&placed).unwrap()).unwrap();
        assert_eq!((back.pill.edge, back.pill.align), (PillEdge::Top, PillAlign::End));
        assert_eq!(back.pill.monitor.as_deref(), Some(r"\\.\DISPLAY2"));
    }

    /// Each desk's displays get the pill back where it was put on them, whatever device names
    /// Windows handed out this time.
    #[test]
    fn the_pill_goes_back_where_it_was_on_each_set_of_displays() {
        let screens = |list: &[(&str, &str)]| -> Vec<(String, String)> { list.iter().map(|(id, name)| (id.to_string(), name.to_string())).collect() };
        let laptop = screens(&[("LAP", r"\\.\DISPLAY1")]);
        let desk = screens(&[("LAP", r"\\.\DISPLAY1"), ("DELL#UID1", r"\\.\DISPLAY2"), ("DELL#UID2", r"\\.\DISPLAY3")]);
        let mut pill = Pill::default();

        // Placed on the desk's second Dell, top right.
        (pill.edge, pill.align, pill.monitor) = (PillEdge::Top, PillAlign::End, Some(r"\\.\DISPLAY3".into()));
        pill.remember(&desk);
        // The laptop alone, never placed on: the last place, its Dell gone, on the automatic display.
        assert!(pill.recall(&laptop));
        assert_eq!((pill.edge, pill.align, pill.monitor.as_deref()), (PillEdge::Top, PillAlign::End, None));
        // Placed on the left there.
        (pill.edge, pill.align, pill.monitor) = (PillEdge::Left, PillAlign::Start, None);
        pill.remember(&laptop);

        // The desk again, its Dells numbered the other way round this time.
        let desk_again = screens(&[("DELL#UID2", r"\\.\DISPLAY5"), ("LAP", r"\\.\DISPLAY1"), ("DELL#UID1", r"\\.\DISPLAY4")]);
        assert!(pill.recall(&desk_again));
        assert_eq!((pill.edge, pill.align, pill.monitor.as_deref()), (PillEdge::Top, PillAlign::End, Some(r"\\.\DISPLAY5")));
        assert!(!pill.recall(&desk_again), "already there");

        assert!(pill.recall(&laptop));
        assert_eq!((pill.edge, pill.align, pill.monitor.as_deref()), (PillEdge::Left, PillAlign::Start, None));

        let config = Config { pill, ..Default::default() };
        let back: Config = toml::from_str(&toml::to_string_pretty(&config).unwrap()).unwrap();
        assert_eq!(back.pill.places, config.pill.places, "kept across runs");
    }

    #[test]
    fn the_motion_constant_is_the_default() {
        assert_eq!(Motion::default(), Motion::DEFAULT);
    }

    /// Configs from when the strip was opt-in carry a `[taskbar]` section; it must be ignored.
    #[test]
    fn legacy_config_with_a_taskbar_section_still_loads() {
        let legacy = "[icons]\n\"{0.0.0.00000000}.{abc}\" = \"Speakers\"\n\n[taskbar]\nenabled = true\n";
        let cfg: Config = toml::from_str(legacy).expect("deserialize legacy");
        assert_eq!(cfg.icon_for("{0.0.0.00000000}.{abc}"), Some(IconId::Speakers));
    }
}
