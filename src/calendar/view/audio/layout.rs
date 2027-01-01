//! Pure layout and hit-testing for the audio card's body: [`Elem`]s placed as [`LaidElem`]s by
//! [`build_view`], its height, and what a mouse coordinate hits. The output's volume on a wide tile,
//! the microphone's beside what plays, the call, then the apps as upright sliders. Its footer is every
//! card's ([`super::super::scene`]). No Win32 or pixel buffers here, so it stays unit-testable.

use super::model::{Fit, Model};
use super::theme::*;
use crate::audio::Flow;

/// Apps side by side in the mixer.
pub(super) const ACROSS: usize = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Elem {
    /// The ground of what follows it, no colour of its own.
    Plate,
    /// Shows or hides a device section's devices: a button on its tile, or the section's own line when
    /// it has no default device to have a tile for.
    GroupHeader { group: usize },
    /// One media session the pill shows, with transport buttons ([`media_button_at`]).
    NowPlaying { index: usize },
    /// Under a Now Playing carousel: a pip per card, the shown one lit ([`pip_at`]).
    Pager,
    /// The call: who is in it, and the user's mute ([`over_voice_button`]).
    Voice,
    /// The apps list's header: clicking it folds or opens the list.
    AppsHeader,
    /// The Batteries section's header.
    BatteriesHeader,
    /// One device's battery: its kind, name and level.
    Battery { index: usize },
    /// One app's volume in the mixer, upright: its slider, then its icon and its name.
    AppSlider { app: usize },
    /// A section's default device: its volume the whole tile's width, its icon the mute.
    Slider { group: usize },
    Device { group: usize, dev: usize },
    /// One line of secondary text above the footer: [`Model::notice`].
    Note,
}

pub(super) struct LaidElem {
    pub elem: Elem,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

impl LaidElem {
    pub(super) fn right(&self) -> i32 {
        self.left + self.width
    }

    pub(super) fn bottom(&self) -> i32 {
        self.top + self.height
    }

    fn contains(&self, (x, y): (i32, i32)) -> bool {
        (self.left..self.right()).contains(&x) && (self.top..self.bottom()).contains(&y)
    }
}

/// Lay out the body's elements, returning them and its height: the footer follows at once.
pub(super) fn build_view(model: &Model, scale: f32) -> (Vec<LaidElem>, i32) {
    let d = |v: f32| (v * scale).round() as i32;
    let mut elems: Vec<LaidElem> = Vec::new();
    let mut put = |elem: Elem, x: f32, y: f32, w: f32, h: f32| elems.push(LaidElem { elem, left: d(x), top: d(y), width: d(x + w) - d(x), height: d(y + h) - d(y) });
    let w = crate::theme::PANEL_W - 2.0 * EDGE;
    let right = EDGE + w;
    let mut y = EDGE;

    // What plays: the first (or the carousel's) beside the microphone, the rest under them.
    let paged = carousel(model);
    let mut playing = if paged { vec![model.page.min(model.now_playing.len() - 1)] } else { (0..model.now_playing.len()).collect::<Vec<_>>() }.into_iter();
    let mut first = playing.next();

    for (group, g) in model.groups.iter().enumerate() {
        let folds = g.devices.len() > 1;
        if g.default_id.is_none() {
            // Nothing to turn up: its devices, to pick one.
            put(Elem::Plate, EDGE, y, w, HEADER_H + shown_devices(model, group).len() as f32 * ITEM_H + 6.0);
            put(Elem::GroupHeader { group }, EDGE, y, w, HEADER_H);
            y += HEADER_H;
            for dev in shown_devices(model, group) {
                put(Elem::Device { group, dev }, EDGE, y, w, ITEM_H);
                y += ITEM_H;
            }
            y += 6.0 + GAP;
            continue;
        }
        if g.flow == Flow::Output {
            put(Elem::Slider { group }, EDGE, y, w, OUTPUT_H);
            if folds {
                put(Elem::GroupHeader { group }, right - INSET - CHANGE_W, y + OUTPUT_H - 12.0 - CHANGE_H, CHANGE_W, CHANGE_H);
            }
            y += OUTPUT_H + GAP;
        } else {
            let beside = first.take();
            let (mw, mh) = if beside.is_some() { (MIC_W, DUO_H) } else { (w, MIC_WIDE_H) };
            put(Elem::Slider { group }, EDGE, y, mw, mh);
            if folds {
                put(Elem::GroupHeader { group }, EDGE + mw - 8.0 - FOLD, y + 8.0, FOLD, FOLD);
            }
            if let Some(index) = beside {
                put(Elem::NowPlaying { index }, EDGE + MIC_W + GAP, y, w - MIC_W - GAP, DUO_H);
            }
            y += mh + GAP;
        }
        if folds && model.expanded.get(group).copied().unwrap_or(false) {
            put(Elem::Plate, EDGE, y, w, g.devices.len() as f32 * ITEM_H + 12.0);
            y += 6.0;
            for dev in 0..g.devices.len() {
                put(Elem::Device { group, dev }, EDGE, y, w, ITEM_H);
                y += ITEM_H;
            }
            y += 6.0 + GAP;
        }
    }
    for index in first.into_iter().chain(playing) {
        put(Elem::NowPlaying { index }, EDGE, y, w, NOW_PLAYING_H);
        y += NOW_PLAYING_H + GAP;
    }
    if paged {
        put(Elem::Pager, EDGE, y - 6.0, w, PAGER_H);
        y += PAGER_H;
    }
    if model.voice.is_some() {
        put(Elem::Voice, EDGE, y, w, VOICE_H);
        y += VOICE_H + GAP;
    }
    if !model.batteries.is_empty() {
        put(Elem::Plate, EDGE, y, w, HEADER_H + model.batteries.len() as f32 * ITEM_H + 6.0);
        put(Elem::BatteriesHeader, EDGE, y, w, HEADER_H);
        y += HEADER_H;
        for index in 0..model.batteries.len() {
            put(Elem::Battery { index }, EDGE, y, w, ITEM_H);
            y += ITEM_H;
        }
        y += 6.0 + GAP;
    }
    if !model.apps.is_empty() {
        let shown = if model.fit.apps_folded { 0 } else { model.apps.len() };
        let rows = shown.div_ceil(ACROSS) as f32;
        put(Elem::Plate, EDGE, y, w, HEADER_H + rows * APP_H);
        put(Elem::AppsHeader, EDGE, y, w, HEADER_H);
        y += HEADER_H;
        // A short last row (or an only one) keeps to its own middle, no wider than five would be.
        let each = (w - 12.0) / ACROSS as f32;
        for app in 0..shown {
            let (row, column) = (app / ACROSS, app % ACROSS);
            let in_row = (shown - row * ACROSS).min(ACROSS) as f32;
            let x = EDGE + (w - in_row * each) / 2.0 + column as f32 * each;
            put(Elem::AppSlider { app }, x, y + row as f32 * APP_H, each, APP_H);
        }
        y += rows * APP_H + GAP;
    }
    if model.notice.is_some() {
        put(Elem::Note, EDGE, y - 4.0, w, NOTE_H);
        y += NOTE_H;
    }
    (elems, d(y))
}

/// Lay out the panel for a card `max_h` tall, giving up what [`Fit`] lists in its order until it fits;
/// sets [`Model::fit`]. The apps list folds only if the user has not opened it. When nothing fits, the
/// last try (the smallest) stands, and the card scrolls.
pub(super) fn fit(model: &mut Model, scale: f32, max_h: i32) -> (Vec<LaidElem>, i32) {
    let apps_folded = model.apps_open == Some(false);
    let mut tries = vec![Fit { apps_folded, carousel: false }];
    if model.apps_open.is_none() {
        tries.push(Fit { apps_folded: true, carousel: false });
    }
    tries.push(Fit { apps_folded: model.apps_open != Some(true), carousel: true });
    let mut laid = None;
    for f in tries {
        model.fit = f;
        let view = build_view(model, scale);
        if view.1 <= max_h {
            return view;
        }
        laid = Some(view);
    }
    laid.expect("at least one try")
}

/// How far down a card `max_h` tall scrolls over `elems`, from `scroll`, to show the list `header` has
/// just opened: to its last row, its header never past the top.
pub(super) fn reveal(elems: &[LaidElem], header: Elem, scroll: i32, max_h: i32) -> i32 {
    let listed = |e: Elem| match header {
        Elem::GroupHeader { group } => matches!(e, Elem::Device { group: g, .. } if g == group),
        Elem::AppsHeader => matches!(e, Elem::AppSlider { .. }),
        _ => false,
    };
    let Some(top) = elems.iter().find(|le| le.elem == header).map(|le| le.top) else { return scroll };
    let Some(end) = elems.iter().filter(|le| listed(le.elem)).map(LaidElem::bottom).max() else { return scroll };
    scroll.max(end - max_h).min(top)
}

/// Whether Now Playing shows as a carousel: asked for, and more than one card to page through.
pub(super) fn carousel(model: &Model) -> bool {
    model.fit.carousel && model.now_playing.len() > 1
}

/// Horizontal centre (px) of pip `i` of `n`, the row centred in the panel.
pub(super) fn pip_center_x(width: i32, scale: f32, n: usize, i: usize) -> f32 {
    let span = (n.max(1) - 1) as f32 * PIP_STEP * scale;
    width as f32 / 2.0 - span / 2.0 + i as f32 * PIP_STEP * scale
}

/// Which of `n` pips is under `mx`: each owns the half-step either side of its centre.
pub(super) fn pip_at(width: i32, scale: f32, n: usize, mx: i32) -> Option<usize> {
    (0..n).find(|&i| ((mx as f32) - pip_center_x(width, scale, n, i)).abs() <= PIP_STEP * scale / 2.0)
}

/// Index of the actionable element at `at`: the topmost, a button before the tile it is on.
pub(super) fn elem_at(elems: &[LaidElem], at: (i32, i32)) -> Option<usize> {
    elems.iter().rposition(|le| !matches!(le.elem, Elem::Plate | Elem::Note | Elem::BatteriesHeader | Elem::Battery { .. }) && le.contains(at))
}

/// The devices listed under a group with no default device: all of them when expanded, else the first.
pub(super) fn shown_devices(model: &Model, group: usize) -> Vec<usize> {
    let g = &model.groups[group];
    let all = model.expanded.get(group).copied().unwrap_or(false);
    (0..if all { g.devices.len() } else { g.devices.len().min(1) }).collect()
}

/// A player's card in the narrow place beside the microphone: its words under its cover, not beside.
pub(super) fn narrow(le: &LaidElem, scale: f32) -> bool {
    (le.width as f32) < 250.0 * scale
}

/// The cover's top-left corner on its card.
pub(super) fn art_at(le: &LaidElem, scale: f32) -> (i32, i32) {
    let inset = (12.0 * scale).round() as i32;
    let art = (super::model::ART_DIP * scale).round() as i32;
    (le.left + inset, if narrow(le, scale) { le.top + inset } else { le.top + (le.height - art) / 2 })
}

/// Which transport button of the Now Playing card is at `at`: 0 previous, 1 play/pause,
/// 2 next. Shared by hit-test and paint ([`media_button_center`]).
pub(super) fn media_button_at(le: &LaidElem, scale: f32, at: (i32, i32)) -> Option<usize> {
    (0..3).find(|&i| within(media_button_center(le, scale, i), MEDIA_BTN * scale / 2.0, at))
}

pub(super) fn media_button_center(le: &LaidElem, scale: f32, i: usize) -> (f32, f32) {
    let step = (MEDIA_BTN + MEDIA_BTN_GAP) * scale;
    let y = art_at(le, scale).1 as f32 + super::model::ART_DIP * scale / 2.0;
    (le.right() as f32 - (10.0 + MEDIA_BTN / 2.0) * scale - (2 - i) as f32 * step, y)
}

fn within((cx, cy): (f32, f32), half: f32, (x, y): (i32, i32)) -> bool {
    (x as f32 - cx).abs() <= half && (y as f32 - cy).abs() <= half
}

/// Whether `at` is over the voice panel's mute button.
pub(super) fn over_voice_button(le: &LaidElem, scale: f32, at: (i32, i32)) -> bool {
    within(voice_button_center(le, scale), VOICE_BTN * scale / 2.0, at)
}

pub(super) fn voice_button_center(le: &LaidElem, scale: f32) -> (f32, f32) {
    (le.right() as f32 - (12.0 + VOICE_BTN / 2.0) * scale, le.top as f32 + le.height as f32 / 2.0)
}

/// Whether `at` is on a volume tile's icon: the mute.
pub(super) fn on_mute(le: &LaidElem, scale: f32, (x, y): (i32, i32)) -> bool {
    let zone = MUTE_ZONE * scale;
    ((x - le.left) as f32) < zone && ((y - le.top) as f32) < zone
}

/// An app's upright track: its left, top, right and bottom.
pub(super) fn app_track(le: &LaidElem, scale: f32) -> (f32, f32, f32, f32) {
    let cx = le.left as f32 + le.width as f32 / 2.0;
    let half = APP_TRACK_W * scale / 2.0;
    let top = le.top as f32 + APP_TRACK_TOP * scale;
    (cx - half, top, cx + half, top + APP_TRACK_H * scale)
}

/// Whether `at` is on an app's icon or its name, under its slider: the mute.
pub(super) fn on_app_mute(le: &LaidElem, scale: f32, (_, y): (i32, i32)) -> bool {
    y as f32 > app_track(le, scale).3 + 2.0 * scale
}

/// An app slider's level at height `my`.
pub(super) fn app_level_at(le: &LaidElem, scale: f32, my: i32) -> f32 {
    let (_, top, _, bottom) = app_track(le, scale);
    ((bottom - my as f32) / (bottom - top)).clamp(0.0, 1.0)
}

/// A volume tile's ends: silent at its first, full at its second.
pub(super) fn track_ends(le: &LaidElem, scale: f32) -> (f32, f32) {
    (le.left as f32 + RADIUS * scale, le.right() as f32 - RADIUS * scale)
}

pub(super) fn level_at(le: &LaidElem, scale: f32, mx: i32) -> f32 {
    let (x0, x1) = track_ends(le, scale);
    ((mx as f32 - x0) / (x1 - x0)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::DeviceId;
    use super::super::model::{DeviceRow, Group, Model};
    use crate::icons::IconId;

    fn dev(label: &str, battery: Option<u8>) -> DeviceRow {
        DeviceRow {
            id: DeviceId(label.to_string()),
            label: label.to_string(),
            icon: IconId::Speakers,
            selected: false,
            battery,
            container: None,
        }
    }

    fn model(groups: Vec<Group>) -> Model {
        Model::new(groups)
    }

    fn output_group(devices: Vec<DeviceRow>) -> Group {
        Group {
            flow: Flow::Output,
            title: "Output",
            default_id: Some(DeviceId("d".into())),
            level: 0.5,
            muted: false,
            peak: 0.0,
            recording: false,
            devices,
            motion: Default::default(),
        }
    }

    #[test]
    fn a_group_lists_its_devices_once_opened() {
        let mut speakers = dev("Speakers", None);
        speakers.selected = true;
        let mut m = model(vec![output_group(vec![dev("Headphones", None), speakers, dev("TV", None)])]);
        let devices = |m: &Model| {
            build_view(m, 1.0)
                .0
                .iter()
                .filter_map(|le| match le.elem {
                    Elem::Device { dev, .. } => Some(dev),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(devices(&m), Vec::<usize>::new(), "folded: the tile names the selected one");
        m.expanded[0] = true;
        assert_eq!(devices(&m), vec![0, 1, 2]);
    }

    /// A panel with `cards` Now Playing cards and `apps` apps.
    fn busy(cards: usize, apps: usize) -> Model {
        use super::super::model::{AppRow, NowPlaying};
        let mut m = model(vec![output_group(vec![dev("Speakers", None)])]);
        m.now_playing = (0..cards)
            .map(|i| NowPlaying {
                app_id: format!("p{i}"),
                title: format!("Track {i}"),
                artist: String::new(),
                app: String::new(),
                playing: true,
                live: false,
                skip: true,
                video: false,
                art: None,
            })
            .collect();
        m.apps = (0..apps).map(|i| AppRow { app: format!("app{i}"), level: 1.0, muted: false, icon: None }).collect();
        m
    }

    fn count(elems: &[LaidElem], pred: impl Fn(&Elem) -> bool) -> usize {
        elems.iter().filter(|le| pred(&le.elem)).count()
    }

    #[test]
    fn a_panel_that_fits_gives_up_nothing() {
        let mut m = busy(4, 6);
        let (elems, h) = fit(&mut m, 1.0, 10_000);
        assert_eq!(m.fit, Fit::default());
        assert_eq!(count(&elems, |e| matches!(e, Elem::NowPlaying { .. })), 4);
        assert_eq!(count(&elems, |e| matches!(e, Elem::AppSlider { .. })), 6);
        assert_eq!(h, build_view(&m, 1.0).1);
    }

    /// Too tall: the apps list folds first, then Now Playing turns into a carousel.
    #[test]
    fn a_tall_panel_folds_the_apps_then_pages_the_players() {
        let mut m = busy(4, 6);
        m.fit = Fit::default();
        let full = build_view(&m, 1.0).1;
        m.fit = Fit { apps_folded: true, ..Fit::default() };
        let folded = build_view(&m, 1.0).1;

        let (elems, h) = fit(&mut m, 1.0, full - 1);
        assert_eq!(m.fit, Fit { apps_folded: true, ..Fit::default() });
        assert!(h < full);
        assert_eq!(count(&elems, |e| matches!(e, Elem::AppSlider { .. })), 0);
        assert_eq!(count(&elems, |e| matches!(e, Elem::AppsHeader)), 1, "the header stays, to open it");

        let (elems, h) = fit(&mut m, 1.0, folded - 1);
        assert_eq!(m.fit, Fit { apps_folded: true, carousel: true });
        assert!(h < folded);
        assert_eq!(count(&elems, |e| matches!(e, Elem::NowPlaying { .. })), 1);
        assert_eq!(count(&elems, |e| matches!(e, Elem::Pager)), 1);
    }

    /// A full HD laptop at 150%, everything opened: nothing closes by itself, the card scrolls, and what
    /// was opened last is brought into view.
    #[test]
    fn what_the_user_opened_stays_and_is_scrolled_to() {
        let room = 596;
        let three = || vec![dev("One", None), dev("Two", None), dev("Three", None)];
        let mut m = busy(1, 7);
        m.groups = vec![output_group(three()), Group { flow: Flow::Input, ..output_group(three()) }];
        m.expanded = vec![true, true];
        m.apps_open = Some(true);
        let (elems, h) = fit(&mut m, 1.0, room);
        assert!(h > room, "{h}");
        assert_eq!(count(&elems, |e| matches!(e, Elem::Device { .. })), 6);
        assert_eq!(count(&elems, |e| matches!(e, Elem::AppSlider { .. })), 7);

        let last = elems.iter().filter(|le| matches!(le.elem, Elem::AppSlider { .. })).map(LaidElem::bottom).max().unwrap();
        let down = reveal(&elems, Elem::AppsHeader, 0, room);
        assert!(down > 0 && down + room >= last && down <= h - room, "{down}");
        assert_eq!(reveal(&elems, Elem::GroupHeader { group: 0 }, 0, room), 0, "in view already");
        let header = elems.iter().find(|le| le.elem == Elem::AppsHeader).unwrap().top;
        assert_eq!(reveal(&elems, Elem::AppsHeader, 0, 100), header, "a list taller than the card starts at its header");
    }

    #[test]
    fn a_folded_apps_list_stays_folded_with_room_to_spare() {
        let mut m = busy(1, 3);
        m.apps_open = Some(false);
        let (elems, _) = fit(&mut m, 1.0, 10_000);
        assert!(m.fit.apps_folded);
        assert_eq!(count(&elems, |e| matches!(e, Elem::AppSlider { .. })), 0);
    }

    #[test]
    fn one_card_is_never_a_carousel() {
        let mut m = busy(1, 0);
        m.fit.carousel = true;
        let (elems, _) = build_view(&m, 1.0);
        assert_eq!(count(&elems, |e| matches!(e, Elem::Pager)), 0);
    }

    #[test]
    fn pips_are_hit_where_they_are_painted() {
        for scale in [1.0_f32, 1.5, 2.0] {
            for n in 2..=4 {
                for i in 0..n {
                    let x = pip_center_x(400, scale, n, i).round() as i32;
                    assert_eq!(pip_at(400, scale, n, x), Some(i));
                }
                assert_eq!(pip_at(400, scale, n, 10), None);
            }
        }
    }

    fn laid(elem: Elem, x: i32, y: i32, w: i32, h: i32) -> LaidElem {
        LaidElem { elem, left: x, top: y, width: w, height: h }
    }

    #[test]
    fn media_buttons_are_hit_where_they_are_painted() {
        for scale in [1.0_f32, 1.5, 2.0] {
            // The narrow card beside the microphone, and one the panel's width.
            for (w, h) in [(196.0, DUO_H), (356.0, NOW_PLAYING_H)] {
                let card = laid(Elem::NowPlaying { index: 0 }, 40, 300, (w * scale) as i32, (h * scale) as i32);
                for i in 0..3 {
                    let (x, y) = media_button_center(&card, scale, i);
                    assert_eq!(media_button_at(&card, scale, (x.round() as i32, y.round() as i32)), Some(i));
                    assert!(x - MEDIA_BTN * scale / 2.0 >= art_at(&card, scale).0 as f32 + super::super::model::ART_DIP * scale, "clear of the cover");
                }
                let (ax, ay) = art_at(&card, scale);
                assert_eq!(media_button_at(&card, scale, (ax + 4, ay + 4)), None, "the art is not a button");
            }
        }
    }

    /// The microphone shares its row with the first player; the button on a tile is hit before it.
    #[test]
    fn the_microphone_sits_beside_what_plays() {
        let mut m = busy(2, 3);
        let mic = Group { flow: Flow::Input, ..output_group(vec![dev("Mic", None), dev("Other", None)]) };
        m.groups.push(mic);
        m.expanded.push(false);
        let (elems, h) = build_view(&m, 1.0);
        let of = |e: Elem| elems.iter().find(|le| le.elem == e).unwrap_or_else(|| panic!("no {e:?}"));
        let (mic, player, second) = (of(Elem::Slider { group: 1 }), of(Elem::NowPlaying { index: 0 }), of(Elem::NowPlaying { index: 1 }));
        assert!(mic.top == player.top && mic.right() < player.left && second.top >= mic.bottom());
        let fold = of(Elem::GroupHeader { group: 1 });
        let hit = elem_at(&elems, (fold.left + 5, fold.top + 5)).map(|i| elems[i].elem);
        assert_eq!(hit, Some(Elem::GroupHeader { group: 1 }));
        assert!(elems.iter().all(|le| le.left >= 0 && le.right() <= crate::theme::PANEL_W as i32 && le.bottom() <= h));
    }

    /// The integration notice sits right above the footer and is not clickable.
    #[test]
    fn a_notice_sits_on_the_footer() {
        let mut m = model(vec![output_group(vec![dev("Speakers", None)])]);
        let (plain, _) = build_view(&m, 1.0);
        m.notice = Some("Taskbar buttons could not be placed");
        let (elems, total) = build_view(&m, 1.0);
        assert_eq!(elems.len(), plain.len() + 1);
        let note = elems.last().unwrap();
        assert!(matches!(note.elem, Elem::Note));
        assert!(note.top + note.height <= total, "the footer starts under it");
        assert_eq!(elem_at(&elems, (note.left + 5, note.top + 1)), None);
    }

    #[test]
    fn levels_run_from_end_to_end() {
        let tile = laid(Elem::Slider { group: 0 }, 18, 0, 534, 200);
        let (x0, x1) = track_ends(&tile, 1.5);
        assert_eq!((level_at(&tile, 1.5, x0 as i32 - 50), level_at(&tile, 1.5, x1 as i32 + 50)), (0.0, 1.0));
        assert!((level_at(&tile, 1.5, ((x0 + x1) / 2.0) as i32) - 0.5).abs() < 0.02);
        let app = laid(Elem::AppSlider { app: 0 }, 0, 100, 70, APP_H as i32);
        let (_, top, _, bottom) = app_track(&app, 1.0);
        assert_eq!((app_level_at(&app, 1.0, top as i32 - 9), app_level_at(&app, 1.0, bottom as i32 + 9)), (1.0, 0.0), "up is louder");
        assert!(on_app_mute(&app, 1.0, (30, bottom as i32 + 10)) && !on_app_mute(&app, 1.0, (30, bottom as i32)));
    }

    #[test]
    fn elem_at_skips_what_does_nothing() {
        let elems = vec![laid(Elem::Note, 0, 0, 100, 40), laid(Elem::Plate, 0, 40, 100, 60), laid(Elem::Device { group: 0, dev: 0 }, 0, 40, 100, 60)];
        assert_eq!(elem_at(&elems, (5, 20)), None, "the notice");
        assert_eq!(elem_at(&elems, (5, 70)), Some(2), "the device, not the ground under it");
        assert_eq!(elem_at(&elems, (5, 500)), None, "past the end");
    }
}
