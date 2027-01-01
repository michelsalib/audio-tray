//! Putting our own visuals into a tray icon (the strip), and taking the shell's indicators out of
//! the way. The XAML accessors the rest of the TAP shares are in [`crate::xaml`].
//!
//! The tree shape is never changed; we *set a property*:
//! `XamlReader.Load(markup)` → live element → `ContentPresenter.Content = it`
//! (why not `CreateInstance`/`Children.Append`: see FINDINGS.md).
//!
//! Everything here must run on the XAML UI thread; calls from any other thread fail
//! with `RPC_E_WRONG_THREAD`.

use crate::log::logf;
use crate::skin::{Strip, StripSkin};
use crate::winrt::{
    IAutomationPropertiesStatics, IContentPresenter, IDependencyObject, IFrameworkElement,
    IUIElement, AUTOMATION_PROPERTIES, VISIBILITY_COLLAPSED,
};
use crate::xaml::{element, factory, hstring_abi, load_xaml, object_from_handle, set_visible};
use crate::xamlom::{IXamlDiagnostics, InstanceHandle};
use core::ffi::c_void;
use windows::Win32::Foundation::S_OK;
use windows_core::{IInspectable, Interface, HSTRING};

/// Segoe Fluent mute glyphs; match the flyout's so the two agree on how "muted" looks.
const GLYPH_MUTE: char = '\u{E74F}';
const GLYPH_MIC_OFF: char = '\u{EC54}';

/// Warm tint on a muted segment, a second signal after the glyph swap.
const MUTED_TINT: &str = "#E8836A";

/// The recording dot, as fractions of the glyph box: disc radius, ring width, centre.
/// Must stay in step with `audio_tray::theme`'s `REC_*` (same badge on the same glyph).
const REC_R: f64 = 0.15;
const REC_BORDER: f64 = 0.05;
const REC_CX: f64 = 0.87;
const REC_CY: f64 = 0.14;

/// The dot's fill: `audio_tray::theme::RECORDING`, opaque.
const RECORDING_FILL: &str = "#FFE81123";

/// The ring: always white, since the accent behind it is the user's and may not contrast with red.
const RECORDING_RING: &str = "#FFFFFFFF";

// Pill geometry in effective pixels (XAML applies DPI scale), mirroring the Control Center
// button. Two 32-epx segments, no Border padding, so each hover plate fills its half.
// `PILL_H` is load-bearing: without it the Border shrink-wraps the FontIcon boxes and clips
// glyph ink overshoot. See FINDINGS.md, "The agreed design".
const PILL_H: u32 = 32;
const PILL_RADIUS: u32 = 6;

/// Gap between the pill and its notification-icon slot on all sides. Equals the 4-epx vertical
/// inset of Explorer's own hover plate, so its surround is even. See FINDINGS.md,
/// "Explorer's own hover plate, and the one lever over it".
const PILL_MARGIN: u32 = 4;
const SEGMENT_W: u32 = 32;
const GLYPH_PX: u32 = 16;

/// The `x:` namespace. The root must declare it itself (standalone parse); without it the
/// parse fails with `0x802B000A` and the strip silently never appears.
const XAML_NS_X: &str = "http://schemas.microsoft.com/winfx/2006/xaml";

/// `x:Name`s of the two interactive segments, found again by name in the recorded tree
/// to attach handlers.
pub const SEGMENT_OUT: &str = "AudioTrayOutput";
pub const SEGMENT_IN: &str = "AudioTrayInput";

/// The hover is a glyph lift, no plate: each segment carries its icons twice, at rest size and
/// at [`GLYPH_LIFT_PX`], and hover cross-fades from one to the other. Plates over the pill
/// (flush halves, inset chips) all looked heavy next to Explorer's own plate; see FINDINGS.md,
/// "The hover treatment". Two copies rather than a `ScaleTransform`: opacity is the one property
/// the handlers can set without more WinRT plumbing.
const GLYPH_LIFT_PX: u32 = 18;

/// Name suffix of a segment's lifted copy (its parts are `{segment}Lift{part}`).
const LIFT: &str = "Lift";
/// Name suffix of the `Grid` holding one copy of a segment's icons.
pub const PART_ICONS: &str = "Icons";

/// On the pill, resting glyphs are dimmed so the hovered one stands out by coming to full white.
/// Without a pill they stay at full strength, like the tray's other icons.
const REST_OPACITY_ACCENT: f64 = 0.72;

/// Opacity of a segment's resting icons, for the strip as configured.
pub fn rest_opacity(accent: Option<[u8; 3]>, kind: Strip) -> f64 {
    if accent.is_some() && kind == Strip::Pill { REST_OPACITY_ACCENT } else { 1.0 }
}

/// `x:Name`s of the capsule filled to the volume and its figures ([`Strip::Level`]).
pub const LEVEL: &str = "AudioTrayLevel";
pub const LEVEL_TEXT: &str = "AudioTrayLevelText";
/// The capsule's size (the app's hook knows where it ends: `STRIP_SPLIT`), and the height of the strip
/// that has it.
const LEVEL_W: u32 = 58;
const LEVEL_H: u32 = 24;
const LEVEL_STRIP_H: u32 = 40;
/// The bare input's button beside the capsule, and the room before it. Narrower than a pill's half, and
/// with no margin after it: the Quick Settings button pads its first icon, and the two added up to a
/// hole between the microphone and the network. (The hook's `STRIP_SPLIT` counts these too.)
const LEVEL_IN_W: u32 = 26;
const LEVEL_IN_GAP: u32 = 3;

/// The `x:Name` of a segment's lifted copy.
pub fn lifted(segment: &str) -> String {
    format!("{segment}{LIFT}")
}

/// Accent alpha: half, to match the Control Center button's weight. Applied as alpha (not
/// pre-blended) so the taskbar backdrop shows through.
const PILL_ALPHA: u8 = 0x80;

/// What the strip should currently show. `PartialEq` so a no-op restyle can skip the rebuild.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct StripState {
    pub output_glyph: char,
    pub input_glyph: char,
    pub output_muted: bool,
    pub input_muted: bool,
    /// An app holds the microphone open (red dot). Independent of `input_muted`, as in Windows.
    pub input_recording: bool,
    /// Accent fill for the pill. `None` draws bare glyphs on the taskbar.
    pub accent: Option<[u8; 3]>,
    /// Alpha applied to `accent`. See [`PILL_ALPHA`].
    pub accent_alpha: u8,
    /// Collapse Explorer's own volume glyph, which our strip duplicates.
    pub hide_system_volume: bool,
    /// Collapse Explorer's "microphone in use" indicator, which our recording dot replaces.
    /// It only exists while recording, so it is found and hidden mid-session.
    pub hide_system_mic: bool,
    /// Collapse Explorer's keyboard-layout indicator ("FRA"). Not replaced by the strip, so hidden
    /// whether or not it is drawn.
    pub hide_system_language: bool,
}

impl Default for StripState {
    fn default() -> Self {
        Self {
            output_glyph: '\u{E767}', // Volume
            input_glyph: '\u{E720}',  // Microphone
            output_muted: false,
            input_muted: false,
            input_recording: false,
            accent: None,
            accent_alpha: PILL_ALPHA,
            hide_system_volume: false,
            hide_system_mic: false,
            hide_system_language: false,
        }
    }
}

impl StripState {
    /// Parse the init-data payload (`out=E767;in=E720;outmuted=1`). Unknown keys are ignored
    /// so the format can grow without breaking an older TAP.
    pub fn parse(data: &str) -> Self {
        let mut state = Self::default();
        for (key, value) in tap_proto::init_pairs(data) {
            let value = value.as_str();
            let glyph = || {
                u32::from_str_radix(value.trim(), 16)
                    .ok()
                    .and_then(char::from_u32)
            };
            let flag = || matches!(value.trim(), "1" | "true");
            use tap_proto::key;
            match key.trim() {
                key::OUT => state.output_glyph = glyph().unwrap_or(state.output_glyph),
                key::IN => state.input_glyph = glyph().unwrap_or(state.input_glyph),
                key::OUT_MUTED => state.output_muted = flag(),
                key::IN_MUTED => state.input_muted = flag(),
                key::IN_RECORDING => state.input_recording = flag(),
                key::ACCENT => state.accent = parse_rgb(value.trim()),
                key::ALPHA => {
                    state.accent_alpha =
                        u8::from_str_radix(value.trim(), 16).unwrap_or(state.accent_alpha)
                }
                key::HIDE_VOLUME => state.hide_system_volume = flag(),
                key::HIDE_MIC => state.hide_system_mic = flag(),
                key::HIDE_LANGUAGE => state.hide_system_language = flag(),
                _ => {}
            }
        }
        state
    }
}

use tap_proto::{GLYPH_ROUND_EARBUDS as EARBUDS_ROUND, GLYPH_WIRELESS_EARBUDS as EARBUDS_WIRELESS};

/// Stroke width of the hand-drawn icons, as a fraction of the box. Must equal
/// `2 × OUTLINE_HW` in `audio_tray::icons`.
const VECTOR_STROKE: f64 = 0.060;

/// One shape of a hand-drawn icon, in normalised (0..1, y down) space like
/// `audio_tray::icons::Shape`.
enum Vector {
    /// Stroked outline of a circle.
    Circle { cx: f64, cy: f64, r: f64 },
    /// Stroked upright capsule: a bud's stem (the raster version's slight tilt is invisible at 16 epx).
    Stem { cx: f64, top: f64, bottom: f64, r: f64 },
}

/// The shapes for a marker codepoint, or `None` for an ordinary font glyph. Coordinates must
/// stay in step with `audio_tray::icons::render_earbuds` / `render_round_earbuds`.
fn vector_icon(glyph: char) -> Option<&'static [Vector]> {
    // AirPods-style: a round bud on a slim stem.
    const WIRELESS: &[Vector] = &[
        Vector::Circle { cx: 0.31, cy: 0.27, r: 0.135 },
        Vector::Stem { cx: 0.295, top: 0.30, bottom: 0.78, r: 0.055 },
        Vector::Circle { cx: 0.69, cy: 0.27, r: 0.135 },
        Vector::Stem { cx: 0.705, top: 0.30, bottom: 0.78, r: 0.055 },
    ];
    // Sony WF / Galaxy Buds silhouette: a round body with a smaller ear-tip fused
    // at its inner-lower edge, mirrored so the tips face each other.
    const ROUND: &[Vector] = &[
        Vector::Circle { cx: 0.28, cy: 0.475, r: 0.155 },
        Vector::Circle { cx: 0.37, cy: 0.595, r: 0.085 },
        Vector::Circle { cx: 0.72, cy: 0.475, r: 0.155 },
        Vector::Circle { cx: 0.63, cy: 0.595, r: 0.085 },
    ];
    match glyph {
        EARBUDS_WIRELESS => Some(WIRELESS),
        EARBUDS_ROUND => Some(ROUND),
        _ => None,
    }
}

/// `Visibility` attribute value.
fn visibility(visible: bool) -> &'static str {
    if visible {
        "Visible"
    } else {
        "Collapsed"
    }
}

/// One icon inside a segment, named so a restyle can find it: a `FontIcon`, or hand-drawn shapes
/// for the two icons Segoe Fluent lacks. Shapes cannot inherit `Foreground`, so they stroke
/// `colour` or white.
fn icon_markup(glyph: char, size: u32, colour: Option<&str>, name: &str, visible: bool) -> String {
    let shown = visibility(visible);
    let Some(shapes) = vector_icon(glyph) else {
        let fg = colour.map_or(String::new(), |c| format!(r#" Foreground="{c}""#));
        return format!(
            r##"      <FontIcon x:Name="{name}" FontFamily="Segoe Fluent Icons" Glyph="&#x{:04X};" FontSize="{size}"
                VerticalAlignment="Center" HorizontalAlignment="Center" Visibility="{shown}"{fg}/>"##,
            glyph as u32
        );
    };

    let box_px = f64::from(size);
    let stroke = colour.unwrap_or("#FFFFFFFF");
    let width = VECTOR_STROKE * box_px;

    // Fit the ink to the box so it matches the neighbouring font glyph's size: uniform scale
    // about the centre; the stroke is a weight and is *not* scaled.
    let half = VECTOR_STROKE / 2.0;
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut include = |ax: f64, ay: f64, bx: f64, by: f64| {
        x0 = x0.min(ax);
        y0 = y0.min(ay);
        x1 = x1.max(bx);
        y1 = y1.max(by);
    };
    for shape in shapes {
        match *shape {
            Vector::Circle { cx, cy, r } => {
                include(cx - r - half, cy - r - half, cx + r + half, cy + r + half)
            }
            Vector::Stem { cx, top, bottom, r } => {
                include(cx - r - half, top - r - half, cx + r + half, bottom + r + half)
            }
        }
    }
    let (span_x, span_y) = (x1 - x0, y1 - y0);
    let fit = 1.0 / span_x.max(span_y);
    let (pad_x, pad_y) = ((1.0 - span_x * fit) / 2.0, (1.0 - span_y * fit) / 2.0);
    let at = |x: f64, y: f64| (((x - x0) * fit + pad_x) * box_px, ((y - y0) * fit + pad_y) * box_px);
    let of = |v: f64| v * fit * box_px;

    let mut drawn = String::new();
    for shape in shapes {
        // Absolute positions in a fixed box, hence a `Canvas`.
        let element = match *shape {
            Vector::Circle { cx, cy, r } => {
                let (left, top) = at(cx - r, cy - r);
                format!(
                    r#"        <Ellipse Canvas.Left="{left:.3}" Canvas.Top="{top:.3}" Width="{0:.3}" Height="{0:.3}"
                 Stroke="{stroke}" StrokeThickness="{width:.3}"/>"#,
                    of(2.0 * r)
                )
            }
            Vector::Stem { cx, top, bottom, r } => {
                let (left, y) = at(cx - r, top - r);
                format!(
                    r#"        <Rectangle Canvas.Left="{left:.3}" Canvas.Top="{y:.3}" Width="{:.3}" Height="{:.3}"
                   RadiusX="{0:.3}" RadiusY="{0:.3}" Stroke="{stroke}" StrokeThickness="{width:.3}"/>"#,
                    of(2.0 * r),
                    of(bottom - top + 2.0 * r),
                )
            }
        };
        drawn.push('\n');
        drawn.push_str(&element);
    }
    format!(
        r#"      <Canvas x:Name="{name}" Width="{box_px}" Height="{box_px}" Visibility="{shown}"
              VerticalAlignment="Center" HorizontalAlignment="Center">{drawn}
      </Canvas>"#
    )
}

/// Name suffixes of a segment's icon variants; see [`segment_icons`].
const PART_GLYPH: &str = "Glyph";
const PART_MUTED: &str = "Muted";
const PART_WIRELESS: &str = "Wireless";
const PART_ROUND: &str = "Round";
const PART_REC: &str = "Rec";

/// Placeholder for the font glyph while a hand-drawn icon is showing (it stays collapsed).
const GLYPH_PLACEHOLDER: char = '\u{E767}';

/// Which variants of a segment are visible, and the font glyph to show.
#[derive(Debug, PartialEq, Eq)]
struct Shown {
    glyph: char,
    font: bool,
    muted: bool,
    wireless: bool,
    round: bool,
    recording: bool,
}

fn shown(glyph: char, muted: bool, recording: bool) -> Shown {
    Shown {
        glyph: if vector_icon(glyph).is_some() { GLYPH_PLACEHOLDER } else { glyph },
        font: !muted && vector_icon(glyph).is_none(),
        muted,
        wireless: !muted && glyph == EARBUDS_WIRELESS,
        round: !muted && glyph == EARBUDS_ROUND,
        recording,
    }
}

/// Extra room beyond the badge's overhang so scale rounding cannot shave the ring.
const REC_SLACK: f64 = 1.0;

/// Badge geometry in epx: wrapper `Grid` side, `Ellipse` box and stroke, and its offset.
struct Badge {
    grid: f64,
    width: f64,
    thickness: f64,
    left: f64,
    top: f64,
}

/// Badge geometry for a `box_px`-square glyph box. Invariant (tested): the ring, stroke
/// included, lands inside the wrapper.
fn badge_geometry(box_px: f64) -> Badge {
    // A XAML stroke straddles its outline, so the box is the disc plus one thickness; the
    // ring is clamped to at least 1 epx, as in the rasteriser.
    let thickness = (REC_BORDER * box_px).max(1.0);
    let width = 2.0 * REC_R * box_px + thickness;
    // Outer ring radius in pixels (accounts for the clamp).
    let outer = (width + thickness) / 2.0;
    let (cx, cy) = (REC_CX * box_px, REC_CY * box_px);
    let pad = (cx + outer - box_px).max(outer - cy).max(0.0) + REC_SLACK;
    Badge {
        grid: box_px + 2.0 * pad,
        width,
        thickness,
        // Equal padding keeps the badge's offset from the (centred) glyph unchanged.
        left: pad + cx - width / 2.0,
        top: pad + cy - width / 2.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ring overhangs the glyph box and the tray clips overflow, so it must fit the
    /// wrapper at every size.
    #[test]
    fn the_ring_fits_inside_its_wrapper() {
        for size in 8..=64 {
            let b = badge_geometry(f64::from(size));
            let half = b.thickness / 2.0;
            let (x0, y0) = (b.left - half, b.top - half);
            let (x1, y1) = (b.left + b.width + half, b.top + b.width + half);
            assert!(x0 >= 0.0 && y0 >= 0.0, "size {size}: badge starts at {x0},{y0}");
            assert!(
                x1 <= b.grid && y1 <= b.grid,
                "size {size}: badge reaches {x1},{y1} of a {} wrapper",
                b.grid
            );
        }
    }

    /// Every part [`restyle_in_place`] looks up must be in the markup, for both segments and with
    /// or without a pill — otherwise every restyle falls back to a rebuild.
    #[test]
    fn the_markup_names_every_part_a_restyle_needs() {
        let accent = Some([0x20, 0x40, 0x60]);
        for (accent, kind) in [(None, Strip::Pill), (accent, Strip::Pill), (accent, Strip::Level)] {
            let skin = StripSkin { kind, ink: "#FF000000".into(), ..Default::default() };
            let markup = strip_markup(StripState { accent, ..StripState::default() }, &skin, Some(40));
            assert_eq!(markup.contains(LEVEL_TEXT), kind == Strip::Level);
            for segment in [SEGMENT_OUT.to_string(), lifted(SEGMENT_OUT), SEGMENT_IN.to_string(), lifted(SEGMENT_IN)] {
                for part in [PART_GLYPH, PART_MUTED, PART_WIRELESS, PART_ROUND, PART_REC, PART_ICONS] {
                    let name = format!(r#"x:Name="{segment}{part}""#);
                    assert_eq!(markup.matches(&name).count(), 1, "{name} with accent {accent:?}, {kind:?}");
                }
            }
        }
    }

    /// Exactly one icon variant shows: the font glyph, the muted glyph, or one of the earbuds.
    #[test]
    fn exactly_one_icon_variant_shows() {
        for glyph in ['\u{E7F6}', EARBUDS_WIRELESS, EARBUDS_ROUND] {
            for muted in [false, true] {
                let s = shown(glyph, muted, false);
                let visible = [s.font, s.muted, s.wireless, s.round].iter().filter(|&&v| v).count();
                assert_eq!(visible, 1, "glyph {:04X} muted {muted}", glyph as u32);
                // A hand-drawn icon leaves a valid font glyph behind (it is set, then collapsed).
                assert!(vector_icon(s.glyph).is_none());
            }
        }
    }

    /// The live style's narrower input button holds the lifted icon and its recording dot unclipped.
    #[test]
    fn the_lifted_icon_fits_the_bare_input() {
        assert!(badge_geometry(f64::from(GLYPH_LIFT_PX)).grid <= f64::from(LEVEL_IN_W));
    }

    /// Equal padding must not shift the badge relative to the glyph centre.
    #[test]
    fn the_badge_keeps_its_offset_from_the_glyph_centre() {
        for size in 8..=64 {
            let box_px = f64::from(size);
            let b = badge_geometry(box_px);
            let centre = b.grid / 2.0;
            let badge_centre = b.left + b.width / 2.0;
            let wanted = (REC_CX - 0.5) * box_px;
            assert!(
                (badge_centre - centre - wanted).abs() < 1e-9,
                "size {size}: badge centre {} off the glyph centre, wanted {wanted}",
                badge_centre - centre
            );
        }
    }
}

/// Every icon variant of a segment, with only the current one visible, plus the recording dot:
/// a restyle then flips visibility and sets a glyph instead of rebuilding the strip
/// ([`restyle_in_place`]). The variants are the device glyph (base colour), the muted glyph (warm
/// tint, fixed), and the two hand-drawn earbuds.
///
/// The dot is placed relative to the glyph box (as in the flyout), inside a centred `Grid`
/// padded by the ring's overhang: an `Ellipse` outside its parent gets clipped by the tray,
/// unlike font ink overshoot. The padding is equal on all sides, so the wrapper does not move
/// the icons (tested by `the_badge_keeps_its_offset_from_the_glyph_centre`).
#[allow(clippy::too_many_arguments)]
fn segment_icons(
    name: &str,
    glyph: char,
    muted_glyph: char,
    size: u32,
    base: Option<&str>,
    muted: bool,
    recording: bool,
    opacity: f64,
    muted_tint: &str,
) -> String {
    let show = shown(glyph, muted, recording);
    let icons = [
        icon_markup(show.glyph, size, base, &format!("{name}{PART_GLYPH}"), show.font),
        icon_markup(muted_glyph, size, Some(muted_tint), &format!("{name}{PART_MUTED}"), show.muted),
        icon_markup(EARBUDS_WIRELESS, size, base, &format!("{name}{PART_WIRELESS}"), show.wireless),
        icon_markup(EARBUDS_ROUND, size, base, &format!("{name}{PART_ROUND}"), show.round),
    ]
    .join("\n");
    let Badge { grid, width, thickness, left, top } = badge_geometry(f64::from(size));
    let rec = visibility(show.recording);
    format!(
        r##"      <Grid x:Name="{name}{PART_ICONS}" Width="{grid:.2}" Height="{grid:.2}" Opacity="{opacity}"
            VerticalAlignment="Center" HorizontalAlignment="Center">
        <Grid.OpacityTransition><ScalarTransition Duration="0:0:0.12"/></Grid.OpacityTransition>
{icons}
        <Ellipse x:Name="{name}{PART_REC}" Visibility="{rec}"
                 Width="{width:.2}" Height="{width:.2}" Fill="{RECORDING_FILL}"
                 Stroke="{RECORDING_RING}" StrokeThickness="{thickness:.2}"
                 HorizontalAlignment="Left" VerticalAlignment="Top"
                 Margin="{left:.2},{top:.2},0,0"/>
      </Grid>"##
    )
}

/// Updates the strip that is up to `state` with property sets alone: glyph, mute and recording
/// changes. Returns false if any part is missing or refused (the caller then rebuilds). Accent
/// and hide flags are not covered: those come with a rebuild.
///
/// # Safety
/// XAML UI thread only, behind the sweep's quiet gate.
pub unsafe fn restyle_in_place(diagnostics: &IXamlDiagnostics, state: StripState) -> bool {
    let segments = [
        (SEGMENT_OUT.to_string(), state.output_glyph, state.output_muted, false),
        (lifted(SEGMENT_OUT), state.output_glyph, state.output_muted, false),
        (SEGMENT_IN.to_string(), state.input_glyph, state.input_muted, state.input_recording),
        (lifted(SEGMENT_IN), state.input_glyph, state.input_muted, state.input_recording),
    ];
    let mut ok = true;
    for (name, glyph, muted, recording) in segments {
        let show = shown(glyph, muted, recording);
        let part = |suffix: &str| crate::tree::newest(crate::tree::find_by_name(&format!("{name}{suffix}")));
        let (Some(font), Some(muted_icon), Some(wireless), Some(round), Some(rec)) = (
            part(PART_GLYPH),
            part(PART_MUTED),
            part(PART_WIRELESS),
            part(PART_ROUND),
            part(PART_REC),
        ) else {
            return false;
        };
        ok &= set_glyph(diagnostics, font, show.glyph);
        ok &= set_visible(diagnostics, font, show.font);
        ok &= set_visible(diagnostics, muted_icon, show.muted);
        ok &= set_visible(diagnostics, wireless, show.wireless);
        ok &= set_visible(diagnostics, round, show.round);
        ok &= set_visible(diagnostics, rec, show.recording);
    }
    if ok {
        logf!("restyle: updated in place");
    }
    ok
}

/// The strip markup: two equal segments, output glyph then input glyph.
///
/// The root declares its own `xmlns` (standalone parse). Without a pill, unmuted glyphs set
/// no `Foreground` and so follow the taskbar's theme brush.
fn strip_markup(state: StripState, skin: &StripSkin, level: Option<u8>) -> String {
    if skin.kind == Strip::Level {
        return level_markup(state, skin, level);
    }
    let base = state.accent.map(|rgb| on_accent(rgb, state.accent_alpha));
    let rest = rest_opacity(state.accent, Strip::Pill);
    let segment = |name: &str,
                   glyph: char,
                   muted_glyph: char,
                   size: u32,
                   width: u32,
                   muted: bool,
                   recording: bool| {
        // `Background="Transparent"` is load-bearing: a null background is not hit-testable.
        // The lifted copy is pre-built at `Opacity="0"` so hover only sets doubles.
        format!(
            r##"    <Grid x:Name="{name}" Width="{width}" Background="Transparent">
{}
{}
    </Grid>"##,
            segment_icons(name, glyph, muted_glyph, size, base, muted, recording, rest, MUTED_TINT),
            segment_icons(&lifted(name), glyph, muted_glyph, GLYPH_LIFT_PX, base, muted, recording, 0.0, MUTED_TINT)
        )
    };

    let strip = format!(
        // No `VerticalAlignment` on purpose: stretching makes each segment (and its hover
        // plate) the pill's full height.
        r#"  <StackPanel Orientation="Horizontal">
{}
{}
  </StackPanel>"#,
        segment(
            SEGMENT_OUT,
            state.output_glyph,
            GLYPH_MUTE,
            GLYPH_PX,
            SEGMENT_W,
            state.output_muted,
            false,
        ),
        segment(
            SEGMENT_IN,
            state.input_glyph,
            GLYPH_MIC_OFF,
            GLYPH_PX,
            SEGMENT_W,
            state.input_muted,
            state.input_recording,
        ),
    );

    match state.accent {
        // `r##`: the markup contains `="#`. The explicit `Height` is load-bearing (`PILL_H`).
        Some([r, g, b]) => {
            let a = state.accent_alpha;
            format!(
                r##"<Border xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="{XAML_NS_X}"
        AutomationProperties.Name="{STRIP_NAME}"
        Background="#{a:02X}{r:02X}{g:02X}{b:02X}" CornerRadius="{PILL_RADIUS}"
        Height="{PILL_H}" Margin="{PILL_MARGIN}" VerticalAlignment="Center">
{strip}
</Border>"##
            )
        }
        None => format!(
            r#"<StackPanel xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
            xmlns:x="{XAML_NS_X}"
            AutomationProperties.Name="{STRIP_NAME}"
            Orientation="Horizontal" VerticalAlignment="Center" HorizontalAlignment="Center">
{strip}
</StackPanel>"#
        ),
    }
}

/// The strip in the live style: the output a capsule filled to the volume with its figures, the input
/// bare. Their icons are the pill's own, so a restyle and the hover work the same.
fn level_markup(state: StripState, skin: &StripSkin, level: Option<u8>) -> String {
    let icons = |name: &str, glyph: char, muted_glyph: char, muted: bool, recording: bool, ink: &str| {
        // On the capsule's fill the warm tint would not be read: the glyph alone says muted.
        let muted_tint = if ink != skin.ink { ink } else { MUTED_TINT };
        format!(
            "{}\n{}",
            segment_icons(name, glyph, muted_glyph, GLYPH_PX, Some(ink), muted, recording, rest_opacity(state.accent, skin.kind), muted_tint),
            segment_icons(&lifted(name), glyph, muted_glyph, GLYPH_LIFT_PX, Some(ink), muted, recording, 0.0, muted_tint)
        )
    };
    // The capsule: its fill the volume, the icon and the figures on it.
    let output = format!(
        r#"    <Grid x:Name="{SEGMENT_OUT}" Width="{LEVEL_W}" Background="Transparent">
      <Border x:Name="{LEVEL}" Height="{LEVEL_H}" CornerRadius="{}" VerticalAlignment="Center"><Border.Background>{}</Border.Background></Border>
      <StackPanel Orientation="Horizontal" HorizontalAlignment="Left" Margin="5,0,0,0">
        <Grid Width="24">
{}
        </Grid>
        <TextBlock x:Name="{LEVEL_TEXT}" Text="{}" FontSize="11" Foreground="{}" Width="26" TextAlignment="Center" VerticalAlignment="Center"/>
      </StackPanel>
    </Grid>"#,
        LEVEL_H / 2,
        crate::skin::level_brush(skin, level),
        icons(SEGMENT_OUT, state.output_glyph, GLYPH_MUTE, state.output_muted, false, &skin.text),
        crate::skin::level_text(level),
        skin.text,
    );
    format!(
        r#"<Border xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="{XAML_NS_X}"
        AutomationProperties.Name="{STRIP_NAME}"
        Height="{LEVEL_STRIP_H}" Margin="{PILL_MARGIN},0,0,0" VerticalAlignment="Center">
  <StackPanel Orientation="Horizontal">
{output}
    <Grid x:Name="{SEGMENT_IN}" Width="{LEVEL_IN_W}" Margin="{LEVEL_IN_GAP},0,0,0" Background="Transparent">
{}
    </Grid>
  </StackPanel>
</Border>"#,
        icons(SEGMENT_IN, state.input_glyph, GLYPH_MIC_OFF, state.input_muted, state.input_recording, &skin.ink)
    )
}

fn parse_rgb(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim_start_matches('#');
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
        .map(|v| [(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Approximate (dark) taskbar ground the translucent accent is composited over before
/// judging contrast.
const TASKBAR_GROUND: [u8; 3] = [0x1F, 0x1F, 0x1F];

/// Relative luminance above which the foreground turns dark; matched to Quick Settings
/// (see FINDINGS.md, "The agreed design").
const DARK_FG_ABOVE: f32 = 0.32;

/// Legible foreground for the accent after `alpha` compositing over the taskbar.
fn on_accent(rgb: [u8; 3], alpha: u8) -> &'static str {
    let a = alpha as f32 / 255.0;
    let composite: Vec<f32> = (0..3)
        .map(|i| a * rgb[i] as f32 + (1.0 - a) * TASKBAR_GROUND[i] as f32)
        .collect();

    let channel = |c: f32| {
        let c = c / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        0.2126 * channel(composite[0]) + 0.7152 * channel(composite[1]) + 0.0722 * channel(composite[2]);
    if luminance > DARK_FG_ABOVE {
        "#FF1A1A1A"
    } else {
        "#FFFFFFFF"
    }
}

/// An element's automation name (for tray icons, the tooltip), used to identify icons.
/// `GetName` takes an `IDependencyObject*`; passing the plain `IInspectable` yields "".
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn automation_name(
    diagnostics: &IXamlDiagnostics,
    handle: InstanceHandle,
) -> Option<String> {
    let statics: IAutomationPropertiesStatics = factory(AUTOMATION_PROPERTIES)?;
    let element = element::<IDependencyObject>(diagnostics, handle)?;
    let mut raw: *mut c_void = core::ptr::null_mut();
    if statics.GetName(element.as_raw(), &mut raw) != S_OK || raw.is_null() {
        return None;
    }
    let name = core::mem::transmute::<*mut c_void, HSTRING>(raw);
    Some(name.to_string())
}

/// Every non-empty automation name in a subtree, breadth-first to `depth`.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn probe_names(
    diagnostics: &IXamlDiagnostics,
    root: InstanceHandle,
    depth: u32,
) -> Vec<(InstanceHandle, String, String)> {
    let mut found = Vec::new();
    let mut frontier = vec![root];
    for _ in 0..depth {
        let mut next = Vec::new();
        for handle in frontier {
            if let Some(name) = automation_name(diagnostics, handle) {
                if !name.is_empty() {
                    let ty = crate::tree::type_of(handle).unwrap_or_default();
                    found.push((handle, ty, name));
                }
            }
            next.extend(crate::tree::children_of(handle));
        }
        if next.is_empty() {
            break;
        }
        frontier = next;
    }
    found
}

/// Replace a tray icon's `ContentPresenter.Content` with our strip. Returns whether it landed.
///
/// # Safety
/// XAML UI thread only; `presenter` must be a live `ContentPresenter` handle.
pub unsafe fn set_chevron_content(
    diagnostics: &IXamlDiagnostics,
    presenter: InstanceHandle,
    state: StripState,
) -> bool {
    let Some(content) = load_xaml(&strip_markup(state, &crate::skin::strip(), crate::skin::level())) else {
        return false;
    };
    logf!(
        "XamlReader.Load ok -> {}",
        content.GetRuntimeClassName().map(|n| n.to_string()).unwrap_or_default()
    );

    let Some(target) = object_from_handle(diagnostics, presenter) else {
        logf!("could not resolve ContentPresenter 0x{presenter:x}");
        return false;
    };
    let Ok(presenter_iface) = target.cast::<IContentPresenter>() else {
        logf!("handle 0x{presenter:x} is not a ContentPresenter");
        return false;
    };

    // Re-enters `OnVisualTreeChange` synchronously. The thread id is logged because a hang
    // here means the wrong island's thread.
    logf!("setting content on 0x{presenter:x} from thread {}…", crate::tid());
    let hr = presenter_iface.put_Content(content.as_raw());
    if hr == S_OK {
        logf!("MUTATION SUCCEEDED — chevron content set on 0x{presenter:x}");
        true
    } else {
        logf!("put_Content failed: 0x{:08x}", hr.0);
        false
    }
}

/// The `ContentPresenter` inside a tray icon, found in the live tree. The recorded tree
/// misses re-parented children; see FINDINGS.md, "The presenter must be found live".
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn descendant_presenter(
    diagnostics: &IXamlDiagnostics,
    icon: InstanceHandle,
) -> Option<InstanceHandle> {
    crate::tree::descendant_of_class(diagnostics, icon, crate::winrt::CONTENT_PRESENTER)
}

/// Whether `presenter` currently holds *our* strip. The shell data-binds `Content` and can
/// overwrite a successful `put_Content`, so callers read back and re-apply.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn holds_our_strip(
    diagnostics: &IXamlDiagnostics,
    presenter: InstanceHandle,
) -> bool {
    let Some(iface) = element::<IContentPresenter>(diagnostics, presenter) else {
        return false;
    };
    let mut raw: *mut c_void = core::ptr::null_mut();
    if iface.get_Content(&mut raw) != S_OK || raw.is_null() {
        return false;
    }
    // Owned: dropping it releases `get_Content`'s reference.
    let content = IInspectable::from_raw(raw);
    // Identity (automation name), not shape: the shell can put its own `Border` here.
    let mut handle: InstanceHandle = 0;
    if diagnostics.GetHandleFromIInspectable(content.as_raw(), &mut handle) != S_OK || handle == 0 {
        return false;
    }
    automation_name(diagnostics, handle).as_deref() == Some(STRIP_NAME)
}

/// Automation name on the strip's root, how [`holds_our_strip`] recognises it. Never shown.
pub const STRIP_NAME: &str = "AudioTrayStrip";

/// Codepoints of Explorer's volume indicator (muted, speaker, four levels, disabled, bars), matched
/// inside `ControlCenterButton` only. Matched by glyph because the automation name is localised.
pub const VOLUME_GLYPHS: &[char] = &[
    '\u{E74F}', '\u{E767}', '\u{E992}', '\u{E993}', '\u{E994}', '\u{E995}', '\u{EA85}', '\u{EBC5}',
];

/// Codepoints of the shell's "microphone in use" indicator, matched inside `MainStack` only.
/// "Microphone + location" (`F47F`) is deliberately absent: hiding it would hide the location
/// warning too. `note_unknown_glyph` logs unrecognised tray glyphs if this needs extending.
pub const MIC_GLYPHS: &[char] = &['\u{E361}', '\u{E720}', '\u{EC71}', '\u{F12E}', '\u{E1D6}'];

/// Collapse one of the shell's own elements. Callers must save it with [`layout_of`] first
/// so [`restore_layout`] can put it back.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn collapse(diagnostics: &IXamlDiagnostics, handle: InstanceHandle) -> bool {
    let Some(object) = object_from_handle(diagnostics, handle) else {
        return false;
    };
    let Ok(element) = object.cast::<IUIElement>() else {
        logf!("handle 0x{handle:x} is not a UIElement — not collapsing");
        return false;
    };
    let hr = element.put_Visibility(VISIBILITY_COLLAPSED);
    if hr != S_OK {
        logf!("put_Visibility on 0x{handle:x} failed: 0x{:08x}", hr.0);
        return false;
    }

    // `Visibility` alone leaves the slot in Quick Settings; zeroing the width closes it.
    // Quiet on success: this is re-applied often.
    if let Ok(framework) = object.cast::<IFrameworkElement>() {
        let hr = framework.put_Width(0.0);
        let min = framework.put_MinWidth(0.0);
        if hr != S_OK || min != S_OK {
            logf!(
                "zeroing width of 0x{handle:x}: put_Width -> 0x{:08x}, put_MinWidth -> 0x{:08x}",
                hr.0,
                min.0
            );
        }
    }
    true
}

/// The layout properties [`collapse`] overwrites, as they were. Unset widths read as `NaN`
/// ("Auto"), which is what must be restored, never `0.0`.
#[derive(Clone, Copy)]
pub struct Layout {
    visibility: i32,
    width: f64,
    min_width: f64,
}

/// Reads the properties [`collapse`] is about to overwrite.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn layout_of(diagnostics: &IXamlDiagnostics, handle: InstanceHandle) -> Option<Layout> {
    let element = element::<IUIElement>(diagnostics, handle)?;
    let mut visibility = 0i32;
    if element.get_Visibility(&mut visibility) != S_OK {
        return None;
    }
    // Non-FrameworkElements have no width; `NaN` means "unset".
    let (mut width, mut min_width) = (f64::NAN, f64::NAN);
    if let Ok(framework) = element.cast::<IFrameworkElement>() {
        if framework.get_Width(&mut width) != S_OK {
            width = f64::NAN;
        }
        if framework.get_MinWidth(&mut min_width) != S_OK {
            min_width = f64::NAN;
        }
    }
    Some(Layout {
        visibility,
        width,
        min_width,
    })
}

/// How putting something back turned out. `Gone` is success (e.g. the app exited and its
/// icon went with it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restored {
    /// Put back as it was.
    Done,
    /// The element no longer exists, so nothing needed doing.
    Gone,
    /// The element is still there and refused the write.
    Failed,
}

impl std::fmt::Display for Restored {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Done => "restored",
            Self::Gone => "already gone",
            Self::Failed => "FAILED",
        })
    }
}

/// Puts back what [`layout_of`] read.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn restore_layout(
    diagnostics: &IXamlDiagnostics,
    handle: InstanceHandle,
    layout: Layout,
) -> Restored {
    let Some(object) = object_from_handle(diagnostics, handle) else {
        return Restored::Gone;
    };
    let Ok(element) = object.cast::<IUIElement>() else {
        return Restored::Failed;
    };
    let mut ok = element.put_Visibility(layout.visibility) == S_OK;
    if let Ok(framework) = object.cast::<IFrameworkElement>() {
        ok &= framework.put_Width(layout.width) == S_OK;
        ok &= framework.put_MinWidth(layout.min_width) == S_OK;
    }
    if ok {
        Restored::Done
    } else {
        Restored::Failed
    }
}

/// The presenter's current `Content` as an owned raw reference. Empty content is
/// `Some(null)` (restorable); `None` means it could not be read.
///
/// # Safety
/// XAML UI thread only. The caller owns the returned reference.
pub unsafe fn content_of(
    diagnostics: &IXamlDiagnostics,
    presenter: InstanceHandle,
) -> Option<*mut c_void> {
    let iface = element::<IContentPresenter>(diagnostics, presenter)?;
    let mut raw: *mut c_void = core::ptr::null_mut();
    (iface.get_Content(&mut raw) == S_OK).then_some(raw)
}

/// Sets `Content` from a raw pointer (the inverse of [`content_of`]). Does not consume the reference.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn set_content_raw(
    diagnostics: &IXamlDiagnostics,
    presenter: InstanceHandle,
    content: *mut c_void,
) -> Restored {
    let Some(object) = object_from_handle(diagnostics, presenter) else {
        return Restored::Gone;
    };
    let Ok(iface) = object.cast::<IContentPresenter>() else {
        return Restored::Failed;
    };
    let hr = iface.put_Content(content);
    if hr != S_OK {
        logf!("restoring content of 0x{presenter:x} failed: 0x{:08x}", hr.0);
        return Restored::Failed;
    }
    Restored::Done
}

/// Laid-out size of a presenter's content (our pill); the presenter itself always fills the slot.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn content_size(
    diagnostics: &IXamlDiagnostics,
    presenter: InstanceHandle,
) -> Option<(f64, f64)> {
    let iface = element::<IContentPresenter>(diagnostics, presenter)?;
    let mut raw: *mut c_void = core::ptr::null_mut();
    if iface.get_Content(&mut raw) != S_OK || raw.is_null() {
        return None;
    }
    // Owned: dropping it releases `get_Content`'s reference.
    let content = IInspectable::from_raw(raw);
    let framework = content.cast::<IFrameworkElement>().ok()?;
    let mut width = 0.0f64;
    let mut height = 0.0f64;
    (framework.get_ActualWidth(&mut width) == S_OK
        && framework.get_ActualHeight(&mut height) == S_OK)
        .then_some((width, height))
}

/// Set a `FontIcon`'s `Glyph` in place.
///
/// # Safety
/// XAML UI thread only.
pub unsafe fn set_glyph(diagnostics: &IXamlDiagnostics, handle: InstanceHandle, glyph: char) -> bool {
    let Some(icon) = element::<crate::winrt::IFontIcon>(diagnostics, handle) else {
        return false;
    };
    let value = HSTRING::from(glyph.to_string());
    icon.put_Glyph(hstring_abi(&value)) == S_OK
}
