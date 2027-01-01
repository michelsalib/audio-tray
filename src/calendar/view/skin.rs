//! The pictures the taskbar's icon styles put on Windows' own icons (`crate::tray::look` picks which,
//! the TAP shows them): each a PNG file of its own, drawn once per colour and scale, as the badges.

use super::*;
use crate::icons::IconId;

type Rgb = [u8; 3];

/// What a picture is drawn from: a device's icon, or a glyph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    Icon(IconId),
    Glyph(char),
}

/// A battery's ring's size, in DIPs.
const RING: f32 = 22.0;

fn colour([r, g, b]: Rgb) -> Color {
    Color(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

fn hex([r, g, b]: Rgb) -> String {
    format!("{r:02x}{g:02x}{b:02x}")
}

/// The picture `name`, `w`×`h` DIPs, drawn by `draw` at the taskbar's scale: a file made once.
/// `name` holds all that changes what it looks like.
fn file(name: &str, (w, h): (f32, f32), draw: impl FnOnce(&paint::Pen)) -> Option<Badge> {
    let dpi = badge::taskbar_dpi();
    let path = folder()?.join(format!("{name}-{dpi}.png"));
    if !path.exists() {
        let scale = dpi as f32 / 96.0;
        let size = ((w * scale).round() as u32, (h * scale).round() as u32);
        let drawn = Gfx::new().and_then(|mut gfx| {
            gfx.frame(size, scale, |pen| {
                pen.clear(Color(0.0, 0.0, 0.0, 0.0));
                draw(pen);
            })?;
            gfx.save_png(&path)
        });
        if let Err(e) = drawn {
            eprintln!("taskbar: could not draw the picture {name} ({e:#})");
            return None;
        }
    }
    Some((path.to_string_lossy().into_owned(), w.round() as u32, dpi))
}

/// Where the pictures are kept. Emptied first when it holds many (accents tried, levels gone by).
fn folder() -> Option<std::path::PathBuf> {
    const KEPT: usize = 400;
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("audio-tray").join("icons");
    std::fs::create_dir_all(&dir).ok()?;
    static CHECKED: std::sync::Once = std::sync::Once::new();
    CHECKED.call_once(|| {
        let files: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten().collect();
        if files.len() > KEPT {
            files.iter().for_each(|f| drop(std::fs::remove_file(f.path())));
        }
    });
    Some(dir)
}

fn mark(pen: &paint::Pen, mark: Mark, at: R, c: Color) {
    match mark {
        Mark::Icon(icon) => pen.icon(icon, at, c),
        Mark::Glyph(glyph) => pen.glyph(glyph, paint::Font::IconTiny, at, c),
    }
}

/// A battery's level as a ring round its device's mark, a red dot on its shoulder when `low`.
pub fn level_ring(level: u8, tone: Rgb, device: Mark, ink: Rgb, low: bool) -> Option<Badge> {
    file(&format!("ring2-{level}-{device:?}-{}-{}{}", hex(tone), hex(ink), if low { "-low" } else { "" }).replace(['(', ')', '\'', '{', '}', '\\'], ""), (RING, RING), |pen| {
        let r = R::new(1.0, 1.0, RING - 2.0, RING - 2.0);
        pen.ring(r, 1.5, colour(ink).alpha(0.22));
        pen.arc(r, 1.5, 0.0, (level as f32 / 100.0).clamp(0.04, 1.0), colour(tone));
        mark(pen, device, R::new(RING / 2.0 - 6.0, RING / 2.0 - 6.0, 12.0, 12.0), colour(ink));
        if low {
            pen.fill(R::new(RING - 7.0, 0.0, 7.0, 7.0), 3.5, colour(scene::RED));
        }
    })
}

/// The month of `day` as a page's band has it: short, in capitals ("JAN", "JANV").
pub fn month_label(day: i32) -> String {
    super::locale::format(day, "MMM").trim_end_matches('.').chars().take(4).collect::<String>().to_uppercase()
}

/// A calendar's page: the month on its `band`, today's number under it.
pub fn page(day: u16, month: &str, (band, band_ink): (Rgb, Rgb), paper: Rgb, ink: Rgb) -> Option<Badge> {
    const W: f32 = 24.0;
    const H: f32 = tap_proto::PAGE_H as f32;
    const BAND: f32 = 9.5;
    file(&format!("page5-{day}-{month}-{}-{}-{}-{}", hex(band), hex(band_ink), hex(paper), hex(ink)), (W, H), |pen| {
        // The band only as far as the paper's straight sides: none of it shows at the lower corners.
        pen.fill(R::new(0.0, 0.0, W, BAND + 3.0), 3.0, colour(band));
        pen.fill(R::new(0.0, BAND, W, H - BAND), 3.0, colour(paper));
        pen.fill(R::new(0.0, BAND, W, 4.0), 0.0, colour(paper));
        pen.text(month, paint::Font::Micro, R::new(0.0, 0.0, W, BAND), colour(band_ink), paint::Align::Center);
        pen.text(&day.to_string(), paint::Font::CaptionStrong, R::new(0.0, BAND - 0.5, W, H - BAND), colour(ink), paint::Align::Center);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dev: `cargo test --features dev -- --ignored the_pictures_drawn` draws some to look at.
    #[test]
    #[ignore]
    fn the_pictures_drawn() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        for (day, month) in [(1, "JANV"), (28, "SEPT")] {
            println!("{:?}", page(day, month, ([0xFF, 0xBE, 0x72], [0x14, 0x21, 0x2A]), [0xFF; 3], [0x1B; 3]));
        }
        for level in [99, 15] {
            println!("{:?}", level_ring(level, [0x7D, 0xDB, 0x70], Mark::Glyph('\u{E7F8}'), [0xFF; 3], level < 20));
        }
    }
}
