//! Design tokens for the audio card's body: layout dimensions (DIPs), Fluent glyphs and fonts. The
//! look every panel shares (the mode, the accent, the panel's ground) is [`crate::theme`]'s,
//! re-exported here.

use std::sync::OnceLock;

use ab_glyph::FontVec;

use crate::icons::glyph;
pub(super) use crate::theme::{endpoint_glyph, panel_accent, recording_dot, text, tint, tint_a, ui_font};

// Layout, in DIPs (scaled by the monitor DPI at show time): tiles, as every card's.
pub(super) use super::super::scene::tile::{EDGE, GAP, INSET, RADIUS};
/// The output's volume tile, the button on it that lists its devices.
pub(super) const OUTPUT_H: f32 = 142.0;
pub(super) const CHANGE_W: f32 = 92.0;
pub(super) const CHANGE_H: f32 = 34.0;
/// The microphone's tile beside a player's, that row's height, and its own the panel's width.
pub(super) const MIC_W: f32 = 148.0;
pub(super) const DUO_H: f32 = 126.0;
pub(super) const MIC_WIDE_H: f32 = 84.0;
/// The microphone's button that lists its devices.
pub(super) const FOLD: f32 = 30.0;
/// A volume tile's corner that mutes: its icon's.
pub(super) const MUTE_ZONE: f32 = 50.0;
/// Where a moving volume bar runs on the output's tile.
pub(super) const BAR_Y: f32 = 78.0;
/// A section's title in its tile.
pub(super) const HEADER_H: f32 = 40.0;
pub(super) const ITEM_H: f32 = 44.0; // device / action row
pub(super) const ICON_PX: f32 = 20.0; // leading icon glyph size
pub(super) const ROW_ICON_X: f32 = 20.0; // left inset of a list row's icon, in its tile
pub(super) const ROW_TEXT_X: f32 = 52.0; // and of its label
pub(super) const RIGHT_PAD: f32 = 16.0;
pub(super) const PILL_W: f32 = 3.0; // accent selection-indicator pill width
pub(super) const PILL_H: f32 = 16.0; // accent selection-indicator pill height
pub(super) const BATTERY_W: f32 = 80.0; // right-hand space reserved on battery rows (the readout + RIGHT_PAD)
pub(super) const NOTE_H: f32 = 26.0; // the one-line integration notice above the footer
pub(super) const NOTE_TEXT_PX: f32 = 12.0;
pub(super) const NOTE_A: f32 = 0.62; // secondary text

// Fluent glyphs painted directly (not from the built-in IconId set).
pub(super) const GLYPH_MIC: char = glyph::MIC;
pub(super) const GLYPH_MIC_OFF: char = glyph::MIC_OFF;

pub(super) const HOVER_A: f32 = 0.06; // white overlay for hover
pub(super) const SEL_A: f32 = 0.09; // white overlay for the selected row

/// Segoe UI Semibold — the weight Windows uses for the flyout's section captions
/// ("BodyStrong"). Falls back to the regular UI font at the call site if absent.
pub(super) fn ui_font_semibold() -> Option<&'static FontVec> {
    static FONT: OnceLock<Option<FontVec>> = OnceLock::new();
    FONT.get_or_init(|| {
        let bytes = std::fs::read(r"C:\Windows\Fonts\seguisb.ttf").ok()?;
        FontVec::try_from_vec(bytes).ok()
    })
    .as_ref()
}

// The redesign's rows: Now Playing, the voice panel, the apps mixer and collapsible device lists.
pub(super) const NOW_PLAYING_H: f32 = 76.0;
/// An app in the mixer: its level said, its track, its icon, its name.
pub(super) const APP_H: f32 = 148.0;
pub(super) const APP_TRACK_TOP: f32 = 18.0;
pub(super) const APP_TRACK_W: f32 = 42.0;
pub(super) const APP_TRACK_H: f32 = 80.0;
pub(super) const MEDIA_BTN: f32 = 32.0; // a transport button's round target
pub(super) const MEDIA_BTN_GAP: f32 = 2.0;
pub(super) const VOICE_H: f32 = 60.0;
pub(super) const FACE_DIP: f32 = 26.0; // a face in the voice panel
pub(super) const VOICE_BTN: f32 = 36.0; // the voice panel's mute button
pub(super) const APP_ICON_DIP: f32 = 20.0; // an app's own icon, in its row's glyph column
pub(super) const CHEVRON_PX: f32 = 12.0; // a section header's expand chevron
pub(super) const PAGER_H: f32 = 16.0; // the carousel's pip row, under its card
pub(super) const PIP_STEP: f32 = 16.0; // centre to centre, and each pip's click target
pub(super) const PIP_D: f32 = 6.0; // a pip's diameter
pub(super) const PIP_ON_W: f32 = 14.0; // the shown card's pip, drawn as a short accent bar
pub(super) const GLYPH_PREVIOUS: char = glyph::PREVIOUS;
pub(super) const GLYPH_PLAY: char = glyph::PLAY;
pub(super) const GLYPH_PAUSE: char = glyph::PAUSE;
pub(super) const GLYPH_NEXT: char = glyph::NEXT;
pub(super) const GLYPH_DOWN: char = glyph::DOWN;
pub(super) const GLYPH_UP: char = glyph::UP;
pub(super) const GLYPH_MUSIC: char = glyph::MUSIC;
pub(super) const GLYPH_VIDEO: char = glyph::VIDEO;
pub(super) const GLYPH_APP: char = '\u{E7F5}'; // a speaker: an app in the mixer
pub(super) const GLYPH_APP_MUTED: char = glyph::MUTE;
pub(super) const SPEAKING: [u8; 3] = [0x3D, 0xD6, 0x8C]; // the speaking ring, as on the pill
