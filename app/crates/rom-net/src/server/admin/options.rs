// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! A new match's options as the admin page edits them: every `rom serve` match option, what
//! each may be (read from the rules, not listed here where the rules hold it), the check of a
//! set of options, the plan they make, the presets file and the match's info beside its state.

use std::path::Path;
use std::time::Duration;

use rom_match::{Roster, Spec};
use rom_rules::Rules;
use rom_sim::EconomyPace;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::super::{Admission, DisconnectPolicy, MatchPlan, NewMatch, ServerConfig};
use crate::MapSpec;

/// Seats in a match, people and computers together (task 262: the one limit of `rom-match`).
pub(crate) const MAX_SEATS: u32 = rom_match::MAX_SEATS;
/// Presets kept.
const MAX_PRESETS: usize = 40;
/// The file beside a match's state that names it and keeps its options.
pub(crate) const MATCH_INFO: &str = "match-info.json";
/// Placements (`--start-placement`).
const PLACEMENTS: [&str; 2] = ["separate", "together"];
/// What a dropped person's seat does (`--on-disconnect`).
const DISCONNECT: [&str; 3] = ["pause-then-computer", "idle", "computer"];
/// `--city-area`.
const CITY_AREA: [&str; 2] = ["on", "off"];
/// Whether players may switch teams during the match (task 196).
const TEAM_SWITCHING: [&str; 2] = ["allowed", "forbidden"];
/// How people without a key are admitted (task 263); blank takes the match's default (open
/// for an open world, keys otherwise).
const ADMISSION: [&str; 4] = ["", "key", "open", "password"];

/// The admin form's word for the team switching option.
fn switching_key(fixed_teams: bool) -> &'static str {
    TEAM_SWITCHING[usize::from(fixed_teams)]
}
/// Game minutes before the admin may free an away person's seat (task 238): least, most and
/// the default.
const SEAT_FREE_MINUTES: (u64, u64, u64) = (1, 10_080, 30);
/// Ticks in a game minute.
const TICKS_PER_MINUTE: u64 = 60 * 20;
/// A universe home planet's face size (rom-match `content.rs`).
const HOME_SIZE: (u32, u32) = (64, 512);

/// A computer player's profile and difficulty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Computer {
    pub profile: String,
    pub difficulty: String,
}

impl Computer {
    fn of(spec: &Spec) -> Self {
        Self {
            profile: spec.profile.clone(),
            difficulty: spec.difficulty.clone(),
        }
    }

    fn spec(&self) -> Spec {
        Spec {
            profile: self.profile.clone(),
            difficulty: self.difficulty.clone(),
        }
    }

    fn easiest() -> Self {
        Self {
            profile: "balanced".into(),
            difficulty: "easiest".into(),
        }
    }
}

/// Every option of a new match (the old controller's names, so its presets load). A key left
/// out takes its default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct MatchOptions {
    pub style: String,
    pub seed: u64,
    pub humans: u32,
    pub computers: Vec<Computer>,
    pub age: i64,
    pub speed: u32,
    pub start_placement: String,
    pub on_disconnect: String,
    pub wait_seconds: u64,
    pub autosave_minutes: u64,
    pub countdown_seconds: u64,
    pub curfew: String,
    pub home_size: Option<u32>,
    pub city_area: String,
    pub gather_rate: u32,
    pub research_speed: u32,
    pub factions: Vec<String>,
    /// The team of each seat (task 195): 0 for none, otherwise 1 to [`rom_match::MAX_TEAMS`].
    pub teams: Vec<u32>,
    /// Whether players may switch teams during the match (task 196): `allowed` or `forbidden`.
    pub team_switching: String,
    pub takeover: Computer,
    /// A drop-in match (task 238): no lobby; people take free seats at any moment.
    pub drop_in: bool,
    /// Game minutes a seat's person must have been away before the admin may free the seat.
    pub seat_free_after: u64,
    /// An open world (task 260), which is drop-in too: free seats hold nothing until a person
    /// takes one, nothing plays an away person's side, and the match never ends.
    pub open_world: bool,
    /// How people without a key are admitted (task 263): `key`, `open`, `password`, or blank
    /// for the match's default.
    pub admission: String,
}

impl Default for MatchOptions {
    fn default() -> Self {
        Self {
            style: "map.many_worlds".into(),
            seed: 7,
            humans: 2,
            computers: vec![Computer::easiest()],
            age: 0,
            speed: 100,
            start_placement: "separate".into(),
            on_disconnect: "pause-then-computer".into(),
            wait_seconds: 120,
            autosave_minutes: 5,
            countdown_seconds: 5,
            curfew: String::new(),
            home_size: None,
            city_area: "on".into(),
            gather_rate: 100,
            research_speed: 100,
            factions: Vec::new(),
            teams: Vec::new(),
            team_switching: "allowed".into(),
            takeover: Computer {
                profile: "balanced".into(),
                difficulty: "moderate".into(),
            },
            drop_in: false,
            seat_free_after: SEAT_FREE_MINUTES.2,
            open_world: false,
            admission: String::new(),
        }
    }
}

impl MatchOptions {
    /// The options a server was started with (its command line).
    pub(crate) fn of_config(config: &ServerConfig, rules: &Rules) -> Self {
        let plan = &config.plan;
        let first_age = rom_match::start_age(rules)
            .and_then(|id| rules.ages.get(&id))
            .map_or(0, |a| a.ordinal);
        let mut factions = plan.factions.clone();
        while factions.last().is_some_and(String::is_empty) {
            factions.pop();
        }
        Self {
            style: plan.style.clone().unwrap_or_else(|| Self::default().style),
            seed: plan.seed,
            humans: plan.humans,
            computers: plan.ai.iter().map(Computer::of).collect(),
            age: plan.age.unwrap_or(first_age),
            speed: config.speed,
            start_placement: plan
                .start_placement
                .clone()
                .unwrap_or_else(|| "separate".into()),
            on_disconnect: config.on_disconnect.key().into(),
            wait_seconds: config.wait.as_secs(),
            autosave_minutes: config.autosave.map_or(0, |d| d.as_secs() / 60),
            countdown_seconds: config.countdown.as_secs(),
            curfew: plan.curfew.text().to_owned(),
            home_size: plan.home_size,
            city_area: plan.city_area.clone().unwrap_or_else(|| "on".into()),
            gather_rate: plan.pace.gather_rate,
            research_speed: plan.pace.research_speed(),
            factions,
            teams: plan.teams.clone(),
            team_switching: switching_key(plan.fixed_teams).into(),
            takeover: Computer::of(&config.takeover),
            drop_in: plan.drop_in,
            seat_free_after: config.seat_free_after / TICKS_PER_MINUTE,
            open_world: plan.open_world,
            admission: plan
                .admission
                .map(|a| a.key().to_owned())
                .unwrap_or_default(),
        }
    }
}

impl MatchOptions {
    /// The options of the match stored in a state folder (a server resumed without the admin
    /// page's match info): its setup and seats, with the server settings of `config`.
    pub(crate) fn of_state(state_dir: &Path, config: &ServerConfig, rules: &Rules) -> Option<Self> {
        let db = crate::state::StateDb::open(state_dir).ok()?;
        let row = db.match_row().ok()??;
        let setup: crate::MatchSetup = serde_json::from_str(&row.setup).ok()?;
        let seats = db.seats().ok()?;
        let launch = Self::of_config(config, rules);
        Some(Self {
            style: setup.style.unwrap_or(launch.style.clone()),
            seed: setup.seed,
            humans: seats.iter().filter(|s| s.human).count() as u32,
            computers: seats
                .iter()
                .filter(|s| !s.human)
                .filter_map(|s| Spec::parse(&s.spec).ok())
                .map(|spec| Computer::of(&spec))
                .collect(),
            age: setup.age.unwrap_or(launch.age),
            speed: row.speed,
            start_placement: setup
                .start_placement
                .unwrap_or(launch.start_placement.clone()),
            curfew: setup.curfew,
            home_size: setup.home_size,
            city_area: setup.city_area.unwrap_or(launch.city_area.clone()),
            gather_rate: setup.gather_rate,
            research_speed: 10_000 / setup.research_time.max(1),
            factions: Vec::new(),
            teams: setup.teams,
            team_switching: switching_key(setup.fixed_teams).into(),
            drop_in: setup.drop_in,
            open_world: setup.open_world,
            admission: row.admission,
            ..launch
        })
    }
}

/// What the form may offer: the rules' map styles, computer players, ages and factions, and
/// the game's fixed lists. The same for the server's whole life.
pub(crate) fn choices(rules: &Rules) -> Value {
    let def = |id| rules.def(id);
    let mut styles: Vec<_> = rules.map_styles.values().collect();
    styles.sort_by_key(|s| (def(s.id).sort, s.id));
    let styles: Vec<Value> = styles
        .iter()
        .map(|s| {
            json!({
                "key": def(s.id).key, "name": def(s.id).name, "descr": def(s.id).descr,
                "home_size": s.planet_n_median, "shared_home": s.shared_home,
            })
        })
        .collect();
    let profiles: Vec<Value> = rules
        .ai_profiles
        .values()
        .map(|p| json!({"key": p.key, "name": p.name, "descr": p.descr}))
        .collect();
    let mut difficulties: Vec<_> = rules.ai_difficulties.values().collect();
    difficulties.sort_by_key(|d| (d.rank, d.key.clone()));
    let difficulties: Vec<Value> = difficulties
        .iter()
        .map(|d| json!({"key": d.key, "name": d.name}))
        .collect();
    let mut ages: Vec<_> = rules.ages.values().collect();
    ages.sort_by_key(|a| (a.ordinal, a.id));
    let ages: Vec<Value> = ages
        .iter()
        .map(|a| json!({"ordinal": a.ordinal, "name": def(a.id).name}))
        .collect();
    let factions: Vec<Value> = rom_match::start_age(rules)
        .map(|age| rules.playable_start_factions(age))
        .unwrap_or_default()
        .into_iter()
        .map(|f| {
            let race = rules.race_of(f);
            json!({
                "key": def(f).key, "name": def(f).name,
                "race": def(race).key, "race_name": def(race).name,
            })
        })
        .collect();
    let default_factions: Vec<String> = rom_match::default_factions(rules, MAX_SEATS)
        .into_iter()
        .map(|f| rules.key(f).to_owned())
        .collect();
    json!({
        "styles": styles,
        "profiles": profiles,
        "difficulties": difficulties,
        "ages": ages,
        "placements": PLACEMENTS,
        "disconnect": DISCONNECT,
        "factions": factions,
        "default_factions": default_factions,
        "city_area": CITY_AREA,
        "gather_rates": EconomyPace::GATHER_RATES,
        "research_speeds": EconomyPace::RESEARCH_SPEEDS,
        "home_size": {"min": HOME_SIZE.0, "max": HOME_SIZE.1},
        "seats": MAX_SEATS,
        "teams": rom_match::MAX_TEAMS,
        "team_switching": TEAM_SWITCHING,
        "drop_in": [false, true],
        "open_world": [false, true],
        "admission": ADMISSION,
        "seat_free_after": {
            "min": SEAT_FREE_MINUTES.0, "max": SEAT_FREE_MINUTES.1, "default": SEAT_FREE_MINUTES.2,
        },
    })
}

fn within<T: PartialOrd + std::fmt::Display + Copy>(
    name: &str,
    value: T,
    low: T,
    high: T,
) -> Result<T, String> {
    if value < low || value > high {
        return Err(format!(
            "{name} must be a whole number from {low} to {high}"
        ));
    }
    Ok(value)
}

fn one_of<T: PartialEq + std::fmt::Display>(name: &str, value: T, list: &[T]) -> Result<T, String> {
    if !list.contains(&value) {
        let all: Vec<String> = list.iter().map(ToString::to_string).collect();
        return Err(format!("{name} must be one of {}", all.join(", ")));
    }
    Ok(value)
}

fn known_computer(rules: &Rules, c: &Computer, what: &str) -> Result<Computer, String> {
    if !rules.ai_profiles.contains_key(&c.profile)
        || !rules.ai_difficulties.contains_key(&c.difficulty)
    {
        return Err(format!("{what} needs a known profile and difficulty"));
    }
    Ok(c.clone())
}

/// The options, each checked against the rules' choices, a list or a range; the curfew is
/// read as the game reads it and spelled as the game spells it.
pub(crate) fn checked(raw: &MatchOptions, rules: &Rules) -> Result<MatchOptions, String> {
    let style_ok = rules
        .id_of(&raw.style)
        .is_some_and(|id| rules.map_styles.contains_key(&id));
    if !style_ok {
        return Err("style must be one of the map styles".into());
    }
    if raw.computers.len() > (MAX_SEATS - 1) as usize {
        return Err(format!(
            "computers must be a list of at most {}",
            MAX_SEATS - 1
        ));
    }
    let computers = raw
        .computers
        .iter()
        .map(|c| known_computer(rules, c, "each computer"))
        .collect::<Result<Vec<_>, _>>()?;
    let humans = within("humans", raw.humans, 1, MAX_SEATS)?;
    let seats = humans + computers.len() as u32;
    if seats > MAX_SEATS {
        return Err(format!("at most {MAX_SEATS} seats in all"));
    }
    if !rules.ages.values().any(|a| a.ordinal == raw.age) {
        return Err("age must be the ordinal of an age".into());
    }
    if let Some(n) = raw.home_size
        && !(HOME_SIZE.0..=HOME_SIZE.1).contains(&n)
    {
        return Err(format!(
            "home_size must be blank (the map's own) or a whole number from {} to {}",
            HOME_SIZE.0, HOME_SIZE.1
        ));
    }
    let curfew = Roster::parse(&raw.curfew).map_err(|e| e.to_string())?;
    let playable: Vec<String> = rom_match::start_age(rules)
        .map(|age| rules.playable_start_factions(age))
        .unwrap_or_default()
        .into_iter()
        .map(|f| rules.key(f).to_owned())
        .collect();
    let mut factions = raw.factions.clone();
    if factions
        .iter()
        .any(|f| !f.is_empty() && !playable.contains(f))
    {
        return Err(
            "factions must list a playable faction or blank (the default) for each seat".into(),
        );
    }
    while factions.last().is_some_and(String::is_empty) {
        factions.pop();
    }
    if factions.len() > seats as usize {
        return Err(format!(
            "factions names {} seats but the match has {seats}",
            factions.len()
        ));
    }
    let mut teams = raw.teams.clone();
    while teams.last() == Some(&0) {
        teams.pop();
    }
    rom_match::check_teams(&teams, seats)?;
    Ok(MatchOptions {
        style: raw.style.clone(),
        seed: within("seed", raw.seed, 0, 2_000_000_000)?,
        humans,
        computers,
        age: raw.age,
        speed: within("speed", raw.speed, 10, 1000)?,
        start_placement: one_of("start_placement", raw.start_placement.as_str(), &PLACEMENTS)?
            .into(),
        on_disconnect: one_of("on_disconnect", raw.on_disconnect.as_str(), &DISCONNECT)?.into(),
        wait_seconds: within("wait_seconds", raw.wait_seconds, 10, 3600)?,
        autosave_minutes: within("autosave_minutes", raw.autosave_minutes, 0, 120)?,
        countdown_seconds: within("countdown_seconds", raw.countdown_seconds, 0, 60)?,
        curfew: curfew.text().to_owned(),
        home_size: raw.home_size,
        city_area: one_of("city_area", raw.city_area.as_str(), &CITY_AREA)?.into(),
        gather_rate: one_of("gather_rate", raw.gather_rate, &EconomyPace::GATHER_RATES)?,
        research_speed: one_of(
            "research_speed",
            raw.research_speed,
            &EconomyPace::RESEARCH_SPEEDS,
        )?,
        factions,
        teams,
        team_switching: one_of(
            "team_switching",
            raw.team_switching.as_str(),
            &TEAM_SWITCHING,
        )?
        .into(),
        takeover: known_computer(rules, &raw.takeover, "takeover")?,
        drop_in: raw.drop_in,
        seat_free_after: within(
            "seat_free_after",
            raw.seat_free_after,
            SEAT_FREE_MINUTES.0,
            SEAT_FREE_MINUTES.1,
        )?,
        open_world: raw.open_world,
        admission: one_of("admission", raw.admission.as_str(), &ADMISSION)?.into(),
    })
}

/// The new match checked options make; a seat left blank among chosen ones takes the faction
/// the server would have given it.
pub(crate) fn new_match(o: &MatchOptions, rules: &Rules, archive_dir: &Path) -> NewMatch {
    let seats = o.humans + o.computers.len() as u32;
    let factions = if o.factions.iter().any(|f| !f.is_empty()) {
        let mix = rom_match::default_factions(rules, seats);
        (0..seats as usize)
            .map(|seat| match o.factions.get(seat) {
                Some(f) if !f.is_empty() => f.clone(),
                _ => mix
                    .get(seat)
                    .map(|f| rules.key(*f).to_owned())
                    .unwrap_or_default(),
            })
            .collect()
    } else {
        Vec::new()
    };
    let first_age = rom_match::start_age(rules)
        .and_then(|id| rules.ages.get(&id))
        .map(|a| a.ordinal);
    NewMatch {
        plan: MatchPlan {
            seed: o.seed,
            style: Some(o.style.clone()),
            map: MapSpec::Universe,
            home_size: o.home_size,
            start_placement: Some(o.start_placement.clone()),
            city_area: Some(o.city_area.clone()),
            // The launcher's setup offers the elimination rule (task 221); the admin page plays
            // the default, conquest.
            elimination: None,
            pace: EconomyPace {
                gather_rate: o.gather_rate,
                research_time: 10_000 / o.research_speed.max(1),
            },
            curfew: Roster::parse(&o.curfew).unwrap_or_default(),
            // The launcher's setup offers cooperative building (task 192); the admin page does
            // not.
            cooperative_building: false,
            teams: o.teams.clone(),
            fixed_teams: o.team_switching == "forbidden",
            drop_in: o.drop_in || o.open_world,
            open_world: o.open_world,
            admission: Admission::parse(&o.admission),
            age: (Some(o.age) != first_age).then_some(o.age),
            script: String::new(),
            humans: o.humans,
            ai: o.computers.iter().map(Computer::spec).collect(),
            factions,
        },
        speed: o.speed,
        on_disconnect: DisconnectPolicy::parse(&o.on_disconnect).unwrap_or_default(),
        wait: Duration::from_secs(o.wait_seconds),
        takeover: o.takeover.spec(),
        autosave: (o.autosave_minutes > 0).then(|| Duration::from_secs(o.autosave_minutes * 60)),
        countdown: Duration::from_secs(o.countdown_seconds),
        seat_free_after: o.seat_free_after * TICKS_PER_MINUTE,
        archive_dir: archive_dir.to_owned(),
    }
}

/// A preset's or a match's name: 1 to 40 letters, digits, spaces or `. _ ' -`, starting with
/// a letter or digit.
pub(crate) fn checked_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let ok = (1..=40).contains(&name.chars().count())
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " ._'-".contains(c));
    if !ok {
        return Err("a name is 1 to 40 letters, digits, spaces or . _ ' -".into());
    }
    Ok(name.to_owned())
}

/// A saved set of options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Preset {
    pub name: String,
    pub options: MatchOptions,
    #[serde(default)]
    pub saved: String,
}

/// The slow games of task 183, as the launcher has them: two people and two balanced
/// computers at easiest, the first age at speed 100, a dropped person waited for 300 s,
/// autosave every 5 minutes.
pub(crate) fn default_presets() -> Vec<Preset> {
    [
        ("All day - about 8 h", 25, 25),
        ("Long evening - about 3.5 h", 50, 50),
        ("Three days - about 3 days", 2, 5),
        ("Week - about 6 days", 1, 1),
        ("Weekend - about 15 h", 10, 10),
    ]
    .into_iter()
    .map(|(name, gather_rate, research_speed)| Preset {
        name: name.into(),
        options: MatchOptions {
            humans: 2,
            computers: vec![Computer::easiest(), Computer::easiest()],
            wait_seconds: 300,
            gather_rate,
            research_speed,
            ..MatchOptions::default()
        },
        saved: String::new(),
    })
    .collect()
}

/// The presets in `file`, sorted by name; the slow games while it does not exist yet. Entries
/// that cannot be read are left out.
pub(crate) fn presets(file: &Path) -> Vec<Preset> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return default_presets();
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| serde_json::from_value::<Preset>(item).ok())
        .collect()
}

fn write_presets(file: &Path, items: &[Preset]) -> Result<(), String> {
    let text = serde_json::to_string_pretty(items).unwrap_or_default() + "\n";
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, file))
        .map_err(|_| "the presets file cannot be written".to_owned())
}

/// Saves (or replaces) a preset; returns them all.
pub(crate) fn save_preset(
    file: &Path,
    name: &str,
    options: MatchOptions,
    now: &str,
) -> Result<Vec<Preset>, String> {
    let mut items: Vec<Preset> = presets(file)
        .into_iter()
        .filter(|p| p.name != name)
        .collect();
    if items.len() >= MAX_PRESETS {
        return Err(format!("at most {MAX_PRESETS} presets"));
    }
    items.push(Preset {
        name: name.into(),
        options,
        saved: now.into(),
    });
    items.sort_by_key(|p| p.name.to_lowercase());
    write_presets(file, &items)?;
    Ok(items)
}

/// Deletes a preset; returns the rest.
pub(crate) fn delete_preset(file: &Path, name: &str) -> Result<Vec<Preset>, String> {
    let items = presets(file);
    let kept: Vec<Preset> = items.iter().filter(|p| p.name != name).cloned().collect();
    if kept.len() == items.len() {
        return Err(format!("no preset named {name}"));
    }
    write_presets(file, &kept)?;
    Ok(kept)
}

/// The match in a state folder as the admin page set it up: its name, options and time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MatchInfo {
    pub name: String,
    pub options: MatchOptions,
    #[serde(default)]
    pub created: String,
}

/// The match info in `state_dir`, if any.
pub(crate) fn match_info(state_dir: &Path) -> Option<MatchInfo> {
    let text = std::fs::read_to_string(state_dir.join(MATCH_INFO)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Writes the match info into `state_dir`.
pub(crate) fn write_match_info(state_dir: &Path, info: &MatchInfo) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(info).unwrap_or_default() + "\n";
    std::fs::write(state_dir.join(MATCH_INFO), text)
}

/// A resumed match takes back the server settings it was set up with on the admin page
/// (the plan and the speed are in its state database).
pub(crate) fn resume_settings(config: &mut ServerConfig) {
    let Some(info) = match_info(&config.state_dir) else {
        return;
    };
    let o = info.options;
    if let Some(policy) = DisconnectPolicy::parse(&o.on_disconnect) {
        config.on_disconnect = policy;
    }
    config.wait = Duration::from_secs(o.wait_seconds.clamp(10, 3600));
    config.takeover = o.takeover.spec();
    config.autosave =
        (o.autosave_minutes > 0).then(|| Duration::from_secs(o.autosave_minutes.min(120) * 60));
    config.countdown = Duration::from_secs(o.countdown_seconds.min(60));
    config.seat_free_after = o
        .seat_free_after
        .clamp(SEAT_FREE_MINUTES.0, SEAT_FREE_MINUTES.1)
        * TICKS_PER_MINUTE;
    (config.log)(&format!(
        "resuming \"{}\" with the server settings it was set up with",
        info.name
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_preset_loads_with_the_new_defaults() {
        // Options the old controller saved before task 171.
        let old = r#"{"style": "map.many_worlds", "seed": 613303677, "humans": 1,
            "computers": [{"profile": "balanced", "difficulty": "easiest"}], "age": 10,
            "speed": 300, "start_placement": "separate", "on_disconnect": "pause-then-computer",
            "wait_seconds": 120, "autosave_minutes": 5, "countdown_seconds": 5, "extra": 1}"#;
        let o: MatchOptions = serde_json::from_str(old).unwrap();
        assert_eq!((o.seed, o.age, o.speed), (613_303_677, 10, 300));
        assert_eq!(
            (o.gather_rate, o.research_speed, o.home_size),
            (100, 100, None)
        );
        assert_eq!(o.takeover.difficulty, "moderate");
        // A value of the wrong kind is refused.
        assert!(serde_json::from_str::<MatchOptions>(r#"{"home_size": "128"}"#).is_err());
        assert!(serde_json::from_str::<MatchOptions>(r#"{"seed": -1}"#).is_err());
    }

    #[test]
    fn names() {
        assert_eq!(
            checked_name("  Weekend - about 15 h ").unwrap(),
            "Weekend - about 15 h"
        );
        for bad in ["", " ", "-x", "a/b", "<b>", &"x".repeat(41)] {
            assert!(checked_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_slow_presets_are_the_launchers() {
        let presets = default_presets();
        assert_eq!(presets.len(), 5);
        for p in &presets {
            assert!(checked_name(&p.name).is_ok());
            assert_eq!(p.options.computers, vec![Computer::easiest(); 2]);
            assert_eq!((p.options.humans, p.options.wait_seconds), (2, 300));
            assert_eq!((p.options.speed, p.options.age), (100, 0));
        }
        let mut names: Vec<_> = presets.iter().map(|p| p.name.to_lowercase()).collect();
        let sorted = {
            let mut n = names.clone();
            n.sort();
            n
        };
        assert_eq!(names, sorted);
        names.dedup();
        assert_eq!(names.len(), 5);
    }
}
