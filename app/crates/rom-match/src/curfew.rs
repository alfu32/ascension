// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The curfew roster (task 184): a weekly list of hours in UTC during which no player may harm
//! another, for example `mon-fri 22:00-07:00; sat,sun 00:00-10:00`.
//!
//! Everything here is pure: instants are UTC seconds since 1970 given by the caller. The match's
//! leader compares the roster with its own clock ([`switch`], [`crate::MatchCore::curfew_due`])
//! and enters the journalled switch; every machine draws the HUD's panel ([`panel`]) and plays
//! the warnings ([`cues_between`]) from its own clock, as presentation only.
//!
//! # Syntax
//!
//! Entries separated by `;`, each `<days> <start>-<end>`:
//!
//! - days: `mon`, `tue`, `wed`, `thu`, `fri`, `sat`, `sun` (or the whole names, any case),
//!   lists `sat,sun`, ranges `mon-fri` (a range may wrap: `fri-mon`), or `daily`;
//! - times `HH:MM` from `00:00` to `24:00`. The interval starts on each named day; when the end
//!   is not later than the start it crosses midnight and ends the next day (Sunday into Monday
//!   too). The start and end may not be equal.
//!
//! Overlapping or touching intervals make one curfew period. An empty roster has no curfew; a
//! roster that covers the whole week is refused.

use std::fmt;

/// Minutes in a week.
const WEEK_MINUTES: u32 = 7 * 24 * 60;
/// Seconds in a week.
const WEEK: i64 = 7 * 24 * 3600;
/// 1970-01-01, the first day of UNIX time, was a Thursday: three days after a Monday.
const EPOCH_WEEKDAY: i64 = 3;
/// The warnings come this long before a curfew starts and before it ends.
pub const WARNING: i64 = 5 * 60;
/// Cues further back than this are not played late (a machine that slept).
const LATE: i64 = 120;

const DAYS: [(&str, &str); 7] = [
    ("mon", "monday"),
    ("tue", "tuesday"),
    ("wed", "wednesday"),
    ("thu", "thursday"),
    ("fri", "friday"),
    ("sat", "saturday"),
    ("sun", "sunday"),
];

/// The names the panel gives the days, Monday first.
const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// A roster that could not be read: the entry and what is wrong with it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("curfew roster, \"{entry}\": {problem}")]
pub struct RosterError {
    /// The entry as written (the whole roster for a problem of the whole).
    pub entry: String,
    /// What is wrong, in words.
    pub problem: String,
}

/// A weekly curfew roster, read and checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Roster {
    /// The roster as the setup spells it: entries in their order, lower case, one space.
    text: String,
    /// The curfew periods as minutes of the week from Monday 00:00, `[start, end)`, in start
    /// order; an end past the week's end wraps into the next week.
    periods: Vec<(u32, u32)>,
}

/// One curfew period: UTC seconds since 1970, from `start` (in force) to `end` (over).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    /// The first second of the curfew.
    pub start: i64,
    /// The first second after it.
    pub end: i64,
}

impl Roster {
    /// Reads a roster; empty text (or only spaces and `;`) is no curfew.
    pub fn parse(text: &str) -> Result<Self, RosterError> {
        let mut week = vec![false; WEEK_MINUTES as usize];
        let mut written = Vec::new();
        for raw in text.split(';') {
            let entry = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            if entry.is_empty() {
                continue;
            }
            let fail = |problem: String| RosterError {
                entry: entry.clone(),
                problem,
            };
            let (days, times) = entry.rsplit_once(' ').ok_or_else(|| {
                fail("write the days, then the hours: mon-fri 22:00-07:00".into())
            })?;
            let days = read_days(&days.replace(' ', "")).map_err(fail)?;
            let (from, to) = times
                .split_once('-')
                .ok_or_else(|| fail(format!("\"{times}\" is not two times: write 22:00-07:00")))?;
            let start = read_time(from).map_err(fail)?;
            let end = read_time(to).map_err(fail)?;
            if start == 24 * 60 {
                return Err(fail("a curfew cannot start at 24:00; write 00:00".into()));
            }
            if start == end {
                return Err(fail(format!(
                    "it starts and ends at {from}: give it some length (00:00-24:00 is a whole day)"
                )));
            }
            let length = if end > start {
                end - start
            } else {
                24 * 60 - start + end
            };
            let (days, spelled) = days;
            for day in (0..7u32).filter(|d| days[*d as usize]) {
                let first = day * 24 * 60 + start;
                for minute in first..first + length {
                    week[(minute % WEEK_MINUTES) as usize] = true;
                }
            }
            written.push(format!("{spelled} {}-{}", clock(start), clock(end)));
        }
        if week.iter().all(|on| *on) {
            return Err(RosterError {
                entry: text.trim().to_owned(),
                problem: "it covers the whole week: there would be no time left to fight".into(),
            });
        }
        Ok(Self {
            text: written.join("; "),
            periods: periods_of(&week),
        })
    }

    /// Whether the roster has no curfew at all.
    pub fn is_empty(&self) -> bool {
        self.periods.is_empty()
    }

    /// The roster as the setup spells it (empty for none).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether a curfew is in force at `now`.
    pub fn in_force(&self, now: i64) -> bool {
        self.period_at(now).is_some()
    }

    /// The period in force at `now`.
    pub fn period_at(&self, now: i64) -> Option<Period> {
        self.around(now).find(|p| p.start <= now && now < p.end)
    }

    /// The first period that starts after `now`.
    pub fn next_period(&self, now: i64) -> Option<Period> {
        self.around(now).find(|p| p.start > now)
    }

    /// The latest period that started at or before `now`.
    pub fn last_period(&self, now: i64) -> Option<Period> {
        self.around(now).filter(|p| p.start <= now).last()
    }

    /// The periods of the week before `now`'s, its own and the two after, in start order.
    fn around(&self, now: i64) -> impl Iterator<Item = Period> + '_ {
        let monday = now - (now + EPOCH_WEEKDAY * 24 * 3600).rem_euclid(WEEK);
        (-1..=2).flat_map(move |week| {
            self.periods.iter().map(move |(start, end)| Period {
                start: monday + week * WEEK + i64::from(*start) * 60,
                end: monday + week * WEEK + i64::from(*end) * 60,
            })
        })
    }
}

impl fmt::Display for Roster {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The days an entry names (Monday first), and the days as the setup spells them.
fn read_days(text: &str) -> Result<([bool; 7], String), String> {
    let lower = text.to_ascii_lowercase();
    if lower == "daily" {
        return Ok(([true; 7], "daily".into()));
    }
    let mut named = [false; 7];
    let mut spelled = Vec::new();
    for part in lower.split(',') {
        let (first, last) = match part.split_once('-') {
            Some((a, b)) => (day_of(a)?, day_of(b)?),
            None => (day_of(part)?, day_of(part)?),
        };
        let mut day = first;
        loop {
            if named[day as usize] {
                return Err(format!("\"{part}\" names a day twice"));
            }
            named[day as usize] = true;
            if day == last {
                break;
            }
            day = (day + 1) % 7;
        }
        spelled.push(if first == last {
            DAYS[first as usize].0.to_owned()
        } else {
            format!("{}-{}", DAYS[first as usize].0, DAYS[last as usize].0)
        });
    }
    Ok((named, spelled.join(",")))
}

fn day_of(text: &str) -> Result<u32, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("a day is missing: write mon, tue, wed, thu, fri, sat or sun".into());
    }
    DAYS.iter()
        .position(|(short, long)| text == *short || text == *long)
        .map(|d| d as u32)
        .ok_or_else(|| {
            format!("\"{text}\" is not a day: write mon, tue, wed, thu, fri, sat, sun or daily")
        })
}

/// Minutes from midnight of `HH:MM`, `00:00` to `24:00`.
fn read_time(text: &str) -> Result<u32, String> {
    let text = text.trim();
    let bad = || format!("\"{text}\" is not a time: write HH:MM, from 00:00 to 24:00");
    let (h, m) = text.split_once(':').ok_or_else(bad)?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return Err(bad());
    }
    let hours: u32 = h.parse().map_err(|_| bad())?;
    let minutes: u32 = m.parse().map_err(|_| bad())?;
    if !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
        || minutes > 59
        || hours > 24
        || (hours == 24 && minutes != 0)
    {
        return Err(bad());
    }
    Ok(hours * 60 + minutes)
}

/// `HH:MM` of minutes from midnight.
fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The runs of a week's minutes, `[start, end)`, joined across Sunday into Monday.
fn periods_of(week: &[bool]) -> Vec<(u32, u32)> {
    let n = week.len() as u32;
    // Start where a run begins after a minute without curfew, so no run is cut in two.
    let Some(free) = (0..n).find(|m| !week[*m as usize]) else {
        return Vec::new();
    };
    let mut runs = Vec::new();
    let mut start = None;
    for step in 1..=n {
        let minute = (free + step) % n;
        match (week[minute as usize], start) {
            (true, None) => start = Some(free + step),
            (false, Some(s)) => {
                runs.push((s, free + step));
                start = None;
            }
            _ => {}
        }
    }
    let mut periods: Vec<(u32, u32)> = runs
        .into_iter()
        .map(|(s, e)| {
            let shift = s / n * n;
            (s - shift, e - shift)
        })
        .collect();
    periods.sort_unstable();
    periods
}

/// The leader's decision (task 184): the switch the roster calls for at `now` when the match's
/// curfew is `on`, or `None` when the match is as the roster says.
pub fn switch(roster: &Roster, on: bool, now: i64) -> Option<bool> {
    let wanted = roster.in_force(now);
    (wanted != on).then_some(wanted)
}

/// The host's UTC clock in seconds since 1970. Only hosts read it, never the match core.
pub fn utc_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The HUD's curfew panel: whether it shows a curfew in force, and its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    /// A curfew is in force in the match.
    pub on: bool,
    /// "CURFEW · Tue 22:00 – Wed 07:00 UTC · 3 h 12 min left", or "Next curfew · …".
    pub text: String,
}

/// The panel at `now` for a match whose curfew is `on`. The state is the match's (the
/// leader's switch); the times are the roster's at this machine's clock. `None` without a
/// roster.
pub fn panel(roster: &Roster, on: bool, now: i64) -> Option<Panel> {
    if roster.is_empty() {
        return None;
    }
    let text = if on {
        match roster.period_at(now) {
            Some(p) => format!("CURFEW · {} · {} left", span(p), left(p.end - now)),
            // The match is still in curfew though this clock says it has ended.
            None => {
                let p = roster.last_period(now)?;
                format!("CURFEW · {} · ending", span(p))
            }
        }
    } else {
        match roster.period_at(now) {
            // This clock says a curfew has begun; the match has not switched yet.
            Some(p) => format!("Next curfew · {} · starting", span(p)),
            None => {
                let p = roster.next_period(now)?;
                format!("Next curfew · {} · in {}", span(p), left(p.start - now))
            }
        }
    };
    Some(Panel { on, text })
}

/// "Tue 22:00 – Wed 07:00 UTC".
fn span(p: Period) -> String {
    format!("{} – {} UTC", day_time(p.start), day_time(p.end))
}

/// "Tue 22:00" of an instant.
fn day_time(at: i64) -> String {
    let day = (at.div_euclid(24 * 3600) + EPOCH_WEEKDAY).rem_euclid(7) as usize;
    format!("{} {}", DAY_NAMES[day], hour_minute(at))
}

/// "07:00" of an instant.
fn hour_minute(at: i64) -> String {
    let minute = at.rem_euclid(24 * 3600) / 60;
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// A time left: hours and minutes ("3 h 12 min", "45 min"), minutes and seconds under ten
/// minutes ("4 min 05 s").
pub fn left(seconds: i64) -> String {
    let s = seconds.max(0);
    if s < 600 {
        return format!("{} min {:02} s", s / 60, s % 60);
    }
    let (h, m) = (s / 3600, s % 3600 / 60);
    if h == 0 {
        format!("{m} min")
    } else {
        format!("{h} h {m} min")
    }
}

/// A moment the HUD announces with a sound and a notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cue {
    /// Five minutes before a curfew starts.
    StartsSoon,
    /// A curfew starts; it lasts until `until`.
    Started {
        /// The end of the period, UTC seconds.
        until: i64,
    },
    /// Five minutes before a curfew ends.
    EndsSoon,
    /// A curfew ends.
    Ended,
}

impl Cue {
    /// The notice of the event line.
    pub fn notice(&self) -> String {
        match self {
            Self::StartsSoon => "Curfew starts in 5 minutes".into(),
            Self::Started { until } => {
                format!(
                    "Curfew has started — no attacks until {} UTC",
                    hour_minute(*until)
                )
            }
            Self::EndsSoon => "Curfew ends in 5 minutes".into(),
            Self::Ended => "Curfew is over".into(),
        }
    }

    /// Whether its sound is the start's (the start and its warning) rather than the end's.
    pub fn of_start(&self) -> bool {
        matches!(self, Self::StartsSoon | Self::Started { .. })
    }

    /// Whether it is a five-minute warning (played quieter).
    pub fn warning(&self) -> bool {
        matches!(self, Self::StartsSoon | Self::EndsSoon)
    }
}

/// The cues whose moments fall after `after` and up to `upto` (UTC seconds), in time order. A
/// cue more than two minutes old is dropped rather than played late.
pub fn cues_between(roster: &Roster, after: i64, upto: i64) -> Vec<Cue> {
    let after = after.max(upto - LATE);
    if roster.is_empty() || upto <= after {
        return Vec::new();
    }
    let mut cues: Vec<(i64, u8, Cue)> = Vec::new();
    let within = |at: i64| after < at && at <= upto;
    for p in roster.around(upto) {
        let warn = p.start - WARNING;
        // No warning of a start while the curfew before it is still on.
        if within(warn) && !roster.in_force(warn) {
            cues.push((warn, 0, Cue::StartsSoon));
        }
        if within(p.start) {
            cues.push((p.start, 1, Cue::Started { until: p.end }));
        }
        if within(p.end - WARNING) && p.end - WARNING > p.start {
            cues.push((p.end - WARNING, 2, Cue::EndsSoon));
        }
        if within(p.end) {
            cues.push((p.end, 3, Cue::Ended));
        }
    }
    cues.sort_by_key(|(at, order, _)| (*at, *order));
    cues.into_iter().map(|(_, _, cue)| cue).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday 2026-11-23 00:00 UTC.
    const MONDAY: i64 = 1_795_392_000;
    const H: i64 = 3600;
    const D: i64 = 24 * H;

    fn roster(text: &str) -> Roster {
        Roster::parse(text).unwrap()
    }

    #[test]
    fn the_test_monday_is_a_monday() {
        // 2026-11-23 is a Monday: 20 415 days after 1970-01-01, a Thursday.
        assert_eq!(MONDAY % D, 0);
        assert_eq!((MONDAY / D + EPOCH_WEEKDAY) % 7, 0);
        assert_eq!(day_time(MONDAY + 22 * H), "Mon 22:00");
    }

    #[test]
    fn an_empty_roster_has_no_curfew() {
        for text in ["", "  ", " ; ;"] {
            let r = roster(text);
            assert!(r.is_empty());
            assert_eq!(r.text(), "");
            assert!(!r.in_force(MONDAY));
            assert_eq!(panel(&r, false, MONDAY), None);
            assert!(cues_between(&r, MONDAY, MONDAY + 60).is_empty());
        }
    }

    #[test]
    fn an_interval_crosses_midnight() {
        let r = roster("Mon-Fri 22:00-07:00;  sat,SUN 00:00-10:00");
        assert_eq!(r.text(), "mon-fri 22:00-07:00; sat,sun 00:00-10:00");
        // Monday 21:59 free, 22:00 in force, Tuesday 06:59 in force, 07:00 free.
        assert!(!r.in_force(MONDAY + 22 * H - 60));
        assert!(r.in_force(MONDAY + 22 * H));
        assert!(r.in_force(MONDAY + D + 7 * H - 1));
        assert!(!r.in_force(MONDAY + D + 7 * H));
        assert_eq!(
            r.period_at(MONDAY + 23 * H),
            Some(Period {
                start: MONDAY + 22 * H,
                end: MONDAY + D + 7 * H
            })
        );
        // Friday 22:00 runs into Saturday 07:00, which joins Saturday's 00:00-10:00.
        let friday = MONDAY + 4 * D;
        assert_eq!(
            r.period_at(friday + 23 * H),
            Some(Period {
                start: friday + 22 * H,
                end: friday + D + 10 * H
            })
        );
    }

    #[test]
    fn an_interval_crosses_sunday_into_monday() {
        let r = roster("sun 20:00-06:00; mon 05:00-08:00");
        let sunday = MONDAY + 6 * D;
        let period = Period {
            start: sunday + 20 * H,
            end: sunday + D + 8 * H,
        };
        assert_eq!(r.period_at(sunday + 23 * H), Some(period));
        // From Monday's side of the week the same period started the Sunday before.
        let next_monday = MONDAY + 7 * D;
        assert_eq!(r.period_at(next_monday + 3 * H), Some(period));
        assert_eq!(
            r.period_at(MONDAY + 3 * H),
            Some(Period {
                start: period.start - WEEK,
                end: period.end - WEEK
            })
        );
        assert!(!r.in_force(next_monday + 8 * H));
        assert_eq!(
            r.next_period(next_monday + 9 * H).unwrap().start,
            sunday + 20 * H + WEEK
        );
        assert_eq!(
            panel(&r, true, sunday + 23 * H).unwrap().text,
            "CURFEW · Sun 20:00 – Mon 08:00 UTC · 9 h 0 min left"
        );
    }

    #[test]
    fn day_lists_ranges_and_daily() {
        assert_eq!(roster("fri-mon 12:00-13:00").text(), "fri-mon 12:00-13:00");
        let r = roster("fri-mon 12:00-13:00");
        for day in [4, 5, 6, 7] {
            assert!(r.in_force(MONDAY + day * D + 12 * H), "{day}");
        }
        assert!(!r.in_force(MONDAY + D + 12 * H));
        let daily = roster("DAILY 03:00-04:00");
        assert_eq!(daily.text(), "daily 03:00-04:00");
        assert!((0..7).all(|d| daily.in_force(MONDAY + d * D + 3 * H)));
        let whole = roster("wednesday 00:00-24:00");
        assert_eq!(whole.text(), "wed 00:00-24:00");
        assert!(whole.in_force(MONDAY + 2 * D) && whole.in_force(MONDAY + 3 * D - 1));
        assert!(!whole.in_force(MONDAY + 3 * D));
    }

    #[test]
    fn bad_rosters_are_refused_with_a_clear_message() {
        let problem = |text: &str| Roster::parse(text).unwrap_err().to_string();
        assert_eq!(
            problem("mon-fri 22:00-07:00; funday 10:00-11:00"),
            "curfew roster, \"funday 10:00-11:00\": \"funday\" is not a day: write mon, tue, \
             wed, thu, fri, sat, sun or daily"
        );
        assert!(problem("mon 25:00-07:00").contains("\"25:00\" is not a time"));
        assert!(problem("mon 22:60-07:00").contains("is not a time"));
        assert!(problem("mon 22-07").contains("is not a time"));
        assert!(problem("mon 22:00").contains("is not two times"));
        assert!(problem("22:00-07:00").contains("write the days, then the hours"));
        assert!(problem("mon 10:00-10:00").contains("starts and ends at 10:00"));
        assert!(problem("mon 24:00-01:00").contains("cannot start at 24:00"));
        assert!(problem("mon,mon 10:00-11:00").contains("names a day twice"));
        assert!(problem("daily 00:00-24:00").contains("covers the whole week"));
        assert!(problem("mon-, 10:00-11:00").contains("a day is missing"));
    }

    #[test]
    fn the_leader_switches_at_the_right_minute() {
        let r = roster("tue 22:00-07:00");
        let tuesday = MONDAY + D;
        // Off at 21:59:59, on from 22:00:00 to 06:59:59, off at 07:00:00.
        assert_eq!(switch(&r, false, tuesday + 22 * H - 1), None);
        assert_eq!(switch(&r, false, tuesday + 22 * H), Some(true));
        assert_eq!(switch(&r, true, tuesday + 22 * H + 1), None);
        assert_eq!(switch(&r, true, tuesday + D + 7 * H - 1), None);
        assert_eq!(switch(&r, true, tuesday + D + 7 * H), Some(false));
        assert_eq!(switch(&r, false, tuesday + D + 7 * H), None);
        // A leader that finds itself out of step (a load, a restart) switches at once.
        assert_eq!(switch(&r, true, MONDAY), Some(false));
        assert_eq!(switch(&r, false, tuesday + 23 * H), Some(true));
        assert_eq!(switch(&Roster::default(), true, MONDAY), Some(false));
    }

    #[test]
    fn the_panel_shows_the_period_and_the_time_left() {
        let r = roster("tue 22:00-07:00");
        let tuesday = MONDAY + D;
        assert_eq!(
            panel(&r, true, tuesday + D + 3 * H + 48 * 60).unwrap(),
            Panel {
                on: true,
                text: "CURFEW · Tue 22:00 – Wed 07:00 UTC · 3 h 12 min left".into()
            }
        );
        assert_eq!(
            panel(&r, false, tuesday + 16 * H + 20 * 60).unwrap(),
            Panel {
                on: false,
                text: "Next curfew · Tue 22:00 – Wed 07:00 UTC · in 5 h 40 min".into()
            }
        );
        // Under ten minutes, minutes and seconds.
        assert_eq!(
            panel(&r, false, tuesday + 22 * H - 295).unwrap().text,
            "Next curfew · Tue 22:00 – Wed 07:00 UTC · in 4 min 55 s"
        );
        assert_eq!(
            panel(&r, true, tuesday + D + 7 * H - 600).unwrap().text,
            "CURFEW · Tue 22:00 – Wed 07:00 UTC · 10 min left"
        );
        assert_eq!(
            panel(&r, true, tuesday + D + 7 * H - 599).unwrap().text,
            "CURFEW · Tue 22:00 – Wed 07:00 UTC · 9 min 59 s left"
        );
        // Days away: hours.
        assert_eq!(
            panel(&r, false, tuesday + D + 8 * H).unwrap().text,
            "Next curfew · Tue 22:00 – Wed 07:00 UTC · in 158 h 0 min"
        );
        // The clocks differ: the match's state, and what the roster says comes next.
        assert_eq!(
            panel(&r, true, tuesday + D + 7 * H + 5).unwrap().text,
            "CURFEW · Tue 22:00 – Wed 07:00 UTC · ending"
        );
        assert_eq!(
            panel(&r, false, tuesday + 22 * H + 5).unwrap().text,
            "Next curfew · Tue 22:00 – Wed 07:00 UTC · starting"
        );
    }

    #[test]
    fn the_four_cues_come_at_their_moments() {
        let r = roster("tue 22:00-07:00");
        let start = MONDAY + D + 22 * H;
        let end = start + 9 * H;
        // Second by second over the whole week, the four cues once each, in order.
        let mut heard = Vec::new();
        let mut at = MONDAY;
        while at < MONDAY + 7 * D {
            for cue in cues_between(&r, at, at + 1) {
                heard.push((at + 1, cue));
            }
            at += 1;
        }
        assert_eq!(
            heard,
            vec![
                (start - 300, Cue::StartsSoon),
                (start, Cue::Started { until: end }),
                (end - 300, Cue::EndsSoon),
                (end, Cue::Ended),
            ]
        );
        assert_eq!(heard[0].1.notice(), "Curfew starts in 5 minutes");
        assert_eq!(
            heard[1].1.notice(),
            "Curfew has started — no attacks until 07:00 UTC"
        );
        assert_eq!(heard[2].1.notice(), "Curfew ends in 5 minutes");
        assert_eq!(heard[3].1.notice(), "Curfew is over");
        assert!(heard[0].1.of_start() && heard[0].1.warning());
        assert!(heard[1].1.of_start() && !heard[1].1.warning());
        assert!(!heard[2].1.of_start() && heard[2].1.warning());
        assert!(!heard[3].1.of_start() && !heard[3].1.warning());
        // A window of a minute takes in what falls in it; an old one is not played late.
        assert_eq!(cues_between(&r, start - 30, start + 30).len(), 1);
        assert!(cues_between(&r, start - 3 * H, start + H).is_empty());
        assert!(cues_between(&r, start, start).is_empty());
    }
}
