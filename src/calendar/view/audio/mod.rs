//! The audio card: Now Playing, the call, the volume sliders, the devices and the apps' mixer.
//!
//! Its frame and its footer are the scene's, as every card's; its body (everything above the
//! footer) is painted in software into [`Audio::pixels`], which [`super::render`] lays over the
//! frame: the sliders' springs and the live peaks move it at up to frame rate, over a static layer
//! kept apart, and the scroll readout draws its slider with the same code ([`crate::motion`]).
//!
//! [`Audio`] is the controller: the panel's window hands it the mouse and its timers
//! ([`View::audio_mouse`] and the rest, below), it changes its [`Model`] and notes what is to be
//! drawn again ([`Dirty`]), and [`View::show_audio`] draws that. [`layout`] and [`model`] stay
//! free of Win32, so tests can build them.

mod layout;
mod model;
mod render;
mod theme;

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::*;
use crate::audio::wasapi::{Meter, VolumeWatch, WasapiBackend};
use crate::audio::Flow;

use layout::{Elem, LaidElem};
use model::{build_groups, Model};

/// Posted by the volume callback when a watched endpoint's volume or mute changes.
pub(super) const WM_VOLUME: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 10;
/// ~30 fps peak-meter sampling, at frame rate while a slider's springs move ([`crate::motion`]).
pub(super) const METER_TIMER: usize = 7;
const METER_MS: u32 = 33;
const FRAME_MS: u32 = 16;
/// Per-tick fall-off of the displayed peak: instant attack, gentle release (a VU-meter feel).
const METER_DECAY: f32 = 0.82;
/// Volume change per wheel notch, applied proportionally so sub-notch touchpad deltas are smooth.
const WHEEL_STEP: f32 = 0.02;

/// The tray read the devices or their defaults again: the open card compares ([`changed`]).
static DEVICES_CHANGED: AtomicBool = AtomicBool::new(false);

/// The sound devices, or which are the default ones, changed: the open audio card follows. Any
/// thread.
pub fn changed() {
    DEVICES_CHANGED.store(true, Ordering::SeqCst);
    data_changed();
}

/// Whether the panel is open on the audio card (its sliders already follow the volume: no readout).
pub fn is_shown() -> bool {
    with_view(|v| v.panel == Panel::Audio).unwrap_or(false)
}

/// What is to be drawn again, the least first.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Dirty {
    #[default]
    Nothing,
    /// The overlays: a slider, a hover.
    Overlay,
    /// The static layer too: a glyph, a label, a row's words.
    Rows,
    /// Rows came or went: laid out again, the card easing to its new height.
    Layout,
}

/// Transient pointer-interaction state: what the cursor is over, and any in-flight
/// press/drag. Cleared on every relayout.
#[derive(Default)]
struct Interaction {
    hover: Option<usize>,
    hover_media: Option<usize>, // the Now Playing transport button under the cursor
    hover_voice: bool,          // the cursor is over the voice panel's mute button
    hover_pip: Option<usize>,   // the carousel pip under the cursor
    wheel: i32,                 // wheel travel not yet turned into a page (touchpads send bits)
    drag: Option<usize>,        // index into elems of the slider being dragged
    pending: Option<usize>,     // index pressed on button-down, acted on button-up
}

/// The card's body: its model, its layout and pixels, and the live audio subscriptions.
pub(super) struct Audio {
    backend: Rc<WasapiBackend>,
    config: Config,
    /// The panel's window (none: drawn ahead or to a file), for its timer and the volume's callbacks.
    hwnd: HWND,
    scale: f32,
    accent: [u8; 3],
    model: Model,
    hit: Interaction,
    elems: Vec<LaidElem>,
    width: i32,
    height: i32,
    /// The tallest the body can show, the footer and the screen's margins taken off: taller, it scrolls.
    max_h: i32,
    /// How far down it is scrolled, in pixels.
    scroll: f32,
    /// The list just opened, to scroll to once it is laid out.
    opened: Option<Elem>,
    /// The static layer (straight RGBA), and it with the overlays.
    base: Vec<u8>,
    buf: Vec<u8>,
    /// What is shown: premultiplied BGRA, as the frame's.
    pixels: Vec<u8>,
    dirty: Dirty,
    watches: Vec<Option<VolumeWatch>>, // per-group volume/mute change subscriptions
    meters: Vec<Option<Meter>>,        // per-group live peak meters (polled on a timer)
    vol_dirty: Arc<AtomicBool>,        // shared coalescing flag for the volume callbacks
    hub_seen: u64,                     // the hub generation the media/apps/voice rows show
    last_tick: Instant,                // the last meter tick, for the sliders' springs
    fast: bool,                        // the meter timer runs at frame rate while a slider moves
}

impl Audio {
    /// The card read and drawn, `width` pixels wide and at most `max_h` tall.
    pub(super) fn open(config: &Config, hwnd: HWND, scale: f32, width: i32, max_h: i32) -> Result<Self> {
        let backend = match crate::tray::backend() {
            Some(backend) => backend,
            // The previews, without a tray.
            None => Rc::new(WasapiBackend::new()?),
        };
        // Windows' light or dark mode, as the other cards'.
        crate::theme::refresh_mode();
        let batteries = model::batteries_now(config);
        let groups = build_groups(&backend, config, &batteries);
        let batteries = model::in_section(config, batteries);
        DEVICES_CHANGED.store(false, Ordering::SeqCst);
        let mut audio = Audio {
            backend,
            config: config.clone(),
            hwnd,
            scale,
            accent: theme::panel_accent(),
            model: Model { notice: crate::taskbar::current_notice(), batteries, ..Model::new(groups) },
            hit: Interaction::default(),
            elems: Vec::new(),
            width,
            height: 0,
            max_h,
            scroll: 0.0,
            opened: None,
            base: Vec::new(),
            buf: Vec::new(),
            pixels: Vec::new(),
            dirty: Dirty::Layout,
            watches: Vec::new(),
            meters: Vec::new(),
            vol_dirty: Arc::new(AtomicBool::new(false)),
            hub_seen: 0,
            last_tick: Instant::now(),
            fast: false,
        };
        // The sliders start on their levels.
        audio.step_sliders();
        audio.load_hub();
        audio.lay_out();
        audio.draw();
        if !hwnd.is_invalid() {
            audio.watch_all();
            audio.set_timer(METER_MS);
        }
        Ok(audio)
    }

    /// Dev: a player and apps made up, for the card drawn off screen.
    #[cfg(feature = "dev")]
    pub(super) fn sample(&mut self) {
        let player = |title: &str, artist: &str| model::NowPlaying { app_id: title.into(), title: title.into(), artist: artist.into(), app: "Spotify".into(), playing: true, live: false, skip: true, video: false, art: None };
        self.model.now_playing = vec![player("A song with a rather long title", "An artist")];
        self.model.apps = [("Spotify", 0.7), ("Edge", 0.45), ("Teams", 0.9), ("System", 0.3)].map(|(app, level)| model::AppRow { app: app.into(), level, muted: app == "System", icon: None }).into();
        self.lay_out();
        self.draw();
    }

    fn set_timer(&self, ms: u32) {
        if !self.hwnd.is_invalid() {
            unsafe { SetTimer(Some(self.hwnd), METER_TIMER, ms, None) };
        }
    }

    /// The body's height, in pixels.
    pub(super) fn height(&self) -> i32 {
        self.height
    }

    /// How far down the body is scrolled, in whole pixels.
    fn scrolled(&self) -> i32 {
        self.scroll as i32
    }

    /// Scroll to `to`, as far as there is more to show.
    fn scroll_to(&mut self, to: f32) {
        let to = to.clamp(0.0, (self.height - self.max_h).max(0) as f32);
        if to != self.scroll {
            self.scroll = to;
            self.mark(Dirty::Overlay);
        }
    }

    /// Row `r` of the body as shown (premultiplied BGRA); `None` past its end, or `w` not its width.
    pub(super) fn row(&self, r: i32, w: i32) -> Option<&[u8]> {
        let r = r + self.scrolled();
        if w != self.width || !(0..self.height).contains(&r) {
            return None;
        }
        let row = w as usize * 4;
        self.pixels.get(r as usize * row..(r as usize + 1) * row)
    }

    fn mark(&mut self, dirty: Dirty) {
        self.dirty = self.dirty.max(dirty);
    }

    /// Lay the rows out again for the model as it is; what the pointer was on is forgotten (their
    /// places moved).
    fn lay_out(&mut self) {
        let held = self.hit.drag.map(|i| self.elems[i].elem);
        (self.elems, self.height) = layout::fit(&mut self.model, self.scale, self.max_h);
        self.hit = Interaction {
            wheel: self.hit.wheel,
            // The slider held stays held, wherever its row went.
            drag: held.and_then(|held| self.elems.iter().position(|le| le.elem == held)),
            ..Interaction::default()
        };
        let scroll = match self.opened.take() {
            Some(header) => layout::reveal(&self.elems, header, self.scrolled(), self.max_h) as f32,
            None => self.scroll,
        };
        self.scroll_to(scroll);
        self.mark(Dirty::Rows);
    }

    /// Draw what is to be drawn again.
    fn draw(&mut self) {
        let dirty = std::mem::take(&mut self.dirty);
        if dirty == Dirty::Nothing {
            return;
        }
        let bytes = (self.width * self.height).max(0) as usize * 4;
        let ctx = render::Ctx::new(&self.model, self.accent, self.scale, (self.width, self.height));
        if dirty >= Dirty::Rows || self.base.len() != bytes {
            self.base.resize(bytes, 0);
            render::render_page(&ctx, &self.elems, &mut self.base);
        }
        self.buf.resize(bytes, 0);
        render::compose(&ctx, &self.hit, &self.elems, &self.base, &mut self.buf);
        render::scrollbar(&ctx, self.scroll as i32, self.max_h, &mut self.buf);
        self.pixels.resize(bytes, 0);
        crate::layered::premultiply(&self.buf, &mut self.pixels);
    }

    /// The button went down at `at`: a slider is held, anything else waits for the release.
    fn press(&mut self, at: (i32, i32)) {
        self.hit.pending = None;
        let Some(i) = layout::elem_at(&self.elems, at) else { return };
        match self.elems[i].elem {
            Elem::Slider { group } => self.press_slider(i, group, at),
            Elem::AppSlider { app } => self.press_app(i, app, at),
            _ => self.hit.pending = Some(i),
        }
    }

    /// The button let go at `at`, no slider held: a click, if on the row it went down on.
    fn release(&mut self, at: Option<(i32, i32)>) -> Option<After> {
        let pressed = self.hit.pending.take()?;
        let at = at?;
        (layout::elem_at(&self.elems, at) == Some(pressed)).then(|| self.activate(pressed, at)).flatten()
    }

    /// The slider held, if any, follows the pointer to `(mx, my)`; whether one is.
    fn dragged(&mut self, (mx, my): (i32, i32)) -> bool {
        let Some(held) = self.hit.drag else { return false };
        match self.elems[held].elem {
            Elem::Slider { group } => {
                self.set_group_level(group, layout::level_at(&self.elems[held], self.scale, mx));
                // Past either end, the Samsung capsule stretches after the pointer.
                let (x0, x1) = layout::track_ends(&self.elems[held], self.scale);
                let x = mx as f32;
                let over = if x < x0 { x - x0 } else if x > x1 { x - x1 } else { 0.0 };
                self.model.groups[group].motion.pull(over / self.scale);
            }
            Elem::AppSlider { app } => self.set_app_level(app, layout::app_level_at(&self.elems[held], self.scale, my)),
            _ => {}
        }
        self.mark(Dirty::Overlay);
        true
    }

    /// The slider held is let go of; `ding`: Windows' sound for a volume set by hand.
    fn let_go(&mut self, ding: bool) {
        let Some(held) = self.hit.drag.take() else { return };
        if let Elem::Slider { group } = self.elems[held].elem {
            // A stretched capsule snaps back.
            self.model.groups[group].motion.pull(0.0);
            self.animate();
            // What changed while dragging (the level set can have unmuted it).
            self.refresh_volumes();
            // Only output volume changes ding.
            if ding && self.model.groups[group].flow == Flow::Output {
                beep_volume();
            }
        }
        // Held back while dragging.
        self.follow_devices();
    }

    /// The devices or their defaults moved while the card is open: read again, its open lists and its
    /// sliders kept. Not mid-drag (the row under the finger would go): its end looks again.
    fn follow_devices(&mut self) {
        if self.hit.drag.is_some() || !DEVICES_CHANGED.swap(false, Ordering::SeqCst) {
            return;
        }
        let batteries = model::batteries_now(&self.config);
        let mut groups = build_groups(&self.backend, &self.config, &batteries);
        if model::same_devices(&self.model.groups, &groups) {
            return;
        }
        let before = std::mem::take(&mut self.model.groups);
        let place = |flow: Flow| before.iter().position(|b| b.flow == flow);
        self.model.expanded = groups.iter().map(|g| place(g.flow).is_some_and(|i| self.model.expanded[i])).collect();
        for g in &mut groups {
            if let Some(i) = place(g.flow) {
                g.motion = before[i].motion;
            }
        }
        self.model.groups = groups;
        self.hit.pending = None;
        self.watch_all();
        self.animate();
        self.mark(Dirty::Layout);
    }

    /// Fill the Now Playing, voice and apps rows from the hub (or, in the `--calendar audio` preview, the
    /// mixer straight from the sessions). Returns whether the panel's rows changed shape.
    fn load_hub(&mut self) -> bool {
        let art_px = (model::ART_DIP * self.scale).round() as u32;
        let icon_px = (theme::APP_ICON_DIP * self.scale).round() as u32;
        let shape = |m: &Model| (m.now_playing.len(), m.voice.is_some(), m.apps.len(), m.batteries.len());
        let before = shape(&self.model);
        match crate::tray::hub_snapshot() {
            Some((generation, state)) => {
                let (now_playing, apps, voice) = model::from_hub(&state, art_px, icon_px, &self.model.now_playing);
                // Cards keep their slots (see `from_hub`), so the carousel stays on its card; on
                // opening, it starts on the first one playing.
                if self.model.now_playing.is_empty() {
                    self.model.page = now_playing.iter().position(|np| np.playing).unwrap_or(0);
                }
                self.model.page = self.model.page.min(now_playing.len().saturating_sub(1));
                self.model.now_playing = now_playing;
                // Mid-drag, keep the level under the finger.
                if self.hit.drag.is_none() {
                    self.model.apps = apps;
                }
                self.model.voice = voice;
                if self.config.levels_in_audio() {
                    model::follow_batteries(&mut self.model, &self.config, &state.batteries);
                }
                self.hub_seen = generation;
            }
            None => {
                self.model.apps = crate::audio::sessions::list()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|s| model::AppRow::of(&s, icon_px))
                    .collect();
            }
        }
        shape(&self.model) != before
    }

    /// The hub moved on while the panel is open: repaint its rows, resizing if they came or went.
    fn follow_hub(&mut self) {
        if crate::tray::hub_generation() == self.hub_seen {
            return;
        }
        if self.load_hub() {
            self.mark(Dirty::Layout);
        } else {
            self.mark(Dirty::Rows);
        }
    }

    fn set_app_level(&mut self, app: usize, level: f32) {
        let row = &mut self.model.apps[app];
        row.level = level;
        if let Err(e) = crate::audio::sessions::set_volume(&row.app, level) {
            eprintln!("audio: could not set {}'s volume ({e:#})", row.app);
        }
        // The hub re-lists sessions only when one opens: without this its old level would come
        // back with the next hub change.
        crate::audio::sessions::CHANGED.post();
    }

    /// A press on an app: its icon or its name toggles the mute, its slider starts a drag.
    fn press_app(&mut self, elem: usize, app: usize, at: (i32, i32)) {
        let on_icon = layout::on_app_mute(&self.elems[elem], self.scale, at);
        if on_icon {
            let row = &mut self.model.apps[app];
            row.muted = !row.muted;
            if let Err(e) = crate::audio::sessions::set_muted(&row.app, row.muted) {
                eprintln!("audio: could not mute {} ({e:#})", row.app);
            }
            crate::audio::sessions::CHANGED.post();
        } else {
            self.hit.drag = Some(elem);
            let level = layout::app_level_at(&self.elems[elem], self.scale, at.1);
            self.set_app_level(app, level);
        }
        self.mark(if on_icon { Dirty::Rows } else { Dirty::Overlay });
    }

    /// The wheel over a carousel turns its page; elsewhere off a slider, it scrolls a body too tall to
    /// show whole. Returns whether it did, else the wheel sets the volume.
    fn wheel_rows(&mut self, at: (i32, i32), raw: i32) -> bool {
        let kind = layout::elem_at(&self.elems, at).map(|i| self.elems[i].elem);
        let notch = WHEEL_DELTA as i32;
        // Wheel down (negative) goes forward: the next card, what is further down.
        if matches!(kind, Some(Elem::NowPlaying { .. } | Elem::Pager)) && layout::carousel(&self.model) {
            self.hit.wheel += raw;
            let steps = self.hit.wheel / notch;
            self.hit.wheel %= notch;
            let n = self.model.now_playing.len() as i32;
            self.turn_page((self.model.page as i32 - steps).rem_euclid(n) as usize);
            return true;
        }
        self.hit.wheel = 0;
        if self.height <= self.max_h || self.hit.drag.is_some() || matches!(kind, Some(Elem::Slider { .. } | Elem::AppSlider { .. })) {
            return false;
        }
        self.scroll_to(self.scroll - raw as f32 / notch as f32 * SCROLL_STEP * self.scale);
        true
    }

    /// Show Now Playing card `page` in the carousel.
    fn turn_page(&mut self, page: usize) {
        if page == self.model.page {
            return;
        }
        self.model.page = page;
        for le in &mut self.elems {
            if let Elem::NowPlaying { index } = &mut le.elem {
                *index = page;
            }
        }
        self.mark(Dirty::Rows);
    }

    /// Push the current glyphs to the taskbar strip at once: a mute raises no device notification, and
    /// the tray's own refresh comes a moment after a switch. Goes through the tray, which dedupes restyles.
    fn sync_strip(&self) {
        crate::tray::restyle_strip(&self.backend, &self.config);
    }

    fn set_group_level(&mut self, group: usize, level: f32) {
        self.model.groups[group].level = level;
        if let Some(id) = self.model.groups[group].default_id.clone() {
            let _ = self.backend.set_volume_of(&id, level);
        }
        self.animate();
    }

    /// Adjust volume for a wheel's `delta` at `at` (none: off the body): the app it is over, else the
    /// endpoint [`Self::scroll_target_group`] picks.
    fn scroll_volume(&mut self, at: Option<(i32, i32)>, delta: i32) {
        let notches = delta as f32 / WHEEL_DELTA as f32;
        let over = at.and_then(|at| layout::elem_at(&self.elems, at)).map(|i| self.elems[i].elem);
        if let Some(Elem::AppSlider { app }) = over {
            let level = (self.model.apps[app].level + notches * WHEEL_STEP).clamp(0.0, 1.0);
            self.set_app_level(app, level);
        } else {
            let Some(group) = self.scroll_target_group(at) else {
                return;
            };
            let before = self.model.groups[group].level;
            let level = (before + notches * WHEEL_STEP).clamp(0.0, 1.0);
            // Already at that end: the Samsung capsule bounces against it.
            if level == before && notches != 0.0 && crate::config::motion().volume == crate::config::MotionStyle::Samsung {
                self.model.groups[group].motion.bump(notches > 0.0);
            }
            self.set_group_level(group, level);
        }
        self.mark(Dirty::Overlay);
    }

    /// The slider under the cursor, else the first output slider; `None` when there is none.
    fn scroll_target_group(&self, at: Option<(i32, i32)>) -> Option<usize> {
        if let Some(i) = at.and_then(|at| layout::elem_at(&self.elems, at)) {
            if let Elem::Slider { group } = self.elems[i].elem {
                return Some(group);
            }
        }
        self.elems.iter().find_map(|le| match le.elem {
            Elem::Slider { group } if self.model.groups[group].flow == Flow::Output => Some(group),
            _ => None,
        })
    }

    /// Subscribe to volume/mute changes and the peak meter on each group's default endpoint.
    fn watch_all(&mut self) {
        self.watches = (0..self.model.groups.len()).map(|_| None).collect();
        self.meters = (0..self.model.groups.len()).map(|_| None).collect();
        for group in 0..self.model.groups.len() {
            self.rewatch(group);
        }
    }

    /// (Re)subscribe a group's watch and peak meter to its current default endpoint; dropping
    /// the old watch unregisters it.
    fn rewatch(&mut self, group: usize) {
        if group >= self.watches.len() {
            return;
        }
        let hwnd = self.hwnd.0 as isize;
        let backend = &self.backend;
        let pending = Arc::clone(&self.vol_dirty);
        let flow = self.model.groups[group].flow;
        let id = self.model.groups[group].default_id.clone();
        self.watches[group] = id
            .as_ref()
            .and_then(|id| backend.watch_volume(id, hwnd, WM_VOLUME, pending).ok());
        // Output only: metering an input needs a capture stream, which lights "microphone in use".
        self.meters[group] = match flow {
            Flow::Output => id.as_ref().and_then(|id| backend.meter_for(id, flow).ok()),
            Flow::Input => None,
        };
    }

    /// Move each slider's springs on to now; whether one is still moving.
    fn step_sliders(&mut self) -> bool {
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        let style = crate::config::motion().volume;
        let mut moving = false;
        for g in &mut self.model.groups {
            moving |= g.motion.step(style, g.level, g.muted, dt);
        }
        moving
    }

    /// A slider was set moving: tick at frame rate until it settles (see [`Self::tick`]).
    fn animate(&mut self) {
        if !self.fast && crate::config::motion().volume != crate::config::MotionStyle::None {
            self.fast = true;
            self.last_tick = Instant::now();
            self.set_timer(FRAME_MS);
        }
    }

    /// The meter timer's tick: follow the hub, move the sliders' springs, fold each endpoint's
    /// live peak into the smoothed `peak` (muted reads as silent), and repaint if anything moved.
    fn tick(&mut self) {
        // The hub's rows ride the meter tick too: a generation compare, nothing more when idle.
        self.follow_hub();
        // And what came while the view was busy, its message missed: a volume's flag left up keeps the
        // next ones from being posted.
        self.follow_devices();
        if self.vol_dirty.load(Ordering::SeqCst) {
            self.refresh_volumes();
        }
        let moving = self.step_sliders();
        if self.fast && !moving {
            self.fast = false;
            self.set_timer(METER_MS);
        }
        // While a slider moves, the peak's fall-off keeps its pace: one meter tick's worth per tick.
        let mut changed = moving;
        let mut base_changed = false;
        // The recording dot rides this tick (an atomic load); it is in the base layer, so a flip re-renders it.
        let recording = crate::audio::mic::in_use();
        for group in 0..self.model.groups.len() {
            let raw = if self.model.groups[group].muted {
                0.0
            } else {
                self.meters.get(group).and_then(|m| m.as_ref()).map_or(0.0, |m| m.peak())
            };
            let g = &mut self.model.groups[group];
            let shown = if raw >= g.peak { raw } else { (g.peak * METER_DECAY).max(raw) };
            if (shown - g.peak).abs() > 0.004 {
                changed = true;
            }
            g.peak = shown;
            if g.flow == Flow::Input && g.recording != recording {
                g.recording = recording;
                base_changed = true;
            }
        }
        if changed || base_changed {
            self.mark(if base_changed { Dirty::Rows } else { Dirty::Overlay });
        }
    }

    /// Re-read each default endpoint's volume/mute from its watch. Mid-drag, only the mute: the
    /// drag owns the level, but setting it can unmute (Windows does, from a muted endpoint), and a
    /// mute missed then stayed drawn until the panel reopened. The drag's end reads both again.
    fn refresh_volumes(&mut self) {
        // Clear the coalescing flag before reading, so a change during the read posts again.
        self.vol_dirty.store(false, Ordering::SeqCst);
        let dragging = self.hit.drag.is_some();
        let backend = Rc::clone(&self.backend);
        let mut vol_changed = false;
        let mut mute_changed = false;
        for group in 0..self.model.groups.len() {
            let reading = match self.watches.get(group).and_then(|w| w.as_ref()) {
                Some(w) => w.read(),
                None => self.model.groups[group].default_id.as_ref().and_then(|id| backend.level_of(id).ok()),
            };
            if let Some((v, m)) = reading {
                let g = &mut self.model.groups[group];
                if !dragging && (v - g.level).abs() > 0.001 {
                    g.level = v;
                    vol_changed = true;
                }
                if m != g.muted {
                    g.muted = m;
                    mute_changed = true;
                }
            }
        }
        // Only a mute flip touches `base` (the glyph); volume ticks (frequent with mic auto-gain) just recompose.
        if mute_changed || vol_changed {
            self.animate();
            self.mark(if mute_changed { Dirty::Rows } else { Dirty::Overlay });
        }
    }

    /// A press on a volume tile: its icon toggles mute, the rest starts a drag.
    fn press_slider(&mut self, elem: usize, group: usize, at: (i32, i32)) {
        if layout::on_mute(&self.elems[elem], self.scale, at) {
            if let Some(id) = self.model.groups[group].default_id.clone() {
                let muted = !self.model.groups[group].muted;
                if let Err(e) = self.backend.set_muted(&id, muted) {
                    eprintln!("mute failed: {e:#}");
                }
                self.model.groups[group].muted = muted;
                self.sync_strip();
                self.animate();
                self.mark(Dirty::Rows);
            }
        } else {
            self.hit.drag = Some(elem);
            let level = layout::level_at(&self.elems[elem], self.scale, at.0);
            self.set_group_level(group, level);
            self.mark(Dirty::Overlay);
        }
    }

    /// Act on a click at button-up; what needs the state released comes back.
    fn activate(&mut self, i: usize, at: (i32, i32)) -> Option<After> {
        match self.elems[i].elem {
            Elem::GroupHeader { group } => {
                if self.model.groups[group].devices.len() > 1 {
                    self.model.expanded[group] = !self.model.expanded[group];
                    self.opened = self.model.expanded[group].then_some(Elem::GroupHeader { group });
                    self.mark(Dirty::Layout);
                }
            }
            Elem::AppsHeader => {
                self.model.apps_open = Some(self.model.fit.apps_folded);
                self.opened = self.model.fit.apps_folded.then_some(Elem::AppsHeader);
                self.mark(Dirty::Layout);
            }
            Elem::Pager => {
                if let Some(i) = layout::pip_at(self.width, self.scale, self.model.now_playing.len(), at.0) {
                    self.turn_page(i);
                }
            }
            Elem::NowPlaying { index } => {
                use crate::music::smtc::Command;
                let app_id = self.model.now_playing.get(index).map(|np| np.app_id.clone())?;
                // The cover brings the app or tab to the front, and the panel steps aside: after, since
                // having the foreground is what lets it give it.
                let (ax, ay) = layout::art_at(&self.elems[i], self.scale);
                let art = (model::ART_DIP * self.scale) as i32;
                if at.0 < ax + art && at.1 < ay + art {
                    return Some(Box::new(move || {
                        crate::tray::perform(crate::hub::Action::Focus(app_id));
                        close();
                    }));
                }
                let command = match self.media_button(i, index, at)? {
                    0 => Command::Previous,
                    1 => Command::TogglePlayPause,
                    _ => Command::Next,
                };
                crate::tray::perform(crate::hub::Action::Media(app_id, command));
                // Show the toggle at once; the hub confirms it a moment later.
                if command == Command::TogglePlayPause {
                    if let Some(np) = self.model.now_playing.get_mut(index) {
                        np.playing = !np.playing;
                    }
                    self.mark(Dirty::Rows);
                }
            }
            Elem::Voice => {
                if layout::over_voice_button(&self.elems[i], self.scale, at) {
                    let app = self.model.voice.as_ref().and_then(|v| v.call.app);
                    crate::tray::perform(crate::hub::Action::ToggleMute(app));
                    if let Some(voice) = self.model.voice.as_mut() {
                        voice.muted = !voice.muted;
                    }
                    self.mark(Dirty::Rows);
                }
            }
            Elem::Device { group, dev } => {
                let id = self.model.groups[group].devices[dev].id.clone();
                if self.model.groups[group].default_id.as_ref() != Some(&id) {
                    if let Err(e) = self.backend.set_default_of(&id) {
                        eprintln!("switch failed: {e:#}");
                    }
                    for row in &mut self.model.groups[group].devices {
                        row.selected = row.id == id;
                    }
                    let was = self.model.groups[group].level;
                    (self.model.groups[group].level, self.model.groups[group].muted) = self.backend.level_of(&id).unwrap_or((was, false));
                    let had = self.model.groups[group].default_id.replace(id).is_some();
                    self.rewatch(group); // follow volume/mute of the new default
                    self.sync_strip();
                    // The section's first default: it has a volume tile from now on.
                    self.mark(if had { Dirty::Rows } else { Dirty::Layout });
                }
            }
            _ => {}
        }
        None
    }

    /// The transport button of card `index` (element `i`) at `at`: play/pause alone where previous and next do not
    /// reach the player (a live stream).
    fn media_button(&self, i: usize, index: usize, at: (i32, i32)) -> Option<usize> {
        let skip = self.model.now_playing.get(index).is_some_and(|np| np.skip);
        layout::media_button_at(&self.elems[i], self.scale, at).filter(|&i| skip || i == 1)
    }

    /// The pointer is at body pixel `at` (`None`: off it): what it is over lights.
    fn set_hover(&mut self, at: Option<(i32, i32)>) {
        let hover = at.and_then(|at| layout::elem_at(&self.elems, at));
        let on = hover.zip(at);
        let kind = hover.map(|i| self.elems[i].elem);
        let on_media = match (kind, on) {
            (Some(Elem::NowPlaying { index }), Some((i, at))) => self.media_button(i, index, at),
            _ => None,
        };
        let on_voice = matches!(kind, Some(Elem::Voice)) && on.is_some_and(|(i, at)| layout::over_voice_button(&self.elems[i], self.scale, at));
        let on_pip = match (kind, at) {
            (Some(Elem::Pager), Some((x, _))) => layout::pip_at(self.width, self.scale, self.model.now_playing.len(), x),
            _ => None,
        };
        let changed = hover != self.hit.hover
            || on_media != self.hit.hover_media
            || on_voice != self.hit.hover_voice
            || on_pip != self.hit.hover_pip;
        self.hit.hover_pip = on_pip;
        self.hit.hover_media = on_media;
        self.hit.hover_voice = on_voice;
        self.hit.hover = hover;
        if changed {
            self.mark(Dirty::Overlay);
        }
    }
}

impl View {
    /// The audio card read (when it is the one shown) or let go of, with its volume watches, its
    /// meters and its timer.
    pub(super) fn follow_audio(&mut self) {
        self.audio = None;
        if self.panel != Panel::Audio {
            if !self.hwnd.is_invalid() {
                let _ = unsafe { KillTimer(Some(self.hwnd), METER_TIMER) };
            }
            return;
        }
        let max_h = self.px(self.room()) - self.px(scene::FOOTER_H);
        match Audio::open(&self.config, self.hwnd, self.scale, self.px(scene::W), max_h) {
            Ok(audio) => self.audio = Some(audio),
            Err(e) => eprintln!("audio: the devices could not be read ({e:#})"),
        }
    }

    /// Draw what the audio card has to show anew, and put it on screen.
    pub(super) fn show_audio(&mut self) {
        let Some(audio) = self.audio.as_mut() else { return };
        match audio.dirty {
            Dirty::Nothing => {}
            Dirty::Layout => {
                audio.lay_out();
                let mut point = cursor();
                let _ = unsafe { ScreenToClient(self.hwnd, &mut point) };
                let at = self.body_point(point.x, point.y);
                if let Some(audio) = self.audio.as_mut() {
                    audio.set_hover(at);
                    audio.draw();
                }
                // The card eases to its new height, as every card.
                self.relayout();
            }
            _ => {
                audio.draw();
                self.present((0, 0), 255);
            }
        }
    }

    /// Client pixel `(x, y)` as the body's own, when it is on the audio card's body (not its footer, nor
    /// off the card).
    fn body_point(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        let foot = self.px(self.shown_height()) - self.px(scene::FOOTER_H);
        let audio = self.audio.as_ref()?;
        ((0..audio.width).contains(&x) && (0..foot.min(audio.height)).contains(&y)).then_some((x, y + audio.scrolled()))
    }

    /// The pointer moved to client pixel `(x, y)`: a slider held follows it, else what it is on lights.
    pub(super) fn audio_moved(&mut self, x: i32, y: i32) {
        let at = self.body_point(x, y);
        let Some(audio) = self.audio.as_mut() else { return };
        if !audio.dragged((x, y + audio.scrolled())) {
            audio.set_hover(at);
        }
        self.show_audio();
    }

    pub(super) fn audio_left(&mut self) {
        if let Some(audio) = self.audio.as_mut().filter(|a| a.hit.drag.is_none()) {
            audio.set_hover(None);
            self.show_audio();
        }
    }

    pub(super) fn audio_pressed(&mut self, x: i32, y: i32) {
        let Some(at) = self.body_point(x, y) else { return };
        let Some(audio) = self.audio.as_mut() else { return };
        audio.press(at);
        if audio.hit.drag.is_some() {
            // Held to the slider wherever the pointer goes, until the button is let go of.
            let _ = unsafe { SetCapture(self.hwnd) };
        }
        self.show_audio();
    }

    pub(super) fn audio_released(&mut self, x: i32, y: i32) -> Option<After> {
        // Taken on a press on a slider (whose row can have gone since). Losing it ends the drag, so the
        // drag is ended first.
        let at = self.body_point(x, y);
        let audio = self.audio.as_mut()?;
        let after = if audio.hit.drag.is_some() {
            audio.let_go(true);
            None
        } else {
            audio.release(at)
        };
        let _ = unsafe { ReleaseCapture() };
        self.show_audio();
        after
    }

    /// The mouse was taken away mid-drag (another window came up): the slider stays where it is.
    pub(super) fn audio_capture_lost(&mut self) {
        if let Some(audio) = self.audio.as_mut().filter(|a| a.hit.drag.is_some()) {
            audio.let_go(false);
            self.show_audio();
        }
    }

    /// The wheel turned `raw` over client pixel `(x, y)`: a page, the card scrolled, an app's volume
    /// or an endpoint's.
    pub(super) fn audio_wheel(&mut self, raw: i32, x: i32, y: i32) {
        let at = self.body_point(x, y);
        let Some(audio) = self.audio.as_mut() else { return };
        if at.is_some_and(|at| audio.wheel_rows(at, raw)) {
            // What came under the pointer lights.
            let at = self.body_point(x, y);
            self.audio.iter_mut().for_each(|a| a.set_hover(at));
        } else {
            audio.scroll_volume(at, crate::win::volume_delta(raw, crate::win::touchpad_delta(raw)));
        }
        self.show_audio();
    }

    pub(super) fn audio_volume_moved(&mut self) {
        if let Some(audio) = self.audio.as_mut() {
            audio.refresh_volumes();
            self.show_audio();
        }
    }

    pub(super) fn audio_tick(&mut self) {
        // While the card moves, its frames come first: the peaks can wait a fifth of a second.
        if self.ease.is_some() || self.swap.is_some() {
            return;
        }
        if let Some(audio) = self.audio.as_mut() {
            audio.tick();
            self.show_audio();
        }
    }

    /// The tray read the devices again.
    pub(super) fn audio_devices_moved(&mut self) {
        if let Some(audio) = self.audio.as_mut() {
            audio.follow_devices();
            self.show_audio();
        }
    }

    /// The body's height in DIPs, for the scene.
    pub(super) fn audio_height(&self) -> f32 {
        self.audio.as_ref().map_or(0.0, |a| a.height() as f32 / self.scale)
    }
}

/// Play the Windows volume-change ding (`SystemDefault`), async and best-effort.
fn beep_volume() {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::MB_OK;
    unsafe {
        let _ = MessageBeep(MB_OK);
    }
}
