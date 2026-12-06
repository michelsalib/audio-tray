//! A banner's card (one notification arriving, over the bell) and a glance's pill, laid out, with
//! the pictures Audio Tray draws in a photo's place.

use super::*;

/// A banner's app line: its logo, its name and when it came.
pub(super) const BANNER_HEAD_H: f32 = 30.0;

/// What a banner draws in its photo's place: Audio Tray's own notices illustrated, a
/// conversation's faces.
#[derive(Clone, Debug, PartialEq)]
pub enum Art {
    None,
    /// A battery filled to `level` (0..1): amber, red once low.
    Battery { level: f32, low: bool },
    /// A speaker playing: its four bars' heights (0..1).
    Speaker { bars: [f32; 4] },
    /// A glyph on a disc of its colour (a meeting's calendar, focus done, the digest's moon).
    Glyph { glyph: char, rgb: [u8; 3] },
    /// A conversation's senders, overlapping (photos, or their initials on a colour).
    Faces(Vec<Face>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    Photo(String, Arc<Vec<u8>>),
    Initials(String, [u8; 3]),
}

/// A banner: one notification arriving, on a card of its own over the bell, drawn as the
/// notification centre draws it under its app's line, in its app's colour.
pub struct Banner {
    pub app: String,
    pub logo: Option<(String, Arc<Vec<u8>>)>,
    pub when: String,
    /// Its notification (`index` 0: a banner holds one).
    pub toast: Toast,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    /// The app's colour, from its logo: washed in from the left, on its countdown and its art.
    pub tint: Option<[u8; 3]>,
    /// Its time left (1 to 0), a line along its foot; `None`: it stays (a call, a reminder).
    pub left: Option<f32>,
    /// The pointer holds it: the line stops, brighter.
    pub paused: bool,
    /// A conversation's banner: how many more came since its first, and how big that count is
    /// drawn (1, more for a moment as it grows).
    pub more: usize,
    pub more_pop: f32,
    /// A call: where its rings are in their pulse (0..1).
    pub pulse: Option<f32>,
    /// Confetti over the card (focus done): each piece's place, colour and opacity.
    pub confetti: Vec<(f32, f32, [u8; 3], u8)>,
    /// Its open reply box's caret is drawn (it blinks).
    pub caret: bool,
    /// Its look, and whether the theme is light (a deep tint is mixed into the theme's ground).
    pub look: BannerLook,
    pub light: bool,
}

/// A solid card's corners (a banner's, and a glance's look carried to it).
pub const SOLID_RADIUS: f32 = 20.0;
/// A notification's corners in the list, solid.
pub(super) const LISTED_RADIUS: f32 = 12.0;

use crate::theme::{deep_tint as deep, words_on};

/// A card's solid ground in `look` for colour `tint`, and what reads on it; `None`: Windows' look
/// (over acrylic, in the palette's colours).
pub(super) fn ground(look: BannerLook, tint: [u8; 3], light_theme: bool) -> Option<([u8; 3], On)> {
    match look {
        BannerLook::Windows => None,
        // The glance's: all of it the colour; its first button in its words, its words' colour
        // the button's.
        BannerLook::Solid => {
            let words = words_on(tint);
            Some((tint, On { words, key: words, key_words: tint, plain_art: true }))
        }
        BannerLook::Deep => {
            let ground = deep(tint, light_theme);
            Some((ground, On { words: words_on(ground), key: tint, key_words: words_on(tint), plain_art: false }))
        }
    }
}

/// Audio Tray's own colours: its notices' (a battery amber or red, a meeting blue, focus green), a
/// call's buttons (green to answer, red to decline), and the digest's purple.
pub const AMBER: [u8; 3] = [0xF2, 0xA3, 0x3A];
pub const RED: [u8; 3] = [0xE5, 0x48, 0x4D];
pub const BLUE: [u8; 3] = [0x2F, 0x86, 0xE0];
pub const GREEN: [u8; 3] = [0x3F, 0xBF, 0x7F];
pub const PURPLE: [u8; 3] = [0xB5, 0x5C, 0xC4];

/// A banner's time line: in from each side, up from the card's foot (to its top), and its height,
/// in DIPs.
pub const LINE_INSET: f32 = 20.0;
pub const LINE_UP: f32 = 5.0;
pub const LINE_H: f32 = 2.0;

/// A banner's card.
pub fn banner(b: &Banner) -> Scene {
    let h = 6.0 + BANNER_HEAD_H + b.toast.height() + 8.0;
    let main = R::new(0.0, 0.0, W, h);
    let mut ink = Layout::new(b.hover, b.pressed, None, b.caret);
    let tint = b.tint.unwrap_or(PURPLE);
    let solid = ground(b.look, tint, b.light);
    match solid {
        // The glance's look: one solid block, no frame (its window has none), its words and
        // buttons made to read on it.
        Some((rgb, on)) => {
            ink.draw(main, Draw::Rect { fill: Fill::Rgb(rgb), radius: SOLID_RADIUS });
            ink.on = Some(on);
        }
        None => {
            ink.draw(main, Draw::Card);
            if let Some(rgb) = b.tint {
                ink.draw(main, Draw::Wash { rgb, alpha: 84, reach: 0.6, radius: 0.0 });
            }
        }
    }
    // Its rings and time line: in its colour, or in its words on a ground of that colour.
    let mark = match solid {
        Some((_, on)) if on.plain_art => on.words,
        _ => tint,
    };
    let line = R::new(8.0, 6.0, W - 16.0, BANNER_HEAD_H);
    let mut tx = line.x + 8.0;
    if let Some((key, bytes)) = &b.logo {
        ink.draw(R::new(tx, line.y + (line.h - 16.0) / 2.0, 16.0, 16.0), Draw::Logo { key: key.clone(), bytes: bytes.clone() });
        tx += 24.0;
    }
    ink.text(R::new(tx, line.y, line.right() - tx - 140.0, line.h), b.app.clone(), Font::CaptionStrong, Ink::Text2, Align::Left);
    let when_w = text_w(&b.when, Font::Caption).max(30.0);
    ink.text(R::new(line.right() - 8.0 - when_w, line.y, when_w, line.h), b.when.clone(), Font::Caption, Ink::Text3, Align::Right);
    if b.more > 0 {
        // "+2 more", before its time, growing for a moment when it counts up.
        let label = (words().more)(b.more);
        let lw = text_w(&label, Font::CaptionStrong) * b.more_pop + 4.0;
        let at = R::new(line.right() - 16.0 - when_w - lw, line.y, lw, line.h);
        ink.text(at, label, Font::CaptionStrong, Ink::Accent, Align::Right);
    }
    let r = R::new(8.0, line.bottom(), W - 16.0, b.toast.height());
    notification(&mut ink, r, &b.toast);
    let spot = R::new(r.x + 12.0, r.y + 12.0, 36.0, 36.0);
    if let Some(phase) = b.pulse {
        // A call: two rings going out from the caller, one after the other.
        for k in 0..2 {
            let p = (phase + k as f32 * 0.5) % 1.0;
            let grow = 2.0 + p * 10.0;
            let ring = R::new(spot.x - grow, spot.y - grow, spot.w + 2.0 * grow, spot.h + 2.0 * grow);
            ink.draw(ring, Draw::Ring { rgb: mark, alpha: ((1.0 - p) * 200.0) as u8, width: 2.0 });
        }
    }
    if let Some(left) = b.left {
        // Its time left, along its foot: brighter while the pointer holds it.
        let track = R::new(LINE_INSET, h - LINE_UP, W - 2.0 * LINE_INSET, LINE_H);
        ink.draw(track, Draw::Rect { fill: Fill::Rgba(mark, 40), radius: 1.0 });
        let run = R::new(track.x, track.y, track.w * left.clamp(0.0, 1.0), track.h);
        ink.draw(run, Draw::Rect { fill: Fill::Rgba(mark, if b.paused { 255 } else { 190 }), radius: 1.0 });
    }
    for &(x, y, rgb, alpha) in &b.confetti {
        ink.draw(R::new(x, y, 5.0, 8.0), Draw::Rect { fill: Fill::Rgba(rgb, alpha), radius: 1.5 });
    }
    ink.into_scene(main)
}

/// A glance's height: a pill, as the edge pill's notices.
pub(super) const GLANCE_H: f32 = 52.0;

/// A picture of its own (a key, its bytes): a song's cover on its glance.
pub type Cover = (String, Arc<Vec<u8>>);

/// A glance: news for a moment, never listed (a keyboard layout switched, a song, an app
/// listening).
pub struct Glance<'a> {
    /// Its glyph in the disc, and a picture over it (a song's cover; the glyph shows where it
    /// cannot be drawn).
    pub glyph: char,
    pub cover: Option<Cover>,
    pub title: &'a str,
    pub body: &'a str,
    /// Its time left, 1 to 0.
    pub left: f32,
    pub hover: Option<Hit>,
    /// A colour of its own (an alert's red), its words then in white; `None`: the accent.
    pub tint: Option<[u8; 3]>,
    /// It has a close button.
    pub closable: bool,
    /// Its look (the banners'), whether the theme is light, and the accent's colour (its colour
    /// without one of its own).
    pub look: BannerLook,
    pub light: bool,
    pub accent: [u8; 3],
}

/// A glance's pill: not a notification's card but Audio Tray's own solid accent pill: its glyph
/// in a disc, its words, and a hairline running down the time it has left.
pub fn glance(g: &Glance) -> Scene {
    let Glance { glyph, ref cover, title, body, left, hover, tint, closable, look, light: light_theme, accent } = *g;
    let words_w = text_w(title, Font::Strong).max(text_w(body, Font::Caption));
    // Room for its close button at the right end, when it has one.
    let close_w = if closable { 36.0 } else { 0.0 };
    let w = (8.0 + 36.0 + 12.0 + words_w + 24.0 + close_w).clamp(180.0, W);
    let main = R::new(0.0, 0.0, w, GLANCE_H);
    let mut ink = Layout::new(hover, None, None, false);
    let round = GLANCE_H / 2.0;
    let lit = hover == Some(Hit::Toast(0));
    let colour = tint.unwrap_or(accent);
    // Its ground, its words, its glyph's disc and the glyph on it, and the wash of its close
    // button and time line.
    let (ink_main, ink_soft, disc_fill, disc_ink, wash) = match look {
        // The accent, or a colour of its own (an alert's red, a battery's amber, focus's green),
        // its words then in white, or near black on a light one (white on amber cannot be read).
        BannerLook::Solid => {
            let (fill, ink_main, ink_soft) = match tint {
                Some(rgb) => {
                    let words = words_on(rgb);
                    (Fill::Rgba(rgb, if lit { 225 } else { 255 }), Ink::Rgba(words, 255), Ink::Rgba(words, 205))
                }
                None => (if lit { Fill::AccentHover } else { Fill::Accent }, Ink::OnAccent, Ink::OnAccent2),
            };
            ink.draw(main, Draw::Rect { fill, radius: round });
            (ink_main, ink_soft, Fill::OnAccentWash, ink_main, Fill::OnAccentWash)
        }
        // Its colour mixed deep into the theme's ground, full only on its disc and time line.
        BannerLook::Deep => {
            let ground = deep(colour, light_theme);
            let words = words_on(ground);
            ink.draw(main, Draw::Rect { fill: Fill::Rgb(ground), radius: round });
            if lit {
                ink.draw(main, Draw::Rect { fill: Fill::Rgba(words, 18), radius: round });
            }
            (Ink::Rgba(words, 255), Ink::Rgba(words, 205), Fill::Rgb(colour), Ink::Rgba(words_on(colour), 255), Fill::Rgba(colour, 255))
        }
        // As Windows' banners: over acrylic in Windows' frame (its window has one), the colour on
        // its disc and time line only.
        BannerLook::Windows => {
            ink.draw(main, Draw::Card);
            if lit {
                ink.draw(main, Draw::Rect { fill: Fill::Hover, radius: 0.0 });
            }
            (Ink::Text, Ink::Text2, Fill::Rgb(colour), Ink::Rgba(words_on(colour), 255), Fill::Rgba(colour, 200))
        }
    };
    // A click on it does its thing (a glance just goes); its close button only closes it.
    ink.hit(main, Hit::Toast(0));
    let disc = R::new(8.0, 8.0, 36.0, 36.0);
    ink.draw(disc, Draw::Rect { fill: disc_fill, radius: 18.0 });
    ink.glyph(disc, glyph, Font::Icon, disc_ink);
    if let Some((key, bytes)) = cover {
        // A song's cover, cut to the disc, over its glyph.
        ink.draw(disc, Draw::Avatar { key: key.clone(), bytes: bytes.clone() });
    }
    let tx = disc.right() + 12.0;
    let tw = w - tx - 20.0 - close_w;
    if body.is_empty() {
        ink.text(R::new(tx, 0.0, tw, GLANCE_H), title, Font::Strong, ink_main, Align::Left);
    } else {
        ink.text(R::new(tx, 7.0, tw, 20.0), title, Font::Strong, ink_main, Align::Left);
        ink.text(R::new(tx, 26.0, tw, 18.0), body, Font::Caption, ink_soft, Align::Left);
    }
    if closable {
        let x = R::new(w - 14.0 - 28.0, (GLANCE_H - 28.0) / 2.0, 28.0, 28.0);
        if hover == Some(Hit::Dismiss(0)) {
            let fill = match look {
                BannerLook::Solid => Fill::OnAccentWash,
                BannerLook::Deep => match ink_main {
                    Ink::Rgba(words, _) => Fill::Rgba(words, 30),
                    _ => Fill::Hover,
                },
                BannerLook::Windows => Fill::Hover,
            };
            ink.draw(x, Draw::Rect { fill, radius: 14.0 });
        }
        ink.glyph(x, '\u{E711}', Font::IconSmall, ink_main);
        ink.hit(x, Hit::Dismiss(0));
    }
    // The time left, along the foot inside the curve.
    let run = w - 2.0 * round;
    if left > 0.0 && run > 0.0 {
        ink.draw(R::new(round, GLANCE_H - 5.0, run * left.clamp(0.0, 1.0), 2.0), Draw::Rect { fill: wash, radius: 1.0 });
    }
    ink.into_scene(main)
}


/// A banner's picture in its photo's place.
pub(super) fn art(ink: &mut Layout, spot: R, art: &Art) {
    // On a solid ground of the picture's own colour, drawn in the ground's words instead.
    let plain = ink.on.filter(|on| on.plain_art).map(|on| on.words);
    // The battery's tip: in the words on a solid ground, white over acrylic.
    let fore = ink.on.map_or([0xFF; 3], |on| on.words);
    match art {
        Art::None => {}
        Art::Battery { level, low: _ } if plain.is_some() => {
            let words = plain.unwrap_or(fore);
            let body = R::new(spot.x + 4.0, spot.y + 11.0, 25.0, 14.0);
            ink.draw(body, Draw::Outline { ink: Ink::Text, radius: 3.0 });
            ink.draw(R::new(body.right(), body.y + 4.0, 3.0, 6.0), Draw::Rect { fill: Fill::Rgba(words, 200), radius: 1.0 });
            let inner = R::new(body.x + 2.5, body.y + 2.5, (body.w - 5.0) * level.clamp(0.04, 1.0), body.h - 5.0);
            ink.draw(inner, Draw::Rect { fill: Fill::Rgba(words, 255), radius: 1.5 });
        }
        Art::Speaker { bars } if plain.is_some() => {
            let words = plain.unwrap_or(fore);
            ink.draw(spot, Draw::Rect { fill: Fill::Rgba(words, 40), radius: 18.0 });
            for (n, height) in bars.iter().enumerate() {
                let bh = 4.0 + height.clamp(0.0, 1.0) * 16.0;
                let bar = R::new(spot.x + 9.0 + n as f32 * 5.0, spot.y + (spot.h - bh) / 2.0, 3.0, bh);
                ink.draw(bar, Draw::Rect { fill: Fill::Rgba(words, 240), radius: 1.5 });
            }
        }
        Art::Glyph { glyph, rgb: _ } if plain.is_some() => {
            let words = plain.unwrap_or(fore);
            ink.draw(spot, Draw::Rect { fill: Fill::Rgba(words, 40), radius: 18.0 });
            ink.glyph(spot, *glyph, Font::Icon, Ink::Rgba(words, 255));
        }
        Art::Battery { level, low } => {
            let body = R::new(spot.x + 4.0, spot.y + 11.0, 25.0, 14.0);
            ink.draw(body, Draw::Outline { ink: Ink::Text, radius: 3.0 });
            ink.draw(R::new(body.right(), body.y + 4.0, 3.0, 6.0), Draw::Rect { fill: Fill::Rgba(fore, 200), radius: 1.0 });
            let fill = if *low { RED } else { AMBER };
            let inner = R::new(body.x + 2.5, body.y + 2.5, (body.w - 5.0) * level.clamp(0.04, 1.0), body.h - 5.0);
            ink.draw(inner, Draw::Rect { fill: Fill::Rgba(fill, 255), radius: 1.5 });
        }
        Art::Speaker { bars } => {
            ink.draw(spot, Draw::Rect { fill: Fill::Accent, radius: 18.0 });
            for (n, height) in bars.iter().enumerate() {
                let bh = 4.0 + height.clamp(0.0, 1.0) * 16.0;
                let bar = R::new(spot.x + 9.0 + n as f32 * 5.0, spot.y + (spot.h - bh) / 2.0, 3.0, bh);
                ink.draw(bar, Draw::Rect { fill: Fill::Rgba([0xFF; 3], 240), radius: 1.5 });
            }
        }
        Art::Glyph { glyph, rgb } => {
            ink.draw(spot, Draw::Rect { fill: Fill::Rgba(*rgb, 255), radius: 18.0 });
            ink.glyph(spot, *glyph, Font::Icon, Ink::Rgba([0xFF; 3], 255));
        }
        Art::Faces(faces) => {
            // Up to three, each a step to the right and down, the newest in front.
            let shown: Vec<&Face> = faces.iter().take(3).collect();
            let many = shown.len() > 1;
            let size = if many { 26.0 } else { 36.0 };
            for (n, face) in shown.iter().enumerate().rev() {
                let (dx, dy) = if many { (n as f32 * 9.0 - 4.0, n as f32 * 3.0 - 3.0) } else { (0.0, 0.0) };
                let f = R::new(spot.x + dx, spot.y + (spot.h - size) / 2.0 + dy, size, size);
                match face {
                    Face::Photo(key, bytes) => ink.draw(f, Draw::Avatar { key: key.clone(), bytes: bytes.clone() }),
                    Face::Initials(text, rgb) => {
                        ink.draw(f, Draw::Rect { fill: Fill::Rgba(*rgb, 255), radius: size / 2.0 });
                        ink.text(f, text.clone(), Font::CaptionStrong, Ink::Rgba([0xFF; 3], 255), Align::Center);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The alert's red keeps white words; a battery's amber and focus's green take dark ones.
    #[test]
    fn light_tints_take_dark_words() {
        assert_eq!(words_on(RED), [0xFF; 3]);
        assert_eq!(words_on(AMBER), [0x1B; 3]);
        assert_eq!(words_on(GREEN), [0x1B; 3]);
    }

    fn sample(look: BannerLook) -> Banner {
        let toast = Toast { index: 0, title: "Camille".into(), when: String::new(), body: "Hello".into(), avatar: None, picture: None, buttons: vec!["Open".into(), "Later".into()], reply: None, menu: Vec::new(), draft: None, menu_open: false, collapse: 1.0, quick: Vec::new(), sent: None, call: false, art: Art::None, tint: Some(BLUE) };
        Banner {
            app: "Teams".into(),
            logo: None,
            when: "now".into(),
            toast,
            hover: None,
            pressed: None,
            tint: Some(BLUE),
            left: Some(0.5),
            paused: false,
            more: 0,
            more_pop: 1.0,
            pulse: None,
            confetti: Vec::new(),
            caret: false,
            look,
            light: false,
        }
    }

    /// Windows' look draws the acrylic card; the solid looks a block of their colour (the app's, or
    /// mixed deep into the ground), its first button in the key colour and no outlines.
    #[test]
    fn a_banner_follows_its_look() {
        let windows = banner(&sample(BannerLook::Windows));
        assert!(matches!(windows.items[0].1, Draw::Card));
        assert!(windows.items.iter().any(|(_, d)| matches!(d, Draw::Outline { .. })));

        let solid = banner(&sample(BannerLook::Solid));
        assert_eq!(solid.items[0].1, Draw::Rect { fill: Fill::Rgb(BLUE), radius: SOLID_RADIUS });
        assert!(!solid.items.iter().any(|(_, d)| matches!(d, Draw::Card | Draw::Outline { .. } | Draw::Wash { .. })));
        let words = words_on(BLUE);
        assert!(solid.items.iter().any(|(_, d)| *d == Draw::Rect { fill: Fill::Rgba(words, 255), radius: 14.0 }), "the first button in the words' colour");

        let deeply = banner(&sample(BannerLook::Deep));
        assert_eq!(deeply.items[0].1, Draw::Rect { fill: Fill::Rgb(deep(BLUE, false)), radius: SOLID_RADIUS });
        assert!(deeply.items.iter().any(|(_, d)| *d == Draw::Rect { fill: Fill::Rgba(BLUE, 255), radius: 14.0 }), "the first button in the app's colour");
    }

    /// A battery's glyph: empty, the tenths, full apart.
    #[test]
    fn a_battery_glyph_follows_its_level() {
        use crate::icons::glyph::battery;
        assert_eq!(battery(0), '\u{E850}');
        assert_eq!(battery(12), '\u{E851}');
        assert_eq!(battery(96), '\u{E83F}');
        assert_eq!(battery(100), '\u{E83F}');
    }
}
