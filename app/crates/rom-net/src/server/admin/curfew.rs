// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The curfew editor's rows (task 187, the same model as the launcher's, task 186): each row is
//! a set of days and a From–To interval in UTC; the rows write the roster text that
//! `rom_match::curfew` reads, and a roster loads back into rows. Each row is checked on its
//! own, then the whole roster.

use rom_match::Roster;
use serde::{Deserialize, Serialize};

const DAYS: [(&str, &str); 7] = [
    ("mon", "monday"),
    ("tue", "tuesday"),
    ("wed", "wednesday"),
    ("thu", "thursday"),
    ("fri", "friday"),
    ("sat", "saturday"),
    ("sun", "sunday"),
];

/// Monday 1970-01-05 00:00 UTC: the week the strip is drawn on.
const A_MONDAY: i64 = 4 * 86_400;
/// Quarter hours in a week: the strip's cells.
pub(crate) const STRIP_CELLS: usize = 7 * 24 * 4;
/// Rows a roster may have.
const MAX_ROWS: usize = 28;

/// One row of the editor.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Row {
    /// Monday first.
    pub days: [bool; 7],
    /// `HH:MM`, UTC.
    pub from: String,
    /// `HH:MM`, UTC; not later than `from` runs past midnight. `24:00` is the day's end.
    pub to: String,
}

/// The rows checked: the roster they write, each row's problem, the whole roster's problem,
/// and the week's quarter hours under curfew, Monday 00:00 first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Checked {
    /// The roster as the game spells it; empty when a row or the whole is wrong.
    pub roster: String,
    /// The rows as given (or as loaded from a roster).
    pub rows: Vec<Row>,
    /// Per row, what is wrong with it.
    pub errors: Vec<Option<String>>,
    /// What is wrong with the roster as a whole.
    pub error: Option<String>,
    /// `1` for a quarter hour under curfew, `0` otherwise, [`STRIP_CELLS`] long.
    pub strip: String,
}

/// Minutes from midnight of `HH:MM`, 00:00 to 24:00.
fn minutes(text: &str) -> Option<u32> {
    let (h, m) = text.trim().split_once(':')?;
    if h.is_empty() || h.len() > 2 || m.len() != 2 {
        return None;
    }
    if !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (m < 60 && (h < 24 || (h == 24 && m == 0))).then_some(h * 60 + m)
}

fn clock(minutes: u32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The days of a row as the roster writes them: `daily`, or runs such as `mon-fri,sun`.
fn days_text(days: &[bool; 7]) -> String {
    if days.iter().all(|d| *d) {
        return "daily".into();
    }
    let mut parts = Vec::new();
    let mut day = 0;
    while day < 7 {
        if !days[day] {
            day += 1;
            continue;
        }
        let first = day;
        while day + 1 < 7 && days[day + 1] {
            day += 1;
        }
        match day - first {
            0 => parts.push(DAYS[first].0.to_owned()),
            1 => parts.push(format!("{},{}", DAYS[first].0, DAYS[day].0)),
            _ => parts.push(format!("{}-{}", DAYS[first].0, DAYS[day].0)),
        }
        day += 1;
    }
    parts.join(",")
}

/// A row's roster entry, or what is wrong with it.
pub(crate) fn row_text(row: &Row) -> Result<String, String> {
    if !row.days.iter().any(|d| *d) {
        return Err("pick at least one day".into());
    }
    let from = minutes(&row.from)
        .ok_or_else(|| format!("From \"{}\" is not a time such as 22:00", row.from.trim()))?;
    let to = minutes(&row.to)
        .ok_or_else(|| format!("To \"{}\" is not a time such as 07:00", row.to.trim()))?;
    if from == 24 * 60 {
        return Err("From cannot be 24:00; write 00:00".into());
    }
    if from == to {
        return Err(format!(
            "From and To are both {}: give it some length (00:00 to 24:00 is a whole day)",
            clock(from)
        ));
    }
    let entry = format!("{} {}-{}", days_text(&row.days), clock(from), clock(to));
    Roster::parse(&entry).map_err(|e| e.problem)?;
    Ok(entry)
}

/// Checks rows and writes the roster.
pub(crate) fn check(rows: Vec<Row>) -> Checked {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for row in &rows {
        match row_text(row) {
            Ok(entry) => {
                entries.push(entry);
                errors.push(None);
            }
            Err(problem) => errors.push(Some(problem)),
        }
    }
    let mut error = None;
    if rows.len() > MAX_ROWS {
        error = Some(format!("at most {MAX_ROWS} intervals"));
    }
    let roster = if errors.iter().all(Option::is_none) && error.is_none() {
        match Roster::parse(&entries.join("; ")) {
            Ok(roster) => Some(roster),
            Err(e) => {
                error = Some(e.problem);
                None
            }
        }
    } else {
        // The strip still shows the rows that are right.
        Roster::parse(&entries.join("; ")).ok()
    };
    let strip = (0..STRIP_CELLS)
        .map(|cell| {
            let on = roster
                .as_ref()
                .is_some_and(|r| r.in_force(A_MONDAY + cell as i64 * 900));
            if on { '1' } else { '0' }
        })
        .collect();
    let valid = errors.iter().all(Option::is_none) && error.is_none();
    Checked {
        roster: if valid {
            roster.map(|r| r.text().to_owned()).unwrap_or_default()
        } else {
            String::new()
        },
        rows,
        errors,
        error,
        strip,
    }
}

/// The rows of a roster as written (each entry one row), or what the game says is wrong.
pub(crate) fn rows_of(text: &str) -> Result<Vec<Row>, String> {
    Roster::parse(text).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for raw in text.split(';') {
        let entry = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if entry.is_empty() {
            continue;
        }
        let bad = || format!("curfew roster, \"{entry}\": cannot be shown as a row");
        let (days, times) = entry.rsplit_once(' ').ok_or_else(bad)?;
        let (from, to) = times.split_once('-').ok_or_else(bad)?;
        let (from, to) = (minutes(from).ok_or_else(bad)?, minutes(to).ok_or_else(bad)?);
        rows.push(Row {
            days: days_of(&days.replace(' ', "")).ok_or_else(bad)?,
            from: clock(from),
            to: clock(to),
        });
    }
    Ok(rows)
}

fn day_of(text: &str) -> Option<usize> {
    DAYS.iter()
        .position(|(short, long)| text == *short || text == *long)
}

/// The days an entry names, Monday first (`daily`, lists, ranges that may wrap).
fn days_of(text: &str) -> Option<[bool; 7]> {
    let lower = text.to_ascii_lowercase();
    if lower == "daily" {
        return Some([true; 7]);
    }
    let mut days = [false; 7];
    for part in lower.split(',') {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row(days: &str, from: &str, to: &str) -> Row {
        let mut set = [false; 7];
        for (i, c) in days.chars().enumerate() {
            set[i] = c == 'x';
        }
        Row {
            days: set,
            from: from.into(),
            to: to.into(),
        }
    }

    #[test]
    fn rows_write_the_roster_and_load_back() {
        let rows = vec![
            row("x......", "08:00", "10:00"),
            row("x......", "20:00", "23:00"),
            row("xxxxx..", "22:00", "07:00"),
            row(".....xx", "00:00", "10:00"),
            row("......x", "23:00", "01:00"),
            row("xxxxxxx", "03:00", "03:15"),
        ];
        let checked = check(rows.clone());
        assert_eq!(checked.errors, vec![None; 6]);
        assert_eq!(checked.error, None);
        assert_eq!(
            checked.roster,
            "mon 08:00-10:00; mon 20:00-23:00; mon-fri 22:00-07:00; sat,sun 00:00-10:00; \
             sun 23:00-01:00; daily 03:00-03:15"
        );
        assert_eq!(rows_of(&checked.roster).unwrap(), rows);
        // Two intervals on Monday, and Sunday night into Monday morning, on the strip.
        let on = |day: usize, hour: usize, quarter: usize| {
            checked.strip.as_bytes()[(day * 24 + hour) * 4 + quarter] == b'1'
        };
        assert!(on(0, 8, 0) && on(0, 9, 3) && !on(0, 10, 0));
        assert!(on(0, 20, 0) && on(0, 22, 0) && on(1, 6, 3) && !on(1, 7, 0));
        assert!(on(6, 23, 0) && on(0, 0, 0) && on(0, 0, 3));
        assert_eq!(checked.strip.len(), STRIP_CELLS);
    }

    #[test]
    fn an_old_roster_loads_into_rows() {
        assert_eq!(
            rows_of("Fri-Mon 12:00-13:00;  wednesday 00:00-24:00").unwrap(),
            vec![
                row("x...xxx", "12:00", "13:00"),
                row("..x....", "00:00", "24:00")
            ]
        );
        assert!(
            rows_of("funday 10:00-11:00")
                .unwrap_err()
                .contains("is not a day")
        );
        assert_eq!(rows_of("").unwrap(), Vec::new());
    }

    #[test]
    fn each_row_says_what_is_wrong_with_it() {
        let checked = check(vec![
            row("x......", "22:00", "07:00"),
            row(".......", "22:00", "07:00"),
            row("..x....", "10:00", "10:00"),
            row("...x...", "24:00", "01:00"),
            row("....x..", "9:5", "10:00"),
        ]);
        assert_eq!(checked.errors[0], None);
        assert!(
            checked.errors[1]
                .as_deref()
                .unwrap()
                .contains("at least one day")
        );
        assert!(checked.errors[2].as_deref().unwrap().contains("both 10:00"));
        assert!(
            checked.errors[3]
                .as_deref()
                .unwrap()
                .contains("cannot be 24:00")
        );
        assert!(checked.errors[4].as_deref().unwrap().contains("not a time"));
        assert_eq!(checked.roster, "");
        // The strip still shows the good row.
        assert_eq!(checked.strip.as_bytes()[22 * 4], b'1');
        let whole = check(vec![
            row("xxxx...", "00:00", "24:00"),
            row("....xxx", "00:00", "24:00"),
        ]);
        assert_eq!(whole.errors, vec![None, None]);
        assert!(whole.error.unwrap().contains("whole week"));
        assert_eq!(whole.roster, "");
        let none = check(Vec::new());
        assert_eq!((none.roster.as_str(), none.error), ("", None));
    }

    /// The compaction table shared with the launcher (task 194).
    const CASES: &str = include_str!("../../../../rom-app/src/launcher/curfew_cases.txt");

    /// The cases of the table, `(name, painted, expected)`.
    fn cases() -> Vec<[&'static str; 3]> {
        CASES
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .map(|line| {
                let parts: Vec<&str> = line.split('|').map(str::trim).collect();
                assert_eq!(parts.len(), 3, "{line}");
                [parts[0], parts[1], parts[2]]
            })
            .collect()
    }

    /// The table's rows (`x...... 22:00-07:00; …`) as the editor's rows.
    fn table_rows(text: &str) -> Vec<Row> {
        if text == "none" {
            return Vec::new();
        }
        text.split(';')
            .map(|entry| {
                let (days, times) = entry.trim().split_once(' ').unwrap();
                let (from, to) = times.split_once('-').unwrap();
                row(days, from, to)
            })
            .collect()
    }

    #[test]
    fn the_shared_compaction_table_draws_the_strips_it_paints() {
        // The rows each case expects make, on the server's strip, the grid the case paints.
        for [name, paint, expected] in cases() {
            if expected.starts_with("refused: ") {
                // The game refuses it too (here the one row is already a whole week).
                let whole = check(table_rows(paint));
                let reason = whole
                    .error
                    .or_else(|| whole.errors.into_iter().flatten().next());
                assert_eq!(
                    reason.as_deref(),
                    expected.strip_prefix("refused: "),
                    "{name}"
                );
                continue;
            }
            let painted: Vec<u8> = {
                let mut strip = vec![b'0'; STRIP_CELLS];
                for r in table_rows(paint) {
                    let (from, to) = (minutes(&r.from).unwrap(), minutes(&r.to).unwrap());
                    for day in (0..7).filter(|d| r.days[*d]) {
                        for q in from / 15..to / 15 {
                            strip[day * 96 + q as usize] = b'1';
                        }
                    }
                }
                strip
            };
            let checked = check(table_rows(expected));
            assert_eq!(checked.error, None, "{name}");
            assert_eq!(checked.strip.as_bytes(), painted.as_slice(), "{name}");
        }
    }

    /// The admin page's `curfew.js` against the same table, with `node` when it is installed
    /// (skipped, and said so, when it is not).
    #[test]
    fn the_page_script_compacts_the_shared_table() {
        const HARNESS: &str = r##"
const fs = require("fs");
const C = require(process.argv[1]);
const lines = fs.readFileSync(process.argv[2], "utf8").split("\n").filter((l) => l.trim() && !l.startsWith("#"));
const mask = (t) => [...t].map((c) => c === "x");
const minutes = (t) => { const [h, m] = t.split(":").map(Number); return h * 60 + m; };
const spell = (rows) => rows.length ? rows.map((r) => `${r.days.map((d) => (d ? "x" : ".")).join("")} ${r.from}-${r.to}`).join("; ") : "none";
let failed = 0;
for (const line of lines) {
  const [name, paint, expected] = line.split("|").map((p) => p.trim());
  let grid = C.gridOf("");
  if (paint !== "none") for (const entry of paint.split(";")) {
    const [days, times] = entry.trim().split(" ");
    const [from, to] = times.split("-").map(minutes);
    mask(days).forEach((on, d) => { if (on) for (let q = from / 15; q < to / 15; q++) grid[d * C.QUARTERS + q] = 1; });
  }
  const out = C.compact(grid);
  const got = out.error ? `refused: ${out.error}` : spell(out.rows);
  if (got !== expected) { failed++; console.log(`case "${name}": got "${got}", expected "${expected}"`); }
}
console.log(`${lines.length} cases, ${failed} failed`);
process.exit(failed ? 1 : 0);
"##;
        let page = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/server/admin/page/curfew.js"
        );
        let table = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../rom-app/src/launcher/curfew_cases.txt"
        );
        let output = match std::process::Command::new("node")
            .args(["-e", HARNESS, page, table])
            .output()
        {
            Ok(output) => output,
            Err(e) => {
                eprintln!("node is not installed ({e}): curfew.js not run against the table");
                return;
            }
        };
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{said}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            said.contains(&format!("{} cases, 0 failed", cases().len())),
            "{said}"
        );
    }
}
