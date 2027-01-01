//! Dimming the displays at night: from the evening's hour each one brighter than the night's level
//! goes down to it, and in the morning back to where it was. One moved by hand meanwhile is the
//! user's: left alone, that night and in the morning. One that was asleep in the evening, or is plugged in
//! later, goes down once it is there.
//!
//! What was dimmed, and from what, is kept in a file ([`Dimmed`]): Audio Tray restarted in the night
//! does not dim again, and one started the next day still puts the levels back.

use serde::{Deserialize, Serialize};

use crate::calendar::time;

/// When the displays dim, and to what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Night {
    /// 0..=100.
    pub level: u8,
    /// The hours it goes from and to, on the local clock.
    pub from: u8,
    pub to: u8,
}

impl Night {
    /// The day whose evening began the night that `hour` of `day` is in; `None` by day.
    fn evening(&self, day: i32, hour: u8) -> Option<i32> {
        if self.from > self.to {
            // Over midnight: the small hours are the evening before's.
            if hour >= self.from { Some(day) } else { (hour < self.to).then_some(day - 1) }
        } else {
            (self.from..self.to).contains(&hour).then_some(day)
        }
    }

    /// The same, now.
    pub(super) fn now(&self) -> Option<i32> {
        let wall = time::now_local();
        self.evening(time::day_of(wall), (time::second_of_day(wall) / 3600) as u8)
    }
}

/// A night's dimming, until the morning undoes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Dimmed {
    /// The day it began.
    pub evening: i32,
    /// What they went down to.
    pub level: u8,
    /// Each display dimmed, and its level before.
    pub before: Vec<(String, u8)>,
    /// Every display there since the evening: dimmed once, then the user's.
    #[serde(default)]
    pub seen: Vec<String>,
    /// Those asleep when another level was asked, or that did not take it, and the one each was left at.
    #[serde(default)]
    pub left: Vec<(String, u8)>,
}

impl Dimmed {
    /// What display `id` was put at.
    fn put(&self, id: &str) -> u8 {
        self.left.iter().find(|(l, _)| l == id).map_or(self.level, |(_, at)| *at)
    }

    /// Display `id` did not take `level` and is at `at`: still to be brought there, at the next look.
    pub(super) fn missed(&mut self, id: &str, level: u8, at: u8) {
        self.left.retain(|(l, _)| l != id);
        self.left.push((id.to_string(), at));
        if !self.before.iter().any(|(b, _)| b == id) {
            self.before.push((id.to_string(), level));
        }
    }

    /// Display `id`'s level before, if it is still where it was put (a monitor's own scale can be a
    /// percent off).
    fn before(&self, id: &str, level: u8) -> Option<u8> {
        self.before.iter().find(|(b, _)| b == id).filter(|_| level.abs_diff(self.put(id)) <= 1).map(|(_, was)| *was)
    }
}

fn file() -> Option<std::path::PathBuf> {
    Some(crate::config::Config::path().ok()?.with_file_name("dimmed.json"))
}

pub(super) fn load() -> Option<Dimmed> {
    serde_json::from_str(&std::fs::read_to_string(file()?).ok()?).ok()
}

pub(super) fn save(dimmed: Option<&Dimmed>) {
    let Some(path) = file() else { return };
    let done = match dimmed {
        Some(d) => serde_json::to_string(d).map_err(std::io::Error::other).and_then(|text| std::fs::write(&path, text)),
        None if path.exists() => std::fs::remove_file(&path),
        None => Ok(()),
    };
    if let Err(e) = done {
        eprintln!("brightness: could not keep the levels from before the night ({e})");
    }
}

/// Whether anything is to be done: `tonight` is the night it is (its evening, the level asked), if
/// one. Asked every minute, so that the displays are only read when it is so (and now and then, for one
/// that was not there).
pub(super) fn due(tonight: Option<(i32, u8)>, dimmed: Option<&Dimmed>) -> bool {
    match (tonight, dimmed) {
        (Some((evening, level)), Some(d)) => (d.evening, d.level) != (evening, level),
        (None, None) => false,
        _ => true,
    }
}

/// What to set, for the displays as they are `now` (id, level), and what to keep of it: those that did
/// not answer (a monitor asleep) keep their level from before, for when they do.
pub(super) fn plan(tonight: Option<(i32, u8)>, dimmed: Option<&Dimmed>, now: &[(String, u8)]) -> (Vec<(String, u8)>, Option<Dimmed>) {
    let mut set = Vec::new();
    let away: Vec<(String, u8)> = dimmed.iter().flat_map(|d| &d.before).filter(|(id, _)| !now.iter().any(|(n, _)| n == id)).cloned().collect();
    let Some((evening, level)) = tonight else {
        // Morning, or no longer asked for.
        set.extend(now.iter().filter_map(|(id, at)| Some((id.clone(), dimmed?.before(id, *at)?))));
        let kept = dimmed.filter(|_| !away.is_empty()).map(|d| Dimmed { before: away, ..d.clone() });
        return (set, kept);
    };
    // Again in the same night (another level picked, a look for late ones): only the displays still dimmed,
    // and those not seen yet.
    let mut seen = dimmed.filter(|d| d.evening == evening).map(|d| d.seen.clone()).unwrap_or_default();
    let left = dimmed.iter().flat_map(|d| away.iter().map(|(id, _)| (id.clone(), d.put(id)))).filter(|(_, at)| *at != level).collect();
    let mut before = away;
    for (id, at) in now {
        let was = dimmed.and_then(|d| d.before(id, *at));
        if !seen.contains(id) {
            seen.push(id.clone());
        } else if was.is_none() {
            continue;
        }
        let was = was.unwrap_or(*at);
        let to = level.min(was);
        if to != *at {
            set.push((id.clone(), to));
        }
        if was > level {
            before.push((id.clone(), was));
        }
    }
    (set, Some(Dimmed { evening, level, before, seen, left }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(levels: &[(&str, u8)]) -> Vec<(String, u8)> {
        levels.iter().map(|(id, level)| (id.to_string(), *level)).collect()
    }

    #[test]
    fn the_small_hours_belong_to_the_evening_before() {
        let night = Night { level: 40, from: 21, to: 7 };
        assert_eq!(night.evening(10, 20), None);
        assert_eq!(night.evening(10, 21), Some(10));
        assert_eq!(night.evening(11, 6), Some(10));
        assert_eq!(night.evening(11, 7), None);
        let early = Night { level: 40, from: 0, to: 7 };
        assert_eq!((early.evening(11, 0), early.evening(11, 23)), (Some(11), None));
    }

    #[test]
    fn a_night_dims_what_is_brighter_and_the_morning_puts_it_back() {
        let (set, kept) = plan(Some((10, 40)), None, &at(&[("a", 90), ("b", 20)]));
        assert_eq!(set, at(&[("a", 40)]), "one already darker stays");
        assert!(!due(Some((10, 40)), kept.as_ref()), "once a night");
        assert!(due(None, kept.as_ref()));
        // The monitor reads a percent off.
        assert_eq!(plan(None, kept.as_ref(), &at(&[("a", 41), ("b", 20)])), (at(&[("a", 90)]), None));
        assert!(!due(None, None));
    }

    #[test]
    fn a_monitor_asleep_in_the_morning_is_put_back_once_it_answers() {
        let (_, kept) = plan(Some((10, 40)), None, &at(&[("a", 90), ("b", 80)]));
        let (set, late) = plan(None, kept.as_ref(), &at(&[("a", 40)]));
        assert_eq!(set, at(&[("a", 90)]));
        assert!(due(None, late.as_ref()), "b is still to be put back");
        assert_eq!(plan(None, late.as_ref(), &at(&[("a", 40), ("b", 40)])), (at(&[("b", 80)]), None), "a is the user's again");
        // Asleep all day: the next night still knows it.
        let (_, next) = plan(Some((11, 40)), late.as_ref(), &at(&[("a", 90)]));
        assert_eq!(plan(None, next.as_ref(), &at(&[("a", 40), ("b", 40)])).0, at(&[("a", 90), ("b", 80)]));
    }

    #[test]
    fn a_monitor_asleep_in_the_evening_dims_once_it_answers() {
        let (_, kept) = plan(Some((10, 40)), None, &at(&[("a", 90)]));
        let (set, both) = plan(Some((10, 40)), kept.as_ref(), &at(&[("a", 40), ("b", 80)]));
        assert_eq!(set, at(&[("b", 40)]));
        assert_eq!(plan(Some((10, 40)), both.as_ref(), &at(&[("a", 40), ("b", 70)])), (Vec::new(), Some(Dimmed { before: at(&[("a", 90)]), ..both.clone().unwrap() })), "then it is the user's");
        assert_eq!(plan(None, both.as_ref(), &at(&[("a", 40), ("b", 40)])).0, at(&[("a", 90), ("b", 80)]));
    }

    #[test]
    fn a_monitor_asleep_when_another_level_is_picked_is_still_put_back() {
        let (_, kept) = plan(Some((10, 40)), None, &at(&[("a", 90), ("b", 80)]));
        let (_, darker) = plan(Some((10, 20)), kept.as_ref(), &at(&[("a", 40)]));
        assert_eq!(plan(None, darker.as_ref(), &at(&[("a", 20), ("b", 40)])).0, at(&[("a", 90), ("b", 80)]), "awake in the morning");
        // Awake the same night, it follows; picked twice more while asleep, it is known all the same.
        let (_, again) = plan(Some((10, 30)), darker.as_ref(), &at(&[("a", 20)]));
        let (set, both) = plan(Some((10, 30)), again.as_ref(), &at(&[("a", 30), ("b", 40)]));
        assert_eq!(set, at(&[("b", 30)]));
        assert_eq!(plan(None, both.as_ref(), &at(&[("a", 30), ("b", 30)])).0, at(&[("a", 90), ("b", 80)]));
    }

    #[test]
    fn a_display_that_did_not_take_its_level_is_tried_again() {
        let (set, kept) = plan(Some((10, 40)), None, &at(&[("a", 90)]));
        let mut kept = kept.unwrap();
        kept.missed("a", set[0].1, 90);
        let (set, mut dark) = plan(Some((10, 40)), Some(&kept), &at(&[("a", 90)]));
        assert_eq!(set, at(&[("a", 40)]), "in the evening");
        assert_eq!(plan(Some((10, 40)), Some(&kept), &at(&[("a", 70)])).0, [], "unless it was moved by hand since");
        // In the morning, stopped on its way back.
        let (set, none) = plan(None, dark.as_ref(), &at(&[("a", 40)]));
        assert_eq!((set, none), (at(&[("a", 90)]), None));
        let dark = dark.as_mut().unwrap();
        dark.missed("a", 90, 60);
        assert_eq!(plan(None, Some(dark), &at(&[("a", 60)])), (at(&[("a", 90)]), None));
    }

    #[test]
    fn a_level_set_by_hand_in_the_night_is_kept() {
        let (_, kept) = plan(Some((10, 40)), None, &at(&[("a", 90)]));
        assert_eq!(plan(None, kept.as_ref(), &at(&[("a", 70)])).0, []);
        assert_eq!(plan(Some((10, 30)), kept.as_ref(), &at(&[("a", 70)])).0, [], "nor when another level is picked");
    }

    #[test]
    fn another_level_picked_or_a_morning_missed_keeps_the_level_from_before() {
        let (_, kept) = plan(Some((10, 40)), None, &at(&[("a", 90)]));
        let (set, brighter) = plan(Some((10, 60)), kept.as_ref(), &at(&[("a", 40)]));
        assert_eq!(set, at(&[("a", 60)]));
        assert_eq!(plan(None, brighter.as_ref(), &at(&[("a", 60)])).0, at(&[("a", 90)]));
        // Off all day: the next evening finds it still dimmed.
        let (set, next) = plan(Some((11, 40)), kept.as_ref(), &at(&[("a", 40)]));
        assert_eq!((set, next.unwrap().before), (Vec::new(), at(&[("a", 90)])));
    }
}
