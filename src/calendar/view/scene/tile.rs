//! The panels' coloured tiles: a hue each, its words and marks readable on it in either theme, and
//! what several cards draw on them (a switch, a ring round a device). The cards are laid out once to
//! be measured and once to be drawn, by the same function ([`measure`]).

use super::*;

/// The tiles' margin in the card, the gap between them, their corners, and the padding inside.
pub(crate) const EDGE: f32 = 12.0;
pub(crate) const GAP: f32 = 10.0;
pub(crate) const RADIUS: f32 = 16.0;
pub(crate) const INSET: f32 = 14.0;

/// A tile's colour: as the dark theme has it, and what the light one is made from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hue {
    ground: [u8; 3],
    words: [u8; 3],
    mark: [u8; 3],
    /// A bright ground with dark words, the same in both themes.
    bright: bool,
}

const fn deep(ground: [u8; 3], mark: [u8; 3]) -> Hue {
    Hue { ground, words: [255; 3], mark, bright: false }
}

pub(crate) const RUST: Hue = deep([0xA6, 0x3D, 0x1C], [0xFF, 0xB5, 0x9B]);
pub(crate) const BROWN: Hue = deep([0x7A, 0x47, 0x08], [0xFF, 0xC4, 0x6B]);
pub(crate) const INDIGO: Hue = deep([0x2C, 0x31, 0x70], [0xB9, 0xBD, 0xFF]);
pub(crate) const GREEN: Hue = deep([0x2F, 0x6B, 0x28], [0x7D, 0xDB, 0x70]);
pub(crate) const BLUE: Hue = deep([0x1F, 0x5F, 0x9E], [0x7C, 0xC0, 0xFF]);
pub(crate) const VIOLET: Hue = deep([0x4B, 0x45, 0xA8], [0xA9, 0xA4, 0xFF]);
pub(crate) const PINK: Hue = deep([0xA1, 0x2C, 0x57], [0xFF, 0x9D, 0xBA]);
pub(crate) const TEAL: Hue = deep([0x2D, 0x4A, 0x55], [0xC9, 0xE6, 0xEF]);
pub(crate) const PEACH: Hue = Hue { ground: [0xFF, 0xB5, 0x9B], words: [0x3A, 0x14, 0x06], mark: [0x3A, 0x14, 0x06], bright: true };
pub(crate) const CORAL: Hue = Hue { ground: [0xE8, 0x83, 0x6A], words: [0x2C, 0x0F, 0x12], mark: [0x2C, 0x0F, 0x12], bright: true };

/// `a` with `part` (0..1) of `b` in it.
pub(crate) fn mix(a: [u8; 3], b: [u8; 3], part: f32) -> [u8; 3] {
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * part).round() as u8)
}

impl Hue {
    /// The hue in the theme shown: a pale ground and dark words of it on the light one.
    pub(crate) fn themed(self, light: bool) -> Hue {
        if self.bright || !light {
            return self;
        }
        Hue { ground: mix(self.mark, [255; 3], 0.62), words: mix(self.ground, [0; 3], 0.55), mark: self.ground, bright: true }
    }

    pub(crate) fn ground(&self) -> [u8; 3] {
        self.ground
    }

    pub(crate) fn words(&self) -> [u8; 3] {
        self.words
    }

    pub(crate) fn mark(&self) -> [u8; 3] {
        self.mark
    }

    /// The hue switched on: its bright side the ground, its deep one the words.
    pub(super) fn lit(self, light: bool) -> Hue {
        if light { Hue { bright: true, ..self } } else { Hue { ground: self.mark, words: mix(self.ground, [0; 3], 0.6), mark: self.ground, bright: true } }
    }

    /// Any colour as a solid ground, with the words that read on it.
    pub(super) fn of(rgb: [u8; 3]) -> Hue {
        let words = if contrast([255; 3], rgb) >= contrast([0x14, 0x17, 0x1C], rgb) { [255; 3] } else { [0x14, 0x17, 0x1C] };
        Hue { ground: rgb, words, mark: words, bright: true }
    }
}

/// WCAG's contrast between two colours (1 to 21).
pub(crate) fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let lum = |c: [u8; 3]| {
        let [r, g, b] = c.map(|v| {
            let v = v as f32 / 255.0;
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    let (a, b) = (lum(a) + 0.05, lum(b) + 0.05);
    a.max(b) / a.min(b)
}

/// How tall `lay` is for `input`: laid out from the top into a layout thrown away, which gives back
/// where it ends. The card is measured by the very code that draws it.
pub(super) fn measure(input: &Input, lay: impl FnOnce(&mut Layout) -> f32) -> f32 {
    let mut scratch = Layout::new(None, None, None, false);
    scratch.look = (input.look, input.light);
    lay(&mut scratch)
}

impl Layout {
    /// A tile in `hue`, and what `lay` puts on it: the palette's words turned to the hue's. `lay` has
    /// the hue as the theme shows it.
    pub(super) fn tile<T>(&mut self, r: R, hue: Hue, lay: impl FnOnce(&mut Layout, Hue) -> T) -> T {
        let hue = hue.themed(self.look.1);
        self.draw(r, Draw::Rect { fill: Fill::Rgb(hue.ground), radius: RADIUS });
        let before = self.on.replace(On { words: hue.words, key: hue.words, key_words: hue.ground, plain_art: true });
        let out = lay(self, hue);
        self.on = before;
        out
    }

    /// A tile of no colour, a shade off the card.
    pub(super) fn plain_tile(&mut self, r: R) {
        self.draw(r, Draw::Rect { fill: Fill::Raised, radius: RADIUS });
    }

    /// The plain tile's own colours, for a switch on it.
    pub(super) fn neutral(&self) -> Hue {
        if self.look.1 {
            Hue { ground: [255; 3], words: [0x1B, 0x1B, 0x1F], mark: [0x1B, 0x1B, 0x1F], bright: true }
        } else {
            Hue { ground: [0x34, 0x32, 0x38], words: [255; 3], mark: [255; 3], bright: true }
        }
    }

    /// The tile's main button: its words for a ground, the tile's colour for its label.
    pub(super) fn key_pill(&mut self, r: R, label: &str, hit: Hit) {
        let Some(on) = self.on else { return self.pill(r, label, hit, true) };
        let lift = if self.pressed == Some(hit) && self.lit(hit) { 200 } else if self.lit(hit) { 228 } else { 255 };
        self.draw(r, Draw::Rect { fill: Fill::Rgba(on.key, lift), radius: r.h / 2.0 });
        self.text(r, label, Font::CaptionStrong, Ink::Rgba(on.key_words, 255), Align::Center);
        self.hit(r, hit);
    }

    /// A switch, its right edge at `right` and its middle at `cy`; its target a finger's size round it.
    pub(super) fn switch(&mut self, right: f32, cy: f32, hit: Hit, on: bool, hue: Hue) {
        let r = R::new(right - 42.0, cy - 11.0, 42.0, 22.0);
        let target = R::new(r.x - 7.0, cy - 18.0, 56.0, 36.0);
        if self.lit(hit) {
            let fill = self.surface(hit, Fill::Hover);
            self.draw(target, Draw::Rect { fill, radius: 18.0 });
        }
        let knob = |x: f32| R::new(x, cy - 7.0, 14.0, 14.0);
        if on {
            self.draw(r, Draw::Rect { fill: Fill::Rgb(hue.mark), radius: 11.0 });
            self.draw(knob(r.right() - 18.0), Draw::Rect { fill: Fill::Rgb(hue.ground), radius: 7.0 });
        } else {
            self.draw(r, Draw::Outline { ink: Ink::Text, radius: 11.0 });
            self.draw(knob(r.x + 4.0), Draw::Rect { fill: Fill::Rgba(hue.words, 210), radius: 7.0 });
        }
        self.hit(target, hit);
    }

    /// The theme's own words' colour, for washes on the card's ground.
    pub(super) fn plain_words(&self) -> [u8; 3] {
        if self.look.1 { [0; 3] } else { [255; 3] }
    }

    /// A device in a ring filled to its level, `size` across: its icon in the middle.
    pub(super) fn level_ring(&mut self, r: R, glyph: char, icon: Option<crate::icons::IconId>, level: Option<(u8, crate::batteries::Tone)>) {
        let words = self.plain_words();
        let width = (r.w * 0.09).max(4.0);
        self.draw(r, Draw::Ring { rgb: words, alpha: 42, width });
        if let Some((level, tone)) = level {
            let to = (level as f32 / 100.0).clamp(crate::batteries::MIN_SHOWN, 1.0);
            self.draw(r, Draw::Arc { rgb: tone.rgb(self.look.1), alpha: 255, width, from: 0.0, to });
        }
        match icon {
            Some(icon) => {
                let s = r.w * 0.4;
                self.draw(R::new(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s), Draw::Icon { icon, ink: Ink::Text });
            }
            None => self.glyph(r, glyph, Font::IconBig, Ink::Text),
        }
    }
}

/// Rows of chips or buttons that wrap: where each goes, from its width.
pub(super) fn flow(x: f32, y: f32, w: f32, h: f32, gap: f32, widths: &[f32]) -> Vec<R> {
    let (mut cx, mut cy) = (x, y);
    widths
        .iter()
        .map(|&each| {
            let each = each.min(w);
            if cx > x && cx + each > x + w {
                cx = x;
                cy += h + gap;
            }
            let r = R::new(cx, cy, each, h);
            cx += each + gap;
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tile_reads_in_both_themes() {
        for hue in [RUST, BROWN, INDIGO, GREEN, BLUE, VIOLET, PINK, TEAL, PEACH, CORAL] {
            for light in [false, true] {
                for hue in [hue.themed(light), if hue.bright { hue } else { hue.lit(light) }] {
                let read = contrast(hue.words, hue.ground);
                assert!(read >= 4.5, "{hue:?}: words {read}");
                // The secondary words, a step fainter.
                let second = mix(hue.ground, hue.words, 210.0 / 255.0);
                assert!(contrast(second, hue.ground) >= 4.5, "{hue:?}: second words {}", contrast(second, hue.ground));
                assert!(contrast(hue.mark, hue.ground) >= 3.0, "{hue:?}: mark {}", contrast(hue.mark, hue.ground));
                }
            }
        }
        for n in 0..=255u8 {
            let grey = Hue::of([n; 3]);
            assert!(contrast(grey.words, grey.ground) >= 4.2, "{n}");
        }
    }

    #[test]
    fn chips_wrap_inside_their_width() {
        let places = flow(10.0, 0.0, 100.0, 20.0, 5.0, &[60.0, 40.0, 30.0, 400.0]);
        assert_eq!(places.iter().map(|r| (r.x, r.y)).collect::<Vec<_>>(), [(10.0, 0.0), (10.0, 25.0), (55.0, 25.0), (10.0, 50.0)]);
        assert!(places.iter().all(|r| r.right() <= 110.0));
    }
}
