//! The light and batteries' card laid out in tiles: a display's brightness on a dial (several
//! displays: a tile each, filled to its level), the night's dimming with its hours, then this PC's
//! battery and its devices' in rings, the word said where one is low. The levels are read, not worked
//! (the battery icon's tooltip says the same for a screen reader).

use super::tile::{measure, EDGE, GAP, INSET, RADIUS};
use super::*;
use crate::batteries::Tone;

/// The dial's tile, the circle its arc is part of, how thick, and its knob.
const DIAL_H: f32 = 190.0;
const DIAL: f32 = 244.0;
const DIAL_TOP: f32 = 46.0;
const DIAL_WIDTH: f32 = 16.0;
const KNOB: f32 = 26.0;
/// One of several displays' tile.
const DISPLAY_H: f32 = 48.0;
/// The night's tile: its line alone, and with its hours under it.
const NIGHT_H: f32 = 60.0;
const HOURS_H: f32 = 48.0;
/// This PC's tile, and the tile beside it.
const PC: (f32, f32) = (130.0, 148.0);
/// A device in its ring: the ring, and all of it.
const RING: f32 = 60.0;
const CELL_H: f32 = 104.0;
const BUDS_H: f32 = 84.0;
const LINK_H: f32 = 36.0;

/// How the night's dimming stands.
#[derive(Clone, Debug, PartialEq)]
pub struct Night {
    pub on: bool,
    /// "To 40%, 21:00 to 07:00".
    pub line: String,
    /// The hours it dims from and to.
    pub from: u8,
    pub to: u8,
    /// Noon and midnight, as the locale writes them.
    pub noon: String,
    pub midnight: String,
}

impl Night {
    fn dark(&self, hour: u8) -> bool {
        if self.from <= self.to { (self.from..self.to).contains(&hour) } else { hour >= self.from || hour < self.to }
    }
}

/// A brightness slider: how a place on it is a level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slider {
    /// Along its width.
    Track(R),
    /// Round the upper half of this circle.
    Dial(R),
}

impl Slider {
    /// The level (0..100) at `(x, y)`; `None` near the dial's centre, where a hair is a big turn.
    pub fn level_at(&self, x: f32, y: f32) -> Option<f32> {
        match self {
            Slider::Track(r) => (r.w > 0.0).then(|| ((x - r.x) / r.w * 100.0).clamp(0.0, 100.0)),
            Slider::Dial(r) => {
                let (dx, dy) = (x - (r.x + r.w / 2.0), y - (r.y + r.h / 2.0));
                let turn = dx.atan2(-dy) / std::f32::consts::TAU;
                (dx.hypot(dy) > r.w * 0.2).then(|| ((turn + 0.25) * 200.0).clamp(0.0, 100.0))
            }
        }
    }
}

/// The only display's brightness: a dial, its level large in the middle, Windows' night light over it.
fn dial(ink: &mut Layout, r: R, display: &DisplayLevel) {
    let t = words();
    let hit = Hit::Brightness(0);
    ink.tile(r, tile::BROWN, |ink, hue| {
        let link_w = text_w(t.night_light, Font::Caption) + 20.0;
        let link = R::new(r.right() - 6.0 - link_w, r.y + 7.0, link_w, 28.0);
        ink.plate(link, Hit::NightLight, 14.0);
        ink.text(link, t.night_light, Font::Caption, Ink::Text2, Align::Center);
        let name = if display.name.is_empty() { t.built_in_screen } else { &display.name };
        ink.text(R::new(r.x + INSET, r.y + 11.0, link.x - r.x - INSET - 4.0, 20.0), name, Font::CaptionStrong, Ink::Text, Align::Left);
        let circle = R::new(r.x + (r.w - DIAL) / 2.0, r.y + DIAL_TOP, DIAL, DIAL);
        let (cx, cy) = (circle.x + DIAL / 2.0, circle.y + DIAL / 2.0);
        let level = display.level.min(100) as f32 / 100.0;
        ink.draw(circle, Draw::Arc { rgb: hue.words(), alpha: 46, width: DIAL_WIDTH, from: -0.25, to: 0.25 });
        ink.draw(circle, Draw::Arc { rgb: hue.mark(), alpha: 255, width: DIAL_WIDTH, from: -0.25, to: -0.25 + level / 2.0 });
        let angle = (level / 2.0 - 0.25) * std::f32::consts::TAU;
        let reach = (DIAL - DIAL_WIDTH) / 2.0;
        let size = if ink.pressed == Some(hit) { KNOB - 3.0 } else if ink.lit(hit) { KNOB + 3.0 } else { KNOB };
        ink.draw(R::new(cx + reach * angle.sin() - size / 2.0, cy - reach * angle.cos() - size / 2.0, size, size), Draw::Rect { fill: Fill::Rgb(hue.words()), radius: size / 2.0 });
        ink.glyph(R::new(cx - 16.0, cy - 88.0, 32.0, 28.0), '\u{E706}', Font::IconBig, Ink::Rgba(hue.mark(), 255));
        ink.text(R::new(cx - 90.0, cy - 60.0, 180.0, 60.0), (t.percent)(display.level), Font::Huge, Ink::Text, Align::Center);
        ink.hit(R::new(circle.x - 8.0, circle.y - 8.0, DIAL + 16.0, DIAL / 2.0 + 20.0), hit);
        ink.sliders.push(Slider::Dial(circle));
    });
}

/// Display `i` of several: a tile filled to its level.
fn display_tile(ink: &mut Layout, r: R, i: usize, display: &DisplayLevel) {
    let hit = Hit::Brightness(i);
    ink.tile(r, tile::BROWN, |ink, hue| {
        // Never less than its handle, under the sun.
        let filled = 2.0 * RADIUS + (r.w - 2.0 * RADIUS) * display.level.min(100) as f32 / 100.0;
        let wash = if ink.lit(hit) { 64 } else { 48 };
        ink.draw(R::new(r.x, r.y, filled, r.h), Draw::Rect { fill: Fill::Rgba(hue.words(), wash), radius: RADIUS });
        ink.glyph(R::new(r.x + 4.0, r.y, 28.0, r.h), '\u{E706}', Font::Icon, Ink::Text);
        ink.text(R::new(r.x + 42.0, r.y, r.w - 42.0 - 70.0, r.h), display.name.clone(), Font::Strong, Ink::Text, Align::Left);
        ink.text(R::new(r.right() - INSET - 56.0, r.y, 56.0, r.h), (words().percent)(display.level), Font::Strong, Ink::Text, Align::Right);
        ink.hit(r, hit);
        ink.sliders.push(Slider::Track(R::new(r.x + RADIUS, r.y, r.w - 2.0 * RADIUS, r.h)));
    });
}

/// The night's dimming: its switch and what it does; on, the day's hours from noon to noon.
fn night_tile(ink: &mut Layout, r: R, night: &Night) {
    ink.tile(r, tile::INDIGO, |ink, hue| {
        ink.glyph(R::new(r.x + 8.0, r.y, 32.0, NIGHT_H), '\u{E708}', Font::Icon, Ink::Text);
        let (x, w) = (r.x + 48.0, r.w - 48.0 - 72.0);
        ink.text(R::new(x, r.y + 11.0, w, 20.0), words().night_dim, Font::Strong, Ink::Text, Align::Left);
        ink.text(R::new(x, r.y + 31.0, w, 18.0), night.line.clone(), Font::Caption, Ink::Text2, Align::Left);
        ink.switch(r.right() - INSET, r.y + NIGHT_H / 2.0, Hit::NightDim, night.on, hue);
        if !night.on {
            return;
        }
        let day = tile::BROWN.themed(ink.look.1).mark();
        let (x, w) = (r.x + INSET, r.w - 2.0 * INSET);
        let each = (w - 23.0 * 3.0) / 24.0;
        for n in 0..24u8 {
            let dark = night.dark((n + 12) % 24);
            let h = if dark { 8.0 } else { 16.0 };
            let bar = R::new(x + n as f32 * (each + 3.0), r.y + NIGHT_H - 2.0 + 16.0 - h, each, h);
            ink.draw(bar, Draw::Rect { fill: if dark { Fill::Rgba(hue.mark(), 150) } else { Fill::Rgb(day) }, radius: 3.0 });
        }
        for (label, align) in [(&night.noon, Align::Left), (&night.midnight, Align::Center), (&night.noon, Align::Right)] {
            ink.text(R::new(x, r.y + NIGHT_H + 18.0, w, 18.0), label.clone(), Font::Tiny, Ink::Text2, align);
        }
    });
}

/// This PC's battery: coloured by how it stands, its state under its level.
fn pc_tile(ink: &mut Layout, r: R, pc: &PcBattery) {
    let t = words();
    let low = pc.tone == Tone::Low && !pc.charging;
    let hue = match pc.tone {
        _ if pc.charging => tile::GREEN,
        Tone::Good => tile::GREEN,
        Tone::Fair => tile::BROWN,
        Tone::Low => tile::RUST,
    };
    ink.tile(r, hue, |ink, hue| {
        let body = R::new(r.x + INSET, r.y + INSET, 38.0, 20.0);
        ink.draw(body, Draw::Outline { ink: Ink::Text, radius: 5.0 });
        ink.draw(R::new(body.right() + 2.0, body.y + 6.0, 2.5, 8.0), Draw::Rect { fill: Fill::Rgb(hue.words()), radius: 1.0 });
        let level = (pc.level as f32 / 100.0).clamp(crate::batteries::MIN_SHOWN, 1.0);
        ink.draw(R::new(body.x + 3.0, body.y + 3.0, (body.w - 6.0) * level, body.h - 6.0), Draw::Rect { fill: Fill::Rgb(hue.mark()), radius: 2.5 });
        if pc.charging {
            ink.glyph(R::new(body.right() + 8.0, body.y, 20.0, body.h), '\u{E945}', Font::Icon, Ink::Text);
        }
        let (x, w) = (r.x + INSET, r.w - INSET - 6.0);
        ink.text(R::new(x, r.y + 42.0, w, 42.0), (t.percent)(pc.level), Font::Number, Ink::Text, Align::Left);
        let said: Vec<&str> = [t.this_pc, if low { t.low } else { "" }, &pc.state].into_iter().filter(|s| !s.is_empty()).collect();
        ink.text(R::new(x, r.y + 86.0, w, 54.0), said.join(" · "), Font::Wrap, Ink::Text2, Align::Left);
    });
}

/// A device in its ring, its level and its name under it.
fn device_cell(ink: &mut Layout, r: R, device: &DeviceBattery) {
    let low = device.tone == Tone::Low;
    ink.level_ring(R::new(r.x + (r.w - RING) / 2.0, r.y, RING, RING), device.glyph, device.icon, Some((device.level, device.tone)));
    ink.text(R::new(r.x, r.y + RING + 5.0, r.w, 18.0), words().level(device.level, low), Font::Strong, Ink::Text, Align::Center);
    ink.text(R::new(r.x + 2.0, r.y + RING + 23.0, r.w - 4.0, 18.0), device.name.clone(), Font::Caption, Ink::Text2, Align::Center);
}

/// A device with a tile to itself: its ring, then its name and its level (earbuds': each part's)
/// beside it.
fn wide_tile(ink: &mut Layout, r: R, device: &DeviceBattery) {
    ink.plain_tile(r);
    ink.level_ring(R::new(r.x + INSET, r.y + (r.h - 56.0) / 2.0, 56.0, 56.0), device.glyph, device.icon, Some((device.level, device.tone)));
    let x = r.x + INSET + 56.0 + 12.0;
    let w = r.right() - x - 10.0;
    let tall = r.h > 100.0;
    let y = r.y + if tall { 22.0 } else { 12.0 };
    ink.text(R::new(x, y, w, 20.0), device.name.clone(), Font::Strong, Ink::Text, Align::Left);
    let low = device.tone == Tone::Low;
    // The parts say which bud is low by its number; the word is said once, before them.
    let said = match &device.parts {
        Some(parts) if low => format!("{} · {parts}", words().low),
        Some(parts) => parts.clone(),
        None => words().level(device.level, low),
    };
    ink.text(R::new(x, y + 22.0, w, r.bottom() - y - 28.0), said, Font::Wrap, Ink::Text2, Align::Left);
}

/// `devices` in rings, `across` to a row, in a tile of their own from `(x, y)`; where it ends.
fn rings(ink: &mut Layout, x: f32, y: f32, w: f32, across: usize, devices: &[&DeviceBattery]) -> f32 {
    let rows = devices.len().div_ceil(across);
    let r = R::new(x, y, w, 2.0 * INSET + rows as f32 * CELL_H + (rows.max(1) - 1) as f32 * GAP);
    ink.plain_tile(r);
    for (row, line) in devices.chunks(across).enumerate() {
        let each = (w - 12.0) / line.len() as f32;
        for (n, device) in line.iter().enumerate() {
            device_cell(ink, R::new(x + 6.0 + n as f32 * each, y + INSET + row as f32 * (CELL_H + GAP), each, CELL_H), device);
        }
    }
    r.bottom()
}

/// The card's tiles from `(x, y)`; where they end.
fn body(ink: &mut Layout, input: &Input, x: f32, mut y: f32, w: f32) -> f32 {
    match &input.displays[..] {
        [] => {}
        [one] => {
            dial(ink, R::new(x, y, w, DIAL_H), one);
            y += DIAL_H + GAP;
        }
        several => {
            for (i, display) in several.iter().enumerate() {
                display_tile(ink, R::new(x, y, w, DISPLAY_H), i, display);
                y += DISPLAY_H + GAP;
            }
            // No room for the link on their tiles: a line of its own.
            let r = R::new(x, y, w, LINK_H);
            let fill = ink.surface(Hit::NightLight, Fill::Raised);
            ink.draw(r, Draw::Rect { fill, radius: RADIUS });
            ink.text(r, words().night_light, Font::CaptionStrong, Ink::Text, Align::Center);
            ink.hit(r, Hit::NightLight);
            y += LINK_H + GAP;
        }
    }
    if let Some(night) = input.night.as_ref().filter(|_| !input.displays.is_empty()) {
        let h = NIGHT_H + if night.on { HOURS_H - 6.0 } else { 0.0 };
        night_tile(ink, R::new(x, y, w, h), night);
        y += h + GAP;
    }
    let (mut buds, plain): (Vec<&DeviceBattery>, Vec<&DeviceBattery>) = input.devices.iter().partition(|d| d.parts.is_some());
    let mut rest = &plain[..];
    if let Some(pc) = &input.pc {
        pc_tile(ink, R::new(x, y, PC.0, PC.1), pc);
        let beside = R::new(x + PC.0 + GAP, y, w - PC.0 - GAP, PC.1);
        if !plain.is_empty() {
            ink.plain_tile(beside);
            let first = &plain[..plain.len().min(2)];
            rest = &plain[first.len()..];
            let each = (beside.w - 8.0) / first.len() as f32;
            for (n, device) in first.iter().enumerate() {
                device_cell(ink, R::new(beside.x + 4.0 + n as f32 * each, y + (PC.1 - CELL_H) / 2.0, each, CELL_H), device);
            }
        } else if !buds.is_empty() {
            wide_tile(ink, beside, buds.remove(0));
        } else {
            ink.plain_tile(beside);
            ink.text(R::new(beside.x + INSET, y + 48.0, beside.w - 2.0 * INSET, 60.0), words().no_devices, Font::Wrap, Ink::Text2, Align::Center);
        }
        y += PC.1 + GAP;
    } else if input.devices.is_empty() {
        let r = R::new(x, y, w, 56.0);
        ink.plain_tile(r);
        ink.text(R::new(r.x + INSET, r.y, r.w - 2.0 * INSET, r.h), words().no_devices, Font::Caption, Ink::Text2, Align::Left);
        y += r.h + GAP;
    }
    // One left over, or the only one, is a line; more share a tile.
    if let [one] = rest {
        buds.push(one);
        rest = &[];
    }
    for device in buds {
        wide_tile(ink, R::new(x, y, w, BUDS_H), device);
        y += BUDS_H + GAP;
    }
    if !rest.is_empty() {
        y = rings(ink, x, y, w, 3, rest) + GAP;
    }
    y
}

/// The card's height with all the room it asks for.
fn batteries_natural(input: &Input) -> f32 {
    measure(input, |ink| body(ink, input, EDGE, EDGE, W - 2.0 * EDGE)) + FOOTER_H
}

/// The card's height; at most the screen's.
pub(super) fn batteries_height(input: &Input) -> f32 {
    batteries_natural(input).min(input.room)
}

/// The card, over its footer (Windows' power settings on a PC with a battery, its devices' on one
/// without); gives back where it scrolls, and how far at most.
pub(super) fn batteries(ink: &mut Layout, card: R, input: &Input) -> (R, f32) {
    let t = words();
    let area = R::new(card.x, card.y, card.w, card.h - FOOTER_H);
    let content = batteries_natural(input) - FOOTER_H;
    // On a small screen, or with many devices, the tiles scroll.
    let max = (content - area.h - 0.5).max(0.0);
    let scroll = input.center_scroll.clamp(0.0, max);
    ink.draw(area, Draw::Clip);
    body(ink, input, card.x + EDGE, area.y + EDGE - scroll, card.w - 2.0 * EDGE);
    ink.draw(area, Draw::Unclip);
    scrollbar(ink, area, content, scroll);
    match input.pc {
        Some(_) => footer(ink, card, '\u{E83F}', t.power_settings, input.update),
        None => footer(ink, card, '\u{E702}', t.bluetooth_settings, input.update),
    }
    (area, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dial_reads_a_turn_from_its_left_over_the_top() {
        let dial = Slider::Dial(R::new(0.0, 0.0, 200.0, 200.0));
        let at = |x, y| dial.level_at(x, y).map(f32::round);
        assert_eq!((at(0.0, 100.0), at(100.0, 0.0), at(200.0, 100.0)), (Some(0.0), Some(50.0), Some(100.0)));
        assert_eq!((at(10.0, 150.0), at(190.0, 150.0)), (Some(0.0), Some(100.0)), "under its ends");
        assert_eq!(at(101.0, 99.0), None, "the middle is no level");
        let track = Slider::Track(R::new(10.0, 0.0, 100.0, 20.0));
        assert_eq!((track.level_at(0.0, 5.0), track.level_at(60.0, 5.0), track.level_at(400.0, 5.0)), (Some(0.0), Some(50.0), Some(100.0)));
    }

    #[test]
    fn the_night_runs_over_midnight() {
        let night = Night { on: true, line: String::new(), from: 21, to: 7, noon: String::new(), midnight: String::new() };
        assert_eq!((0..24).filter(|&h| night.dark(h)).count(), 10);
        assert!(night.dark(21) && night.dark(6) && !night.dark(7) && !night.dark(20));
    }
}
