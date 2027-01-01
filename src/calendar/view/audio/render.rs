//! Painting the audio card's body: turn the display [`Model`] + its laid-out elements into pixels.
//!
//! [`render_page`] paints the panel's static layer; [`compose`] copies it and draws over it what
//! changes without a relayout (the volume tiles whole, the apps' levels, hover).

use ab_glyph::FontVec;

use crate::icons;

use super::super::scene::tile::{self, contrast, mix, Hue};
use super::layout::{self, Elem, LaidElem};
use super::model::{AppRow, Group, Model, NowPlaying, Voice};
use super::theme::*;
use super::Interaction;
use crate::audio::Flow;
use crate::canvas::{fit_label, lerp3, measure, Canvas, Rect};
use crate::config::MotionStyle;
use crate::lang::tr;

/// The render context shared by both passes: model, accent, DPI `scale` and panel size.
pub(super) struct Ctx<'a> {
    pub model: &'a Model,
    pub accent: [u8; 3],
    pub scale: f32,
    pub width: i32,
    pub height: i32,
}

impl<'a> Ctx<'a> {
    pub(super) fn new(model: &'a Model, accent: [u8; 3], scale: f32, size: (i32, i32)) -> Self {
        Ctx { model, accent, scale, width: size.0, height: size.1 }
    }

    /// DIPs to whole pixels.
    fn d(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }
}

/// What the static layer's rows share: the fonts and the sizes every row reads.
struct Page<'a> {
    ctx: &'a Ctx<'a>,
    font: Option<&'static FontVec>,
    /// Semibold, else the regular font.
    font_sb: Option<&'static FontVec>,
    text_px: f32,
    icon_px: u32,
}

/// A glyph `size` pixels in colour `col`, blitted with its top-left at `(x, y)` from its size.
fn blit_glyph(cv: &mut Canvas, glyph: char, size: u32, col: [u8; 3], alpha: f32, at: impl FnOnce(u32, u32) -> (i32, i32)) {
    if let Ok((rgba, gw, gh)) = icons::render_glyph(glyph, size, col) {
        let (x, y) = at(gw, gh);
        cv.blit(x, y, &rgba, gw, gh, alpha);
    }
}

impl LaidElem {
    fn rect(&self) -> Rect {
        Rect::new(self.left as f32, self.top as f32, self.right() as f32, self.bottom() as f32)
    }

    fn middle(&self) -> f32 {
        self.top as f32 + self.height as f32 / 2.0
    }
}

/// The output's tile: a deep ground of the accent, the part of it that is filled brighter, and the
/// words that read on both.
struct OutputHue {
    ground: [u8; 3],
    fill: [u8; 3],
    words: [u8; 3],
}

impl OutputHue {
    fn of(accent: [u8; 3], light: bool) -> Self {
        let (words, away) = if light { ([0x1B; 3], [0xFF; 3]) } else { ([0xFF; 3], [0x10; 3]) };
        // As much of the accent as leaves the words readable.
        let shade = |from: f32, least: f32| {
            let mut part = from;
            while part < 1.0 && contrast(words, mix(accent, away, part)) < least {
                part += 0.03;
            }
            mix(accent, away, part.min(1.0))
        };
        OutputHue { ground: shade(0.6, 8.0), fill: shade(0.1, 4.6), words }
    }
}

fn player_hue() -> Hue {
    tile::CORAL
}

/// A level as every card says one ("43%", "43 %").
fn percent(level: f32) -> String {
    (super::super::words::words().percent)((level.clamp(0.0, 1.0) * 100.0).round() as u8)
}

/// Render the panel's static layer into `out`.
pub(super) fn render_page(ctx: &Ctx, elems: &[LaidElem], out: &mut [u8]) {
    let mut cv = Canvas::new(out, ctx.width, ctx.height);

    // Square: the window's corners are rounded by Windows, as every card's.
    cv.fill(tint(), tint_a());

    let page = Page::new(ctx);
    for le in elems {
        match le.elem {
            Elem::Plate => cv.fill_round_rect(le.rect(), RADIUS * ctx.scale, plate().0, plate().1),
            Elem::AppsHeader => page.apps_header(&mut cv, le),
            Elem::Pager => page.pager(&mut cv, le),
            Elem::NowPlaying { index } => {
                if let Some(np) = ctx.model.now_playing.get(index) {
                    page.now_playing(&mut cv, le, np);
                }
            }
            Elem::Voice => {
                if let Some(voice) = &ctx.model.voice {
                    page.voice(&mut cv, le, voice);
                }
            }
            Elem::AppSlider { app } => page.app_foot(&mut cv, le, &ctx.model.apps[app]),
            Elem::Note => page.note(&mut cv, le),
            Elem::Device { group, dev } => page.device(&mut cv, le, group, dev),
            Elem::BatteriesHeader => page.header(&mut cv, le, tr("Batteries", "Batteries"), None),
            Elem::Battery { index } => page.battery(&mut cv, le, &ctx.model.batteries[index]),
            // In compose: they move, and their buttons are on them.
            Elem::Slider { .. } | Elem::GroupHeader { .. } => {}
        }
    }
}

/// A plain tile's ground, as the scenes' raised surface.
fn plate() -> ([u8; 3], f32) {
    if crate::theme::light() { ([0xFF; 3], 0.7) } else { ([0xFF; 3], 0.05) }
}

impl<'a> Page<'a> {
    fn new(ctx: &'a Ctx<'a>) -> Self {
        let font = ui_font();
        Page { ctx, font, font_sb: ui_font_semibold().or(font), text_px: 14.0 * ctx.scale, icon_px: (ICON_PX * ctx.scale).round() as u32 }
    }

    /// A line of text, cut to `max_w` pixels.
    #[allow(clippy::too_many_arguments)]
    fn line(&self, cv: &mut Canvas, bold: bool, dip: f32, at: (f32, f32), col: [u8; 3], alpha: f32, text: &str, max_w: f32) {
        if let Some(f) = if bold { self.font_sb } else { self.font } {
            let px = dip * self.ctx.scale;
            let line = fit_label(f, px, text, max_w);
            cv.draw_text(f, px, at, col, alpha, &line);
        }
    }

    /// The same, centred on `cx`.
    #[allow(clippy::too_many_arguments)]
    fn centred(&self, cv: &mut Canvas, bold: bool, dip: f32, (cx, base): (f32, f32), col: [u8; 3], alpha: f32, text: &str, max_w: f32) {
        if let Some(f) = if bold { self.font_sb } else { self.font } {
            let px = dip * self.ctx.scale;
            let line = fit_label(f, px, text, max_w);
            cv.draw_text(f, px, (cx - measure(f, px, &line) / 2.0, base), col, alpha, &line);
        }
    }

    /// A section's title in its tile; `fold`: what is behind it and whether it is open, with a chevron.
    fn header(&self, cv: &mut Canvas, le: &LaidElem, label: &str, fold: Option<(bool, &str)>) {
        let s = self.ctx.scale;
        let base = le.middle() + self.text_px * 0.34;
        self.line(cv, true, 13.0, (le.left as f32 + INSET * s, base), text(), 1.0, label, le.width as f32 / 2.0);
        if let Some((open, count)) = fold {
            let right = le.right() as f32 - INSET * s;
            blit_glyph(cv, if open { GLYPH_UP } else { GLYPH_DOWN }, (CHEVRON_PX * s).round() as u32, text(), 0.8, |gw, gh| ((right - gw as f32).round() as i32, (le.middle() - gh as f32 / 2.0).round() as i32));
            if let Some(f) = self.font {
                let px = 12.5 * s;
                cv.draw_text(f, px, (right - (CHEVRON_PX + 8.0) * s - measure(f, px, count), base), text(), 0.68, count);
            }
        }
    }

    fn apps_header(&self, cv: &mut Canvas, le: &LaidElem) {
        let model = self.ctx.model;
        // The count says what folding hides.
        let count = match model.apps.len() {
            1 => tr("1 app", "1 application").to_string(),
            n => crate::tf!("{n} apps", "{n} applications"),
        };
        self.header(cv, le, tr("Apps", "Applications"), Some((!model.fit.apps_folded, &count)));
    }

    fn pager(&self, cv: &mut Canvas, le: &LaidElem) {
        let (scale, w) = (self.ctx.scale, self.ctx.width);
        let n = self.ctx.model.now_playing.len();
        let cy = le.middle();
        let r = PIP_D * scale / 2.0;
        for i in 0..n {
            let cx = layout::pip_center_x(w, scale, n, i);
            if i == self.ctx.model.page {
                let half = PIP_ON_W * scale / 2.0;
                cv.fill_round_rect(Rect::new(cx - half, cy - r, cx + half, cy + r), r, player_hue().ground(), 1.0);
            } else {
                cv.fill_round_rect(Rect::new(cx - r, cy - r, cx + r, cy + r), r, text(), 0.35);
            }
        }
    }

    fn now_playing(&self, cv: &mut Canvas, le: &LaidElem, np: &NowPlaying) {
        let scale = self.ctx.scale;
        let hue = player_hue();
        let words = hue.words();
        cv.fill_round_rect(le.rect(), RADIUS * scale, hue.ground(), 1.0);
        let art = (super::model::ART_DIP * scale).round() as i32;
        let (ax, ay) = layout::art_at(le, scale);
        match &np.art {
            Some(sprite) => cv.blit(ax, ay, sprite, art as u32, art as u32, 1.0),
            None => {
                cv.fill_round_rect(Rect::new(ax as f32, ay as f32, (ax + art) as f32, (ay + art) as f32), art as f32 * 0.15, words, 0.14);
                let glyph = if np.video { GLYPH_VIDEO } else { GLYPH_MUSIC };
                blit_glyph(cv, glyph, (art as f32 * 0.42) as u32, words, 0.85, |gw, gh| (ax + (art - gw as i32) / 2, ay + (art - gh as i32) / 2));
            }
        }
        let live = if np.live { tr(" · LIVE", " · EN DIRECT") } else { "" };
        let by: Vec<&str> = [np.artist.as_str(), np.app.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
        let by = format!("{}{live}", by.join(" · "));
        // Under the cover on the narrow card, else beside it, up to the buttons.
        let (tx, max_w, base) = if layout::narrow(le, scale) {
            (ax as f32, le.width as f32 - 24.0 * scale, (ay + art) as f32 + 22.0 * scale)
        } else {
            let tx = (ax + art) as f32 + 12.0 * scale;
            (tx, layout::media_button_center(le, scale, 0).0 - MEDIA_BTN * scale / 2.0 - tx - 4.0 * scale, le.middle() - 5.0 * scale)
        };
        self.line(cv, true, 14.0, (tx, base), words, 1.0, &np.title, max_w);
        self.line(cv, false, 12.5, (tx, base + 19.0 * scale), words, 0.9, &by, max_w);
        let bpx = (16.0 * scale).round() as u32;
        for (i, glyph) in [GLYPH_PREVIOUS, if np.playing { GLYPH_PAUSE } else { GLYPH_PLAY }, GLYPH_NEXT].into_iter().enumerate() {
            let (cx, cy) = layout::media_button_center(le, scale, i);
            // Play on a disc of the words' colour; previous/next greyed out where they do not reach the
            // player, as on the pill.
            let (col, alpha) = match i {
                1 => (hue.ground(), 1.0),
                _ => (words, if np.skip { 1.0 } else { 0.35 }),
            };
            if i == 1 {
                let r = MEDIA_BTN * scale / 2.0;
                cv.fill_round_rect(Rect::new(cx - r, cy - r, cx + r, cy + r), r, words, 1.0);
            }
            blit_glyph(cv, glyph, bpx, col, alpha, |gw, gh| ((cx - gw as f32 / 2.0).round() as i32, (cy - gh as f32 / 2.0).round() as i32));
        }
    }

    fn voice(&self, cv: &mut Canvas, le: &LaidElem, voice: &Voice) {
        let scale = self.ctx.scale;
        let hue = tile::INDIGO.themed(crate::theme::light());
        cv.fill_round_rect(le.rect(), RADIUS * scale, hue.ground(), 1.0);
        let cy = le.middle();
        let x = self.faces(cv, le.left as f32 + INSET * scale, cy, voice, hue);
        let (bx, _) = layout::voice_button_center(le, scale);
        let r = VOICE_BTN * scale / 2.0;
        let max_w = bx - r - x - 6.0 * scale;
        self.line(cv, true, 14.0, (x, cy - 4.0 * scale), hue.words(), 1.0, &voice.title, max_w);
        self.line(cv, false, 12.5, (x, cy + 14.0 * scale), hue.words(), 0.85, &voice.call.status_text(voice.muted), max_w);
        // The mute button: a disc, solid when muted.
        let (glyph, col, a, gcol) = if voice.muted { (GLYPH_MIC_OFF, hue.mark(), 1.0, hue.ground()) } else { (GLYPH_MIC, hue.words(), 0.14, hue.words()) };
        cv.fill_round_rect(Rect::new(bx - r, cy - r, bx + r, cy + r), r, col, a);
        blit_glyph(cv, glyph, (16.0 * scale) as u32, gcol, 1.0, |gw, gh| ((bx - gw as f32 / 2.0).round() as i32, cy as i32 - gh as i32 / 2));
    }

    /// The voice panel's overlapping faces, the speakers ringed green, or a mic glyph when nobody
    /// is listed. Returns where the text after them starts.
    fn faces(&self, cv: &mut Canvas, mut x: f32, cy: f32, voice: &Voice, hue: Hue) -> f32 {
        let scale = self.ctx.scale;
        let face = FACE_DIP * scale;

        let members = &voice.call.members;
        if members.is_empty() {
            blit_glyph(cv, GLYPH_MIC, self.icon_px, hue.words(), 1.0, |_, gh| (x as i32, cy as i32 - gh as i32 / 2));
            return x + self.icon_px as f32 + 14.0 * scale;
        }
        for member in members.iter().take(5) {
            let r = face / 2.0;
            let cx = x + r;
            cv.fill_round_rect(Rect::new(cx - r - 2.0, cy - r - 2.0, cx + r + 2.0, cy + r + 2.0), r + 2.0, hue.ground(), 1.0);
            cv.fill_round_rect(Rect::new(cx - r, cy - r, cx + r, cy + r), r, icons::name_colour(&member.name), 1.0);
            if let Some(f) = self.font_sb {
                let initial: String = member.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let px = 12.0 * scale;
                let tw = measure(f, px, &initial);
                cv.draw_text(f, px, (cx - tw / 2.0, cy + px * 0.36), text(), 1.0, &initial);
            }
            if member.speaking {
                ring(cv, cx, cy, r + 1.5, 2.0 * scale, SPEAKING);
            }
            x += face * 0.72;
        }
        x + face * 0.28 + 10.0 * scale
    }

    /// An app's icon and name, under its slider: they mute it.
    fn app_foot(&self, cv: &mut Canvas, le: &LaidElem, row: &AppRow) {
        let scale = self.ctx.scale;
        let cx = le.left as f32 + le.width as f32 / 2.0;
        let cy = layout::app_track(le, scale).3 + 17.0 * scale;
        let mark = |cv: &mut Canvas, size: f32, cx: f32, cy: f32| {
            blit_glyph(cv, if row.muted { GLYPH_APP_MUTED } else { GLYPH_APP }, (size * scale).round() as u32, text(), 1.0, |gw, gh| ((cx - gw as f32 / 2.0).round() as i32, (cy - gh as f32 / 2.0).round() as i32));
        };
        match &row.icon {
            // Muted, faded under a small mute badge.
            Some(sprite) => {
                let px = (APP_ICON_DIP * scale).round();
                cv.blit((cx - px / 2.0) as i32, (cy - px / 2.0) as i32, sprite, px as u32, px as u32, if row.muted { 0.35 } else { 1.0 });
                if row.muted {
                    mark(cv, 11.0, cx + px / 2.0, cy + px / 2.0 - 2.0 * scale);
                }
            }
            None => mark(cv, 16.0, cx, cy),
        }
        self.centred(cv, false, 12.0, (cx, cy + 26.0 * scale), text(), 0.85, &row.app, le.width as f32 - 6.0 * scale);
    }

    fn note(&self, cv: &mut Canvas, le: &LaidElem) {
        if let Some(notice) = self.ctx.model.notice {
            let scale = self.ctx.scale;
            let base = le.middle() + NOTE_TEXT_PX * scale * 0.34;
            self.line(cv, false, NOTE_TEXT_PX, (le.left as f32 + 4.0 * scale, base), text(), NOTE_A, notice, le.width as f32 - 8.0 * scale);
        }
    }

    fn device(&self, cv: &mut Canvas, le: &LaidElem, group: usize, dev: usize) {
        let scale = self.ctx.scale;
        let row = &self.ctx.model.groups[group].devices[dev];
        if row.selected {
            cv.fill_round_rect(row_rect(le, scale), 12.0 * scale, text(), SEL_A);
            let (ph, pw) = (PILL_H * scale, PILL_W * scale);
            let (px, py) = (le.left as f32 + 8.0 * scale, le.middle() - ph / 2.0);
            cv.fill_round_rect(Rect::new(px, py, px + pw, py + ph), pw / 2.0, self.ctx.accent, 1.0);
        }
        if let Ok((rgba, gw, gh)) = row.icon.render(self.icon_px, text()) {
            cv.blit(le.left + self.ctx.d(ROW_ICON_X), le.middle() as i32 - gh as i32 / 2, &rgba, gw, gh, 1.0);
        }
        self.row_label(cv, le, &row.label, row.battery);
    }

    /// A row's label, and its battery on the right when it has one (the label never runs under it).
    fn row_label(&self, cv: &mut Canvas, le: &LaidElem, label: &str, battery: Option<u8>) {
        let scale = self.ctx.scale;
        let x = le.left as f32 + ROW_TEXT_X * scale;
        let reserve = if battery.is_some() { BATTERY_W } else { RIGHT_PAD };
        self.line(cv, false, 14.0, (x, le.middle() + self.text_px * 0.34), text(), 1.0, label, le.right() as f32 - x - reserve * scale);
        if let Some(pct) = battery {
            draw_battery(cv, scale, le.right() as f32 - RIGHT_PAD * scale, le.middle(), pct, self.font);
        }
    }

    fn battery(&self, cv: &mut Canvas, le: &LaidElem, b: &crate::hub::Battery) {
        let (x, cy) = (le.left + self.ctx.d(ROW_ICON_X), le.middle() as i32);
        match b.icon.map(|icon| icon.render(self.icon_px, text())) {
            // The icon picked for its sound device, as its device row draws it.
            Some(Ok((rgba, gw, gh))) => cv.blit(x, cy - gh as i32 / 2, &rgba, gw, gh, 1.0),
            _ => blit_glyph(cv, b.kind.glyph(), self.icon_px, text(), 1.0, |_, gh| (x, cy - gh as i32 / 2)),
        }
        self.row_label(cv, le, &b.name, Some(b.level));
    }

    /// The icon in a volume tile's corner: the device's own, or its section's mute.
    fn volume_icon(&self, cv: &mut Canvas, le: &LaidElem, g: &Group, words: [u8; 3]) {
        let (x, y) = (le.left + self.ctx.d(INSET), le.top + self.ctx.d(INSET));
        let size = (24.0 * self.ctx.scale).round() as u32;
        let device = g.devices.iter().find(|d| d.selected).filter(|_| g.flow == Flow::Output && !g.muted);
        match device.map(|d| d.icon.render(size, words)) {
            Some(Ok((rgba, gw, gh))) => cv.blit(x, y, &rgba, gw, gh, 1.0),
            _ => blit_glyph(cv, endpoint_glyph(g.flow, g.muted), size, words, 1.0, |_, _| (x, y)),
        }
        // An app is holding the microphone open.
        if g.recording {
            recording_dot(cv, x, y, size);
        }
    }

    /// A default device's volume: its tile filled to the level (or the moving bar of the output's
    /// motion style across it), the level large, the device's name.
    fn volume(&self, cv: &mut Canvas, le: &LaidElem, g: &Group) {
        let (s, light) = (self.ctx.scale, crate::theme::light());
        let output = g.flow == Flow::Output;
        let hue = if output {
            OutputHue::of(self.ctx.accent, light)
        } else {
            let teal = tile::TEAL.themed(light);
            OutputHue { ground: teal.ground(), fill: mix(teal.ground(), teal.mark(), 0.22), words: teal.words() }
        };
        let r = RADIUS * s;
        cv.fill_round_rect(le.rect(), r, hue.ground, 1.0);
        let style = crate::config::motion().volume;
        let bar = output && style != MotionStyle::None;
        let level = if style == MotionStyle::None { g.level.clamp(0.0, 1.0) } else { g.motion.shown().clamp(0.0, 1.0) };
        let (left, top, right, bottom) = (le.left as f32, le.top as f32, le.right() as f32, le.bottom() as f32);
        if !bar && level > 0.0 {
            // Glowing with what plays.
            let peak = if g.muted { 0.0 } else { g.peak.clamp(0.0, 1.0).powf(0.55) };
            let fill = if g.muted { lerp3(hue.fill, hue.ground, 0.6) } else { lerp3(hue.fill, hue.ground, 0.3 * (1.0 - peak) * f32::from(u8::from(output))) };
            cv.fill_round_rect(Rect::new(left, top, left + 2.0 * r + (right - left - 2.0 * r) * level, bottom), r, fill, 1.0);
        }
        if bar {
            let (x0, x1) = layout::track_ends(le, s);
            crate::motion::draw(cv, style, crate::motion::Track { x0, x1, cy: top + BAR_Y * s, scale: s }, &g.motion, g.muted, g.peak, self.ctx.accent, false);
        }
        self.volume_icon(cv, le, g, hue.words);
        let inset = INSET * s;
        let label = percent(level);
        let name = g.devices.iter().find(|d| d.selected).map_or(g.title.to_string(), |d| match d.battery {
            Some(battery) => format!("{} · {}", d.label, (super::super::words::words().percent)(battery)),
            None => d.label.clone(),
        });
        let alpha = if g.muted { 0.6 } else { 1.0 };
        let folds = g.devices.len() > 1;
        if output {
            if let Some(f) = self.font_sb {
                let px = 40.0 * s;
                cv.draw_text(f, px, (right - inset - measure(f, px, &label), top + 44.0 * s), hue.words, alpha, &label);
            }
            let max_w = right - left - 2.0 * inset - if folds { (CHANGE_W + 10.0) * s } else { 0.0 };
            self.line(cv, false, 12.5, (left + inset, bottom - 34.0 * s), hue.words, 0.9, g.title, max_w);
            self.line(cv, true, 15.0, (left + inset, bottom - 15.0 * s), hue.words, 1.0, &name, max_w);
        } else if layout::narrow(le, s) {
            self.line(cv, true, 32.0, (left + inset, bottom - 36.0 * s), hue.words, alpha, &label, right - left - inset);
            self.line(cv, false, 12.5, (left + inset, bottom - 15.0 * s), hue.words, 0.9, &name, right - left - 1.6 * inset);
        } else {
            let x = left + inset + 40.0 * s;
            if let Some(f) = self.font_sb {
                let px = 28.0 * s;
                cv.draw_text(f, px, (left + inset, bottom - 14.0 * s), hue.words, alpha, &label);
                let after = left + inset + measure(f, px, "100 %") + 12.0 * s;
                self.line(cv, false, 13.0, (after, bottom - 16.0 * s), hue.words, 0.9, &name, right - inset - after);
            }
            self.line(cv, true, 13.0, (x, top + 31.0 * s), hue.words, 1.0, g.title, right - x - 60.0 * s);
        }
    }

    /// What lists a section's devices: a labelled button on the output's tile, a chevron on the
    /// microphone's; the section's own line when it has no tile.
    fn group_header(&self, cv: &mut Canvas, le: &LaidElem, group: usize, hovered: bool) {
        let g = &self.ctx.model.groups[group];
        let open = self.ctx.model.expanded.get(group).copied().unwrap_or(false);
        let folds = g.devices.len() > 1;
        if g.default_id.is_none() {
            if folds && hovered {
                cv.fill_round_rect(row_rect(le, self.ctx.scale), 12.0 * self.ctx.scale, text(), HOVER_A);
            }
            let n = g.devices.len();
            let count = crate::tf!("{n} devices", "{n} appareils");
            self.header(cv, le, g.title, folds.then_some((open, &count)));
            return;
        }
        let s = self.ctx.scale;
        let light = crate::theme::light();
        let words = if g.flow == Flow::Output { OutputHue::of(self.ctx.accent, light).words } else { tile::TEAL.themed(light).words() };
        cv.fill_round_rect(le.rect(), le.height as f32 / 2.0, words, if hovered { 0.24 } else { 0.14 });
        let chevron = if open { GLYPH_UP } else { GLYPH_DOWN };
        if g.flow == Flow::Output {
            let label = if open { tr("Close", "Fermer") } else { tr("Change", "Changer") };
            self.centred(cv, true, 12.5, (le.left as f32 + le.width as f32 / 2.0, le.middle() + 4.4 * s), words, 1.0, label, le.width as f32 - 16.0 * s);
        } else {
            let cx = le.left as f32 + le.width as f32 / 2.0;
            blit_glyph(cv, chevron, (CHEVRON_PX * s).round() as u32, words, 1.0, |gw, gh| ((cx - gw as f32 / 2.0).round() as i32, (le.middle() - gh as f32 / 2.0).round() as i32));
        }
    }

    /// An app's level: said, then its upright track filled to it.
    fn app_level(&self, cv: &mut Canvas, le: &LaidElem, app: usize, hovered: bool) {
        let s = self.ctx.scale;
        let row = &self.ctx.model.apps[app];
        let level = row.level.clamp(0.0, 1.0);
        let (x0, y0, x1, y1) = layout::app_track(le, s);
        let r = 13.0 * s;
        cv.fill_round_rect(Rect::new(x0, y0, x1, y1), r, text(), if hovered { 0.18 } else { 0.13 });
        // Its colour: one of a round of them, a different one from its neighbours'.
        const HUES: [Hue; ACROSS_HUES] = [tile::RUST, tile::BLUE, tile::VIOLET, tile::GREEN, tile::BROWN];
        let hue = HUES[app % ACROSS_HUES].mark();
        let col = if crate::theme::light() { mix(hue, [0; 3], 0.18) } else { hue };
        if level > 0.0 {
            let top = y1 - (2.0 * r).max((y1 - y0) * level);
            let (col, a) = if row.muted { (text(), 0.3) } else { (col, 1.0) };
            cv.fill_round_rect(Rect::new(x0, top, x1, y1), r, col, a);
        }
        let said = if row.muted { tr("muted", "muet").to_string() } else { percent(level) };
        self.centred(cv, false, 11.5, ((x0 + x1) / 2.0, y0 - 6.0 * s), text(), if row.muted { 0.62 } else { 0.85 }, &said, le.width as f32);
    }
}

const ACROSS_HUES: usize = 5;

/// A list row's plate: in from its tile's sides.
fn row_rect(le: &LaidElem, scale: f32) -> Rect {
    let r = le.rect();
    let m = 4.0 * scale;
    Rect::new(r.x0 + m, r.y0 + 1.0, r.x1 - m, r.y1 - 1.0)
}

/// Copy the static `base` into `buf`, then draw what moves over it.
pub(super) fn compose(ctx: &Ctx, hit: &Interaction, elems: &[LaidElem], base: &[u8], buf: &mut [u8]) {
    buf.copy_from_slice(base);
    let mut cv = Canvas::new(buf, ctx.width, ctx.height);
    let page = Page::new(ctx);
    for (idx, le) in elems.iter().enumerate() {
        let hovered = hit.hover == Some(idx);
        match le.elem {
            Elem::AppSlider { app } => page.app_level(&mut cv, le, app, hovered || hit.drag == Some(idx)),
            Elem::Slider { group } => page.volume(&mut cv, le, &ctx.model.groups[group]),
            Elem::GroupHeader { group } => page.group_header(&mut cv, le, group, hovered),
            _ if hovered => hover(&mut cv, ctx, hit, le),
            _ => {}
        }
    }
}

/// A thin bar at the right of a body taller than the `seen` pixels shown of it from `scroll`: the other
/// cards' ([`super::super::scene`]).
pub(super) fn scrollbar(ctx: &Ctx, scroll: i32, seen: i32, buf: &mut [u8]) {
    let (content, seen, scroll) = (ctx.height as f32, seen as f32, scroll as f32);
    if content <= seen {
        return;
    }
    let scale = ctx.scale;
    let h = (seen * seen / content).max(24.0 * scale);
    let y = scroll + (seen - h) * (scroll / (content - seen));
    let right = ctx.width as f32 - 3.0 * scale;
    Canvas::new(buf, ctx.width, ctx.height).fill_round_rect(Rect::new(right - 3.0 * scale, y, right, y + h), 1.5 * scale, text(), 0.5);
}

/// The row or the round button under the pointer, on element `le`.
fn hover(cv: &mut Canvas, ctx: &Ctx, hit: &Interaction, le: &LaidElem) {
    let scale = ctx.scale;
    // A round button's hover disc.
    let disc = |cv: &mut Canvas, (cx, cy): (f32, f32), diameter: f32, col: [u8; 3], a: f32| {
        let r = diameter * scale / 2.0;
        cv.fill_round_rect(Rect::new(cx - r, cy - r, cx + r, cy + r), r, col, a);
    };
    match le.elem {
        // A selected row already carries a plate in base.
        Elem::Device { group, dev } if !ctx.model.groups[group].devices[dev].selected => cv.fill_round_rect(row_rect(le, scale), 12.0 * scale, text(), HOVER_A),
        Elem::AppsHeader => cv.fill_round_rect(row_rect(le, scale), 12.0 * scale, text(), HOVER_A),
        Elem::Pager => {
            if let Some(i) = hit.hover_pip.filter(|&i| i != ctx.model.page) {
                let n = ctx.model.now_playing.len();
                disc(cv, (layout::pip_center_x(ctx.width, scale, n, i), le.middle()), PIP_D, text(), 0.5);
            }
        }
        Elem::NowPlaying { .. } => {
            if let Some(i) = hit.hover_media {
                // Play's disc is the words' colour: a wash of the ground over it.
                let col = if i == 1 { player_hue().ground() } else { player_hue().words() };
                disc(cv, layout::media_button_center(le, scale, i), MEDIA_BTN, col, 0.16);
            }
        }
        Elem::Voice if hit.hover_voice => disc(cv, layout::voice_button_center(le, scale), VOICE_BTN, tile::INDIGO.themed(crate::theme::light()).words(), 0.12),
        _ => {}
    }
}

/// A ring of `stroke` px at radius `r`, as the difference of two discs' coverage.
fn ring(cv: &mut Canvas, cx: f32, cy: f32, r: f32, stroke: f32, col: [u8; 3]) {
    let outer = r + stroke / 2.0;
    let inner = r - stroke / 2.0;
    for y in (cy - outer).floor() as i32..(cy + outer).ceil() as i32 {
        for x in (cx - outer).floor() as i32..(cx + outer).ceil() as i32 {
            let dist = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let coverage = (outer - dist + 0.5).clamp(0.0, 1.0) * (dist - inner + 0.5).clamp(0.0, 1.0);
            if coverage > 0.0 {
                cv.fill_round_rect(Rect::new(x as f32, y as f32, x as f32 + 1.0, y as f32 + 1.0), 0.0, col, coverage);
            }
        }
    }
}

/// Draw the battery readout (a level glyph + "NN%") ending at right edge `right` (px).
fn draw_battery(cv: &mut Canvas, scale: f32, right: f32, cy: f32, pct: u8, font: Option<&FontVec>) {
    const DIM: f32 = 0.9;
    let pct = pct.min(100);
    let label = format!("{pct}%");
    let px = 12.5 * scale;
    let tw = font.map(|f| measure(f, px, &label)).unwrap_or(0.0);
    if let Some(f) = font {
        cv.draw_text(f, px, (right - tw, cy + px * 0.34), text(), DIM, &label);
    }
    let glyph = crate::icons::glyph::battery(pct);
    let size = (20.0 * scale).round() as u32;
    let gap = 5.0 * scale;
    blit_glyph(cv, glyph, size, text(), DIM, |gw, gh| ((right - tw - gap - gw as f32).round() as i32, (cy - gh as f32 / 2.0).round() as i32));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever accent Windows has, the output's words read on its tile, filled or not.
    #[test]
    fn the_output_tile_reads_in_any_accent() {
        for accent in [[0xB5, 0x5C, 0xC4], [0xFF, 0xFF, 0x00], [0x00, 0x00, 0x00], [0xFF, 0xFF, 0xFF], [0x60, 0xCD, 0xFF], [0x10, 0x20, 0xFF]] {
            for light in [false, true] {
                let hue = OutputHue::of(accent, light);
                assert!(contrast(hue.words, hue.ground) >= 4.5 && contrast(hue.words, hue.fill) >= 4.5, "{accent:?} light {light}");
            }
        }
    }
}
