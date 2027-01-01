//! What audio-tray and its TAP (inside `explorer.exe`) must agree on. The exe and DLL can be
//! different builds (RELEASING.md), so values are never renumbered, only added.
//!
//! Message ids share the app's receiver window with app-internal ones: `WM_APP + 1..=19`,
//! `+ 30..=39` and `+ 41..=49` are the app's own (audio, tray, calendar); `+ 20..=29`, `+ 40` and
//! `+ 50..` are this crate's.

/// `WM_APP`, spelled out so this crate needs no Windows bindings.
const WM_APP: u32 = 0x8000;

/// The TAP's class id, matched by its `DllGetClassObject`.
pub const CLSID_TAP: u128 = 0xb3e9_2816_117d_476f_936e_06ed_52b2_e55d;
/// The XAML Diagnostics endpoint — shared with TranslucentTB/Windhawk, hence single-consumer.
pub const ENDPOINT_NAME: &str = "VisualDiagConnection1";
/// The TAP's file name, next to `audio-tray.exe`.
pub const TAP_DLL: &str = "audio_tray_tap.dll";

/// Class of the TAP's control window (in Explorer), found by the app with `EnumWindows`.
pub const CONTROL_CLASS: &str = "AudioTrayTapControl";
/// Class of the app's receiver window, found by the TAP with `EnumWindows`.
pub const RECEIVER_CLASS: &str = "AudioTrayTaskbarIpc";

// ---- Message ids, by value ----

/// TAP → app: a gesture on the strip; `wParam` is an action code below.
pub const WM_TASKBAR_ACTION: u32 = WM_APP + 20;
/// App → TAP: put the taskbar back. `wParam`: the requesting owner's pid, 0 = unconditional.
pub const WM_TAP_REVERT: u32 = WM_APP + 21;
/// App-internal: Explorer restarted (re-posted `TaskbarCreated`).
pub const WM_TASKBAR_RESTARTED: u32 = WM_APP + 22;
/// App → TAP: redraw the strip. `wParam` output, `lParam` input, each a packed glyph (below).
pub const WM_TAP_RESTYLE: u32 = WM_APP + 23;
/// TAP or wheel hook → app: a scroll over a button; `wParam` flow code, `lParam` signed delta.
pub const WM_TASKBAR_SCROLL: u32 = WM_APP + 24;
/// App-internal: the music feed's progress-bar value for the tray thread.
pub const WM_MUSIC_PROGRESS: u32 = WM_APP + 25;
/// TAP-internal: wire the hover preview's transport buttons now.
pub const WM_TAP_WIRE_TRANSPORT: u32 = WM_APP + 26;
/// TAP-internal: re-pin the music tile's indicators now.
pub const WM_TAP_REPIN: u32 = WM_APP + 27;
/// App → TAP: the window the app last put a taskbar progress bar on (`wParam`, 0 = none), so a
/// revert after the app dies clears exactly that window.
pub const WM_TAP_PROGRESS_WINDOW: u32 = WM_APP + 28;
/// App → TAP: the now-playing state file was rewritten; re-read it.
pub const WM_TAP_MUSIC_CHANGED: u32 = WM_APP + 29;
/// TAP → app: which parts of the taskbar integration are not working (`wParam`, `STATUS_*` bits;
/// 0 = all well). Posted when it changes, after a start-up grace period.
pub const WM_TASKBAR_STATUS: u32 = WM_APP + 40;
/// TAP → app: where the pointer is on the clock's button, while the calendar replaces the shell's
/// (`wParam`, one of `HOVER_*`). The app's mouse hook then takes the button's left clicks.
pub const WM_TASKBAR_CLOCK_HOVER: u32 = WM_APP + 50;
/// App → TAP: which of audio-tray's panels is open (`wParam`, one of `OPEN_*`). The TAP keeps the
/// clock or the bell lit while its card is open, as the shell's buttons are while their flyouts
/// are, and takes the tooltips of the strip, the clock and the bell off while any panel is open, so
/// none shows over it.
pub const WM_TAP_PANEL: u32 = WM_APP + 51;
/// TAP → app, `wParam` [`PART_FORGET`]: the clock and the bell moved (the bell widened for its
/// badge), so the rects the app measured for them (UI Automation, [`PART_CLOCK`], [`PART_BELL`],
/// packed with [`pack_rect`]) are out of date. The hook falls back on those rects when no hover was
/// told since the pointer last left (Windows' right-click menu takes the pointer and gives no enter
/// back).
pub const WM_TASKBAR_CLOCK_RECT: u32 = WM_APP + 52;
/// App → TAP: a notification went to the bell's list (its banner flew into it): the bell gives a
/// little ring, its glyph swinging for a moment.
pub const WM_TAP_BELL_RING: u32 = WM_APP + 53;
/// TAP → app: the pointer entered ([`BATTERY_HOVER_OVER`]) or left ([`BATTERY_HOVER_LEFT`])
/// Windows' battery icon, while audio-tray's batteries replace its click (init data `battery=1`).
/// The app's mouse hook then takes its left clicks ([`ACTION_OPEN_BATTERIES`]); the rest of the
/// Quick Settings button stays the shell's.
pub const WM_TASKBAR_BATTERY_HOVER: u32 = WM_APP + 54;
/// TAP → app: the pointer entered (`wParam` 1) or left (0) Windows' network icon, while audio-tray's
/// network panel replaces its click (init data `network=1`; [`ACTION_OPEN_NETWORK`]). The volume icon
/// beside it stays the shell's.
pub const WM_TASKBAR_NETWORK_HOVER: u32 = WM_APP + 55;
/// App → TAP: the output's volume (`wParam` 0..=100; anything else: none to show, or muted), for a
/// look that draws it in the output button ([`LOOK_MAGIC`]).
pub const WM_TAP_LEVEL: u32 = WM_APP + 56;
/// [`WM_TAP_LEVEL`]'s value for a muted output, or none.
pub const LEVEL_NONE: usize = 101;

// ---- Message values ----

/// [`WM_TASKBAR_CLOCK_HOVER`]'s values. The button holds the clock and, when Windows shows it, the
/// bell: the button's own enter and leave say 1 and 0, the bell's 2 and 3, each independently.
pub const HOVER_LEFT: usize = 0;
pub const HOVER_OVER: usize = 1;
pub const HOVER_BELL: usize = 2;
pub const HOVER_BELL_LEFT: usize = 3;

/// [`WM_TASKBAR_BATTERY_HOVER`]'s values.
pub const BATTERY_HOVER_LEFT: usize = 0;
pub const BATTERY_HOVER_OVER: usize = 1;

/// [`WM_TASKBAR_CLOCK_RECT`]'s parts.
pub const PART_CLOCK: usize = 0;
pub const PART_BELL: usize = 1;
pub const PART_FORGET: usize = 2;
/// Windows' battery icon (app-internal: the app measures it, as it does the clock and the bell).
pub const PART_BATTERY: usize = 3;
/// Windows' network icon (app-internal, as the battery's).
pub const PART_NETWORK: usize = 4;

/// Four signed 16-bit coordinates in one 64-bit `lParam`, and back.
pub fn pack_rect(left: i32, top: i32, right: i32, bottom: i32) -> isize {
    let p = |v: i32| v as i16 as u16 as u64;
    (p(left) | p(top) << 16 | p(right) << 32 | p(bottom) << 48) as isize
}

pub fn unpack_rect(packed: isize) -> (i32, i32, i32, i32) {
    let v = packed as u64;
    let q = |shift: u32| (v >> shift) as u16 as i16 as i32;
    (q(0), q(16), q(32), q(48))
}

/// [`WM_TAP_PANEL`]'s values: which of audio-tray's panels is open.
pub const OPEN_NONE: usize = 0;
pub const OPEN_CALENDAR: usize = 1;
pub const OPEN_NOTIFICATIONS: usize = 2;
/// The audio panel (the strip's or the tray icon's).
pub const OPEN_AUDIO: usize = 3;
/// The battery panel: the battery icon stays lit while it is open.
pub const OPEN_BATTERIES: usize = 4;
/// The network panel: the network icon stays lit while it is open.
pub const OPEN_NETWORK: usize = 5;

/// Our buttons are not on the taskbar (the notification icon was not found or not decorated).
pub const STATUS_NO_STRIP: usize = 1 << 0;
/// Moving the icons next to wifi failed and was given up.
pub const STATUS_REORDER_FAILED: usize = 1 << 1;
/// Taskbar elements the TAP relies on are missing on this Windows build.
pub const STATUS_SHAPE_CHANGED: usize = 1 << 2;

/// Restyle packing: the codepoint in the low 24 bits, then these flags.
pub const RESTYLE_GLYPH_MASK: usize = 0x00FF_FFFF;
pub const RESTYLE_MUTED: usize = 1 << 24;
pub const RESTYLE_RECORDING: usize = 1 << 25;

/// Action codes in [`WM_TASKBAR_ACTION`]'s `wParam`; music starts at 10, away from audio.
pub const ACTION_CYCLE_OUTPUT: usize = 1;
pub const ACTION_CYCLE_INPUT: usize = 2;
pub const ACTION_OPEN_PANEL: usize = 3;
/// A click on the taskbar clock, when the calendar replaces the shell's (init data `clock=1`).
pub const ACTION_OPEN_CALENDAR: usize = 4;
/// A click on the bell beside the clock: audio-tray's notifications.
pub const ACTION_OPEN_NOTIFICATIONS: usize = 5;
/// A click on Windows' battery icon: audio-tray's batteries.
pub const ACTION_OPEN_BATTERIES: usize = 6;
/// A click on Windows' network icon: audio-tray's network panel.
pub const ACTION_OPEN_NETWORK: usize = 7;
pub const ACTION_MUSIC_PREVIOUS: usize = 10;
pub const ACTION_MUSIC_PLAY_PAUSE: usize = 11;
pub const ACTION_MUSIC_NEXT: usize = 12;

/// Flow codes in [`WM_TASKBAR_SCROLL`]'s `wParam`.
pub const FLOW_OUTPUT: usize = 0;
pub const FLOW_INPUT: usize = 1;

// ---- `WM_COPYDATA` tags ----

/// Handover `WM_COPYDATA` tag ("ATH1") and its results; 0 means a TAP without the handler.
pub const HANDOVER_MAGIC: usize = 0x4154_4831;
pub const HANDOVER_ACCEPTED: isize = 1;
pub const HANDOVER_DECLINED: isize = 2;
/// App → TAP `WM_COPYDATA` tag ("ATC1"): how the clock reads, as init-data pairs: `time` and
/// `date` (`GetTimeFormatEx`/`GetDateFormatEx` patterns, empty for the locale's, `date=-` to hide
/// it), `oneline`, `badge` (how many wait) and `badge_image`, `badge_width`, `badge_scale` (the
/// app-drawn badge PNG, its width in DIPs, its pixels per DIP; on the bell's corner when Windows
/// shows the bell, else beside the clock), `quiet` (Windows keeps notifications quiet: the bell is
/// drawn crossed), `waiting` (`1`/`0`: Audio Tray's list has some or none, the bell filled or
/// plain; empty: the shell's fill).
/// `release=1` alone hands the clock back to the shell (the TAP undoes its changes and stops).
pub const CLOCK_MAGIC: usize = 0x4154_4331;
/// App → TAP `WM_COPYDATA` tag ("ATB1"): what Windows' battery icon says, as init-data pairs: `tip`
/// (its tooltip, lines split by `\n`; empty: the shell's own) and `badge_image`, `badge_scale` (an
/// app-drawn dot at its upper right, as the clock's badge; empty: none). A `badge_width` is
/// tolerated and unused: the dot is shown at its pixel size.
pub const BATTERY_MAGIC: usize = 0x4154_4231;
/// App → TAP `WM_COPYDATA` tag ("ATL1"): how the taskbar's icons look, as init-data pairs. For each
/// part of the shell's ([`LOOK_NETWORK`], [`LOOK_BATTERY`], [`LOOK_BELL`], [`LOOK_CLOCK`]), its prefix
/// then one of `key::LOOK_*`: `ink`, `image`, `width`, `for`, `hide`, `plate`, `lit` (colours are
/// `AARRGGBB`, pictures files drawn at `badge_scale` pixels per DIP); and the audio buttons'
/// `key::LOOK_STRIP*`. A key left out is the shell's own look, or the audio buttons' pill.
pub const LOOK_MAGIC: usize = 0x4154_4C31;
/// The parts a look dresses, as the prefixes of their keys.
pub const LOOK_NETWORK: &str = "net";
pub const LOOK_BATTERY: &str = "bat";
pub const LOOK_BELL: &str = "bell";
pub const LOOK_CLOCK: &str = "clock";
/// The height of the clock's picture (the calendar's page), in DIPs.
pub const PAGE_H: f64 = 26.0;

// ---- Init data ----

/// The keys of the init data (`SetSite`'s and a handover's) and of the [`CLOCK_MAGIC`] and
/// [`BATTERY_MAGIC`] payloads, all [`encode_init`]-encoded.
pub mod key {
    // The init data.
    /// `1`: the TAP logs verbosely.
    pub const DEBUG: &str = "debug";
    /// The tooltip (substring) of the tray icon to decorate; empty: the first.
    pub const TOOLTIP: &str = "tooltip";
    /// The app name of the taskbar button that hosts the music tile; absent: no tile.
    pub const TILE: &str = "tile";
    /// The music tile's content width.
    pub const STRIP: &str = "strip";
    /// The app's receiver window.
    pub const HWND: &str = "hwnd";
    /// The owner's process id: the TAP reverts when it exits.
    pub const PID: &str = "pid";
    /// `0`: the strip's section is not moved next to wifi.
    pub const REORDER: &str = "reorder";
    /// `0`: no audio buttons, only the music tile.
    pub const BUTTONS: &str = "buttons";
    /// The clock: [`super::CLOCK_CALENDAR`] or [`super::CLOCK_BELL_ONLY`]; absent: the shell's.
    pub const CLOCK: &str = "clock";
    /// `1`: Windows' battery icon opens audio-tray's batteries.
    pub const BATTERY: &str = "battery";
    /// `1`: Windows' network icon opens audio-tray's network panel.
    pub const NETWORK: &str = "network";
    /// The app/TAP [`super::PROTOCOL`], for a handover.
    pub const PROTO: &str = "proto";
    /// The app's version, for a handover from an app that predates the protocol.
    pub const VER: &str = "ver";
    /// The TAP DLL's path the app would inject, for a handover.
    pub const TAP: &str = "tap";
    /// The strip: output and input glyphs (hex codepoints), mute and recording flags, accent
    /// (`RRGGBB`) and its alpha (hex).
    pub const OUT: &str = "out";
    pub const IN: &str = "in";
    pub const OUT_MUTED: &str = "outmuted";
    pub const IN_MUTED: &str = "inmuted";
    pub const IN_RECORDING: &str = "inrec";
    pub const ACCENT: &str = "accent";
    pub const ALPHA: &str = "alpha";
    /// `1`: the shell's own volume, microphone and keyboard-layout indicators are hidden.
    pub const HIDE_VOLUME: &str = "hidevolume";
    pub const HIDE_MIC: &str = "hidemic";
    pub const HIDE_LANGUAGE: &str = "hidelanguage";

    // The clock ([`super::CLOCK_MAGIC`]).
    pub const RELEASE: &str = "release";
    pub const TIME: &str = "time";
    pub const DATE: &str = "date";
    pub const ONE_LINE: &str = "oneline";
    pub const BADGE: &str = "badge";
    pub const QUIET: &str = "quiet";
    pub const WAITING: &str = "waiting";

    // The clock's and the battery's badge pictures.
    pub const BADGE_IMAGE: &str = "badge_image";
    pub const BADGE_WIDTH: &str = "badge_width";
    pub const BADGE_SCALE: &str = "badge_scale";

    // The battery ([`super::BATTERY_MAGIC`]).
    pub const TIP: &str = "tip";

    // The look ([`super::LOOK_MAGIC`]): a part's, after its prefix.
    pub const LOOK_INK: &str = "_ink";
    pub const LOOK_IMAGE: &str = "_image";
    pub const LOOK_WIDTH: &str = "_width";
    pub const LOOK_HIDE: &str = "_hide";
    /// `1`: the taskbar is light.
    pub const LOOK_LIGHT: &str = "light";
    /// The audio buttons: `level` (the output a capsule filled to the volume); absent: the pill.
    pub const LOOK_STRIP: &str = "strip";
    pub const LOOK_STRIP_INK: &str = "strip_ink";
    pub const LOOK_STRIP_TEXT: &str = "strip_text";
    pub const LOOK_STRIP_FILL: &str = "strip_fill";
    pub const LOOK_STRIP_TRACK: &str = "strip_track";
}

/// [`key::CLOCK`]'s values: the clock opens audio-tray's calendar (and the bell, when shown, its
/// notifications), or only the bell is audio-tray's and the clock's taps stay the shell's.
pub const CLOCK_CALENDAR: &str = "1";
pub const CLOCK_BELL_ONLY: &str = "2";

/// Plane-15 PUA markers (Segoe Fluent owns the BMP PUA) for earbuds the TAP draws as vectors.
pub const GLYPH_WIRELESS_EARBUDS: char = '\u{F0001}';
pub const GLYPH_ROUND_EARBUDS: char = '\u{F0002}';

/// The now-playing state file in `%TEMP%`, written by the app and re-read by the TAP.
pub const MUSIC_STATE_FILE: &str = "audio-tray-music.txt";

/// Version of the app ↔ TAP contract (init-data keys, messages, state file). A loaded TAP adopts a
/// new app on a handover when this matches and the DLL file is the same, instead of requiring the
/// identical app version. Bump it on any change an older TAP or app would misread.
pub const PROTOCOL: u32 = 7;

/// Encodes init data: `key=value` pairs joined by `;`. Values escape `%`, `;` and `=` as `%25`,
/// `%3B` and `%3D`, so a tile name or install path containing them survives; anything else is
/// written as is (so ordinary payloads read the same to an older parser).
pub fn encode_init<'a>(pairs: impl IntoIterator<Item = (&'a str, String)>) -> String {
    pairs
        .into_iter()
        .map(|(key, value)| format!("{key}={}", escape_value(&value)))
        .collect::<Vec<_>>()
        .join(";")
}

fn escape_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => out.push_str("%25"),
            ';' => out.push_str("%3B"),
            '=' => out.push_str("%3D"),
            c => out.push(c),
        }
    }
    out
}

fn unescape_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let code = rest.get(at + 1..at + 3);
        match code {
            Some("25") => out.push('%'),
            Some("3B") | Some("3b") => out.push(';'),
            Some("3D") | Some("3d") => out.push('='),
            // Not one of ours: keep it verbatim.
            _ => {
                out.push('%');
                rest = &rest[at + 1..];
                continue;
            }
        }
        rest = &rest[at + 3..];
    }
    out.push_str(rest);
    out
}

/// Every `(key, value)` in init data, keys and values trimmed and values unescaped.
pub fn init_pairs(data: &str) -> impl Iterator<Item = (&str, String)> {
    data.split(';')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.trim(), unescape_value(value.trim())))
}

/// One value out of init data; `None` when absent or empty.
pub fn init_value(data: &str, wanted: &str) -> Option<String> {
    init_pairs(data)
        .find(|(key, _)| *key == wanted)
        .map(|(_, value)| value)
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_data_round_trips_awkward_values() {
        let tile = "Rock; Roll = 100%".to_string();
        let path = r"C:\Users\a=b;c\audio_tray_tap.dll".to_string();
        let data = encode_init([("tile", tile.clone()), ("tap", path.clone()), ("pid", "7".into())]);
        assert_eq!(init_value(&data, "tile"), Some(tile));
        assert_eq!(init_value(&data, "tap"), Some(path));
        assert_eq!(init_value(&data, "pid").as_deref(), Some("7"));
        assert_eq!(init_value(&data, "missing"), None);
    }

    /// An ordinary payload is byte-identical to the old unescaped format, so an older TAP reads it.
    #[test]
    fn plain_values_are_not_escaped() {
        let data = encode_init([("tooltip", "Audio Tray".into()), ("out", "E767".into())]);
        assert_eq!(data, "tooltip=Audio Tray;out=E767");
    }

    #[test]
    fn empty_values_read_as_absent_and_stray_percents_survive() {
        assert_eq!(init_value("tile=;pid=1", "tile"), None);
        assert_eq!(init_value("tile=50%off", "tile").as_deref(), Some("50%off"));
    }

    #[test]
    fn message_ids_are_distinct() {
        let ids = [
            WM_TASKBAR_ACTION, WM_TAP_REVERT, WM_TASKBAR_RESTARTED, WM_TAP_RESTYLE, WM_TASKBAR_SCROLL,
            WM_MUSIC_PROGRESS, WM_TAP_WIRE_TRANSPORT, WM_TAP_REPIN, WM_TAP_PROGRESS_WINDOW,
            WM_TAP_MUSIC_CHANGED, WM_TASKBAR_STATUS, WM_TASKBAR_CLOCK_HOVER, WM_TAP_PANEL,
            WM_TASKBAR_CLOCK_RECT, WM_TAP_BELL_RING, WM_TASKBAR_BATTERY_HOVER,
            WM_TASKBAR_NETWORK_HOVER, WM_TAP_LEVEL,
        ];
        for (i, a) in ids.iter().enumerate() {
            assert!(ids[i + 1..].iter().all(|b| a != b));
        }
    }

    #[test]
    fn rects_survive_packing_on_any_monitor() {
        for r in [(0, 0, 10, 20), (1713, 1128, 1854, 1200), (-1920, -40, -1800, 32), (-32768, 32767, -1, 1)] {
            assert_eq!(unpack_rect(pack_rect(r.0, r.1, r.2, r.3)), r);
        }
    }

    #[test]
    fn a_glyph_survives_the_restyle_flags() {
        assert_eq!(GLYPH_ROUND_EARBUDS as usize & !RESTYLE_GLYPH_MASK, 0);
    }
}
