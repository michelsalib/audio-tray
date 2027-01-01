//! The calendar card laid out: the date and the world clocks, the month, the next event, the list;
//! or one event's details. Its height is summed from the same measures it is drawn with.

use super::tile::{EDGE, GAP, INSET, RADIUS};
use super::*;

/// An event's details at most (shorter when the screen is).
pub(super) const DETAIL_H: f32 = 500.0;

/// The calendar card's parts, top to bottom, as [`calendar`] draws them and [`main_height`] sums
/// them: the head ([`head_height`]: the date's tile, the next event's beside it and the clocks under
/// them), the month ([`grid_height`]), then the list in a tile: the gap over its title, the title,
/// the rows, the gap over the footer.
const DATE: f32 = 130.0;
/// The date's tile alone, the card's width: lower.
const DATE_WIDE_H: f32 = 84.0;
const CLOCKS_H: f32 = 20.0;
pub(super) const LIST_GAP: f32 = 14.0;
pub(super) const LIST_TITLE_H: f32 = 26.0;
pub(super) const FOOT_GAP: f32 = 18.0;
/// The month's title row, its weekdays' row, its weeks, and the gap under it.
pub(super) const MONTH_TITLE_H: f32 = 32.0;
pub(super) const WEEKDAYS_H: f32 = 22.0;
pub(super) const WEEKS: f32 = 6.0;
pub(super) const GRID_GAP: f32 = 4.0;
/// A day's heading in the grouped list ("Tomorrow"), shorter than a row.
pub(super) const HEAD_H: f32 = 26.0;

/// The calendar card's height, the list's rows at most `rows`, with the next event or not.
pub(super) fn main_height(input: &Input, rows: usize, hero: bool) -> f32 {
    if input.detail.is_some() {
        return DETAIL_H;
    }
    let mut h = head_height(input, hero) + grid_height(input);
    h += LIST_GAP + LIST_TITLE_H + rows.max(1) as f32 * ROW_H;
    if matches!(input.notice, Notice::Problem(_)) {
        h += PROBLEM_H;
    }
    h + FOOT_GAP + FOOTER_H
}

/// The head's height, the gap under it included: the clocks take a line of their own when the next
/// event has the room beside the date.
pub(super) fn head_height(input: &Input, hero: bool) -> f32 {
    let clocks = if hero && !input.clocks.is_empty() { CLOCKS_H } else { 0.0 };
    EDGE + if hero { DATE } else { DATE_WIDE_H } + clocks + GAP
}

/// The calendar's height and what it shows: its list's rows (fewer on a short screen), and the
/// next event (left out when even one row would not fit with it).
pub(super) fn calendar_plan(input: &Input) -> (f32, usize, bool) {
    let room = input.room;
    if let Some(plan) = input.day.as_ref().filter(|_| input.detail.is_none()) {
        return (day_height(input, plan).0, 0, false);
    }
    let hero = input.hero.is_some() && main_height(input, 1, true) <= room;
    let mut rows = input.rows.len().clamp(1, input.rows_max.max(1));
    while rows > 1 && main_height(input, rows, hero) > room {
        rows -= 1;
    }
    let mut h = main_height(input, rows, hero);
    if input.detail.is_some() {
        // An event's details take what there is, never more than their height.
        h = h.min(room).max(240.0);
    }
    (h, rows, hero)
}

/// The calendar card. Returns the list's scrolling area.
pub(super) fn calendar(ink: &mut Layout, card: R, input: &Input, rows: usize, hero: bool) -> Option<(R, f32)> {
    let x = card.x + PAD;
    let w = card.w - 2.0 * PAD;
    let tx = card.x + EDGE;
    let tw = card.w - 2.0 * EDGE;
    let hero = input.hero.as_ref().filter(|_| hero);
    date_tile(ink, R::new(tx, card.y + EDGE, if hero.is_some() { DATE } else { tw }, if hero.is_some() { DATE } else { DATE_WIDE_H }), input, hero.is_none());
    if let Some(hero) = hero {
        hero_tile(ink, R::new(tx + DATE + GAP, card.y + EDGE, tw - DATE - GAP, DATE), hero);
        if !input.clocks.is_empty() {
            clocks(ink, R::new(x, card.y + EDGE + DATE + 6.0, w, 18.0), input, Align::Left);
        }
    }
    let mut y = card.y + head_height(input, hero.is_some());

    if let Some(plan) = &input.day {
        return day_body(ink, card, input, plan, y);
    }

    // The month; nothing with the agenda alone.
    if input.grid != Grid::None {
        y = days_grid(ink, card, input, y);
    }

    // The rest of the week, or the picked day.
    ink.plain_tile(R::new(tx, y + 4.0, tw, card.bottom() - FOOTER_H - GAP - y - 4.0));
    y += LIST_GAP;
    let (x, w) = (tx + INSET, tw - 2.0 * INSET);
    ink.text(R::new(x, y, w, 20.0), input.list_title.clone(), Font::CaptionStrong, Ink::Text, Align::Left);
    y += LIST_TITLE_H;
    if matches!(input.notice, Notice::Problem(_)) {
        y = problem_line(ink, input, x, y, w);
    }
    let area = R::new(tx, y, tw, rows.max(1) as f32 * ROW_H);
    let content: f32 = input.rows.iter().map(row_height).sum();
    let max = (content - area.h).max(0.0);
    let scroll = input.list_scroll.clamp(0.0, max);
    if input.rows.is_empty() {
        empty_line(ink, input, R::new(x, y, w, ROW_H));
    }
    // The when column as wide as its longest label (12-hour times are longer), within reason.
    let left_w = input.rows.iter().filter(|r| !r.head).map(|r| text_w(&r.left, Font::Caption) + 4.0).fold(40.0, f32::max).min(110.0);
    ink.draw(area, Draw::Clip);
    let mut ry = area.y - scroll;
    for (i, row) in input.rows.iter().enumerate() {
        let r = R::new(x, ry, w, row_height(row));
        ry += r.h;
        if r.bottom() <= area.y || r.y >= area.bottom() {
            continue;
        }
        if row.head {
            // A day's heading: its name, and its date on the right.
            ink.text(R::new(x, r.y + 6.0, w - 120.0, 20.0), row.title.clone(), Font::CaptionStrong, Ink::Text2, Align::Left);
            ink.text(R::new(x + w - 120.0, r.y + 6.0, 120.0, 20.0), row.right.clone(), Font::Caption, Ink::Text3, Align::Right);
            continue;
        }
        ink.text(R::new(x, r.y, left_w, r.h), row.left.clone(), Font::Caption, Ink::Text2, Align::Left);
        // The event: a block of its calendar's colour.
        let block = R::new(x + left_w + 8.0, r.y + 2.0, w - left_w - 8.0, r.h - 4.0);
        event_block(ink, block, row.color, Hit::Row(i), |ink| {
            let right_w = if row.joinable { join_w() + 4.0 } else if row.right.is_empty() { 0.0 } else { 56.0 };
            ink.text(R::new(block.x + 12.0, block.y, block.w - 20.0 - right_w, block.h), row.title.clone(), Font::Strong, Ink::Text, Align::Left);
            if row.joinable {
                ink.key_pill(R::new(block.right() - 4.0 - join_w(), block.y + 4.0, join_w(), block.h - 8.0), words().join, Hit::Join(i));
            } else if !row.right.is_empty() {
                ink.text(R::new(block.right() - 64.0, block.y, 54.0, block.h), row.right.clone(), Font::Caption, Ink::Text2, Align::Right);
            }
        });
    }
    ink.draw(area, Draw::Unclip);
    scrollbar(ink, area, content, scroll);

    footer(ink, card, '\u{E787}', words().date_settings, input.update);
    Some((area, max))
}

/// A block of an event's colour, lit under the pointer, a target whole; `lay` puts words on it that
/// read there.
fn event_block(ink: &mut Layout, r: R, rgb: [u8; 3], hit: Hit, lay: impl FnOnce(&mut Layout)) {
    let hue = tile::Hue::of(rgb);
    ink.draw(r, Draw::Rect { fill: Fill::Rgb(hue.ground()), radius: 10.0 });
    let before = ink.on.replace(On { words: hue.words(), key: hue.words(), key_words: hue.ground(), plain_art: true });
    ink.plate(r, hit, 10.0);
    lay(ink);
    ink.on = before;
}

/// The date's tile: its number large, a click goes back to today. `wide`: the weekday and the month
/// beside the number, and the clocks at the right.
fn date_tile(ink: &mut Layout, r: R, input: &Input, wide: bool) {
    // "15 November": the number apart from the month, whichever comes first in the language.
    let number: String = input.date.split(' ').find(|p| p.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(&input.date).to_string();
    let month = input.date.split(' ').filter(|p| *p != number).collect::<Vec<_>>().join(" ");
    ink.tile(r, tile::RUST, |ink, _| {
        ink.plate(r, Hit::Today, RADIUS);
        if wide {
            let nw = text_w(&number, Font::Huge).max(66.0);
            ink.text(R::new(r.x + INSET, r.y, nw, r.h), number, Font::Huge, Ink::Text, Align::Left);
            let tx = r.x + INSET + nw + 10.0;
            ink.text(R::new(tx, r.y + 18.0, 130.0, 24.0), input.weekday.clone(), Font::Title, Ink::Text, Align::Left);
            ink.text(R::new(tx, r.y + 42.0, 130.0, 20.0), month, Font::Body, Ink::Text2, Align::Left);
            if !input.clocks.is_empty() {
                let lines: Vec<&str> = input.clocks.split(" · ").collect();
                let cw = lines.iter().map(|l| text_w(l, Font::Caption)).fold(0.0, f32::max).min(r.right() - INSET - tx - 90.0);
                let c = R::new(r.right() - INSET - cw, r.y + r.h / 2.0 - lines.len() as f32 * 9.0, cw, lines.len() as f32 * 18.0);
                ink.plate(R::new(c.x - 8.0, c.y - 4.0, c.w + 16.0, c.h + 8.0), Hit::Clocks, 8.0);
                for (n, line) in lines.into_iter().enumerate() {
                    ink.text(R::new(c.x, c.y + n as f32 * 18.0, c.w, 18.0), line, Font::Caption, Ink::Text2, Align::Right);
                }
            }
        } else {
            let w = r.w - INSET - 6.0;
            ink.text(R::new(r.x + INSET, r.y + 12.0, w, 18.0), input.weekday.clone(), Font::CaptionStrong, Ink::Text, Align::Left);
            ink.text(R::new(r.x + INSET, r.y + 34.0, w, 62.0), number, Font::Huge, Ink::Text, Align::Left);
            ink.text(R::new(r.x + INSET, r.y + 98.0, w, 20.0), month, Font::Body, Ink::Text2, Align::Left);
        }
    });
}

/// The next event's tile: how soon, its title on two lines when it needs them, when, and Join.
fn hero_tile(ink: &mut Layout, r: R, hero: &Hero) {
    ink.tile(r, tile::PEACH, |ink, _| {
        ink.plate(r, Hit::Hero, RADIUS);
        let (x, w) = (r.x + INSET, r.w - 2.0 * INSET);
        // Which calendar it is from.
        ink.draw(R::new(x, r.y + 16.0, 8.0, 8.0), Draw::Rect { fill: Fill::Rgb(hero.color), radius: 4.0 });
        ink.text(R::new(x + 14.0, r.y + 11.0, w - 14.0, 18.0), hero.caption.clone(), Font::CaptionStrong, Ink::Text, Align::Left);
        let two = text_w(&hero.title, Font::Title) > w;
        let title_h = if two { 48.0 } else { 26.0 };
        ink.text(R::new(x, r.y + 31.0, w, title_h), hero.title.clone(), if two { Font::TitleWrap } else { Font::Title }, Ink::Text, Align::Left);
        ink.text(R::new(x, r.y + 31.0 + title_h, w, 18.0), hero.when.clone(), Font::Caption, Ink::Text2, Align::Left);
        if hero.joinable {
            ink.key_pill(R::new(x, r.bottom() - 32.0, w, 26.0), words().join, Hit::HeroJoin);
        }
    });
}

/// The world clocks' line, a link to where they are chosen.
fn clocks(ink: &mut Layout, r: R, input: &Input, align: Align) {
    let r = R::new(r.x, r.y, (text_w(&input.clocks, Font::Caption) + 4.0).min(r.w), r.h);
    ink.hit(r, Hit::Clocks);
    let tint = if ink.lit(Hit::Clocks) { Ink::Text } else { Ink::Text2 };
    ink.text(r, input.clocks.clone(), Font::Caption, tint, align);
}

/// A row's height in the list: a day's heading is shorter.
fn row_height(row: &Row) -> f32 {
    if row.head { HEAD_H } else { ROW_H }
}

/// A source failed: a line of its own, in the accent, a link to where it is mended (the events
/// under it may be old). Returns where it ends.
pub(super) fn problem_line(ink: &mut Layout, input: &Input, x: f32, y: f32, w: f32) -> f32 {
    let Notice::Problem(problem) = &input.notice else { return y };
    let r = R::new(x, y, w, PROBLEM_H - 4.0);
    ink.hit(r, Hit::Settings);
    ink.glyph(R::new(r.x, r.y, 16.0, r.h), '\u{E7BA}', Font::IconSmall, Ink::Accent);
    let tint = if ink.lit(Hit::Settings) { Ink::Text } else { Ink::Accent };
    ink.text(R::new(r.x + 24.0, r.y, r.w - 24.0, r.h), format!("{problem} \u{2192}"), Font::Caption, tint, Align::Left);
    y + PROBLEM_H
}

/// What an empty list says: where to connect a calendar, that it loads, or that there is nothing.
pub(super) fn empty_line(ink: &mut Layout, input: &Input, line: R) {
    match &input.notice {
        Notice::NoSources => {
            ink.hit(line, Hit::Settings);
            let tint = if ink.lit(Hit::Settings) { Ink::Accent } else { Ink::Text2 };
            ink.text(line, words().connect, Font::Body, tint, Align::Left);
        }
        Notice::Loading => ink.text(line, words().loading, Font::Body, Ink::Text3, Align::Left),
        _ => ink.text(line, input.empty.clone(), Font::Body, Ink::Text3, Align::Left),
    }
}

/// The Day/Month switch, its right edge at `right`: the view shown filled. Returns its left edge.
fn switch(ink: &mut Layout, right: f32, y: f32, day: bool) -> f32 {
    let t = words();
    let half = (text_w(t.day_view, Font::CaptionStrong).max(text_w(t.month_view, Font::CaptionStrong)) + 20.0).max(48.0);
    let whole = R::new(right - 2.0 * half - 4.0, y, 2.0 * half + 4.0, 28.0);
    ink.draw(whole, Draw::Rect { fill: Fill::Raised, radius: 14.0 });
    for (n, (label, hit, on)) in [(t.day_view, Hit::ShowDay, day), (t.month_view, Hit::ShowMonth, !day)].into_iter().enumerate() {
        let r = R::new(whole.x + 2.0 + n as f32 * half, y + 2.0, half, 24.0);
        if on {
            ink.draw(r, Draw::Rect { fill: Fill::Rgb(tile::RUST.ground()), radius: 12.0 });
            ink.hit(r, hit);
        } else {
            ink.plate(r, hit, 12.0);
        }
        ink.text(r, label, if on { Font::CaptionStrong } else { Font::Caption }, if on { Ink::Rgba(tile::RUST.words(), 255) } else { Ink::Text }, Align::Center);
    }
    whole.x
}

/// A day cell's height and its circle's size, for the grid.
pub(super) fn cell_size(grid: Grid) -> (f32, f32) {
    match grid {
        Grid::Compact => (32.0, 24.0),
        _ => (40.0, 30.0),
    }
}

/// The grid's height (its title, the weekdays, the days).
pub(super) fn grid_height(input: &Input) -> f32 {
    if input.grid == Grid::None {
        return 0.0;
    }
    let (cell, _) = cell_size(input.grid);
    MONTH_TITLE_H + WEEKDAYS_H + WEEKS * cell + GRID_GAP
}

/// The month's days from `y`, with week numbers when asked. Returns where it ends.
pub(super) fn days_grid(ink: &mut Layout, card: R, input: &Input, y: f32) -> f32 {
    let x = card.x + PAD;
    let w = card.w - 2.0 * PAD;
    let mut y = month_title_row(ink, card, input, &input.month_title, y);
    // Week numbers in a narrow column of their own, before Monday (or the week's first day).
    let numbers = if input.week_numbers.is_empty() { 0.0 } else { 22.0 };
    let gx = x + numbers;
    let col = (w - numbers) / 7.0;
    for (i, head) in input.heads.iter().enumerate() {
        ink.text(R::new(gx + i as f32 * col, y, col, 18.0), head.clone(), Font::Tiny, Ink::Text3, Align::Center);
    }
    y += WEEKDAYS_H;
    let (cell_h, d) = cell_size(input.grid);
    for (row, number) in input.week_numbers.iter().enumerate() {
        ink.text(R::new(x, y + row as f32 * cell_h + 2.0, numbers - 4.0, d), number.to_string(), Font::Tiny, Ink::Text3, Align::Left);
    }
    for (i, cell) in input.days.iter().enumerate() {
        day_cell(ink, R::new(gx + (i % 7) as f32 * col, y + (i / 7) as f32 * cell_h, col, cell_h), cell, d);
    }
    y + WEEKS * cell_h + GRID_GAP
}

/// The month's (or the day's) title, the Day/Month switch, and the arrows to the month (or week)
/// before and after. Returns where it ends.
pub(super) fn month_title_row(ink: &mut Layout, card: R, input: &Input, title: &str, y: f32) -> f32 {
    let x = card.x + PAD;
    let next = R::new(card.right() - PAD - 28.0, y, 28.0, 28.0);
    let prev = R::new(next.x - 30.0, y, 28.0, 28.0);
    let left = input.switch.map_or(prev.x, |day| switch(ink, prev.x - 6.0, y, day));
    ink.text(R::new(x, y, left - 6.0 - x, 28.0), title, Font::Strong, Ink::Text, Align::Left);
    ink.plate(prev, Hit::Prev, prev.h / 2.0);
    ink.glyph(prev, '\u{E76B}', Font::IconSmall, Ink::Text2);
    ink.plate(next, Hit::Next, next.h / 2.0);
    ink.glyph(next, '\u{E76C}', Font::IconSmall, Ink::Text2);
    y + MONTH_TITLE_H
}

/// A day in cell `r`: its number in a circle `d` across (the date tile's colour today, ringed when picked),
/// and a mark under it when it is busy.
pub(super) fn day_cell(ink: &mut Layout, r: R, cell: &DayCell, d: f32) {
    let circle = R::new(r.x + (r.w - d) / 2.0, r.y + 2.0, d, d);
    if cell.today {
        ink.draw(circle, Draw::Rect { fill: Fill::Rgb(tile::RUST.ground()), radius: d / 2.0 });
    } else if ink.lit(Hit::Day(cell.day)) {
        ink.draw(circle, Draw::Rect { fill: Fill::Hover, radius: d / 2.0 });
    }
    if cell.selected && !cell.today {
        ink.draw(circle, Draw::Outline { ink: Ink::Accent, radius: d / 2.0 });
    }
    let color = if cell.today { Ink::Rgba(tile::RUST.words(), 255) } else if cell.dim { Ink::Text3 } else { Ink::Text };
    ink.text(circle, cell.label.clone(), Font::Body, color, Align::Center);
    if cell.busy > 0 {
        let bw = if cell.busy > 1 { 10.0 } else { 4.0 };
        let mark = R::new(r.x + (r.w - bw) / 2.0, (circle.bottom() + 3.0).min(r.bottom() - 4.0), bw, 4.0);
        ink.draw(mark, Draw::Rect { fill: if cell.today { Fill::Rgb(tile::RUST.themed(ink.look.1).mark()) } else { Fill::Mark }, radius: 2.0 });
    }
    ink.hit(r, Hit::Day(cell.day));
}

/// One event's details, in place of the calendar.
pub(super) fn detail_card(ink: &mut Layout, card: R, d: &Detail) {
    let x = card.x + PAD;
    let w = card.w - 2.0 * PAD;
    let mut y = card.y + 12.0;
    let back = R::new(x - 8.0, y, 32.0, 32.0);
    ink.plate(back, Hit::Back, back.h / 2.0);
    ink.glyph(back, '\u{E72B}', Font::IconSmall, Ink::Text);
    ink.text(R::new(x + 28.0, y, w - 28.0, 32.0), d.back.clone(), Font::Caption, Ink::Text2, Align::Left);
    y += 44.0;

    // The title whole, on two lines when it needs them.
    let two = text_w(&d.title, Font::Title) > w - 2.0 * INSET;
    let title_h = if two { 48.0 } else { 24.0 };
    let head = R::new(card.x + EDGE, y, card.w - 2.0 * EDGE, title_h + 68.0);
    ink.tile(head, tile::Hue::of(d.color), |ink, _| {
        let (x, w) = (head.x + INSET, head.w - 2.0 * INSET);
        ink.text(R::new(x, y + 12.0, w, title_h), d.title.clone(), if two { Font::TitleWrap } else { Font::Title }, Ink::Text, Align::Left);
        ink.text(R::new(x, y + title_h + 14.0, w, 20.0), d.when.clone(), Font::Body, Ink::Text2, Align::Left);
        ink.text(R::new(x, y + title_h + 35.0, w, 18.0), d.soon.clone(), Font::CaptionStrong, Ink::Text, Align::Left);
    });
    y = head.bottom() + 16.0;

    let line = |ink: &mut Layout, y: &mut f32, glyph: char, text: &str, h: f32| {
        ink.glyph(R::new(x, *y, 16.0, 20.0), glyph, Font::IconSmall, Ink::Text2);
        ink.text(R::new(x + 30.0, *y, w - 30.0, h), text, if h > 20.0 { Font::Wrap } else { Font::Body }, Ink::Text, Align::Left);
        *y += h + 10.0;
    };
    if !d.place.is_empty() {
        line(ink, &mut y, '\u{E707}', &d.place, 20.0);
        // A place one can go to, not an online meeting's.
        if d.directions {
            let dir = R::new(x + 26.0, y - 8.0, text_w(words().directions, Font::Caption) + 12.0, 20.0);
            ink.plate(dir, Hit::Directions, 4.0);
            ink.text(R::new(dir.x + 4.0, dir.y, dir.w, dir.h), words().directions, Font::Caption, Ink::Accent, Align::Left);
            y += 16.0;
        }
    }
    if !d.people.is_empty() {
        ink.glyph(R::new(x, y + 2.0, 16.0, 24.0), '\u{E716}', Font::IconSmall, Ink::Text2);
        let mut px = x + 30.0;
        for initials in d.initials.iter().take(3) {
            let c = R::new(px, y, 26.0, 26.0);
            ink.draw(c, Draw::Rect { fill: Fill::Raised, radius: 13.0 });
            ink.text(c, initials.clone(), Font::Tiny, Ink::Text, Align::Center);
            px += 30.0;
        }
        ink.text(R::new(px + 4.0, y, x + w - px - 4.0, 26.0), d.people.clone(), Font::Caption, Ink::Text2, Align::Left);
        y += 36.0;
    }
    let buttons_y = card.bottom() - PAD - 34.0;
    if !d.notes.is_empty() {
        let h = (buttons_y - 70.0 - y).clamp(20.0, 120.0);
        line(ink, &mut y, '\u{E70B}', &d.notes, h);
    }
    line(ink, &mut y, '\u{E787}', &d.source, 20.0);

    let mut bx = x;
    if d.joinable {
        let r = R::new(bx, buttons_y, (text_w(words().join, Font::CaptionStrong) + 40.0).max(96.0), 34.0);
        let fill = ink.accent(Hit::DetailJoin);
        ink.draw(r, Draw::Rect { fill, radius: 4.0 });
        ink.text(r, words().join, Font::CaptionStrong, Ink::OnAccent, Align::Center);
        ink.hit(r, Hit::DetailJoin);
        bx += r.w + 8.0;
    }
    if let Some(open) = &d.open {
        let r = R::new(bx, buttons_y, x + w - bx, 34.0);
        let fill = ink.surface(Hit::DetailOpen, Fill::Raised);
        ink.draw(r, Draw::Rect { fill, radius: 4.0 });
        ink.text(r, open.clone(), Font::Caption, Ink::Text, Align::Center);
        ink.hit(r, Hit::DetailOpen);
    }
}
