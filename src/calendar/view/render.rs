//! The panel's frames: the scene drawn off screen (only where it changed, when little did), and the
//! card's pixels sent to its window (not at all when they are the same). The audio card's body is
//! painted in software ([`super::audio`]) and laid over the frame, above its footer.

use super::*;

/// Dev: how the frames of one movement went, said when it ends.
#[cfg(feature = "dev")]
pub(super) mod pace {
    use std::cell::RefCell;
    use std::time::Instant;

    thread_local! {
        /// Each frame's start, and how long it took.
        static FRAMES: RefCell<Vec<(Instant, f32)>> = const { RefCell::new(Vec::new()) };
    }

    pub fn frame(began: Instant, more: bool, what: &str) {
        FRAMES.with(|f| {
            let mut f = f.borrow_mut();
            f.push((began, began.elapsed().as_secs_f32() * 1000.0));
            if more {
                return;
            }
            let gaps: Vec<f32> = f.windows(2).map(|w| (w[1].0 - w[0].0).as_secs_f32() * 1000.0).collect();
            let stat = |v: &[f32]| (v.iter().sum::<f32>() / v.len().max(1) as f32, v.iter().copied().fold(0.0, f32::max));
            let (gap, gap_max) = stat(&gaps);
            let (work, work_max) = stat(&f.iter().map(|x| x.1).collect::<Vec<_>>());
            println!("pace: {what}: {} frames, every {gap:.1} ms (worst {gap_max:.1}), each {work:.1} ms of work (worst {work_max:.1})", f.len());
            f.clear();
        });
    }
}

/// The card the panel showed before it became another: its pixels as last on screen, fading out.
pub(super) struct Swap {
    pixels: Vec<u8>,
    size: (i32, i32),
    /// The footer's height in pixels: held to the card's foot, the rest to its top.
    foot: i32,
    since: Instant,
}

impl Swap {
    /// The fade starts now: what the new card had to read first (the sound devices) is not part of it.
    pub(super) fn begin(&mut self) {
        self.since = Instant::now();
    }

    pub(super) fn done(&self) -> bool {
        self.since.elapsed() >= SWAP
    }

    /// How much of the new card shows, 0..=256.
    fn shown(&self) -> u32 {
        (eased(self.since) * 256.0) as u32
    }

    /// The old card's row behind row `r` of one `h` high; `None` past its end (the card grew there).
    fn row(&self, r: i32, w: i32, h: i32) -> Option<&[u8]> {
        let (ow, oh) = self.size;
        let at = source_row(r, h, oh, self.foot);
        let start = usize::try_from(at).ok()? * ow as usize * 4;
        (ow == w && at < oh).then(|| self.pixels.get(start..start + ow as usize * 4)).flatten()
    }

    /// Mix the old card into `out` (row `r` of the new, premultiplied), the new showing `new` of 256.
    fn mix(&self, out: &mut [u8], r: i32, w: i32, h: i32, new: u32) {
        // Where the old card had nothing, its bare ground.
        let bare = self.pixels.first_chunk::<4>().copied().unwrap_or_default();
        match self.row(r, w, h) {
            Some(row) => out.as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<4>().0).for_each(|(px, was)| *px = blend(*px, *was, new)),
            None => out.as_chunks_mut::<4>().0.iter_mut().for_each(|px| *px = blend(*px, bare, new)),
        }
    }
}

/// `new` parts of 256 of one pixel over the rest of another: two bytes at a time.
fn blend(px: [u8; 4], was: [u8; 4], new: u32) -> [u8; 4] {
    const LANES: u32 = 0x00FF_00FF;
    let (a, b, old) = (u32::from_le_bytes(px), u32::from_le_bytes(was), 256 - new);
    let low = ((a & LANES) * new + (b & LANES) * old) >> 8 & LANES;
    let high = ((a >> 8 & LANES) * new + (b >> 8 & LANES) * old) & !LANES;
    (low | high).to_le_bytes()
}

/// Which row of a card `full` high shows at row `r` of a window `h` high: its foot at the window's foot,
/// the rest from its top. In a window taller than the card, `full` or more between the two: bare ground.
pub(super) fn source_row(r: i32, h: i32, full: i32, foot: i32) -> i32 {
    if h == full || r >= h - foot {
        r + full - h
    } else if r < full - foot {
        r
    } else {
        full
    }
}

impl View {
    /// What is on screen now, to fade out of.
    pub(super) fn swap_from(&self) -> Option<Swap> {
        let sent = self.shown.borrow();
        let size = sent.canvas.size();
        (size.0 > 0 && size.1 > 0).then(|| Swap { pixels: sent.canvas.pixels().to_vec(), size, foot: self.px(scene::FOOTER_H), since: Instant::now() })
    }

    /// Draw the scene off screen.
    pub(super) fn draw_frame(&self) {
        let size = (self.px(self.scene.w) as u32, self.px(self.scene.h) as u32);
        // Nothing when nothing changed, the card where it was.
        let mut last = self.last.borrow_mut();
        let card = self.scene.main;
        let same = last.as_ref().is_some_and(|(was_size, was_card, items)| *was_size == size && *was_card == card && *items == self.scene.items);
        if same {
            return;
        }
        // Only where something changed (a hover, a pressed button, a line typed), over the same
        // frame: the rest of the bitmap stands.
        let areas = last.as_ref().filter(|(was_size, was_card, _)| *was_size == size && *was_card == card).and_then(|(_, _, old)| changed_areas(old, &self.scene.items, card));
        let drawn = self.gfx.borrow_mut().frame_in(size, self.scale, areas.as_deref(), |pen, area| draw(pen, &self.scene, &self.palette, area));
        match drawn {
            Ok(_) => *last = Some((size, card, self.scene.items.clone())),
            Err(e) => {
                *last = None;
                eprintln!("calendar: could not draw ({e:#})");
            }
        }
    }

    /// Dev: the card whole, the audio's body on it, as a PNG.
    #[cfg(feature = "dev")]
    pub(super) fn save_whole(&self, path: &std::path::Path) -> Result<()> {
        let gfx = self.gfx.borrow();
        let (w, h) = (self.px(self.scene.w), self.px(self.scene.h));
        let span = w as usize * 4;
        let mut pixels = Vec::with_capacity(span * h as usize);
        for r in 0..h {
            let body = self.audio.as_ref().filter(|_| r < h - self.px(scene::FOOTER_H)).and_then(|a| a.row(r, w));
            pixels.extend_from_slice(body.unwrap_or(&gfx.pixels[r as usize * span..][..span]));
        }
        std::fs::write(path, crate::image::png_from_pbgra(&pixels, w as u32, h as u32)?).context("write the PNG")
    }

    /// Draw and put on screen.
    pub(super) fn render(&self) {
        self.draw_frame();
        self.present((0, 0), 255);
    }

    /// The card to its window, `offset` from its place: as much of it as its height now shows, over the
    /// card it fades out of.
    pub(super) fn present(&self, (dx, dy): (i32, i32), alpha: u8) {
        let gfx = self.gfx.borrow();
        let (w, full) = (self.px(self.scene.w).max(0), self.px(self.scene.main.h));
        let h = self.px(self.shown_height()).max(0);
        let span = w as usize * 4;
        let foot = self.px(scene::FOOTER_H);
        // The card's bare ground, where the window is taller than it for now.
        let bare: Vec<u8> = if h > full { gfx.pixels.first_chunk::<4>().copied().unwrap_or_default().repeat(w as usize) } else { Vec::new() };
        let line = |r: i32| -> &[u8] {
            let at = source_row(r, h, full, foot);
            // The audio's body, down to the footer; the frame's own ground under it where it is shorter.
            if let Some(body) = self.audio.as_ref().filter(|_| at < full - foot).and_then(|a| a.row(at, w)) {
                return body;
            }
            gfx.pixels.get(at as usize * span..(at as usize + 1) * span).filter(|_| at < full).unwrap_or(&bare)
        };
        let at = (self.origin.0 + dx, self.origin.1 + dy);
        let sent = &mut *self.shown.borrow_mut();
        // A card that looks as it did is not sent again (a slide changes nothing): compared with
        // what its window holds, a memory compare.
        let same = self.swap.is_none() && sent.canvas.size() == (w, h) && {
            let held = sent.canvas.pixels();
            (0..h).all(|r| held[r as usize * span..][..span] == *line(r))
        };
        if !same {
            let new = self.swap.as_ref().map(Swap::shown);
            sent.canvas.present(self.hwnd, (w, h), at, alpha, |dst| {
                for (r, out) in dst.chunks_exact_mut(span.max(1)).enumerate().take(h as usize) {
                    let row = line(r as i32);
                    if row.len() == out.len() {
                        out.copy_from_slice(row);
                    }
                    if let Some((swap, new)) = self.swap.as_ref().zip(new) {
                        swap.mix(out, r as i32, w, h, new);
                    }
                }
            });
        } else if (sent.at, sent.alpha) != (at, alpha) {
            // Only moved or faded (a slide): the window keeps its pixels.
            crate::layered::Canvas::shift(self.hwnd, at.0, at.1, alpha);
        }
        sent.at = at;
        sent.alpha = alpha;
    }
}

pub(super) fn overlaps(a: R, b: R) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// Where the drawing `new` differs from `old`: the places of what went and what came (an item
/// unchanged at another index is no change), merged where they touch. `None`: redraw it all (too
/// much changed for parts to pay, or a clip or an unclip moved, which reshapes what follows).
pub(super) fn changed_areas(old: &[(R, Draw)], new: &[(R, Draw)], card: R) -> Option<Vec<R>> {
    let clips = |items: &[(R, Draw)]| items.iter().filter(|(_, d)| matches!(d, Draw::Clip | Draw::Unclip)).cloned().collect::<Vec<_>>();
    if clips(old) != clips(new) {
        return None;
    }
    let mut used = vec![false; new.len()];
    let mut areas: Vec<R> = Vec::new();
    for (i, item) in old.iter().enumerate() {
        // The same index first (most items stay where they were), else anywhere not yet matched.
        let found = if new.get(i) == Some(item) && !used[i] { Some(i) } else { new.iter().enumerate().position(|(j, n)| !used[j] && n == item) };
        match found {
            Some(j) => used[j] = true,
            None => areas.push(item.0),
        }
    }
    areas.extend(new.iter().zip(&used).filter(|(_, u)| !**u).map(|((r, _), _)| *r));
    // Merged where they overlap or touch, a pixel's slack for antialiased edges.
    let grown: Vec<R> = areas.into_iter().map(|r| R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0)).collect();
    let mut merged: Vec<R> = Vec::new();
    for r in grown {
        let mut r = r;
        while let Some(at) = merged.iter().position(|m| overlaps(*m, r)) {
            let m = merged.remove(at);
            let (x0, y0) = (m.x.min(r.x), m.y.min(r.y));
            r = R::new(x0, y0, m.right().max(r.right()) - x0, m.bottom().max(r.bottom()) - y0);
        }
        merged.push(r);
    }
    let changed: f32 = merged.iter().map(|r| r.w * r.h).sum();
    (!merged.is_empty() && merged.len() <= 16 && changed < card.w * card.h * 0.5).then_some(merged)
}

/// Draw `scene`, or only what falls in `area` (the frame is clipped to it).
pub(super) fn draw(pen: &Pen, scene: &Scene, p: &Palette, area: Option<R>) {
    pen.clear(Color(0.0, 0.0, 0.0, 0.0));
    let ink = |ink: Ink| match ink {
        Ink::Text => p.text,
        Ink::Text2 => p.text2,
        Ink::Text3 => p.text3,
        Ink::Accent => p.accent,
        Ink::OnAccent => p.on_accent,
        Ink::OnAccent2 => p.on_accent.alpha(0.78),
        Ink::Rgba(rgb, a) => Color::rgb(rgb).alpha(a as f32 / 255.0),
    };
    let fill = |fill: Fill| match fill {
        Fill::Raised => p.raised,
        Fill::Hover => p.hover,
        Fill::Pressed => p.text.alpha(0.12),
        Fill::Accent => p.accent,
        Fill::AccentHover => p.accent.alpha(0.85),
        Fill::AccentPressed => p.accent.alpha(0.7),
        Fill::Shade => p.shade,
        Fill::Divider => p.divider,
        Fill::Mark => p.text.alpha(0.5),
        Fill::Tip => p.tip,
        Fill::OnAccentWash => p.on_accent.alpha(0.18),
        Fill::AccentWash => p.accent.alpha(0.20),
        Fill::Rgb(rgb) => Color::rgb(rgb),
        Fill::Rgba(rgb, a) => Color::rgb(rgb).alpha(a as f32 / 255.0),
    };
    for (r, d) in &scene.items {
        if area.is_some_and(|a| !overlaps(*r, a)) && !matches!(d, Draw::Clip | Draw::Unclip) {
            continue;
        }
        match d {
            Draw::Card => pen.fill(*r, 0.0, p.bg),
            Draw::Rect { fill: f, radius } => pen.fill(*r, *radius, fill(*f)),
            Draw::Outline { ink: i, radius } => pen.stroke(*r, *radius, 1.0, ink(*i).alpha(0.6)),
            Draw::Text { text, font, ink: i, align } => pen.text(text, *font, *r, ink(*i), *align),
            Draw::Glyph { glyph, font, ink: i } => pen.glyph(*glyph, *font, *r, ink(*i)),
            Draw::Logo { key, bytes } => pen.image(key, bytes, *r),
            Draw::Icon { icon, ink: i } => pen.icon(*icon, *r, ink(*i)),
            Draw::Avatar { key, bytes } => pen.avatar(key, bytes, *r),
            Draw::Picture { key, bytes } => pen.picture(key, bytes, *r),
            Draw::Wash { rgb, alpha, reach, radius } => pen.wash(*r, *radius, Color::rgb(*rgb).alpha(*alpha as f32 / 255.0), *reach),
            Draw::Ring { rgb, alpha, width } => pen.ring(*r, *width, Color::rgb(*rgb).alpha(*alpha as f32 / 255.0)),
            Draw::Arc { rgb, alpha, width, from, to } => pen.arc(*r, *width, *from, *to, Color::rgb(*rgb).alpha(*alpha as f32 / 255.0)),
            Draw::Field { editor, font, caret } => pen.field(editor, *font, *r, [p.text, p.accent, p.on_accent], caret.then_some(p.text)),
            Draw::Clip => pen.clip(*r),
            Draw::Unclip => pen.unclip(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_fading_out_keeps_its_head_at_the_top_and_its_footer_at_the_foot() {
        // One pixel wide, a row's number in each byte: six rows, the last two the footer.
        let swap = Swap { pixels: (0u8..6).flat_map(|r| [r; 4]).collect(), size: (1, 6), foot: 2, since: Instant::now() };
        let at = |r, h| swap.row(r, 1, h).map(|p| p[0]);
        assert_eq!((0..6).map(|r| at(r, 6)).collect::<Vec<_>>(), (0u8..6).map(Some).collect::<Vec<_>>());
        assert_eq!((0..8).map(|r| at(r, 8)).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), Some(3), None, None, Some(4), Some(5)], "taller");
        assert_eq!((0..4).map(|r| at(r, 4)).collect::<Vec<_>>(), [Some(0), Some(1), Some(4), Some(5)], "shorter");
        assert_eq!(swap.row(0, 2, 6), None, "another width");
    }

    #[test]
    fn a_pixel_fades_from_the_old_to_the_new() {
        let (new, old) = ([10, 200, 0, 255], [250, 0, 255, 209]);
        assert_eq!(blend(new, old, 256), new);
        assert_eq!(blend(new, old, 0), old);
        assert_eq!(blend(new, old, 128), [130, 100, 127, 232]);
    }

    /// A movement ends, whatever the frames did.
    #[test]
    fn an_ease_ends_on_its_height() {
        let ago = |ms| Instant::now().checked_sub(Duration::from_millis(ms)).expect("up long enough");
        let late = Ease { from: 100.0, to: 400.7, since: ago(1000) };
        assert!(late.done() && late.at() == 400.7);
        let midway = Ease { from: 100.0, to: 400.7, since: ago(60) };
        assert!(!midway.done() && midway.at() > 100.0 && midway.at() < 400.7);
    }
}
