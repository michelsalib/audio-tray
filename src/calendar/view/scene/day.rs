//! The calendar's day view (the header's Day/Month switch on Day): the week the picked day is in,
//! its all-day events as chips, and its hours on a timeline that scrolls through the whole day,
//! each event a block at its time (side by side where they overlap), the free hours between them,
//! and, today, a line at the time it is now.

use super::*;

/// An hour on the timeline.
pub const HOUR_H: f32 = 44.0;
/// The timeline shows this many hours at most (fewer on a short screen, never under the least).
const SHOWN_HOURS: f32 = 10.0;
const LEAST_HOURS: f32 = 3.0;
/// The all-day events' row.
const CHIPS_H: f32 = 32.0;
/// The hours' column, left of the events.
const HOURS_W: f32 = 44.0;
/// Room over midnight and under the next: their labels show whole.
const EDGE: f32 = 8.0;
/// A short event still takes a line.
const BLOCK_MIN_H: f32 = 18.0;

/// The week's strip: its title row, the weekdays, one row of days, the gap under it.
fn week_height(input: &Input) -> f32 {
    MONTH_TITLE_H + WEEKDAYS_H + cell_size(input.grid).0 + GRID_GAP
}

/// A line over the timeline saying how the sources stand.
fn notice_height(input: &Input) -> f32 {
    match input.notice {
        Notice::Problem(_) => PROBLEM_H,
        Notice::NoSources | Notice::Loading => ROW_H,
        Notice::None => 0.0,
    }
}

/// The card's height and its timeline's, the timeline as tall as the screen lets it be.
pub(super) fn day_height(input: &Input, plan: &DayPlan) -> (f32, f32) {
    let chips = if plan.chips.is_empty() { 0.0 } else { CHIPS_H };
    let fixed = head_height(input, false) + week_height(input) + chips + notice_height(input) + LIST_GAP + FOOT_GAP + FOOTER_H;
    let timeline = (input.room - fixed).clamp(LEAST_HOURS * HOUR_H, SHOWN_HOURS * HOUR_H);
    (fixed + timeline, timeline)
}

/// Lanes for events that overlap: each one's lane and how many lanes its group of overlapping
/// events takes, from their spans (start, end, in minutes), in the order given (by start). An
/// event overlaps as it is drawn: a short one takes a line's height ([`BLOCK_MIN_H`]), so a
/// quarter-hour stand-up right before a meeting goes beside it, not over it.
pub fn lanes(spans: &[(f32, f32)]) -> Vec<(u8, u8)> {
    let least = BLOCK_MIN_H / HOUR_H * 60.0;
    let spans: Vec<(f32, f32)> = spans.iter().map(|&(start, end)| (start, end.max(start + least))).collect();
    let mut out = vec![(0u8, 1u8); spans.len()];
    // The group being laid out: its members, each lane's end, and where the group ends.
    let mut group: Vec<usize> = Vec::new();
    let mut ends: Vec<f32> = Vec::new();
    let mut group_end = f32::MIN;
    let close = |group: &mut Vec<usize>, ends: &mut Vec<f32>, out: &mut Vec<(u8, u8)>| {
        for &i in group.iter() {
            out[i].1 = ends.len().max(1) as u8;
        }
        group.clear();
        ends.clear();
    };
    for (i, &(start, end)) in spans.iter().enumerate() {
        if start >= group_end {
            close(&mut group, &mut ends, &mut out);
            group_end = f32::MIN;
        }
        let lane = match ends.iter().position(|&e| e <= start) {
            Some(lane) => lane,
            None => {
                ends.push(f32::MIN);
                ends.len() - 1
            }
        };
        ends[lane] = end;
        out[i].0 = lane as u8;
        group.push(i);
        group_end = group_end.max(end);
    }
    close(&mut group, &mut ends, &mut out);
    out
}

/// The week strip: the picked day's title, the arrows (a week each), and the week's days.
fn week_strip(ink: &mut Layout, card: R, input: &Input, plan: &DayPlan, y: f32) -> f32 {
    let x = card.x + PAD;
    let w = card.w - 2.0 * PAD;
    let y = month_title_row(ink, card, input, &plan.title, y);
    let col = w / 7.0;
    for (i, head) in input.heads.iter().enumerate() {
        ink.text(R::new(x + i as f32 * col, y, col, 18.0), head.clone(), Font::Tiny, Ink::Text3, Align::Center);
    }
    let y = y + WEEKDAYS_H;
    let (cell_h, d) = cell_size(input.grid);
    for (i, cell) in plan.week.iter().enumerate() {
        day_cell(ink, R::new(x + i as f32 * col, y, col, cell_h), cell, d);
    }
    y + cell_h + GRID_GAP
}

/// The day's all-day events, as chips in a row (what does not fit, counted).
fn chips(ink: &mut Layout, x: f32, y: f32, w: f32, plan: &DayPlan) {
    let h = 24.0;
    let mut cx = x;
    for (n, chip) in plan.chips.iter().enumerate() {
        let left = plan.chips.len() - n;
        // Room kept for "+2" when this one is not the last.
        let reserve = if left > 1 { 36.0 } else { 0.0 };
        let cw = (text_w(&chip.title, Font::Caption) + 24.0).min(x + w - cx - reserve);
        if cw < 60.0 {
            ink.text(R::new(cx, y, 36.0, h), format!("+{left}"), Font::Caption, Ink::Text2, Align::Left);
            break;
        }
        let r = R::new(cx, y, cw, h);
        let hit = Hit::Row(chip.index);
        ink.draw(r, Draw::Rect { fill: Fill::Rgba(chip.color, 64), radius: h / 2.0 });
        if ink.lit(hit) {
            let fill = ink.surface(hit, Fill::Hover);
            ink.draw(r, Draw::Rect { fill, radius: h / 2.0 });
        }
        ink.text(R::new(r.x + 12.0, r.y, r.w - 20.0, r.h), chip.title.clone(), Font::Caption, Ink::Text, Align::Left);
        ink.hit(r, hit);
        cx += cw + 6.0;
    }
}

/// The day view under the header. Returns the timeline's scrolling area.
pub(super) fn day_body(ink: &mut Layout, card: R, input: &Input, plan: &DayPlan, mut y: f32) -> Option<(R, f32)> {
    let x = card.x + PAD;
    let w = card.w - 2.0 * PAD;
    y = week_strip(ink, card, input, plan, y);
    if !plan.chips.is_empty() {
        chips(ink, x, y + 2.0, w, plan);
        y += CHIPS_H;
    }
    match &input.notice {
        Notice::Problem(_) => y = problem_line(ink, input, x, y, w),
        Notice::NoSources | Notice::Loading => {
            empty_line(ink, input, R::new(x, y, w, ROW_H));
            y += ROW_H;
        }
        Notice::None => {}
    }
    y += LIST_GAP;

    let (_, timeline) = day_height(input, plan);
    let area = R::new(card.x, y, card.w, timeline);
    let content = 24.0 * HOUR_H + 2.0 * EDGE;
    let max = (content - area.h).max(0.0);
    let scroll = input.list_scroll.clamp(0.0, max);
    let at = |minutes: f32| area.y + EDGE + minutes / 60.0 * HOUR_H - scroll;
    let gx = x + HOURS_W;
    let right = card.right() - PAD;
    ink.draw(area, Draw::Clip);

    // The hours gone by today, a shade darker.
    if let Some((now, _)) = &plan.now {
        let (top, bottom) = (at(0.0).max(area.y), at(*now).min(area.bottom()));
        if bottom > top {
            ink.draw(R::new(gx, top, right - gx, bottom - top), Draw::Rect { fill: Fill::Rgba([0, 0, 0], 40), radius: 0.0 });
        }
    }
    let now_y = plan.now.as_ref().map(|(now, _)| at(*now));
    for (h, label) in plan.hours.iter().enumerate() {
        let ly = at(h as f32 * 60.0);
        if ly < area.y - 10.0 || ly > area.bottom() + 10.0 {
            continue;
        }
        ink.draw(R::new(gx, ly, right - gx, 1.0), Draw::Rect { fill: Fill::Divider, radius: 0.0 });
        // The time now takes the column's place where they would meet.
        if now_y.is_none_or(|n| (n - ly).abs() >= 12.0) {
            ink.text(R::new(x - 6.0, ly - 8.0, HOURS_W - 4.0, 16.0), label.clone(), Font::Tiny, Ink::Text3, Align::Right);
        }
    }
    // The free time between events, where there is room to say it.
    for (from, to, label) in &plan.free {
        let r = R::new(gx + 6.0, at(*from) + 5.0, right - gx - 10.0, at(*to) - at(*from) - 10.0);
        if r.h >= 30.0 {
            ink.draw(r, Draw::Outline { ink: Ink::Text3, radius: 6.0 });
            ink.text(r, label.clone(), Font::Caption, Ink::Text3, Align::Center);
        }
    }
    for b in &plan.blocks {
        block(ink, b, gx, right, &at);
    }
    // The time now: a line in the accent, its dot on the hours' edge, the time in the column.
    if let (Some(ly), Some((_, label))) = (now_y, &plan.now) {
        ink.draw(R::new(gx, ly - 1.0, right - gx, 2.0), Draw::Rect { fill: Fill::Accent, radius: 1.0 });
        ink.draw(R::new(gx - 4.0, ly - 4.0, 8.0, 8.0), Draw::Rect { fill: Fill::Accent, radius: 4.0 });
        ink.text(R::new(x - 6.0, ly - 8.0, HOURS_W - 4.0, 16.0), label.clone(), Font::TinyStrong, Ink::Accent, Align::Right);
    }
    ink.draw(area, Draw::Unclip);
    scrollbar(ink, area, content, scroll);

    footer(ink, card, '\u{E787}', words().date_settings, input.update);
    Some((area, max))
}

/// An event on the timeline: tinted in its calendar's colour, its title and time; Join while it
/// can be joined and there is room.
fn block(ink: &mut Layout, b: &Block, gx: f32, right: f32, at: &dyn Fn(f32) -> f32) {
    let lane_w = (right - gx - 4.0) / b.lanes.max(1) as f32;
    let top = at(b.start) + 1.0;
    let h = (at(b.end) - at(b.start) - 2.0).max(BLOCK_MIN_H);
    let r = R::new(gx + 4.0 + b.lane as f32 * lane_w, top, lane_w - 2.0, h);
    let hit = Hit::Row(b.index);
    ink.draw(r, Draw::Rect { fill: Fill::Rgba(b.color, 72), radius: 4.0 });
    if ink.lit(hit) {
        let fill = ink.surface(hit, Fill::Hover);
        ink.draw(r, Draw::Rect { fill, radius: 4.0 });
    }
    ink.draw(R::new(r.x, r.y, 3.0, r.h), Draw::Rect { fill: Fill::Rgb(b.color), radius: 1.5 });
    ink.hit(r, hit);
    let join = b.joinable && r.h >= 24.0 && r.w >= join_w() + 80.0;
    let tx = r.x + 10.0;
    let tw = (r.right() - tx - 6.0 - if join { join_w() + 6.0 } else { 0.0 }).max(0.0);
    if r.h >= 36.0 {
        ink.text(R::new(tx, r.y + 3.0, tw, 16.0), b.title.clone(), Font::CaptionStrong, Ink::Text, Align::Left);
        ink.text(R::new(tx, r.y + 19.0, tw, 14.0), b.when.clone(), Font::Tiny, Ink::Text2, Align::Left);
    } else {
        // One line: the title, then its time where there is room.
        let line = R::new(tx, r.y, tw, r.h.min(22.0));
        let title_w = (text_w(&b.title, Font::CaptionStrong) + 8.0).min(tw);
        ink.text(R::new(line.x, line.y, title_w, line.h), b.title.clone(), Font::CaptionStrong, Ink::Text, Align::Left);
        if tw - title_w > 48.0 {
            ink.text(R::new(line.x + title_w + 2.0, line.y, tw - title_w - 2.0, line.h), b.when.clone(), Font::Tiny, Ink::Text2, Align::Left);
        }
    }
    if join {
        ink.join(r.right() - 4.0, r.y + 3.0, (r.h - 6.0).min(22.0), Hit::Join(b.index));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_events_share_the_width_and_others_take_it_whole() {
        // 9–10 and 9:30–11 overlap; 10–10:30 fits under the first; 14–15 is alone.
        let spans = [(540.0, 600.0), (570.0, 660.0), (600.0, 630.0), (840.0, 900.0)];
        assert_eq!(lanes(&spans), vec![(0, 2), (1, 2), (0, 2), (0, 1)]);
        assert!(lanes(&[]).is_empty());
        // Back to back is no overlap.
        assert_eq!(lanes(&[(0.0, 60.0), (60.0, 120.0)]), vec![(0, 1), (0, 1)]);
        // A quarter hour is drawn taller than it lasts: the meeting right after goes beside it.
        assert_eq!(lanes(&[(585.0, 600.0), (600.0, 630.0)]), vec![(0, 2), (1, 2)]);
    }
}
