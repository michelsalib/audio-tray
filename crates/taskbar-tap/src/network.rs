//! Windows' network icon: where audio-tray's network panel opens from (`network=1` in the init
//! data).
//!
//! As for the battery beside it in the Quick Settings button, the TAP only says when the pointer is
//! over the network's part (`WM_TASKBAR_NETWORK_HOVER`) and the app's mouse hook takes its click.
//! That part is all the shell's plate lights: with the volume icon hidden the network is alone on it,
//! and the strips either side of the icon are its own (a click on one used to open Quick Settings as
//! well). With the volume there, the part is the icon alone and the rest stays the shell's.
//!
//! Under the pointer the shell's plate lights by itself; while the panel is open and the pointer is
//! elsewhere, the icon's grid wears a plate of the same shape, stretched over the strips by a
//! negative margin given back as padding, so nothing moves.
//!
//! The shell reuses an icon view for another indicator by changing its text, so which one is the
//! network is read each time.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use crate::log::logf;
use crate::part::{offset_in, SavedGrid, GLYPH_BLOCK, ICON, ICON_GRID, PLATE, PLATE_GAP, QUICK_SETTINGS};
use crate::tree::{descendants, named};
use crate::winrt::{IFrameworkElement, IGrid2, Thickness};
use crate::{tree, xaml, xamlom};

const WHO: &str = "network";

static ENABLED: AtomicBool = AtomicBool::new(false);
/// Turned off while its plate stands: [`wire`] takes it off at the next sweep (this runs off the
/// XAML thread).
static UNPLATE_PENDING: AtomicBool = AtomicBool::new(false);
/// Quick Settings buttons that already have the handlers.
static WIRED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// The pointer is on the network icon.
static OVER: AtomicBool = AtomicBool::new(false);
/// [`PART`] was measured since the pointer came in (found or not).
static MEASURED: AtomicBool = AtomicBool::new(false);
/// How many more moves read the plate's look, of [`LOOKS_TAKEN`] as the pointer comes on the icon.
static LOOKS: AtomicU32 = AtomicU32::new(0);
const LOOKS_TAKEN: u32 = 8;
/// Where the network's part is across its button, in DIPs, measured as the pointer comes in.
static PART: Mutex<Option<(f64, f64)>> = Mutex::new(None);
/// Icon grids made plates.
static PLATES: Mutex<Vec<Plate>> = Mutex::new(Vec::new());

/// Network icons pulled to their button's left edge ([`tighten`]): how far, and their margin before.
static PULLED: Mutex<Vec<(u64, f64, Thickness)>> = Mutex::new(Vec::new());
/// The most one is pulled: a button pads its first icon by 4 DIPs.
const PULL_MAX: f64 = 6.0;

/// An icon's grid made a plate: how far it goes past the icon either side, and what it held before.
#[derive(Clone, Copy)]
struct Plate {
    icon: u64,
    reach: (f64, f64),
    grid: SavedGrid,
    padding: Thickness,
}

pub fn set_enabled(on: bool) {
    if ENABLED.swap(on, Ordering::SeqCst) != on {
        logf!("network: {}", if on { "clicks open audio-tray's network panel" } else { "left to the shell" });
        UNPLATE_PENDING.store(!on, Ordering::SeqCst);
    }
}

/// Whether a click on the icon is ours: asked for, the TAP live, and the app there to take it.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::SeqCst) && crate::live() && crate::ipc::receiver_present()
}

/// Each Quick Settings button with its icon views, the battery's left out; worked out once per
/// version of the tree, as the battery's are.
fn views() -> Vec<(u64, Vec<u64>)> {
    type Found = (u64, Vec<(u64, Vec<u64>)>);
    static FOUND: Mutex<Found> = Mutex::new((u64::MAX, Vec::new()));
    let version = tree::version();
    let mut found = crate::lock(&FOUND);
    if found.0 != version {
        let of = |section: u64| {
            let battery = crate::battery::battery_of(section);
            descendants(section).into_iter().filter(|h| tree::type_of(*h).as_deref() == Some(ICON) && Some(*h) != battery).collect()
        };
        *found = (version, tree::find_by_name(QUICK_SETTINGS).into_iter().map(|s| (s, of(s))).collect());
    }
    found.1.clone()
}

/// Whether icon view `icon` shows the network now: a glyph, and not one of the volume's.
///
/// # Safety
/// XAML UI thread only.
unsafe fn is_network(diagnostics: &xamlom::IXamlDiagnostics, icon: u64) -> bool {
    let glyphs: String = descendants(icon)
        .into_iter()
        .filter(|h| tree::name_of(*h).as_deref() == Some(GLYPH_BLOCK))
        .filter_map(|h| xaml::text_of(diagnostics, h))
        .collect();
    shows_network(&glyphs)
}

fn shows_network(glyphs: &str) -> bool {
    !glyphs.trim().is_empty() && !glyphs.contains(crate::decorate::VOLUME_GLYPHS)
}

/// The network icons (the main taskbar's, as a rule).
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn icons(diagnostics: &xamlom::IXamlDiagnostics) -> Vec<u64> {
    if !ENABLED.load(Ordering::SeqCst) {
        return Vec::new();
    }
    views().into_iter().filter_map(|(_, views)| views.into_iter().find(|v| unsafe { is_network(diagnostics, *v) })).collect()
}

/// Nothing left to wire, or to take off.
pub fn settled() -> bool {
    if !ENABLED.load(Ordering::SeqCst) {
        return !UNPLATE_PENDING.load(Ordering::SeqCst);
    }
    let wired = crate::lock(&WIRED).clone();
    views().iter().all(|(section, _)| wired.contains(section))
}

/// Wire every button not yet done.
///
/// # Safety
/// XAML UI thread only, behind the wiring gate.
pub unsafe fn wire(diagnostics: &xamlom::IXamlDiagnostics) {
    if !ENABLED.load(Ordering::SeqCst) {
        if UNPLATE_PENDING.swap(false, Ordering::SeqCst) {
            restore(diagnostics);
        }
        return;
    }
    // Elements gone from the tree (a taskbar rebuilt) are forgotten: their handles can come back.
    crate::lock(&WIRED).retain(|h| tree::type_of(*h).is_some());
    crate::lock(&PLATES).retain(|p| tree::type_of(p.icon).is_some());
    for (section, _) in views() {
        if crate::lock(&WIRED).contains(&section) {
            continue;
        }
        crate::lock(&WIRED).push(section);
        let wired = crate::interact::attach_network(diagnostics, section);
        logf!("network: the Quick Settings button 0x{section:x} {}", if wired { "follows the pointer" } else { "could not follow the pointer" });
    }
}

/// Where the network is in its button, in DIPs across it.
struct Place {
    icon: u64,
    plate: u64,
    /// The icon, from and to.
    at: (f64, f64),
    /// The shell's plate, from and to; `None` when another icon (the volume's) is on it too.
    lit: Option<(f64, f64)>,
}

/// Whether the shell or audio-tray has `icon` (or the slot around it) collapsed.
///
/// # Safety
/// XAML UI thread only.
unsafe fn collapsed(diagnostics: &xamlom::IXamlDiagnostics, icon: u64, section: u64) -> bool {
    let mut at = icon;
    for _ in 0..8 {
        if at == section {
            return false;
        }
        let mut visibility = 0i32;
        if let Some(element) = xaml::element::<crate::winrt::IUIElement>(diagnostics, at) {
            // `Visibility.Collapsed`.
            if element.get_Visibility(&mut visibility).is_ok() && visibility == 1 {
                return true;
            }
        }
        let Some(parent) = tree::parent_of(at) else { return false };
        at = parent;
    }
    false
}

/// Where the network is in `section` now; `None` when it is not found, or not laid out.
///
/// # Safety
/// XAML UI thread only.
unsafe fn place(diagnostics: &xamlom::IXamlDiagnostics, section: u64) -> Option<Place> {
    let views = views().into_iter().find(|(s, _)| *s == section)?.1;
    let icon = views.iter().copied().find(|v| is_network(diagnostics, *v))?;
    let plate = named(section, PLATE)?;
    let span = |h: u64| {
        let (x, w) = (offset_in(diagnostics, h, section)?, xaml::actual_width(diagnostics, h)?);
        (w > 0.0).then_some((x, x + w))
    };
    let at = span(icon)?;
    let alone = views.iter().all(|v| *v == icon || collapsed(diagnostics, *v, section));
    // The battery left to the shell shares the plate: the button is not split, nor is the network alone.
    let split = crate::battery::battery_of(section).is_none_or(crate::battery::is_split);
    let lit = if alone && split { span(plate).filter(|l| l.0 <= at.0 + 0.5 && l.1 >= at.1 - PLATE_GAP) } else { None };
    Some(Place { icon, plate, at, lit })
}

/// Take up the button's own padding left of the network, alone in it: added to the room in the icon
/// itself, it set the network apart from the microphone. The plate still starts where it did. Back
/// where the shell had it with the volume icon. Once a sweep, as [`crate::battery::tighten`].
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn tighten(diagnostics: &xamlom::IXamlDiagnostics) {
    if !crate::live() {
        return;
    }
    crate::lock(&PULLED).retain(|(icon, ..)| tree::type_of(*icon).is_some());
    let mut keep = Vec::new();
    for (section, icons) in views() {
        let Some(place) = place(diagnostics, section) else {
            // Not drawn for a moment (its glyph changing): left where it is.
            keep.extend(icons);
            continue;
        };
        if place.lit.is_none() {
            continue;
        }
        keep.push(place.icon);
        if place.at.0 < 0.5 || crate::lock(&PULLED).iter().any(|(icon, ..)| *icon == place.icon) {
            continue;
        }
        let Some(framework) = xaml::element::<IFrameworkElement>(diagnostics, place.icon) else { continue };
        let mut margin = Thickness::default();
        let by = place.at.0.min(PULL_MAX);
        if framework.get_Margin(&mut margin).is_err() || framework.put_Margin(Thickness { left: margin.left - by, ..margin }).is_err() {
            continue;
        }
        crate::lock(&PULLED).push((place.icon, by, margin));
        logf!("network: {by:.1} closer to its button's edge");
        crate::ipc::forget_part_rects();
    }
    let gone: Vec<u64> = crate::lock(&PULLED).iter().map(|(icon, ..)| *icon).filter(|i| !keep.contains(i)).collect();
    for icon in gone {
        let_go(diagnostics, icon);
    }
}

/// Put a pulled icon's margin back.
///
/// # Safety
/// XAML UI thread only.
unsafe fn let_go(diagnostics: &xamlom::IXamlDiagnostics, icon: u64) {
    let held = {
        let mut pulled = crate::lock(&PULLED);
        pulled.iter().position(|(i, ..)| *i == icon).map(|at| pulled.remove(at))
    };
    if let Some((_, by, margin)) = held {
        if let Some(framework) = xaml::element::<IFrameworkElement>(diagnostics, icon) {
            let _ = framework.put_Margin(margin);
        }
        logf!("network: back {by:.1} from its button's edge");
        crate::ipc::forget_part_rects();
    }
}

/// Where the network ends in `section`, in DIPs across it, when it is the only icon before the
/// battery's plate (the volume icon hidden), `Some(None)` when it is not; `None`: not known now.
///
/// # Safety
/// XAML UI thread only.
pub(crate) unsafe fn ends_alone(diagnostics: &xamlom::IXamlDiagnostics, section: u64) -> Option<Option<f64>> {
    place(diagnostics, section).map(|p| p.lit.map(|_| p.at.1))
}

/// The pointer in a Quick Settings button, `x` DIPs across it (`None`: it left). `entered`: the
/// network's part is measured again (it moves when an icon beside it comes or goes).
pub fn section_pointer(section: u64, x: Option<f64>, entered: bool) {
    let Some(diagnostics) = crate::diagnostics() else { return };
    // Once as it comes in, found or not: every move over the button comes through here.
    if entered || !MEASURED.swap(true, Ordering::SeqCst) {
        MEASURED.store(true, Ordering::SeqCst);
        // Alone, everything up to the battery's plate: the button's own edge strip too, which lights
        // the plate as well.
        let part = unsafe { place(&diagnostics, section) }.map(|p| p.lit.map_or(p.at, |lit| (f64::MIN, lit.1 + PLATE_GAP / 2.0)));
        *crate::lock(&PART) = part;
    }
    let part = *crate::lock(&PART);
    let over = enabled() && part.zip(x).is_some_and(|((from, to), x)| x >= from && x < to);
    if over && !OVER.load(Ordering::SeqCst) {
        LOOKS.store(LOOKS_TAKEN, Ordering::SeqCst);
    }
    if over && LOOKS.try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1)).is_ok() {
        // The shell's plate as it lights now: worn while the panel is open. The first moves only, by
        // which it has lit.
        if let Some(look) = named(section, PLATE).and_then(|plate| unsafe { crate::part::plate_look(&diagnostics, plate) }) {
            crate::part::remember_look(WHO, &look);
        }
    }
    if over != OVER.swap(over, Ordering::SeqCst) {
        crate::ipc::send_network_hover(over);
        unsafe { light(&diagnostics) };
    }
}

/// The icon lit while the panel is open; under the pointer the shell's own plate lights it.
///
/// # Safety
/// XAML UI thread only.
unsafe fn light(diagnostics: &xamlom::IXamlDiagnostics) {
    let open = crate::clock::open_panel() == tap_proto::OPEN_NETWORK && enabled();
    if open {
        for (section, _) in views() {
            if let Some(place) = place(diagnostics, section) {
                plate(diagnostics, &place);
            }
        }
    }
    let over = OVER.load(Ordering::SeqCst);
    let look = if open && !over { crate::part::open_look(WHO) } else { None };
    let plates = crate::lock(&PLATES).clone();
    for plate in plates {
        // A view since reused for another indicator stays bare.
        let look = look.as_ref().filter(|_| is_network(diagnostics, plate.icon));
        crate::part::wear(diagnostics, plate.grid.grid, look);
    }
}

/// Make the icon's grid a plate, the shape and the place of the shell's where the network is alone
/// on it (again when that changes: the volume icon hidden or back).
///
/// # Safety
/// XAML UI thread only.
unsafe fn plate(diagnostics: &xamlom::IXamlDiagnostics, place: &Place) {
    let reach = place.lit.map_or((0.0, 0.0), |lit| ((place.at.0 - lit.0).max(0.0), (lit.1 - place.at.1).max(0.0)));
    let old = {
        let mut plates = crate::lock(&PLATES);
        match plates.iter().position(|p| p.icon == place.icon) {
            Some(at) if (plates[at].reach.0 - reach.0).abs() < 0.5 && (plates[at].reach.1 - reach.1).abs() < 0.5 => return,
            Some(at) => Some(plates.remove(at)),
            None => None,
        }
    };
    if let Some(old) = old {
        put_back(diagnostics, &old);
    }
    let Some(grid) = named(place.icon, ICON_GRID) else { return };
    let (Some(to_plate), Some(padded)) = (crate::part::to_plate(diagnostics, grid), xaml::element::<IGrid2>(diagnostics, grid)) else { return };
    let mut padding = Thickness::default();
    if padded.get_Padding(&mut padding).is_err() {
        return;
    }
    let (margin, radius, edge) = crate::part::plate_shape(diagnostics, place.plate);
    let inset = Thickness { left: -reach.0, top: margin.top, right: -reach.1, bottom: margin.bottom };
    let saved = crate::part::make_plate(to_plate, inset, radius, edge);
    let _ = padded.put_Padding(Thickness { left: padding.left + reach.0, right: padding.right + reach.1, ..padding });
    crate::part::dress_like_plate(diagnostics, place.plate, &[grid]);
    logf!("network: its plate reaches {:.1} and {:.1} past the icon", reach.0, reach.1);
    crate::lock(&PLATES).push(Plate { icon: place.icon, reach, grid: saved, padding });
}

/// Put one icon's grid back as it was.
///
/// # Safety
/// XAML UI thread only.
unsafe fn put_back(diagnostics: &xamlom::IXamlDiagnostics, plate: &Plate) {
    if let Some(padded) = xaml::element::<IGrid2>(diagnostics, plate.grid.grid) {
        let _ = padded.put_Padding(plate.padding);
    }
    crate::part::restore_grid(diagnostics, &plate.grid);
}

/// audio-tray opened, swapped or closed a panel.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn panel_changed(diagnostics: &xamlom::IXamlDiagnostics) {
    if ENABLED.load(Ordering::SeqCst) {
        light(diagnostics);
    }
}

/// Every icon as the shell had it (a revert, or turned off).
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn restore(diagnostics: &xamlom::IXamlDiagnostics) {
    let plates = std::mem::take(&mut *crate::lock(&PLATES));
    for plate in plates {
        put_back(diagnostics, &plate);
    }
    let pulled: Vec<u64> = crate::lock(&PULLED).iter().map(|(icon, ..)| *icon).collect();
    for icon in pulled {
        let_go(diagnostics, icon);
    }
    OVER.store(false, Ordering::SeqCst);
    MEASURED.store(false, Ordering::SeqCst);
    *crate::lock(&PART) = None;
}

#[cfg(test)]
mod tests {
    use super::shows_network;

    #[test]
    fn the_volume_and_an_icon_not_drawn_yet_are_not_the_network() {
        assert!(shows_network("\u{E701}") && shows_network("\u{E839}") && shows_network("\u{E871}\u{E701}"));
        assert!(!shows_network("\u{E995}") && !shows_network("") && !shows_network(" "));
    }
}
