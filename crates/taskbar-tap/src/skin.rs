//! The taskbar icons' style, as the app chose it (`tap_proto::LOOK_MAGIC`): the colour of a part's
//! glyph, a picture in its place, and what the audio buttons are drawn as. The app decides all of it and draws the pictures; this only puts them on
//! (and takes them off), so a new style needs no new TAP.
//!
//! Nothing is added to the shell's tree: a colour is the `Foreground` of its text blocks (what was
//! there is kept, and given back), a picture is the brush of an icon's inner grid, a glyph hidden is
//! its content's opacity.

use std::cell::RefCell;
use std::sync::Mutex;

use windows_core::{IInspectable, IUnknown, Interface};

use crate::log::logf;
use crate::part::INNER_GRID;
use crate::tree::{children_of, descendants, named};
use crate::winrt::{IBorder, IDependencyObject, IFrameworkElement, ITextBlockStatics, TEXT_BLOCK};
use crate::{tree, xaml, xamlom};
use tap_proto::key;

/// The parts of the shell's a look dresses, by their prefix in the payload.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Network,
    Battery,
    Bell,
    Clock,
}

/// How one part looks; everything `None` or empty: as the shell has it.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Face {
    /// The glyph's colour (`AARRGGBB`; the clock's: its date line's).
    ink: Option<u32>,
    /// A picture in the middle of the icon, and its width in DIPs (the icon is widened to it).
    image: Option<(String, f64)>,
    /// The glyph is hidden: the picture says it all.
    hide: bool,
}

/// What the audio buttons are drawn as.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) enum Strip {
    /// One accent pill behind both (or bare glyphs, without an accent).
    #[default]
    Pill,
    /// The output a capsule filled to the volume with its number, the input bare.
    Level,
}

/// The audio buttons' look.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct StripSkin {
    pub(crate) kind: Strip,
    /// The glyphs' colour (`#AARRGGBB`), and the capsule's figures'.
    pub(crate) ink: String,
    pub(crate) text: String,
    /// The filled part of the capsule's, and the rest of it.
    pub(crate) fill: String,
    pub(crate) track: String,
}

#[derive(Clone, Default, PartialEq, Debug)]
struct Skin {
    faces: [Face; 4],
    strip: StripSkin,
    /// The pictures' pixels per DIP.
    scale: f64,
    light: bool,
}

static SKIN: Mutex<Option<Skin>> = Mutex::new(None);

fn hex(value: &str) -> Option<u32> {
    (value.len() == 8).then(|| u32::from_str_radix(value, 16).ok()).flatten()
}

fn parse(data: &str) -> Skin {
    let get = |k: &str| tap_proto::init_value(data, k);
    let face = |part: &str| {
        let of = |what: &str| get(&format!("{part}{what}"));
        Face {
            ink: of(key::LOOK_INK).as_deref().and_then(hex),
            image: of(key::LOOK_IMAGE).map(|path| (path, of(key::LOOK_WIDTH).and_then(|w| w.parse().ok()).unwrap_or(0.0))),
            hide: of(key::LOOK_HIDE).as_deref() == Some("1"),
        }
    };
    let colour = |k: &str| get(k).as_deref().and_then(hex).map_or_else(|| "#00000000".to_string(), |c| format!("#{c:08X}"));
    let kind = match get(key::LOOK_STRIP).as_deref() {
        Some("level") => Strip::Level,
        _ => Strip::Pill,
    };
    Skin {
        faces: [face(tap_proto::LOOK_NETWORK), face(tap_proto::LOOK_BATTERY), face(tap_proto::LOOK_BELL), face(tap_proto::LOOK_CLOCK)],
        strip: StripSkin {
            kind,
            ink: colour(key::LOOK_STRIP_INK),
            text: colour(key::LOOK_STRIP_TEXT),
            fill: colour(key::LOOK_STRIP_FILL),
            track: colour(key::LOOK_STRIP_TRACK),
        },
        scale: get(key::BADGE_SCALE).and_then(|v| v.parse().ok()).unwrap_or(1.0),
        light: get(key::LOOK_LIGHT).as_deref() == Some("1"),
    }
}

/// The app's look. Put on at once where it can be; the sweep does the rest, and keeps it on.
pub(crate) fn set(data: &str) {
    let skin = parse(data);
    let strip_changed = {
        let mut held = crate::lock(&SKIN);
        let before = held.as_ref().map(|s| s.strip.clone()).unwrap_or_default();
        let changed = before != skin.strip;
        // The look comes again each minute with the clock's picture: only news is worth a line.
        if changed {
            logf!("skin: the audio buttons as {:?}", skin.strip.kind);
        }
        *held = Some(skin);
        changed
    };
    if strip_changed {
        crate::redraw_strip();
    }
    if let Some(diagnostics) = crate::diagnostics() {
        unsafe {
            apply(&diagnostics);
            // The battery's picture follows at once.
            crate::battery::apply_look(&diagnostics);
        }
    }
    // The clock's tick puts the bell's picture on.
    crate::lifecycle::arm_clock_timer(1);
}

/// The audio buttons' look now.
pub(crate) fn strip() -> StripSkin {
    crate::lock(&SKIN).as_ref().map(|s| s.strip.clone()).unwrap_or_default()
}

fn face(part: Part) -> Face {
    crate::lock(&SKIN).as_ref().map(|s| s.faces[part as usize].clone()).unwrap_or_default()
}

/// The picture `part` wears in its middle, with its pixels per DIP.
pub(crate) fn picture(part: Part) -> Option<(String, f64)> {
    let skin = crate::lock(&SKIN);
    let skin = skin.as_ref()?;
    skin.faces[part as usize].image.as_ref().map(|(path, _)| (path.clone(), skin.scale))
}

/// The picture beside the clock's lines, its width in DIPs and its pixels per DIP.
pub(crate) fn clock_picture() -> Option<(String, f64, f64)> {
    let width = face(Part::Clock).image.map(|(_, w)| w).filter(|_| crate::clock::calendar())?;
    picture(Part::Clock).map(|(path, scale)| (path, width, scale))
}

// ---- Putting it on ----

/// A text block inked: what it had before (a brush of its own; `None`: nothing), the taskbar's
/// theme then, and the colour it wears (`None`: given back).
struct Inked {
    block: u64,
    before: Option<IInspectable>,
    light: bool,
    now: Option<u32>,
}

thread_local! {
    /// The XAML thread's objects.
    static INKED: RefCell<Vec<Inked>> = const { RefCell::new(Vec::new()) };
    /// A solid brush per colour.
    static BRUSHES: RefCell<Vec<(u32, IInspectable)>> = const { RefCell::new(Vec::new()) };
}

/// Contents hidden, and grids widened with their minimum width before.
static HIDDEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static WIDENED: Mutex<Vec<(u64, f64, f64)>> = Mutex::new(Vec::new());

fn brush(colour: u32) -> Option<IInspectable> {
    if let Some(brush) = BRUSHES.with(|b| b.borrow().iter().find(|(c, _)| *c == colour).map(|(_, b)| b.clone())) {
        return Some(brush);
    }
    let markup = format!(r##"<SolidColorBrush xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Color="#{colour:08X}"/>"##);
    let made = unsafe { xaml::load_xaml(&markup) }?;
    BRUSHES.with(|b| {
        let mut b = b.borrow_mut();
        // An accent dragged through its colours leaves many behind: only the last few are kept.
        if b.len() >= 24 {
            b.remove(0);
        }
        b.push((colour, made.clone()));
    });
    Some(made)
}

/// `TextBlock.ForegroundProperty`.
unsafe fn foreground() -> Option<IUnknown> {
    let statics = xaml::factory::<ITextBlockStatics>(TEXT_BLOCK)?;
    let mut dp: *mut core::ffi::c_void = core::ptr::null_mut();
    if statics.get_ForegroundProperty(&mut dp).is_err() || dp.is_null() {
        return None;
    }
    Some(IUnknown::from_raw(dp))
}

/// The brush set on `object` itself, if one is (not one inherited or styled).
unsafe fn own_brush(object: &IDependencyObject, dp: &IUnknown) -> Option<IInspectable> {
    let mut raw: *mut core::ffi::c_void = core::ptr::null_mut();
    if object.ReadLocalValue(dp.as_raw(), &mut raw).is_err() || raw.is_null() {
        return None;
    }
    let value = IInspectable::from_raw(raw);
    value.GetRuntimeClassName().is_ok_and(|n| n.to_string().contains("Brush")).then_some(value)
}

/// Colour the text of `block`, or give it back what it had (`None`). Written only when it differs:
/// what the shell wrote over it since is what is given back.
///
/// # Safety
/// XAML UI thread only.
unsafe fn ink(diagnostics: &xamlom::IXamlDiagnostics, block: u64, colour: Option<u32>, light: bool) {
    // Taken out: a message pumped inside a XAML call can come back here.
    let at = INKED.with(|m| {
        let mut m = m.borrow_mut();
        m.iter().position(|i| i.block == block).map(|at| m.remove(at))
    });
    if at.is_none() && colour.is_none() {
        return;
    }
    let (Some(object), Some(dp)) = (xaml::element::<IDependencyObject>(diagnostics, block), foreground()) else { return };
    let same = |a: &IInspectable, b: &IInspectable| match (a.cast::<IUnknown>(), b.cast::<IUnknown>()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    let entry = match (at, colour) {
        (at, Some(colour)) => {
            let Some(ours) = brush(colour) else { return };
            let own = own_brush(&object, &dp);
            let worn = own.as_ref().is_some_and(|own| same(own, &ours));
            // What is there and not of ours is the shell's.
            let entry = match at {
                Some(old) => {
                    let last = old.now.and_then(brush);
                    let shells = !worn && !own.as_ref().zip(last.as_ref()).is_some_and(|(own, last)| same(own, last));
                    if shells && old.now.is_some() { Inked { block, before: own, light, now: Some(colour) } } else { Inked { now: Some(colour), ..old } }
                }
                None => Inked { block, before: own, light, now: Some(colour) },
            };
            if !worn {
                let hr = object.SetValue(dp.as_raw(), ours.as_raw());
                if hr.is_err() {
                    logf!("skin: a glyph's colour was refused: 0x{:08x}", hr.0);
                    return;
                }
            }
            entry
        }
        (Some(old), None) => {
            if old.now.is_none() && old.light == light {
                old
            } else {
                match &old.before {
                    None => {
                        let _ = object.ClearValue(dp.as_raw());
                        return;
                    }
                    Some(before) if old.light == light => {
                        let _ = object.SetValue(dp.as_raw(), before.as_raw());
                        Inked { now: None, ..old }
                    }
                    // The theme changed since: that brush was the other theme's.
                    Some(_) => {
                        let Some(plain) = brush(if light { 0xE400_0000 } else { 0xFFFF_FFFF }) else { return };
                        let _ = object.SetValue(dp.as_raw(), plain.as_raw());
                        Inked { block, before: Some(plain), light, now: None }
                    }
                }
            }
        }
        (None, None) => return,
    };
    INKED.with(|m| m.borrow_mut().push(entry));
}

/// The plain text blocks under `root`: its glyphs.
fn glyphs_of(root: u64) -> Vec<u64> {
    descendants(root).into_iter().filter(|h| tree::type_of(*h).as_deref() == Some(TEXT_BLOCK)).collect()
}

/// The icons of each part found now.
unsafe fn icons(diagnostics: &xamlom::IXamlDiagnostics) -> Vec<(Part, u64)> {
    let mut all: Vec<(Part, u64)> = crate::network::icons(diagnostics).into_iter().map(|i| (Part::Network, i)).collect();
    all.extend(crate::battery::icons().into_iter().map(|i| (Part::Battery, i)));
    all.extend(crate::clock::own_bells().into_iter().map(|i| (Part::Bell, i)));
    all
}

/// Have the parts look as asked: colours, hidden glyphs and room (the battery's picture is
/// put on with its badge). Asked at each sweep: written only where
/// it differs.
///
/// # Safety
/// XAML UI thread only.
pub(crate) unsafe fn apply(diagnostics: &xamlom::IXamlDiagnostics) {
    if !crate::live() {
        return;
    }
    let Some(skin) = crate::lock(&SKIN).clone() else { return };
    INKED.with(|m| m.borrow_mut().retain(|i| tree::type_of(i.block).is_some()));
    let icons = icons(diagnostics);
    let mut wanted: Vec<(u64, u32)> = Vec::new();
    let mut moved = false;
    for &(part, icon) in &icons {
        let face = &skin.faces[part as usize];
        if let Some(colour) = face.ink {
            wanted.extend(glyphs_of(icon).into_iter().map(|b| (b, colour)));
        }
        let Some(grid) = named(icon, INNER_GRID) else { continue };
        let picture = picture(part);
        hide(diagnostics, &children_of(grid), face.hide && picture.is_some());
        moved |= widen(diagnostics, grid, if picture.is_some() { face.image.as_ref().map_or(0.0, |(_, w)| *w) } else { 0.0 });
    }
    if let Some(colour) = skin.faces[Part::Clock as usize].ink.filter(|_| crate::clock::calendar()) {
        wanted.extend(crate::clock::date_blocks().into_iter().map(|b| (b, colour)));
    }
    // What is no longer asked for is given back.
    let gone: Vec<u64> = INKED.with(|m| m.borrow().iter().map(|i| i.block).filter(|b| !wanted.iter().any(|(w, _)| w == b)).collect());
    for block in gone {
        ink(diagnostics, block, None, skin.light);
    }
    for (block, colour) in wanted {
        ink(diagnostics, block, Some(colour), skin.light);
    }
    // An icon view since reused for another indicator gets its glyph and its width back.
    let worn: Vec<u64> = icons.iter().filter_map(|(_, i)| named(*i, INNER_GRID)).collect();
    let stale: Vec<u64> = crate::lock(&HIDDEN).iter().copied().filter(|h| !tree::parent_of(*h).is_some_and(|p| worn.contains(&p))).collect();
    hide(diagnostics, &stale, false);
    let stale: Vec<u64> = crate::lock(&WIDENED).iter().map(|(g, ..)| *g).filter(|g| !worn.contains(g)).collect();
    for grid in stale {
        moved |= widen(diagnostics, grid, 0.0);
    }
    if moved {
        // The icons moved: the rects the app keeps are out of date.
        crate::ipc::forget_part_rects();
    }
}

/// Have an icon's inner `grid` wear `picture` in its middle, or no picture of `owner`'s.
///
/// # Safety
/// XAML UI thread only.
pub(crate) unsafe fn wear_picture(diagnostics: &xamlom::IXamlDiagnostics, grid: u64, owner: &'static str, picture: Option<&(String, f64)>) {
    crate::part::set_grid_brush(diagnostics, grid, owner, picture.map_or("", |(path, _)| path), || {
        let (path, scale) = picture?;
        crate::part::image_brush(path, *scale, ("Center", "Center"), (0.5, 0.5), 0.0)
    });
}

/// Hide `contents` (kept in place, so nothing moves), or show those hidden.
unsafe fn hide(diagnostics: &xamlom::IXamlDiagnostics, contents: &[u64], hidden: bool) {
    for &content in contents {
        let was = crate::lock(&HIDDEN).contains(&content);
        if was == hidden {
            continue;
        }
        xaml::set_opacity(diagnostics, content, if hidden { 0.0 } else { 1.0 });
        let mut list = crate::lock(&HIDDEN);
        list.retain(|h| *h != content && tree::type_of(*h).is_some());
        if hidden {
            list.push(content);
        }
    }
}

/// Have `grid` at least `width` DIPs wide (0: as it was). Whether it changed.
unsafe fn widen(diagnostics: &xamlom::IXamlDiagnostics, grid: u64, width: f64) -> bool {
    let held = crate::lock(&WIDENED).iter().find(|(g, ..)| *g == grid).copied();
    if held.map_or(0.0, |(_, w, _)| w) == width {
        return false;
    }
    let Some(framework) = xaml::element::<IFrameworkElement>(diagnostics, grid) else { return false };
    let before = held.map_or_else(
        || {
            let mut min = 0.0;
            let _ = framework.get_MinWidth(&mut min);
            min
        },
        |(.., before)| before,
    );
    let _ = framework.put_MinWidth(width.max(before));
    let mut widened = crate::lock(&WIDENED);
    widened.retain(|(g, ..)| *g != grid && tree::type_of(*g).is_some());
    if width > 0.0 {
        widened.push((grid, width, before));
    }
    true
}

/// Everything as the shell had it (a revert). The look is kept for a re-apply by the same app.
///
/// # Safety
/// XAML UI thread only.
pub(crate) unsafe fn restore(diagnostics: &xamlom::IXamlDiagnostics) {
    let light = crate::lock(&SKIN).as_ref().is_some_and(|s| s.light);
    for block in INKED.with(|m| m.borrow().iter().map(|i| i.block).collect::<Vec<_>>()) {
        ink(diagnostics, block, None, light);
    }
    INKED.with(|m| m.borrow_mut().clear());
    let hidden = crate::lock(&HIDDEN).clone();
    hide(diagnostics, &hidden, false);
    // Out of the lock first: a `for` over it would hold it through the loop, and `widen` takes it.
    let widened = crate::lock(&WIDENED).clone();
    for (grid, ..) in widened {
        widen(diagnostics, grid, 0.0);
    }
}

/// The look forgotten (the app that asked for it is gone).
pub(crate) fn forget() {
    *crate::lock(&SKIN) = None;
}

pub(crate) fn keep() -> Option<String> {
    crate::lock(&LAST).clone()
}

/// The payload last taken, so a re-apply for the same app can say it again.
static LAST: Mutex<Option<String>> = Mutex::new(None);

/// [`set`], remembered.
pub(crate) fn take(data: &str) {
    *crate::lock(&LAST) = Some(data.to_string());
    set(data);
}

// ---- The volume in the output button ----

/// 0..=100; more: nothing to show (muted, or no output).
static LEVEL: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(NO_LEVEL);
const NO_LEVEL: usize = usize::MAX;

/// The capsule's fill at `level`: a brush cut hard where the volume ends.
pub(crate) fn level_brush(skin: &StripSkin, level: Option<u8>) -> String {
    let at = f64::from(level.unwrap_or(0).min(100)) / 100.0;
    format!(
        r#"<LinearGradientBrush xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" StartPoint="0,0" EndPoint="1,0"><GradientStop Offset="{at:.3}" Color="{}"/><GradientStop Offset="{at:.3}" Color="{}"/></LinearGradientBrush>"#,
        skin.fill, skin.track
    )
}

/// The capsule's figures at `level`.
pub(crate) fn level_text(level: Option<u8>) -> String {
    level.map_or_else(String::new, |l| l.min(100).to_string())
}

pub(crate) fn level() -> Option<u8> {
    u8::try_from(LEVEL.load(core::sync::atomic::Ordering::SeqCst)).ok().filter(|l| *l <= 100)
}

/// The volume moved: the capsule follows in place (properties of elements of ours, no structure).
pub(crate) fn set_level(value: usize) {
    if LEVEL.swap(value, core::sync::atomic::Ordering::SeqCst) == value {
        return;
    }
    if let Some(diagnostics) = crate::diagnostics() {
        unsafe { show_level(&diagnostics) };
    }
}

unsafe fn show_level(diagnostics: &xamlom::IXamlDiagnostics) {
    let skin = strip();
    if skin.kind != Strip::Level || !crate::live() {
        return;
    }
    let (Some(capsule), Some(figures)) = (tree::newest(tree::find_by_name(crate::decorate::LEVEL)), tree::newest(tree::find_by_name(crate::decorate::LEVEL_TEXT))) else { return };
    if let (Some(border), Some(fill)) = (xaml::element::<IBorder>(diagnostics, capsule), xaml::load_xaml(&level_brush(&skin, level()))) {
        let _ = border.put_Background(fill.as_raw());
    }
    xaml::set_text(diagnostics, figures, &level_text(level()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_reads_back_and_an_empty_one_is_the_shells() {
        let data = tap_proto::encode_init([
            ("strip", "level".to_string()),
            ("strip_fill", "FF102030".to_string()),
            ("net_ink", "FF7CC0FF".to_string()),
            ("bell_image", r"C:\a b\x.png".to_string()),
            ("bell_width", "28".to_string()),
            ("bell_hide", "1".to_string()),
        ]);
        let skin = parse(&data);
        assert_eq!(skin.strip.kind, Strip::Level);
        assert_eq!(skin.strip.fill, "#FF102030");
        assert_eq!(skin.faces[0].ink, Some(0xFF7C_C0FF));
        assert_eq!(skin.faces[2].image, Some((r"C:\a b\x.png".to_string(), 28.0)));
        assert!(skin.faces[2].hide && !skin.faces[1].hide);
        assert_eq!(parse("").faces[0], Face::default());
        assert_eq!(parse("").strip.kind, Strip::Pill);
    }

    #[test]
    fn the_capsule_fills_to_the_volume_and_empties_when_muted() {
        let skin = StripSkin { fill: "#FF000001".into(), track: "#FF000002".into(), ..Default::default() };
        assert!(level_brush(&skin, Some(58)).contains(r#"Offset="0.580""#));
        assert!(level_brush(&skin, None).contains(r#"Offset="0.000""#));
        assert_eq!((level_text(Some(58)), level_text(None)), ("58".into(), String::new()));
    }
}
