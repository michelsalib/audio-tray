//! The notification centre laid out: its header, each app's notifications (as a banner draws its
//! one too), and its height.

use super::tile::{EDGE, GAP, INSET, RADIUS};
use super::*;

/// The tiles at the top: what waits, Do not disturb and the focus timer.
const HEAD_TILE_H: f32 = 96.0;
const SIDE_W: f32 = 82.0;
const HEAD_H: f32 = EDGE + HEAD_TILE_H + 6.0;
/// A short notification's tile, two to a row.
const SMALL_H: f32 = 96.0;
/// The gap between notifications.
const BETWEEN: f32 = 8.0;

/// The notification centre's height: all it lists, up to the screen's; its tiles alone when none wait.
pub(super) fn center_card_height(input: &Input) -> f32 {
    if input.groups.is_empty() {
        return HEAD_H + 4.0 + FOOTER_H;
    }
    (HEAD_H + list_height(input) + 8.0 + FOOTER_H).min(input.room).max(CENTER_MIN.min(input.room))
}

fn list_height(input: &Input) -> f32 {
    tile::measure(input, |ink| list(ink, input, EDGE, 0.0, W - 2.0 * EDGE))
}

/// Few enough words, and nothing to press: it reads whole in half the width.
fn short(t: &Toast) -> bool {
    let w = (W - 2.0 * EDGE - BETWEEN) / 2.0 - 24.0;
    let bare = !t.has_actions() && t.menu.is_empty() && t.picture.is_none() && t.avatar.is_none() && t.art == Art::None;
    bare && text_w(&t.title, Font::Strong) <= w && text_w(&t.body, Font::Body) <= 1.8 * w && !t.body.contains('\n')
}

/// A short notification: its words, its time at the foot, its X under the pointer.
fn small(ink: &mut Layout, r: R, toast: &Toast) {
    let i = toast.index;
    if !ink.inert {
        ink.places.push((i, r));
    }
    let lit = ink.hover.and_then(toast_of) == Some(i) || ink.focus.and_then(toast_of) == Some(i);
    let (rgb, on) = list_ground(ink, toast);
    ink.draw(r, Draw::Rect { fill: Fill::Rgb(rgb), radius: RADIUS });
    let outer = ink.on.replace(on);
    if lit {
        let fill = ink.surface(Hit::Toast(i), Fill::Hover);
        ink.draw(r, Draw::Rect { fill, radius: RADIUS });
    }
    ink.hit(r, Hit::Toast(i));
    let (x, w) = (r.x + 12.0, (r.w - 24.0).max(0.0));
    ink.text(R::new(x, r.y + 9.0, w - if lit { 26.0 } else { 0.0 }, 20.0), toast.title.clone(), Font::Strong, Ink::Text, Align::Left);
    ink.text(R::new(x, r.y + 30.0, w, 38.0), toast.body.clone(), Font::Wrap, Ink::Text2, Align::Left);
    ink.text(R::new(x, r.bottom() - 24.0, w, 16.0), toast.when.clone(), Font::Tiny, Ink::Text2, Align::Left);
    if lit {
        let x_r = R::new(r.right() - 34.0, r.y + 3.0, 32.0, 32.0);
        ink.plate(x_r, Hit::Dismiss(i), x_r.h / 2.0);
        ink.glyph(x_r, '\u{E711}', Font::IconSmall, Ink::Text2);
    }
    ink.on = outer;
}

/// A listed notification's ground: solid in its app's colour or on it mixed deep, as the banners'
/// look is set; with Windows' look, the newest solid and the others deep.
fn list_ground(ink: &Layout, toast: &Toast) -> ([u8; 3], On) {
    let look = match ink.look.0 {
        BannerLook::Solid => BannerLook::Solid,
        BannerLook::Windows if toast.index == 0 => BannerLook::Solid,
        _ => BannerLook::Deep,
    };
    ground(look, toast.tint.unwrap_or(PURPLE), ink.look.1).expect("a solid look has a ground")
}

/// One notification in `r`: the sender's photo, its text, its picture, then its buttons (or its
/// reply box, while open) and its menu.
pub(super) fn notification(ink: &mut Layout, r: R, toast: &Toast) {
    let i = toast.index;
    if !ink.inert {
        ink.places.push((i, r));
    }
    let lit = ink.hover.and_then(toast_of) == Some(i) || ink.focus.and_then(toast_of) == Some(i) || toast.draft.is_some();
    // In the list, a solid card of its own colour, its words and buttons made to read on it (a
    // banner's card is its ground already).
    let outer = ink.on;
    if ink.listing {
        let (rgb, on) = list_ground(ink, toast);
        ink.draw(r, Draw::Rect { fill: Fill::Rgb(rgb), radius: RADIUS });
        ink.on = Some(on);
    }
    let fill = if ink.pressed == Some(Hit::Toast(i)) && ink.lit(Hit::Toast(i)) { Fill::Pressed } else if lit { Fill::Hover } else { Fill::Raised };
    let radius = if ink.listing { RADIUS } else { 6.0 };
    ink.draw(r, Draw::Rect { fill, radius });
    if let Some(rgb) = toast.tint.filter(|_| ink.on.is_none()) {
        // Its app's colour, from the left edge: the list as colourful as the banners.
        ink.draw(r, Draw::Wash { rgb, alpha: 64, reach: 0.55, radius: 6.0 });
    }
    ink.hit(r, Hit::Toast(i));
    let mut tx = r.x + 12.0;
    if toast.art != Art::None {
        // Its picture (a battery, a speaker, a conversation's faces) where a photo goes.
        art(ink, R::new(tx, r.y + 12.0, 36.0, 36.0), &toast.art);
        tx += 48.0;
    } else if let Some((key, bytes)) = &toast.avatar {
        ink.draw(R::new(tx, r.y + 12.0, 36.0, 36.0), Draw::Avatar { key: key.clone(), bytes: bytes.clone() });
        tx += 48.0;
    }
    ink.text(R::new(tx, r.y + 8.0, r.right() - tx - 76.0, 20.0), toast.title.clone(), Font::Strong, Ink::Text, Align::Left);
    ink.text(R::new(tx, r.y + 30.0, r.right() - tx - 12.0, 38.0), toast.body.clone(), Font::Wrap, Ink::Text2, Align::Left);
    if lit {
        // A full-size target, under the pointer or the keyboard.
        let x_r = R::new(r.right() - 38.0, r.y + 4.0, 32.0, 32.0);
        ink.plate(x_r, Hit::Dismiss(i), x_r.h / 2.0);
        ink.glyph(x_r, '\u{E711}', Font::IconSmall, Ink::Text2);
        if !toast.has_actions() && !toast.menu.is_empty() {
            // A menu with no buttons: its "…" beside the X, no row of its own.
            let more = R::new(x_r.x - 34.0, x_r.y, 32.0, 32.0);
            ink.plate(more, Hit::Menu(i), more.h / 2.0);
            ink.glyph(more, '\u{E712}', Font::IconSmall, Ink::Text2);
        }
    } else {
        // Its own time, in the X's place.
        ink.text(R::new(r.right() - 76.0, r.y + 8.0, 64.0, 20.0), toast.when.clone(), Font::Caption, Ink::Text3, Align::Right);
    }
    let mut y = r.y + TOAST_H - 4.0;
    if let Some((key, bytes)) = &toast.picture {
        ink.draw(R::new(r.x + 12.0, y, r.w - 24.0, PICTURE_H), Draw::Picture { key: key.clone(), bytes: bytes.clone() });
        y += PICTURE_H + 8.0;
    }
    if toast.has_actions() {
        let row = R::new(r.x + 12.0, y, r.w - 24.0, ACTIONS_H);
        match &toast.draft {
            // Sent: one word in the accent where its buttons were, for a moment.
            _ if toast.sent.is_some() => {
                let word = toast.sent.clone().unwrap_or_default();
                let pw = (text_w(&word, Font::CaptionStrong) + 32.0).min(row.w);
                let pill = R::new(row.x, row.y + 2.0, pw, row.h - 4.0);
                ink.draw(pill, Draw::Rect { fill: Fill::Accent, radius: pill.h / 2.0 });
                ink.text(pill, word, Font::CaptionStrong, Ink::OnAccent, Align::Center);
            }
            Some(draft) => {
                let field = R::new(row.x, row.y, row.w - ACTIONS_H - 6.0, row.h);
                // Windows 11's text box with the focus: a hairline round it, the accent underneath.
                ink.draw(field, Draw::Rect { fill: Fill::Raised, radius: 4.0 });
                ink.draw(field, Draw::Outline { ink: Ink::Text3, radius: 4.0 });
                ink.draw(R::new(field.x + 1.0, field.bottom() - 2.0, field.w - 2.0, 2.0), Draw::Rect { fill: Fill::Accent, radius: 1.0 });
                ink.hit(field, Hit::Draft(i));
                let inner = R::new(field.x + 10.0, field.y, field.w - 20.0, field.h);
                if draft.is_empty() {
                    // The hint stays put, the caret before it, as Windows' own boxes do.
                    let hint = toast.reply.clone().unwrap_or_default();
                    ink.text(R::new(inner.x + 1.0, inner.y, inner.w - 1.0, inner.h), hint, Font::Body, Ink::Text3, Align::Left);
                }
                let caret = ink.caret;
                ink.draw(inner, Draw::Field { editor: draft.clone(), font: Font::Body, caret });
                let send = R::new(row.right() - ACTIONS_H, row.y, ACTIONS_H, ACTIONS_H);
                let fill = ink.accent(Hit::Send(i));
                ink.draw(send, Draw::Rect { fill, radius: 4.0 });
                ink.glyph(send, '\u{E724}', Font::IconSmall, Ink::OnAccent);
                ink.hit(send, Hit::Send(i));
            }
            None => {
                let mut bx = row.x;
                let end = if toast.menu.is_empty() { row.right() } else { row.right() - ACTIONS_H - 6.0 };
                let mut pills: Vec<(String, Hit)> = toast.buttons.iter().enumerate().map(|(n, label)| (label.clone(), Hit::Action(i, n))).collect();
                if toast.reply.is_some() {
                    pills.insert(0, (words().reply.to_string(), Hit::Reply(i)));
                    // The reactions after Reply, before the app's own buttons.
                    for (n, emoji) in toast.quick.iter().enumerate() {
                        pills.insert(1 + n, (emoji.clone(), Hit::Quick(i, n)));
                    }
                }
                let buttons = toast.buttons.len();
                for (n, (label, hit)) in pills.into_iter().enumerate() {
                    // What room is left, before sizing: a clamp with less than its minimum panics.
                    let room = end - bx;
                    if room < 32.0 {
                        break;
                    }
                    if matches!(hit, Hit::Quick(..)) {
                        // A reaction: a small round button, the emoji in its colours.
                        let q = R::new(bx, row.y + 2.0, (row.h - 4.0).min(room), row.h - 4.0);
                        match ink.on {
                            Some(on) => {
                                let fill = on.wash(ink.lit(hit), ink.pressed == Some(hit) && ink.lit(hit));
                                ink.draw(q, Draw::Rect { fill, radius: q.h / 2.0 });
                            }
                            None => {
                                let fill = ink.surface(hit, Fill::Raised);
                                ink.draw(q, Draw::Rect { fill, radius: q.h / 2.0 });
                                ink.draw(q, Draw::Outline { ink: Ink::Text3, radius: q.h / 2.0 });
                            }
                        }
                        ink.text(q, label, Font::Body, Ink::Text, Align::Center);
                        ink.hit(q, hit);
                        bx += q.w + 6.0;
                        continue;
                    }
                    let pw = (text_w(&label, Font::CaptionStrong) + 28.0).max(64.0).min(room);
                    let pill = R::new(bx, row.y + 2.0, pw, row.h - 4.0);
                    // A call answers in green and declines in red, as phones do.
                    let call = match hit {
                        Hit::Action(_, 0) if toast.call && buttons >= 2 => Some((GREEN, [0x08, 0x15, 0x0E])),
                        Hit::Action(_, n) if toast.call && buttons >= 2 && n + 1 == buttons => Some((RED, [0xFF, 0xFF, 0xFF])),
                        _ => None,
                    };
                    // On a solid ground, its first button stands out in the key colour, as a glance's
                    // ground does.
                    let call = call.or_else(|| ink.on.filter(|_| n == 0).map(|on| (on.key, on.key_words)));
                    match call {
                        Some((ground, text)) => {
                            let lift = if ink.lit(hit) { 230 } else { 255 };
                            ink.draw(pill, Draw::Rect { fill: Fill::Rgba(ground, lift), radius: pill.h / 2.0 });
                            ink.text(pill, label, Font::CaptionStrong, Ink::Rgba(text, 255), Align::Center);
                            ink.hit(pill, hit);
                        }
                        None => ink.pill(pill, &label, hit, false),
                    }
                    bx += pw + 6.0;
                }
                if !toast.menu.is_empty() {
                    let more = R::new(row.right() - ACTIONS_H, row.y, ACTIONS_H, ACTIONS_H);
                    ink.plate(more, Hit::Menu(i), more.h / 2.0);
                    ink.glyph(more, '\u{E712}', Font::IconSmall, Ink::Text2);
                }
            }
        }
        y += ACTIONS_H + 8.0;
    }
    if toast.menu_open {
        for (n, label) in toast.menu.iter().enumerate() {
            let line = R::new(r.x + 8.0, y, r.w - 16.0, MENU_ROW_H);
            ink.plate(line, Hit::MenuItem(i, n), 4.0);
            ink.text(R::new(line.x + 12.0, line.y, line.w - 24.0, line.h), label.clone(), Font::Body, Ink::Text, Align::Left);
            y += MENU_ROW_H;
        }
    }
    ink.on = outer;
}

/// One of the head's switches: its icon over its words, in its hue; on, its hue's bright side.
fn side_tile(ink: &mut Layout, r: R, hue: tile::Hue, glyph: char, label: &str, hit: Hit, on: bool) {
    let hue = if on { hue.lit(ink.look.1) } else { hue };
    ink.tile(r, hue, |ink, _| {
        ink.plate(r, hit, RADIUS);
        ink.glyph(R::new(r.x + 10.0, r.y + 10.0, 26.0, 26.0), glyph, Font::IconBig, Ink::Text);
        ink.text(R::new(r.x + 12.0, r.bottom() - 46.0, r.w - 14.0, 38.0), label, Font::Wrap, Ink::Text, Align::Left);
    });
}

/// What waits, in how many apps, and Clear all; or that there is nothing, or no right to read them.
fn count_tile(ink: &mut Layout, r: R, input: &Input) {
    let t = words();
    ink.tile(r, tile::PINK, |ink, _| {
        let (x, w) = (r.x + INSET, r.w - 2.0 * INSET);
        if input.groups.is_empty() {
            // What was just done ("3 notifications cleared") for a moment, then the empty state.
            let said = if input.notifications_denied { t.not_allowed.to_string() } else { input.flash.clone().unwrap_or_else(|| t.no_notifications.to_string()) };
            if input.notifications_denied {
                ink.plate(r, Hit::Allow, RADIUS);
            }
            ink.glyph(R::new(x - 4.0, r.y + 10.0, 26.0, 26.0), '\u{EA8F}', Font::IconBig, Ink::Text);
            ink.text(R::new(x, r.bottom() - 48.0, w, 40.0), said, Font::Wrap, Ink::Text, Align::Left);
            return;
        }
        let count = if input.unread > 99 { "99+".to_string() } else { input.unread.to_string() };
        ink.text(R::new(x, r.y + 12.0, w - 40.0, 42.0), count, Font::Number, Ink::Text, Align::Left);
        ink.text(R::new(x, r.bottom() - 34.0, w, 20.0), (t.unread_from)(input.groups.len()), Font::Caption, Ink::Text, Align::Left);
        let clear = R::new(r.right() - 42.0, r.y + 8.0, 34.0, 34.0);
        let on = ink.on;
        if let Some(on) = on {
            let fill = on.wash(ink.lit(Hit::ClearAll), ink.pressed == Some(Hit::ClearAll));
            ink.draw(clear, Draw::Rect { fill, radius: 17.0 });
        }
        ink.glyph(clear, '\u{E74D}', Font::Icon, Ink::Text);
        ink.hit(clear, Hit::ClearAll);
    });
}

/// Each app's line and its notifications from `y`, short ones side by side; where they end.
fn list(ink: &mut Layout, input: &Input, x: f32, mut y: f32, w: f32) -> f32 {
    ink.listing = true;
    let mut newest = true;
    for (g, group) in input.groups.iter().enumerate() {
        // A group whose last notifications are going collapses with them, its line too.
        let shown = group.collapse();
        folded(ink, R::new(x, y, w, GROUP_H), shown, |ink, line| group_line(ink, line, g, group));
        y += GROUP_H * shown;
        let mut at = 0;
        while let Some(toast) = group.toasts.get(at) {
            let beside = group.toasts.get(at + 1).filter(|next| !newest && short(toast) && short(next));
            if let Some(next) = beside {
                // Side by side: one going leaves its width to the other, both going the row's height.
                let (a, b) = (toast.collapse.clamp(0.0, 1.0), next.collapse.clamp(0.0, 1.0));
                let gap = BETWEEN * a.min(b);
                let first = (w - gap) * if a + b > 0.0 { a / (a + b) } else { 0.5 };
                let h = SMALL_H * a.max(b);
                for (each, r, part) in [(toast, R::new(x, y, first, SMALL_H), a), (next, R::new(x + first + gap, y, w - first - gap, SMALL_H), b)] {
                    if part < 1.0 {
                        ink.inert = true;
                        ink.draw(R::new(r.x, r.y, r.w, h), Draw::Clip);
                        small(ink, r, each);
                        ink.draw(r, Draw::Unclip);
                        ink.inert = false;
                    } else {
                        small(ink, r, each);
                    }
                }
                y += (SMALL_H + BETWEEN) * a.max(b);
                at += 2;
            } else {
                // Going: drawn in what is left of it (its foot first), the ones under it coming
                // up, and no target in it.
                folded(ink, R::new(x, y, w, toast.height()), toast.collapse.clamp(0.0, 1.0), |ink, r| notification(ink, r, toast));
                y += toast.room();
                at += 1;
            }
            newest = false;
        }
    }
    ink.listing = false;
    y
}

/// `lay` in `r`, cut to the part of its height that shows, and no target while it folds.
fn folded(ink: &mut Layout, r: R, shown: f32, lay: impl FnOnce(&mut Layout, R)) {
    if shown >= 1.0 {
        return lay(ink, r);
    }
    ink.inert = true;
    ink.draw(R::new(r.x, r.y, r.w, r.h * shown), Draw::Clip);
    lay(ink, r);
    ink.draw(r, Draw::Unclip);
    ink.inert = false;
}

/// An app's line over its notifications: its logo, its name, when the newest came; under the pointer
/// the button that clears them.
fn group_line(ink: &mut Layout, line: R, g: usize, group: &Group) {
    // No plate: one would run into the notification under it. The name brightens instead.
    ink.hit(line, Hit::Group(g));
    let lit = ink.lit(Hit::Group(g)) || ink.lit(Hit::DismissGroup(g));
    let mut tx = line.x + 4.0;
    if let Some((key, bytes)) = &group.logo {
        ink.draw(R::new(tx, line.y + (line.h - 16.0) / 2.0, 16.0, 16.0), Draw::Logo { key: key.clone(), bytes: bytes.clone() });
        tx += 24.0;
    }
    ink.text(R::new(tx, line.y, line.right() - tx - 80.0, line.h), group.name.clone(), Font::CaptionStrong, if lit { Ink::Text } else { Ink::Text2 }, Align::Left);
    if lit {
        let x_r = R::new(line.right() - 28.0, line.y + (line.h - 24.0) / 2.0, 24.0, 24.0);
        ink.plate(x_r, Hit::DismissGroup(g), x_r.h / 2.0);
        ink.glyph(x_r, '\u{E711}', Font::IconSmall, Ink::Text2);
    } else {
        ink.text(R::new(line.right() - 76.0, line.y, 72.0, line.h), group.when.clone(), Font::Caption, Ink::Text3, Align::Right);
    }
}

/// The notification centre: its tiles (what waits, Do not disturb, the focus timer), then each app's
/// notifications. Returns its scrolling area.
pub(super) fn center(ink: &mut Layout, card: R, input: &Input) -> (R, f32) {
    let t = words();
    let (x, w) = (card.x + EDGE, card.w - 2.0 * EDGE);
    let y = card.y + EDGE;
    count_tile(ink, R::new(x, y, w - 2.0 * (SIDE_W + GAP), HEAD_TILE_H), input);
    side_tile(ink, R::new(x + w - 2.0 * SIDE_W - GAP, y, SIDE_W, HEAD_TILE_H), tile::INDIGO, '\u{E708}', t.do_not_disturb, Hit::Quiet, input.quiet);
    // While the timer runs, the minutes left; a click stops it.
    let focus = format!("{} min", input.focus_left.unwrap_or(input.focus_minutes));
    side_tile(ink, R::new(x + w - SIDE_W, y, SIDE_W, HEAD_TILE_H), tile::TEAL, '\u{E916}', &format!("{}\n{focus}", t.focus_short), Hit::Focus, input.focus_left.is_some());
    footer(ink, card, '\u{EA8F}', t.notification_settings, input.update);

    let top = card.y + HEAD_H;
    let area = R::new(card.x, top, card.w, (card.bottom() - FOOTER_H - 4.0 - top).max(0.0));
    if input.groups.is_empty() {
        return (area, 0.0);
    }
    let content = list_height(input);
    let max = (content - area.h).max(0.0);
    let scroll = input.center_scroll.clamp(0.0, max);
    ink.draw(area, Draw::Clip);
    list(ink, input, x, area.y - scroll, w);
    ink.draw(area, Draw::Unclip);
    scrollbar(ink, area, content, scroll);
    (area, max)
}
