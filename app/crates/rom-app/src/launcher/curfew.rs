// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The curfew editor's rows (task 186), window-independent. Each row is one interval: the days
//! it starts on (Monday first), and From and To in UTC as typed. The stored value stays the
//! roster text of task 184 (`rom_match::curfew`), written from the rows one entry per row, so
//! presets, saved forms and the advanced launcher's text field keep working; an old roster reads
//! back into rows. Any number of rows may share a day.

use rom_match::Roster;
use rom_match::curfew::Period;

/// The days as the editor shows them, Monday first.
pub(super) const DAY_NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// The days as the roster spells them, and their whole names.
const DAYS: [(&str, &str); 7] = [
    ("mon", "monday"),
    ("tue", "tuesday"),
    ("wed", "wednesday"),
    ("thu", "thursday"),
    ("fri", "friday"),
    ("sat", "saturday"),
    ("sun", "sunday"),
];
/// The step of the − and + beside a time, in minutes.
pub(super) const STEP: u32 = 15;
/// Minutes in a day.
pub(super) const DAY: u32 = 24 * 60;
/// A Monday 00:00 UTC (1970-01-05) from which the week strip reads the roster.
const MONDAY: i64 = 4 * 86_400;

/// Which end of an interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// From: the first minute of the curfew.
    From,
    /// To: the first minute after it.
    To,
}

/// The quick picks of a row's days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    /// Monday to Sunday.
    Every,
    /// Monday to Friday.
    Weekdays,
    /// Saturday and Sunday.
    Weekend,
}

impl Pick {
    /// The three quick picks, in the order the row shows them.
    pub const ALL: [Pick; 3] = [Pick::Every, Pick::Weekdays, Pick::Weekend];

    /// Its label.
    pub fn label(self) -> &'static str {
        match self {
            Pick::Every => "Every day",
            Pick::Weekdays => "Weekdays",
            Pick::Weekend => "Weekend",
        }
    }

    /// The days it chooses.
    pub fn days(self) -> [bool; 7] {
        match self {
            Pick::Every => [true; 7],
            Pick::Weekdays => [true, true, true, true, true, false, false],
            Pick::Weekend => [false, false, false, false, false, true, true],
        }
    }
}

/// One interval of the roster: it starts on each chosen day at From and ends at To, the next
/// day when To is not later than From.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    /// The days it starts on, Monday first.
    pub days: [bool; 7],
    /// From, `HH:MM` as typed.
    pub from: String,
    /// To, `HH:MM` as typed.
    pub to: String,
}

impl Default for Row {
    /// What "Add interval" adds: every night from 22:00 to 07:00.
    fn default() -> Self {
        Self {
            days: [true; 7],
            from: "22:00".into(),
            to: "07:00".into(),
        }
    }
}

impl Row {
    /// A row of `days` from `from` to `to`.
    #[cfg(test)]
    pub fn of(days: [bool; 7], from: &str, to: &str) -> Self {
        Self {
            days,
            from: from.into(),
            to: to.into(),
        }
    }

    /// The text of one end.
    pub fn time(&self, end: End) -> &str {
        match end {
            End::From => &self.from,
            End::To => &self.to,
        }
    }

    /// Changes one end to `text` as typed.
    pub fn set_time(&mut self, end: End, text: &str) {
        match end {
            End::From => self.from = text.to_owned(),
            End::To => self.to = text.to_owned(),
        }
    }

    /// Moves one end to the next step of 15 minutes up (`up`) or down, from 00:00 to 24:00
    /// (From stops at 23:45). A time that cannot be read starts from 00:00.
    pub fn step(&mut self, end: End, up: bool) {
        let now = minutes(self.time(end)).unwrap_or(0);
        let high = if end == End::From { DAY - STEP } else { DAY };
        let next = if up {
            (now / STEP + 1) * STEP
        } else {
            now.saturating_sub(1) / STEP * STEP
        };
        self.set_time(end, &clock(next.min(high)));
    }

    /// Whether the days are exactly those of `pick`.
    pub fn is(&self, pick: Pick) -> bool {
        self.days == pick.days()
    }

    /// Why this row cannot be a curfew interval, if it cannot.
    pub fn problem(&self) -> Option<String> {
        if !self.days.iter().any(|on| *on) {
            return Some("choose at least one day".into());
        }
        let Some(from) = minutes(&self.from) else {
            return Some(format!(
                "From \"{}\" is not a time: write HH:MM, from 00:00",
                self.from.trim()
            ));
        };
        let Some(to) = minutes(&self.to) else {
            return Some(format!(
                "To \"{}\" is not a time: write HH:MM, up to 24:00",
                self.to.trim()
            ));
        };
        if from == DAY {
            return Some("From cannot be 24:00: choose 00:00".into());
        }
        if from == to {
            return Some("From and To are the same: give it some length".into());
        }
        None
    }

    /// The note of a valid row that runs past midnight: "until Tue 07:00" for one day,
    /// "Mon until Tue 07:00 … Fri until Sat 07:00" for several.
    pub fn crossing(&self) -> Option<String> {
        if self.problem().is_some() {
            return None;
        }
        let (from, to) = (minutes(&self.from)?, minutes(&self.to)?);
        if to > from {
            return None;
        }
        let order = day_order(&self.days);
        let until = |day: usize| {
            format!(
                "{} until {} {}",
                DAY_NAMES[day],
                DAY_NAMES[(day + 1) % 7],
                clock(to)
            )
        };
        Some(match order.as_slice() {
            [day] => format!(
                "Past midnight: until {} {}",
                DAY_NAMES[(day + 1) % 7],
                clock(to)
            ),
            [first, second] => format!("Past midnight: {}, {}", until(*first), until(*second)),
            [first, .., last] => format!("Past midnight: {} … {}", until(*first), until(*last)),
            [] => return None,
        })
    }

    /// The row as one roster entry, `mon-fri 22:00-07:00`; the times keep only digits and `:`.
    pub fn entry(&self) -> String {
        let clean = |text: &str| -> String {
            text.chars()
                .filter(|c| c.is_ascii_digit() || *c == ':')
                .collect()
        };
        let times = format!("{}-{}", clean(&self.from), clean(&self.to));
        match spell(&self.days) {
            days if days.is_empty() => times,
            days => format!("{days} {times}"),
        }
    }
}

/// The rows of a roster text, and the entries that cannot be read as rows (not days, or not
/// two times), as written. Blank entries are skipped.
pub(super) fn rows_of(text: &str) -> (Vec<Row>, Vec<String>) {
    let mut rows = Vec::new();
    let mut unread = Vec::new();
    for raw in text.split(';') {
        let entry = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if entry.is_empty() {
            continue;
        }
        let (days, times) = match entry.rsplit_once(' ') {
            Some(split) => split,
            None if entry.chars().any(|c| c.is_ascii_digit()) => ("", entry.as_str()),
            None => (entry.as_str(), ""),
        };
        let (from, to) = times.split_once('-').unwrap_or((times, ""));
        match read_days(days) {
            Some(days) => rows.push(Row {
                days,
                from: from.trim().to_owned(),
                to: to.trim().to_owned(),
            }),
            None => unread.push(entry.clone()),
        }
    }
    (rows, unread)
}

/// The roster text of `rows`, one entry each, with `unread` entries kept after them.
pub(super) fn text_of(rows: &[Row], unread: &[String]) -> String {
    rows.iter()
        .map(Row::entry)
        .chain(unread.iter().cloned())
        .collect::<Vec<_>>()
        .join("; ")
}

/// The roster of `text`, or what is wrong: the first entry that cannot be read, the first row
/// that cannot be valid ("in row 2, choose at least one day"), or the roster as a whole (one that
/// covers the whole week).
pub(super) fn check(text: &str) -> Result<Roster, String> {
    let (rows, unread) = rows_of(text);
    if let Some(entry) = unread.first() {
        return Err(Roster::parse(entry).err().map_or_else(
            || format!("\"{entry}\" cannot be read"),
            |e| format!("\"{}\": {}", e.entry, e.problem),
        ));
    }
    if let Some((index, problem)) = rows
        .iter()
        .enumerate()
        .find_map(|(i, row)| row.problem().map(|p| (i, p)))
    {
        return Err(format!("in row {}, {problem}", index + 1));
    }
    Roster::parse(text).map_err(|e| e.problem)
}

/// The roster of the rows that are valid, leaving out those that are not (the week strip while
/// a row is being put right); `None` when even those cover the whole week.
pub(super) fn valid_roster(rows: &[Row]) -> Option<Roster> {
    let valid: Vec<Row> = rows
        .iter()
        .filter(|row| row.problem().is_none())
        .cloned()
        .collect();
    Roster::parse(&text_of(&valid, &[])).ok()
}

/// The curfew of each day of the week (Monday first) as minutes `[start, end)` of that day,
/// read from the parsed roster, so joined and crossing intervals show as they are played.
pub(super) fn week(roster: &Roster) -> [Vec<(u32, u32)>; 7] {
    let mut days: [Vec<(u32, u32)>; 7] = Default::default();
    let end = MONDAY + 7 * i64::from(DAY) * 60;
    let mut at = MONDAY;
    while at < end {
        let Some(Period { start, end: stop }) =
            roster.period_at(at).or_else(|| roster.next_period(at))
        else {
            break;
        };
        let mut from = start.max(MONDAY);
        let until = stop.min(end);
        while from < until {
            let day = (from - MONDAY) / 86_400;
            let midnight = MONDAY + (day + 1) * 86_400;
            let to = until.min(midnight);
            let base = midnight - 86_400;
            days[day as usize].push((((from - base) / 60) as u32, ((to - base) / 60) as u32));
            from = to;
        }
        at = stop;
    }
    days
}

/// Minutes of curfew in a week.
pub(super) fn weekly_minutes(week: &[Vec<(u32, u32)>; 7]) -> u32 {
    week.iter().flatten().map(|(a, b)| b - a).sum()
}

/// Minutes from midnight of `HH:MM`, `00:00` to `24:00`.
pub(super) fn minutes(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (hours, mins): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (mins < 60 && (hours < 24 || (hours == 24 && mins == 0))).then_some(hours * 60 + mins)
}

/// `HH:MM` of minutes from midnight.
pub(super) fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The days of a days text, or `None` when it names something that is not a day. Without a
/// letter it names no day. Lists (`sat,sun`), ranges (`mon-fri`, wrapping `fri-mon`), whole
/// names and `daily`, in any case.
fn read_days(text: &str) -> Option<[bool; 7]> {
    let text = text.replace(' ', "").to_ascii_lowercase();
    let mut days = [false; 7];
    if !text.chars().any(|c| c.is_ascii_alphabetic()) {
        return Some(days);
    }
    if text == "daily" {
        return Some([true; 7]);
    }
    for part in text.split(',').filter(|p| !p.is_empty()) {
        let (first, last) = match part.split_once('-') {
            Some((a, b)) => (day_of(a)?, day_of(b)?),
            None => (day_of(part)?, day_of(part)?),
        };
        let mut day = first;
        loop {
            days[day] = true;
            if day == last {
                break;
            }
            day = (day + 1) % 7;
        }
    }
    Some(days)
}

fn day_of(text: &str) -> Option<usize> {
    DAYS.iter()
        .position(|(short, long)| text == *short || text == *long)
}

/// The runs of chosen days round the week, `(first day, length)`, in the order of their first
/// day; a run through Sunday into Monday starts on its first day.
fn runs(days: &[bool; 7]) -> Vec<(usize, usize)> {
    if days.iter().all(|on| *on) {
        return vec![(0, 7)];
    }
    (0..7)
        .filter(|d| days[*d] && !days[(d + 6) % 7])
        .map(|first| {
            let length = (0..7).take_while(|k| days[(first + k) % 7]).count();
            (first, length)
        })
        .collect()
}

/// The chosen days in the order the roster spells them.
fn day_order(days: &[bool; 7]) -> Vec<usize> {
    runs(days)
        .into_iter()
        .flat_map(|(first, length)| (0..length).map(move |k| (first + k) % 7))
        .collect()
}

/// The days as the roster spells them: `daily`, runs of three or more as ranges (`mon-fri`),
/// others listed (`sat,sun`); empty for none.
fn spell(days: &[bool; 7]) -> String {
    if days.iter().all(|on| *on) {
        return "daily".into();
    }
    runs(days)
        .into_iter()
        .map(|(first, length)| {
            let last = (first + length - 1) % 7;
            match length {
                1 => DAYS[first].0.to_owned(),
                2 => format!("{},{}", DAYS[first].0, DAYS[last].0),
                _ => format!("{}-{}", DAYS[first].0, DAYS[last].0),
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON: [bool; 7] = [true, false, false, false, false, false, false];
    const SUN: [bool; 7] = [false, false, false, false, false, false, true];

    fn days(list: &[usize]) -> [bool; 7] {
        let mut days = [false; 7];
        for d in list {
            days[*d] = true;
        }
        days
    }

    #[test]
    fn rows_round_trip_through_the_roster() {
        // Two intervals on Monday, one crossing midnight on weekdays, Sunday into Monday.
        let rows = vec![
            Row::of(MON, "08:00", "10:00"),
            Row::of(MON, "20:00", "23:00"),
            Row::of(Pick::Weekdays.days(), "22:30", "06:15"),
            Row::of(SUN, "21:00", "05:00"),
            Row::of(days(&[4, 5, 6, 0]), "12:00", "13:00"),
            Row::of(Pick::Every.days(), "03:00", "04:00"),
            Row::of(Pick::Weekend.days(), "00:00", "24:00"),
        ];
        let text = text_of(&rows, &[]);
        assert_eq!(
            text,
            "mon 08:00-10:00; mon 20:00-23:00; mon-fri 22:30-06:15; sun 21:00-05:00; \
             fri-mon 12:00-13:00; daily 03:00-04:00; sat,sun 00:00-24:00"
        );
        assert_eq!(rows_of(&text), (rows.clone(), Vec::new()));
        // The roster reads it and keeps it as written.
        let roster = check(&text).unwrap();
        assert_eq!(roster.text(), text);
        // Invalid rows are kept as they are, to be put right.
        let invalid = vec![
            Row::of([false; 7], "22:00", "07:00"),
            Row::of(MON, "10:00", "10:00"),
            Row::of([false; 7], "", ""),
            Row::of(SUN, "9:5", ""),
        ];
        assert_eq!(rows_of(&text_of(&invalid, &[])), (invalid, Vec::new()));
    }

    #[test]
    fn an_old_roster_loads_into_rows() {
        let (rows, unread) = rows_of("Mon-Fri 22:00-07:00;  sat, SUNDAY 00:00-10:00 ; ;");
        assert!(unread.is_empty());
        assert_eq!(
            rows,
            vec![
                Row::of(Pick::Weekdays.days(), "22:00", "07:00"),
                Row::of(Pick::Weekend.days(), "00:00", "10:00"),
            ]
        );
        assert_eq!(
            text_of(&rows, &[]),
            "mon-fri 22:00-07:00; sat,sun 00:00-10:00"
        );
        assert!(rows[0].is(Pick::Weekdays) && rows[1].is(Pick::Weekend));
        // An entry that names no day is kept apart, and the roster says what is wrong with it.
        let text = "mon 08:00-09:00; funday 10:00-11:00";
        let (rows, unread) = rows_of(text);
        assert_eq!(rows, vec![Row::of(MON, "08:00", "09:00")]);
        assert_eq!(unread, vec!["funday 10:00-11:00".to_owned()]);
        assert_eq!(text_of(&rows, &unread), text);
        assert!(check(text).unwrap_err().contains("\"funday\" is not a day"));
        assert_eq!(rows_of(""), (Vec::new(), Vec::new()));
    }

    #[test]
    fn several_intervals_on_one_day_are_played() {
        // Task 186, step 3: the roster accepts several intervals on the same day.
        let roster = check("mon 08:00-10:00; mon 20:00-23:00; sat,sun 22:00-07:00").unwrap();
        let week = week(&roster);
        // Monday: Sunday night's end, then its own two intervals.
        assert_eq!(
            week[0],
            vec![(0, 7 * 60), (8 * 60, 10 * 60), (20 * 60, 23 * 60)]
        );
        assert!(week[1..5].iter().all(Vec::is_empty));
        assert_eq!(week[5], vec![(22 * 60, DAY)]);
        // Saturday night runs into Sunday and joins Sunday's own interval.
        assert_eq!(week[6], vec![(0, 7 * 60), (22 * 60, DAY)]);
        // Sunday night runs into the Monday at the start of the week strip.
        let wrap = check("sun 20:00-06:00; mon 05:00-08:00").unwrap();
        let week = super::week(&wrap);
        assert_eq!(week[0], vec![(0, 8 * 60)]);
        assert_eq!(week[6], vec![(20 * 60, DAY)]);
        assert_eq!(weekly_minutes(&week), 12 * 60);
        assert!(super::week(&Roster::default()).iter().all(Vec::is_empty));
    }

    #[test]
    fn an_invalid_row_is_refused_with_its_reason() {
        let problem = |row: Row| row.problem().unwrap();
        assert_eq!(
            problem(Row::of([false; 7], "22:00", "07:00")),
            "choose at least one day"
        );
        assert_eq!(
            problem(Row::of(MON, "10:00", "10:00")),
            "From and To are the same: give it some length"
        );
        assert!(
            problem(Row::of(MON, "25:00", "07:00")).starts_with("From \"25:00\" is not a time")
        );
        assert!(problem(Row::of(MON, "22:00", "7")).starts_with("To \"7\" is not a time"));
        assert_eq!(
            problem(Row::of(MON, "24:00", "07:00")),
            "From cannot be 24:00: choose 00:00"
        );
        assert_eq!(Row::of(MON, "00:00", "24:00").problem(), None);
        // The form names the row.
        assert_eq!(
            check("mon 08:00-10:00; 22:00-07:00").unwrap_err(),
            "in row 2, choose at least one day"
        );
        assert_eq!(
            check("mon 08:00-10:00; tue 10:00-10:00").unwrap_err(),
            "in row 2, From and To are the same: give it some length"
        );
        // A roster that covers the whole week is refused, as rom_match does.
        assert!(
            check("daily 12:00-12:30; daily 12:15-12:00")
                .unwrap_err()
                .contains("covers the whole week")
        );
        assert!(check("").unwrap().is_empty());
        // The week strip meanwhile shows the rows that are right.
        let (rows, _) = rows_of("fri 22:00-07:00; 20:00-23:00");
        assert_eq!(valid_roster(&rows).unwrap().text(), "fri 22:00-07:00");
    }

    #[test]
    fn a_row_past_midnight_says_until_when() {
        assert_eq!(
            Row::of(MON, "22:00", "07:00").crossing().unwrap(),
            "Past midnight: until Tue 07:00"
        );
        assert_eq!(
            Row::of(SUN, "23:00", "00:00").crossing().unwrap(),
            "Past midnight: until Mon 00:00"
        );
        assert_eq!(
            Row::of(Pick::Weekdays.days(), "22:00", "07:00")
                .crossing()
                .unwrap(),
            "Past midnight: Mon until Tue 07:00 … Fri until Sat 07:00"
        );
        assert_eq!(
            Row::of(Pick::Weekend.days(), "22:00", "07:00")
                .crossing()
                .unwrap(),
            "Past midnight: Sat until Sun 07:00, Sun until Mon 07:00"
        );
        assert_eq!(Row::of(MON, "08:00", "10:00").crossing(), None);
        assert_eq!(Row::of(MON, "08:00", "24:00").crossing(), None);
        assert_eq!(Row::of([false; 7], "22:00", "07:00").crossing(), None);
    }

    #[test]
    fn times_step_by_a_quarter_hour() {
        let mut row = Row::of(MON, "22:10", "23:45");
        row.step(End::From, true);
        assert_eq!(row.from, "22:15");
        row.step(End::From, false);
        assert_eq!(row.from, "22:00");
        row.step(End::From, false);
        assert_eq!(row.from, "21:45");
        row.step(End::To, true);
        assert_eq!(row.to, "24:00");
        row.step(End::To, true);
        assert_eq!(row.to, "24:00");
        row.set_time(End::From, "23:45");
        row.step(End::From, true);
        assert_eq!(row.from, "23:45");
        row.set_time(End::From, "00:00");
        row.step(End::From, false);
        assert_eq!(row.from, "00:00");
        row.set_time(End::To, "junk");
        row.step(End::To, true);
        assert_eq!(row.to, "00:15");
    }
}
