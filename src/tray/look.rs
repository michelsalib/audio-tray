//! The taskbar icons' style (`[strip] style`): what each of Audio Tray's icons wears, worked out here
//! from what they have to say (the volume, the lowest battery, how many wait, the next meeting) and
//! put on by the TAP (`tap_proto::LOOK_MAGIC`). Told again only when that changes; a TAP that does not
//! take it is asked again as for the battery icon ([`super::battery`]).

use std::time::{Duration, Instant};

use tap_proto::key;

use crate::batteries::Tone;
use crate::calendar::skin::{self, Mark};
use crate::calendar::Badge;
use crate::config::{Config, TaskbarStyle};
use crate::hub::Battery;
use crate::taskbar;

type Rgb = [u8; 3];

/// The styles' colours, on a dark taskbar or a light one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hues {
    /// The user's accent: the audio buttons' and the calendar page's.
    pub audio: Rgb,
    pub network: Rgb,
    pub battery: Rgb,
    pub bell: Rgb,
    pub text: Rgb,
    /// Words and glyphs on one of the colours above.
    pub on: Rgb,
}

impl Hues {
    pub(crate) fn of(light: bool, accent: Rgb) -> Self {
        if light {
            Hues { audio: accent, network: [0x1A, 0x66, 0xB8], battery: [0x2C, 0x7D, 0x22], bell: [0xB8, 0x30, 0x5C], text: [0x1B, 0x1B, 0x1F], on: [0xFF; 3] }
        } else {
            Hues { audio: accent, network: [0x7C, 0xC0, 0xFF], battery: [0x7D, 0xDB, 0x70], bell: [0xFF, 0x9D, 0xBA], text: [0xFF; 3], on: [0x14, 0x21, 0x2A] }
        }
    }

    /// On the taskbar as it is now, and whether it is light.
    pub(crate) fn now() -> (Self, bool) {
        let light = super::icon::taskbar_is_light();
        let accent = crate::theme::accent_shade(if light { 4 } else { 1 }).unwrap_or_else(crate::theme::accent_rgb);
        (Hues::of(light, accent), light)
    }

    fn tone(&self, tone: Tone, light: bool) -> Rgb {
        if tone == Tone::Good { self.battery } else { tone.rgb(light) }
    }
}

/// Everything a look is made from.
#[derive(Clone, Debug, PartialEq)]
struct Facts {
    style: TaskbarStyle,
    light: bool,
    hues: Hues,
    dpi: u32,
    network: bool,
    /// The lowest battery of all, this PC's among them: its level, its tone, what it is.
    lowest: Option<(u8, Tone, Mark)>,
    /// The bell is Audio Tray's.
    bell: bool,
    /// The clock is Audio Tray's: today's number, and the minutes to a meeting within the hour.
    clock: Option<(u16, Option<i64>)>,
    /// This month, on the page beside the clock.
    month: String,
}

/// How long the TAP is given to take a revert, which is posted: a look sent before would be wiped by it.
const REVERT_TAKEN: Duration = Duration::from_millis(1500);

/// The look's state, owned by the tray.
#[derive(Default)]
pub(super) struct IconLook {
    sent: Option<Facts>,
    level: Option<usize>,
    tries: usize,
    /// Nothing is sent before: a revert is on its way.
    held: Option<Instant>,
}

impl IconLook {
    /// The TAP was reloaded: all of it is told again.
    pub(super) fn forget(&mut self) {
        *self = Self::default();
    }

    /// The TAP was asked to revert, which drops the look: all of it is told again once that is done.
    pub(super) fn reverted(&mut self) {
        *self = Self { held: Some(Instant::now() + REVERT_TAKEN), ..Self::default() };
    }

    pub(super) fn sync(&mut self, config: &Config, devices: &[Battery]) {
        super::hook::set_strip_split(config.strip.style);
        if !config.injects() {
            self.forget();
            return;
        }
        if let Some(left) = self.held.map(|at| at.saturating_duration_since(Instant::now())).filter(|left| !left.is_zero()) {
            super::set_timer(super::BATTERY_RETRY_TIMER, left.as_millis() as u32 + 1);
            return;
        }
        self.held = None;
        let facts = facts(config, devices);
        if self.sent.as_ref() == Some(&facts) {
            return;
        }
        if taskbar::send_look(&tap_proto::encode_init(pairs(&facts))) {
            if self.sent.as_ref().is_none_or(|s| s.style != facts.style) {
                println!("taskbar: the icons are drawn {:?}", facts.style);
            }
            self.sent = Some(facts);
            self.tries = 0;
        } else {
            super::battery::retry(&mut self.tries);
        }
    }

    /// The output's volume (`None`: muted, or no output), for the style that draws it.
    pub(super) fn show_level(&mut self, config: &Config, level: Option<f32>) {
        if config.strip.style != TaskbarStyle::Live {
            return;
        }
        let value = level.map_or(tap_proto::LEVEL_NONE, |l| (l.clamp(0.0, 1.0) * 100.0).round() as usize);
        if self.level != Some(value) && taskbar::send_level(value) {
            self.level = Some(value);
        }
    }
}

/// Have the badges (the bell's count, the timer's pie) take the style's bell colour, the accent in the
/// classic one. Whether that changed what they look like.
pub(super) fn follow_badges(config: &Config) -> bool {
    let fill = (config.strip.style != TaskbarStyle::Classic).then(|| Hues::now().0.bell);
    crate::calendar::set_badge_fill(fill)
}

fn facts(config: &Config, devices: &[Battery]) -> Facts {
    let (hues, light) = Hues::now();
    let low_at = config.batteries.low_at;
    let pc = crate::batteries::system().filter(|_| config.uses_windows_battery_icon()).map(|pc| (pc.level, Tone::of(pc.level, low_at)));
    let lowest = pc.map(|(level, tone)| {
        let device = devices.iter().min_by_key(|d| d.level).filter(|d| d.level < level);
        match device {
            Some(d) => (d.level, Tone::of(d.level, low_at), d.icon.map_or(Mark::Glyph(d.kind.glyph()), Mark::Icon)),
            None => (level, tone, Mark::Glyph('\u{E7F8}')),
        }
    });
    Facts {
        style: config.strip.style,
        light,
        hues,
        dpi: crate::calendar::taskbar_dpi(),
        network: config.uses_windows_network_icon(),
        lowest,
        bell: crate::calendar::merges_notices(config),
        clock: config.calendar.enabled.then(|| (crate::calendar::time::today_number(), crate::calendar::schedule::next_meeting(config))),
        month: skin::month_label(crate::calendar::time::today()),
    }
}

/// A colour with its opacity, as the TAP reads it.
fn argb([r, g, b]: Rgb, a: u8) -> String {
    format!("{a:02X}{r:02X}{g:02X}{b:02X}")
}

/// The pairs being written, a part's after its prefix.
struct Pairs(Vec<(String, String)>);

impl Pairs {
    fn set(&mut self, part: &str, what: &str, value: impl Into<String>) {
        self.0.push((format!("{part}{what}"), value.into()));
    }

    /// `picture` for `part`: in its glyph's place, or beside the clock's lines.
    fn picture(&mut self, part: &str, picture: Option<Badge>) {
        let Some((path, width, _)) = picture else { return };
        self.set(part, key::LOOK_IMAGE, path);
        self.set(part, key::LOOK_WIDTH, width.to_string());
        self.set(part, key::LOOK_HIDE, "1");
    }

    fn strip(&mut self, kind: &str, colours: &[(&str, String)]) {
        self.set("", key::LOOK_STRIP, kind);
        for (what, colour) in colours {
            self.set("", what, colour.clone());
        }
    }
}

fn pairs(f: &Facts) -> impl Iterator<Item = (&str, String)> {
    use tap_proto::{LOOK_BATTERY as BATTERY, LOOK_BELL as BELL, LOOK_CLOCK as CLOCK, LOOK_NETWORK as NETWORK};
    let mut p = Pairs(Vec::new());
    let h = &f.hues;
    p.set("", key::BADGE_SCALE, (f.dpi as f32 / 96.0).to_string());
    p.set("", key::LOOK_LIGHT, if f.light { "1" } else { "0" });
    match f.style {
        TaskbarStyle::Classic => {}
        TaskbarStyle::Live => {
            let track = if f.light { argb([0; 3], 0x22) } else { argb([0xFF; 3], 0x26) };
            // The accent itself under white figures, deep enough to read them on either half.
            let fill = if f.light { argb(h.audio, 0x66) } else { argb(h.audio, 0x80) };
            p.strip("level", &[(key::LOOK_STRIP_INK, argb(h.audio, 255)), (key::LOOK_STRIP_TEXT, argb(h.text, 255)), (key::LOOK_STRIP_FILL, fill), (key::LOOK_STRIP_TRACK, track)]);
            if f.network {
                p.set(NETWORK, key::LOOK_INK, argb(h.network, 255));
            }
            if let Some((level, tone, device)) = f.lowest {
                p.picture(BATTERY, skin::level_ring(level, h.tone(tone, f.light), device, h.text, tone == Tone::Low));
            }
            if f.bell {
                p.set(BELL, key::LOOK_INK, argb(h.bell, 255));
            }
            if let Some((day, soon)) = f.clock {
                let (paper, ink) = ([0xFF; 3], [0x1B, 0x1B, 0x1F]);
                p.picture(CLOCK, skin::page(day, &f.month, (h.audio, h.on), paper, ink));
                // The countdown under the time.
                if soon.is_some() {
                    p.set(CLOCK, key::LOOK_INK, argb(h.audio, 255));
                }
            }
        }
    }
    p.0.into_iter().map(|(k, v)| (&*Box::leak(k.into_boxed_str()), v))
}
