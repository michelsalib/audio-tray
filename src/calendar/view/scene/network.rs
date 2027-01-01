//! The network's card laid out in tiles: the Wi-Fi and Bluetooth with their switches, the networks in
//! range as chips (one opened at a time under them: its button, or its password box), the paired
//! Bluetooth devices, then a button to what Windows' Quick Settings has and this has not.

use super::tile::{measure, EDGE, GAP, INSET, RADIUS};
use super::*;
use crate::calendar::view::editor::Editor;

/// One of the two radios.
#[derive(Clone, Debug, PartialEq)]
pub struct RadioTile {
    pub on: bool,
    /// Off by a hardware switch or a policy: no target.
    pub blocked: bool,
    /// What it is doing ("Connected to …", "Off"), under its name.
    pub status: String,
}

/// A network in range.
#[derive(Clone, Debug, PartialEq)]
pub struct NetRow {
    pub glyph: char,
    pub locked: bool,
    pub name: String,
    /// "Connected", "Saved"; empty: nothing to say.
    pub status: String,
    /// Its status is news (it is connecting, it failed): said on its chip.
    pub urgent: bool,
    pub connected: bool,
    pub open: Option<NetOpen>,
}

/// What an opened network offers.
#[derive(Clone, Debug, PartialEq)]
pub enum NetOpen {
    /// One button; `accent`: the thing to do.
    Button { label: String, accent: bool },
    /// A password to type first. `editor` is as it is to be drawn: already masked, unless `shown`.
    Password { editor: Editor, shown: bool, ready: bool },
}

/// A paired Bluetooth device.
#[derive(Clone, Debug, PartialEq)]
pub struct BtRow {
    pub glyph: char,
    pub name: String,
    pub status: String,
    pub connected: bool,
    /// Its battery, when it says it.
    pub level: Option<(u8, crate::batteries::Tone)>,
    /// Its button's label (audio devices only: the others connect by themselves).
    pub button: Option<String>,
}

/// The network's card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetCard {
    /// Everything was read once.
    pub loaded: bool,
    /// `None`: this PC has no such radio.
    pub wifi: Option<RadioTile>,
    pub bluetooth: Option<RadioTile>,
    /// How the network joined stands ("Connected"); empty: none joined.
    pub internet: String,
    /// A cable's connection, and how it stands.
    pub wired: Option<(String, String)>,
    /// A sign-in page stands in front of the internet.
    pub sign_in: bool,
    /// The networks in range are listed once asked for only.
    pub unasked: bool,
    /// Windows keeps the networks from apps.
    pub denied: bool,
    pub networks: Vec<NetRow>,
    /// More networks than are listed: the line that shows them all.
    pub more: Option<String>,
    pub devices: Vec<BtRow>,
}

impl NetCard {
    fn wifi_on(&self) -> bool {
        self.wifi.as_ref().is_some_and(|t| t.on)
    }

    fn bluetooth_on(&self) -> bool {
        self.bluetooth.as_ref().is_some_and(|t| t.on)
    }
}

/// The radios' tiles, the Bluetooth one's width beside the Wi-Fi's.
const RADIO_H: f32 = 142.0;
const BLUETOOTH_W: f32 = 132.0;
/// A network's chip, and what opens under them all.
const CHIP_H: f32 = 34.0;
const OPEN_H: f32 = 70.0;
const TITLE_H: f32 = 28.0;
/// A connected device's ring, all it takes, and its button's room.
const RING: f32 = 56.0;
const CELL_H: f32 = 98.0;
const CELL_BUTTON_H: f32 = 34.0;
/// A device away: its name, how it connects, its button.
const AWAY_H: f32 = 44.0;
/// A line in a tile of its own (a cable, the sign-in page).
const LINE_H: f32 = 48.0;
const BUTTON_H: f32 = 32.0;
const FOOT_BUTTON_H: f32 = 40.0;

/// A radio's tile in its colour while on, plain while off: its switch the only target on it.
fn radio(ink: &mut Layout, r: R, hue: tile::Hue, state: &RadioTile, hit: Hit, lay: impl FnOnce(&mut Layout, tile::Hue)) {
    let whole = |ink: &mut Layout, hue: tile::Hue| {
        if !state.blocked {
            ink.switch(r.right() - INSET, r.y + 25.0, hit, state.on, hue);
        }
    };
    if state.on {
        ink.tile(r, hue, |ink, hue| {
            lay(ink, hue);
            whole(ink, hue);
        });
    } else {
        ink.plain_tile(r);
        let hue = ink.neutral();
        lay(ink, hue);
        whole(ink, hue);
    }
}

fn wifi_tile(ink: &mut Layout, r: R, state: &RadioTile, internet: &str) {
    radio(ink, r, tile::BLUE, state, Hit::NetWifi, |ink, hue| {
        if state.on {
            // The waves, from the tile's corner.
            let (cx, cy) = (r.right() - 84.0, r.bottom() - 12.0);
            for (n, alpha) in [(1.0, 84), (2.0, 62), (3.0, 40)] {
                let reach = n * 30.0;
                ink.draw(R::new(cx - reach, cy - reach, 2.0 * reach, 2.0 * reach), Draw::Arc { rgb: hue.mark(), alpha, width: 11.0, from: -0.125, to: 0.125 });
            }
        }
        ink.text(R::new(r.x + INSET, r.y + 15.0, r.w - 90.0, 20.0), words().wifi, Font::CaptionStrong, Ink::Text, Align::Left);
        let w = r.w - 2.0 * INSET;
        let y = r.bottom() - INSET - if internet.is_empty() { 30.0 } else { 48.0 };
        ink.text(R::new(r.x + INSET, y, w, 30.0), state.status.clone(), if state.blocked { Font::Strong } else { Font::Big }, Ink::Text, Align::Left);
        ink.text(R::new(r.x + INSET, y + 30.0, w, 18.0), internet, Font::Caption, Ink::Text2, Align::Left);
    });
}

fn bluetooth_tile(ink: &mut Layout, r: R, state: &RadioTile, connected: usize) {
    radio(ink, r, tile::VIOLET, state, Hit::NetBluetooth, |ink, _| {
        ink.glyph(R::new(r.x + 10.0, r.y + 11.0, 28.0, 28.0), '\u{E702}', Font::IconBig, Ink::Text);
        let w = r.w - INSET - 6.0;
        if state.on {
            ink.text(R::new(r.x + INSET, r.bottom() - 96.0, w, 42.0), connected.to_string(), Font::Number, Ink::Text, Align::Left);
        }
        ink.text(R::new(r.x + INSET, r.bottom() - 52.0, w, 20.0), words().bluetooth, Font::CaptionStrong, Ink::Text, Align::Left);
        ink.text(R::new(r.x + INSET, r.bottom() - 32.0, w, 18.0), state.status.clone(), Font::Caption, Ink::Text2, Align::Left);
    });
}

fn button_w(label: &str) -> f32 {
    (text_w(label, Font::CaptionStrong) + 28.0).max(76.0)
}

/// A network's chip: what is worth saying at once (it is connecting, it failed) after its name.
fn chip_label(row: &NetRow) -> String {
    if row.urgent { format!("{} · {}", row.name, row.status) } else { row.name.clone() }
}

fn chip_w(row: &NetRow) -> f32 {
    // Short names run wider than the average letter says.
    34.0 + text_w(&chip_label(row), Font::Caption) + 14.0 + if row.locked { 16.0 } else { 0.0 } + 8.0
}

fn network_chip(ink: &mut Layout, r: R, i: usize, row: &NetRow) {
    let hit = Hit::NetRow(i);
    let blue = tile::BLUE.themed(ink.look.1);
    let (fill, text) = if row.connected { (Fill::Rgb(blue.ground()), Ink::Rgba(blue.words(), 255)) } else { (Fill::Rgba(ink.plain_words(), 20), Ink::Text) };
    ink.draw(r, Draw::Rect { fill, radius: r.h / 2.0 });
    if row.open.is_some() {
        ink.draw(r, Draw::Outline { ink: Ink::Text, radius: r.h / 2.0 });
    }
    ink.plate(r, hit, r.h / 2.0);
    ink.glyph(R::new(r.x + 8.0, r.y, 22.0, r.h), row.glyph, Font::Icon, text);
    let lock = if row.locked { 16.0 } else { 0.0 };
    ink.text(R::new(r.x + 34.0, r.y, r.w - 34.0 - lock - 8.0, r.h), chip_label(row), Font::Caption, text, Align::Left);
    if row.locked {
        ink.glyph(R::new(r.right() - 26.0, r.y, 16.0, r.h), '\u{E72E}', Font::IconSmall, text);
    }
}

/// The network opened, under the chips: its name and how it stands, its button or its password box.
fn opened(ink: &mut Layout, r: R, i: usize, row: &NetRow, open: &NetOpen) {
    ink.draw(R::new(r.x, r.y, r.w, 1.0), Draw::Rect { fill: Fill::Divider, radius: 0.0 });
    let said = if row.status.is_empty() { row.name.clone() } else { format!("{} · {}", row.name, row.status) };
    ink.text(R::new(r.x, r.y + 8.0, r.w, 20.0), said, Font::CaptionStrong, Ink::Text, Align::Left);
    let foot = R::new(r.x, r.y + 34.0, r.w, BUTTON_H);
    match open {
        NetOpen::Button { label, accent } => {
            let w = button_w(label).min(foot.w);
            ink.pill(R::new(foot.x, foot.y, w, foot.h), label, Hit::NetAct(i), *accent);
        }
        NetOpen::Password { editor, shown, ready } => {
            let w = button_w(words().net_connect);
            let field = R::new(foot.x, foot.y, foot.w - w - 8.0, foot.h);
            // Windows 11's text box with the focus, as the reply box.
            ink.draw(field, Draw::Rect { fill: Fill::Raised, radius: 4.0 });
            ink.draw(field, Draw::Outline { ink: Ink::Text3, radius: 4.0 });
            ink.draw(R::new(field.x + 1.0, field.bottom() - 2.0, field.w - 2.0, 2.0), Draw::Rect { fill: Fill::Accent, radius: 1.0 });
            ink.hit(field, Hit::NetField);
            let eye = R::new(field.right() - BUTTON_H, field.y, BUTTON_H, field.h);
            let inner = R::new(field.x + 10.0, field.y, eye.x - field.x - 14.0, field.h);
            if editor.is_empty() {
                ink.text(R::new(inner.x + 1.0, inner.y, inner.w - 1.0, inner.h), words().net_password, Font::Body, Ink::Text3, Align::Left);
            }
            let caret = ink.caret;
            ink.draw(inner, Draw::Field { editor: editor.clone(), font: Font::Body, caret });
            ink.plate(R::new(eye.x + 2.0, eye.y + 3.0, eye.w - 5.0, eye.h - 7.0), Hit::NetReveal, 4.0);
            ink.glyph(eye, if *shown { '\u{ED1A}' } else { '\u{E7B3}' }, Font::IconSmall, Ink::Text2);
            let connect = R::new(foot.right() - w, foot.y, w, foot.h);
            if *ready {
                ink.pill(connect, words().net_connect, Hit::NetAct(i), true);
            } else {
                // Not a password yet: nothing to press.
                ink.draw(connect, Draw::Rect { fill: Fill::Raised, radius: foot.h / 2.0 });
                ink.text(connect, words().net_connect, Font::Caption, Ink::Text3, Align::Center);
            }
        }
    }
}

/// The networks in range, as chips in a tile; where it ends.
fn networks(ink: &mut Layout, x: f32, y: f32, w: f32, net: &NetCard) -> f32 {
    let t = words();
    let (ix, iw) = (x + INSET, w - 2.0 * INSET);
    let mut widths: Vec<f32> = net.networks.iter().map(chip_w).collect();
    if let Some(more) = &net.more {
        widths.push(text_w(more, Font::Caption) + 28.0);
    }
    // In the networks' place, the one thing to press for them.
    let first = if net.unasked {
        Some(('\u{E701}', t.net_list, Hit::NetList))
    } else {
        net.denied.then_some(('\u{E819}', t.net_allow_location, Hit::NetLocation))
    };
    if let Some((_, label, _)) = first {
        widths = vec![text_w(label, Font::Caption) + 52.0];
    }
    let places = tile::flow(ix, y + 12.0 + TITLE_H, iw, CHIP_H, 8.0, &widths);
    let open = net.networks.iter().enumerate().filter(|_| first.is_none()).find_map(|(i, row)| Some((i, row, row.open.as_ref()?)));
    let mut end = places.last().map_or(y + 12.0 + TITLE_H + 20.0, R::bottom);
    if open.is_some() {
        end += 12.0 + OPEN_H;
    }
    let r = R::new(x, y, w, end + INSET - y);
    ink.plain_tile(r);
    ink.text(R::new(ix, y + 11.0, iw, 20.0), t.net_in_range, Font::CaptionStrong, Ink::Text, Align::Left);
    if let Some((glyph, label, hit)) = first {
        let r = places[0];
        ink.draw(r, Draw::Rect { fill: Fill::Rgba(ink.plain_words(), 20), radius: r.h / 2.0 });
        ink.plate(r, hit, r.h / 2.0);
        ink.glyph(R::new(r.x + 8.0, r.y, 22.0, r.h), glyph, Font::Icon, Ink::Text);
        ink.text(R::new(r.x + 36.0, r.y, r.w - 42.0, r.h), label, Font::Caption, Ink::Text, Align::Left);
        return r.bottom().max(end) + INSET;
    }
    if places.is_empty() {
        ink.text(R::new(ix, y + 12.0 + TITLE_H, iw, 20.0), t.net_searching, Font::Caption, Ink::Text2, Align::Left);
    }
    for (i, (row, place)) in net.networks.iter().zip(&places).enumerate() {
        network_chip(ink, *place, i, row);
    }
    if let (Some(more), Some(place)) = (&net.more, places.last()) {
        ink.draw(*place, Draw::Rect { fill: Fill::Rgba(ink.plain_words(), 20), radius: CHIP_H / 2.0 });
        ink.plate(*place, Hit::NetAll, CHIP_H / 2.0);
        ink.text(*place, more.clone(), Font::Caption, Ink::Text, Align::Center);
    }
    if let Some((i, row, open)) = open {
        opened(ink, R::new(ix, end - OPEN_H, iw, OPEN_H), i, row, open);
    }
    r.bottom()
}

/// The paired devices: those connected in rings filled to their battery, those away in lines saying
/// how they connect; where the tile ends.
fn devices(ink: &mut Layout, x: f32, y: f32, w: f32, net: &NetCard) -> f32 {
    const ACROSS: usize = 3;
    let (near, away): (Vec<_>, Vec<_>) = net.devices.iter().enumerate().partition(|(_, d)| d.connected);
    let row_h = |row: &[(usize, &BtRow)]| CELL_H + if row.iter().any(|(_, d)| d.button.is_some()) { CELL_BUTTON_H } else { 0.0 };
    let rings: f32 = near.chunks(ACROSS).map(|row| row_h(row) + 8.0).sum();
    let r = R::new(x, y, w, 12.0 + TITLE_H + rings + away.len() as f32 * AWAY_H + 6.0);
    ink.plain_tile(r);
    ink.text(R::new(x + INSET, y + 11.0, w - 2.0 * INSET, 20.0), words().net_devices, Font::CaptionStrong, Ink::Text, Align::Left);
    let mut y = y + 12.0 + TITLE_H;
    for row in near.chunks(ACROSS) {
        let each = (w - 12.0) / row.len() as f32;
        for (n, (i, d)) in row.iter().enumerate() {
            let c = R::new(x + 6.0 + n as f32 * each, y, each, CELL_H);
            ink.level_ring(R::new(c.x + (c.w - RING) / 2.0, c.y, RING, RING), d.glyph, None, d.level);
            ink.text(R::new(c.x + 2.0, c.y + RING + 4.0, c.w - 4.0, 18.0), d.name.clone(), Font::CaptionStrong, Ink::Text, Align::Center);
            ink.text(R::new(c.x + 2.0, c.y + RING + 21.0, c.w - 4.0, 18.0), d.status.clone(), Font::Caption, Ink::Text2, Align::Center);
            if let Some(label) = &d.button {
                let bw = button_w(label).min(c.w - 4.0);
                ink.pill(R::new(c.x + (c.w - bw) / 2.0, c.y + CELL_H + 2.0, bw, 28.0), label, Hit::NetDevice(*i), false);
            }
        }
        y += row_h(row) + 8.0;
    }
    for (i, d) in &away {
        let line = R::new(x + INSET, y, w - 2.0 * INSET, AWAY_H);
        let mut right = line.right();
        if let Some(label) = &d.button {
            let bw = button_w(label);
            ink.pill(R::new(right - bw, line.y + 7.0, bw, 30.0), label, Hit::NetDevice(*i), false);
            right -= bw + 8.0;
        }
        ink.glyph(R::new(line.x, line.y, 24.0, line.h), d.glyph, Font::Icon, Ink::Text2);
        let (tx, tw) = (line.x + 36.0, right - line.x - 36.0);
        ink.text(R::new(tx, line.y + 4.0, tw, 20.0), d.name.clone(), Font::Body, Ink::Text, Align::Left);
        ink.text(R::new(tx, line.y + 22.0, tw, 18.0), d.status.clone(), Font::Caption, Ink::Text2, Align::Left);
        y += AWAY_H;
    }
    r.bottom()
}

/// The card's tiles from `(x, y)`; where they end.
fn body(ink: &mut Layout, input: &Input, x: f32, mut y: f32, w: f32) -> f32 {
    let t = words();
    let net = &input.net;
    let connected = net.devices.iter().filter(|d| d.connected).count();
    match (&net.wifi, &net.bluetooth) {
        (Some(wifi), Some(bluetooth)) => {
            wifi_tile(ink, R::new(x, y, w - BLUETOOTH_W - GAP, RADIO_H), wifi, &net.internet);
            bluetooth_tile(ink, R::new(x + w - BLUETOOTH_W, y, BLUETOOTH_W, RADIO_H), bluetooth, connected);
            y += RADIO_H + GAP;
        }
        (Some(wifi), None) => {
            wifi_tile(ink, R::new(x, y, w, RADIO_H), wifi, &net.internet);
            y += RADIO_H + GAP;
        }
        (None, Some(bluetooth)) => {
            bluetooth_tile(ink, R::new(x, y, w, RADIO_H), bluetooth, connected);
            y += RADIO_H + GAP;
        }
        (None, None) => {}
    }
    if net.sign_in {
        let r = R::new(x, y, w, LINE_H);
        ink.tile(r, tile::PEACH, |ink, _| {
            ink.plate(r, Hit::NetSignIn, RADIUS);
            ink.glyph(R::new(r.x + 10.0, r.y, 28.0, r.h), '\u{E774}', Font::Icon, Ink::Text);
            ink.text(R::new(r.x + 48.0, r.y, r.w - 62.0, r.h), t.net_sign_in, Font::Strong, Ink::Text, Align::Left);
        });
        y += LINE_H + GAP;
    }
    if let Some((name, status)) = &net.wired {
        let r = R::new(x, y, w, LINE_H);
        ink.tile(r, tile::TEAL, |ink, _| {
            ink.glyph(R::new(r.x + 10.0, r.y, 28.0, r.h), '\u{E839}', Font::Icon, Ink::Text);
            ink.text(R::new(r.x + 48.0, r.y + 5.0, r.w - 62.0, 20.0), name.clone(), Font::Strong, Ink::Text, Align::Left);
            ink.text(R::new(r.x + 48.0, r.y + 24.0, r.w - 62.0, 18.0), status.clone(), Font::Caption, Ink::Text2, Align::Left);
        });
        y += LINE_H + GAP;
    }
    if !net.loaded || (net.wifi.is_none() && net.bluetooth.is_none() && net.wired.is_none()) {
        let r = R::new(x, y, w, LINE_H);
        ink.plain_tile(r);
        ink.text(R::new(r.x + INSET, r.y, r.w - 2.0 * INSET, r.h), if net.loaded { t.net_no_radio } else { t.loading }, Font::Body, Ink::Text2, Align::Left);
        y += LINE_H + GAP;
    }
    if net.loaded && net.wifi_on() {
        y = networks(ink, x, y, w, net) + GAP;
    }
    if net.loaded && net.bluetooth_on() && !net.devices.is_empty() {
        y = devices(ink, x, y, w, net) + GAP;
    }
    // What Windows' Quick Settings has and this has not, a button away; and pairing.
    let mut buttons = vec![(t.quick_settings, Hit::QuickSettings)];
    if net.loaded && net.bluetooth_on() {
        buttons.push((t.add_device, Hit::NetAdd));
    }
    let each = (w - GAP * (buttons.len() - 1) as f32) / buttons.len() as f32;
    for (n, (label, hit)) in buttons.into_iter().enumerate() {
        let r = R::new(x + n as f32 * (each + GAP), y, each, FOOT_BUTTON_H);
        let fill = ink.surface(hit, Fill::Raised);
        ink.draw(r, Draw::Rect { fill, radius: RADIUS });
        ink.text(r, label, Font::CaptionStrong, Ink::Text, Align::Center);
        ink.hit(r, hit);
    }
    y + FOOT_BUTTON_H + GAP
}

/// The card's height with all the room it asks for.
fn network_natural(input: &Input) -> f32 {
    measure(input, |ink| body(ink, input, EDGE, EDGE, W - 2.0 * EDGE)) + FOOTER_H
}

/// The card's height; at most the screen's.
pub(super) fn network_height(input: &Input) -> f32 {
    network_natural(input).min(input.room)
}

/// The card; gives back where it scrolls, and how far at most.
pub(super) fn network_card(ink: &mut Layout, card: R, input: &Input) -> (R, f32) {
    let area = R::new(card.x, card.y, card.w, card.h - FOOTER_H);
    let content = network_natural(input) - FOOTER_H;
    let max = (content - area.h - 0.5).max(0.0);
    let scroll = input.center_scroll.clamp(0.0, max);
    ink.draw(area, Draw::Clip);
    body(ink, input, card.x + EDGE, area.y + EDGE - scroll, card.w - 2.0 * EDGE);
    ink.draw(area, Draw::Unclip);
    scrollbar(ink, area, content, scroll);
    footer(ink, card, '\u{E774}', words().network_settings, input.update);
    (area, max)
}
