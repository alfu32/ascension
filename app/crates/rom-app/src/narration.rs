// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The narration (task 198): a player's autopilot speaks in the first person about what it
//! decides and what happens to it ("I'm going to build a granary.", "Oh no, I'm under attack!"),
//! as lines with a mood, for subtitles and a voice generator. Each line also keeps the facts it
//! was made from (kind, item, count, reason), so a later edit can word it again in the third
//! person.
//! It only reads the world and the orders the autopilot gave (no simulation change). Everything
//! it says about a thing comes from the rules: names, the description the tooltips show, a
//! unit's weapons, a technology's modifiers; the only words in code are the templates.
//!
//! Pacing, in wall time because the movie runs on it: a line at most every 8 to 10 seconds, at
//! least 3 seconds of silence after the last one; when lines crowd, they are dropped, not delayed
//! (an alarmed line may follow after the silence alone). A line is shown for 70
//! milliseconds a character, between 2.5 and 6 seconds.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rom_rules::{DefKind, EntityClass, Rules};
use rom_sim::{Command, PlayerId, World};

use crate::sim_thread::TICKS_PER_SECOND;

/// The narrator's tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    /// Plain telling.
    Neutral,
    /// Eager.
    Excited,
    /// Worried and quick.
    Alarmed,
    /// Pleased.
    Proud,
}

/// A line waiting for its slot.
#[derive(Debug)]
struct Pending {
    mood: Mood,
    text: String,
    facts: serde_json::Value,
    at: f64,
}

impl Mood {
    /// Alarmed over proud over the rest.
    fn priority(self) -> u8 {
        match self {
            Self::Alarmed => 3,
            Self::Proud => 2,
            Self::Excited => 1,
            Self::Neutral => 0,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::Excited => "excited",
            Self::Alarmed => "alarmed",
            Self::Proud => "proud",
        }
    }
}

/// The longest a line is.
const MAX_CHARS: usize = 90;
/// Silence after a line, seconds.
const SILENCE: f64 = 3.0;
/// How long a thing already told is not told again, seconds.
const REPEAT: f64 = 45.0;
/// How long after an attack a trained fighter is rushed, seconds.
const ALARM: f64 = 40.0;

fn wall() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Comments on one player's game.
#[derive(Debug)]
pub struct Narrator {
    file: std::fs::File,
    me: PlayerId,
    rng: u64,
    /// When the last line began and when its time on screen ends.
    began: f64,
    ended: f64,
    /// The gap this line must keep from the last one's beginning, 6 to 8 seconds.
    gap: f64,
    told: BTreeMap<String, f64>,
    alarmed_at: Option<f64>,
    fighters: usize,
    fighting: bool,
    pending: Option<Pending>,
}

impl Narrator {
    /// Opens (and empties) `path` for the lines about `me`; `seed` seeds the choice of templates.
    pub fn open(path: &Path, me: PlayerId, seed: u64) -> Result<Self, String> {
        let file = std::fs::File::create(path)
            .map_err(|e| format!("narration {}: {e}", path.display()))?;
        Ok(Self {
            file,
            me,
            rng: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
            began: 0.0,
            ended: 0.0,
            gap: 8.0,
            told: BTreeMap::new(),
            alarmed_at: None,
            fighters: 0,
            fighting: false,
            pending: None,
        })
    }

    fn pick(&mut self, count: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 8) as usize % count.max(1)
    }

    /// Says the line that waited for its slot, if the slot has come and it is still fresh.
    pub fn flush(&mut self, world: &World) {
        let now = wall();
        let Some(pending) = self.pending.take() else {
            return;
        };
        if now - pending.at > 9.0 {
            return;
        }
        if now < self.ended + SILENCE || now < self.began + self.gap {
            self.pending = Some(pending);
            return;
        }
        self.say(world, pending.mood, pending.text, pending.facts);
    }

    /// A line about the camera's subject, said as the camera goes there (it skips the repeat
    /// check; the director holds each shot long enough).
    pub fn shot(&mut self, world: &World, mood: Mood, text: String, subject: &str) -> bool {
        let facts = Self::facts("camera", subject, 1, "");
        self.say(world, mood, text, facts)
    }

    /// Writes the line if the pacing allows it; a lower priority than one still showing, or one
    /// too soon after the last, is dropped.
    fn say(&mut self, world: &World, mood: Mood, text: String, facts: serde_json::Value) -> bool {
        let now = wall();
        let crowded =
            now < self.ended + SILENCE || (now < self.began + self.gap && mood != Mood::Alarmed);
        if text.chars().count() > MAX_CHARS {
            return false;
        }
        if crowded {
            // Said when the slot comes, if that is soon and nothing more important wants it.
            let free_at = (self.ended + SILENCE).max(self.began + self.gap);
            let better = self
                .pending
                .as_ref()
                .is_none_or(|p| mood.priority() > p.mood.priority() || now - p.at > 4.0);
            if free_at - now <= 7.0 && better {
                self.pending = Some(Pending {
                    mood,
                    text,
                    facts,
                    at: now,
                });
            }
            return false;
        }
        let seconds = (text.chars().count() as f64 * 0.07).clamp(2.5, 6.0);
        self.began = now;
        self.ended = now + seconds;
        self.gap = 8.0 + self.pick(3) as f64;
        let line = serde_json::json!({
            "wall": now,
            "tick": world.tick(),
            "game_seconds": world.tick() / u64::from(TICKS_PER_SECOND),
            "player": self.me.0,
            "mood": mood.name(),
            "seconds": seconds,
            "text": text,
            "facts": facts,
        });
        let _ = writeln!(self.file, "{line}");
        let _ = self.file.flush();
        true
    }

    /// Tells it unless it was told lately.
    fn say_once(
        &mut self,
        world: &World,
        key: String,
        mood: Mood,
        text: String,
        facts: serde_json::Value,
    ) {
        let now = wall();
        if self.told.get(&key).is_some_and(|at| now - at < REPEAT) {
            return;
        }
        let wording = text.clone();
        let said = self.say(world, mood, text, facts);
        // A line that waits for its slot counts as told too, or it would be queued again.
        if said || self.pending.as_ref().is_some_and(|p| p.text == wording) {
            self.told.insert(key, now);
        }
    }

    /// The autopilot's intentions: what its orders build, train and research.
    pub fn commands(&mut self, world: &World, commands: &[Command]) {
        let rules = world.rules();
        let mut counts: BTreeMap<rom_rules::DefId, u32> = BTreeMap::new();
        for command in commands {
            if command.player == self.me
                && let Some(subject) = command.subject
            {
                *counts.entry(subject).or_default() += 1;
            }
        }
        for (subject, count) in counts {
            let definition = rules.def(subject);
            let name = definition.name.clone();
            let line = match definition.kind {
                DefKind::EntityType => match rules.entity_types.get(&subject).map(|t| t.class) {
                    Some(EntityClass::Building) => Some(self.building(world, subject, &name)),
                    Some(EntityClass::Unit) => Some(self.training(world, subject, &name, count)),
                    _ => None,
                },
                DefKind::Tech => Some(self.research(world, subject, &name)),
                _ => None,
            };
            if let Some((mood, text, facts)) = line {
                self.say_once(world, format!("{subject:?}"), mood, text, facts);
            }
        }
    }

    /// The facts a line is made from, for a later edit to word it again.
    fn facts(kind: &str, item: &str, count: u32, reason: &str) -> serde_json::Value {
        serde_json::json!({"kind": kind, "item": item, "count": count, "reason": reason})
    }

    fn building(
        &mut self,
        world: &World,
        id: rom_rules::DefId,
        name: &str,
    ) -> (Mood, String, serde_json::Value) {
        let article = article(name);
        let mut text = match self.pick(3) {
            0 => format!("I'm going to build {article} {name}"),
            1 => format!("Time to build {article} {name}"),
            _ => format!("I'm raising {article} {name}"),
        };
        let reason = sentence(world.rules().def(id).descr.as_str());
        if let Some(about) = &reason
            && text.chars().count() + about.chars().count() + 3 <= MAX_CHARS
        {
            text.push_str(&format!(": {about}"));
        }
        let facts = Self::facts("build", name, 1, reason.as_deref().unwrap_or(""));
        (Mood::Neutral, finish(text), facts)
    }

    fn training(
        &mut self,
        world: &World,
        id: rom_rules::DefId,
        name: &str,
        count: u32,
    ) -> (Mood, String, serde_json::Value) {
        let rules = world.rules();
        let plural = plural(name);
        let armed = rules
            .entity_types
            .get(&id)
            .is_some_and(|t| !t.weapons.is_empty());
        let rushed = armed && self.alarmed_at.is_some_and(|at| wall() - at < ALARM);
        let number = match count {
            1 => "a".to_owned(),
            n => number_word(n),
        };
        // "it" for one unit of a singular name, "they" otherwise.
        let single = count == 1 && !is_plural_name(name);
        let works = rules
            .entity_types
            .get(&id)
            .is_some_and(|t| t.builder.is_some() || !t.harvester.is_empty());
        // A worker is not described by its weapon.
        let about = sentence(&rules.def(id).descr).or_else(|| {
            if works {
                None
            } else {
                strength(rules, id, single)
            }
        });
        let facts = Self::facts("train", name, count, about.as_deref().unwrap_or(""));
        if rushed {
            self.alarmed_at = None;
            let text = match self.pick(2) {
                0 => format!("Quickly, let's train some {plural}!"),
                _ => format!("I must train {plural} at once!"),
            };
            return (
                Mood::Alarmed,
                text,
                Self::facts("train_alarmed", name, count, "under attack"),
            );
        }
        // A name that is already a plural ("Citizens") is trained "some".
        let (number, noun) = if count == 1 && !is_plural_name(name) {
            (number, name.to_lowercase())
        } else if count == 1 {
            ("some".to_owned(), plural)
        } else {
            (number, plural)
        };
        let mut text = match self.pick(2) {
            0 => format!("I'm training {number} {noun}"),
            _ => format!("Let's train {number} {noun}"),
        };
        if let Some(about) = &about
            && text.chars().count() + about.chars().count() + 3 <= MAX_CHARS
        {
            text.push_str(&format!(": {about}"));
        }
        (
            if armed { Mood::Excited } else { Mood::Neutral },
            finish(text),
            facts,
        )
    }

    fn research(
        &mut self,
        world: &World,
        id: rom_rules::DefId,
        name: &str,
    ) -> (Mood, String, serde_json::Value) {
        let rules = world.rules();
        let mut text = match self.pick(2) {
            0 => format!("I'm researching {name}"),
            _ => format!("Researching {name} next"),
        };
        let about = sentence(&rules.def(id).descr).or_else(|| effect(world, self.me, id));
        if let Some(about) = &about
            && text.chars().count() + about.chars().count() + 3 <= MAX_CHARS
        {
            text.push_str(&format!(": {about}"));
        }
        let facts = Self::facts("research", name, 1, about.as_deref().unwrap_or(""));
        (Mood::Neutral, finish(text), facts)
    }

    /// Something happened to the player: `kind` and `detail` are the event log's.
    pub fn event(&mut self, world: &World, kind: &str, detail: &str) {
        match kind {
            "age" => {
                let age = detail.split(": ").nth(1).unwrap_or(detail).to_owned();
                let text = match self.pick(2) {
                    0 => format!("We have reached the {age}!"),
                    _ => format!("Welcome to the {age}!"),
                };
                self.say(world, Mood::Proud, text, Self::facts("age", &age, 1, ""));
            }
            "city" => {
                self.say(
                    world,
                    Mood::Proud,
                    "A new city is founded!".into(),
                    Self::facts("city", "city", 1, ""),
                );
            }
            "battle" => {
                self.alarmed_at = Some(wall());
                self.fighting = true;
                self.fighters = self.fighters_now(world);
                let text = match self.pick(2) {
                    0 => "Oh no, I'm under attack!".to_owned(),
                    _ => "We're under attack!".to_owned(),
                };
                self.say(
                    world,
                    Mood::Alarmed,
                    text,
                    Self::facts("attacked", detail, 1, "an enemy struck"),
                );
            }
            "built" => {
                let text = match self.pick(2) {
                    0 => format!("My {} is finished.", detail.to_lowercase()),
                    _ => format!("I have finished my {}.", detail.to_lowercase()),
                };
                self.say(
                    world,
                    Mood::Proud,
                    text,
                    Self::facts("built", detail, 1, ""),
                );
            }
            "batch" => {
                let text = format!(
                    "{} more are ready now.",
                    detail.split(' ').next().unwrap_or("Some")
                );
                let text = match detail.split_once(' ') {
                    Some((n, name)) => format!("{} new {} are ready.", n, plural(name)),
                    None => text,
                };
                self.say(
                    world,
                    Mood::Excited,
                    text,
                    Self::facts("batch", detail, 1, ""),
                );
            }
            "researched" => {
                let line = match self.pick(2) {
                    0 => format!("{detail} is researched."),
                    _ => format!("I have learned {detail}."),
                };
                self.say(
                    world,
                    Mood::Proud,
                    line,
                    Self::facts("researched", detail, 1, ""),
                );
            }
            "stock" => {
                let text = match detail.split_once(' ') {
                    Some((n, name)) => format!("I now hold {n} {}.", name.to_lowercase()),
                    None => format!("My stores grow: {detail}."),
                };
                self.say(
                    world,
                    Mood::Proud,
                    text,
                    Self::facts("stock", detail, 1, ""),
                );
            }
            "people" => {
                let text = format!("My people number {detail} now.");
                self.say(
                    world,
                    Mood::Neutral,
                    text,
                    Self::facts("people", detail, 1, ""),
                );
            }
            "enemy" => {
                self.say(
                    world,
                    Mood::Alarmed,
                    "I see an enemy over there!".into(),
                    Self::facts("enemy", detail, 1, ""),
                );
            }
            "low" => {
                let text = match self.pick(2) {
                    0 => format!("I'm running low on {}.", detail.to_lowercase()),
                    _ => format!("{} is running low.", detail),
                };
                self.say(
                    world,
                    Mood::Alarmed,
                    text,
                    Self::facts("low", detail, 1, "stock below 40"),
                );
            }
            "liftoff" => {
                self.say(
                    world,
                    Mood::Excited,
                    "Lift-off!".into(),
                    Self::facts("liftoff", detail, 1, ""),
                );
            }
            "aircraft" => {
                self.say(
                    world,
                    Mood::Excited,
                    "Our first aircraft is in the air!".into(),
                    Self::facts("aircraft", "first aircraft", 1, ""),
                );
            }
            "spacecraft" => {
                self.say(
                    world,
                    Mood::Excited,
                    "Our first starship is ready!".into(),
                    Self::facts("spacecraft", "first starship", 1, ""),
                );
            }
            "starship" | "jump" | "colony" | "claim" | "ascend" | "avatar" | "power"
            | "stellarator" => self.space_event(world, kind, detail),
            _ => {}
        }
    }

    /// The moments of the space ages and ascended play, in the first person: what happened,
    /// which path was chosen and why it matters (the win it leads to), from the world's own
    /// progress and the rules' names.
    fn space_event(&mut self, world: &World, kind: &str, detail: &str) {
        let me = self.me;
        let (mood, text) = match kind {
            "starship" => (
                Mood::Excited,
                match self.pick(2) {
                    0 => format!("My {} is away!", detail.trim_end_matches(" launched")),
                    _ => format!(
                        "Look, my {} leaves for the stars!",
                        detail.trim_end_matches(" launched")
                    ),
                },
            ),
            "jump" => (
                Mood::Excited,
                match detail.strip_prefix("jump to ") {
                    Some(star) => format!("Charged and gone: my fleet jumps to {star}!"),
                    None => "Charged and gone: my fleet jumps!".into(),
                },
            ),
            "colony" => (
                Mood::Proud,
                match detail.strip_prefix("colony on ") {
                    Some(body) => format!("A colony is founded on {body}!"),
                    None => "A colony is founded!".into(),
                },
            ),
            "claim" => (
                Mood::Proud,
                match detail.strip_prefix("claimed ") {
                    Some(body) => format!("My starship keeps {body}: it is mine."),
                    None => "A world is mine now.".into(),
                },
            ),
            "ascend" if detail == "ascended" => {
                (Mood::Proud, "I have learned everything. I ascend!".into())
            }
            "ascend" => match world.side(me) {
                Some(rom_sim::Side::Good) => (
                    Mood::Proud,
                    "I choose the good path: I heal worlds, make new ones, then light stars."
                        .into(),
                ),
                Some(rom_sim::Side::Evil) => (
                    Mood::Alarmed,
                    "I choose the evil path: I destroy cities, then worlds, then suns.".into(),
                ),
                None => return,
            },
            "avatar" if detail == "avatar fight" => {
                (Mood::Alarmed, "My avatar is fighting for its life!".into())
            }
            "avatar" => (
                Mood::Neutral,
                format!(
                    "{}. Only ascended beings can hurt it.",
                    capital_first(detail)
                ),
            ),
            "power" => match self.power_line(world, detail) {
                Some(line) => line,
                None => return,
            },
            "stellarator" => (
                Mood::Excited,
                match detail {
                    "placed" => "A stellarator stands: a door to anywhere.".into(),
                    "dialed" => "The stellarator is dialing its address.".into(),
                    _ => "Through the stellarator in one step!".into(),
                },
            ),
            _ => return,
        };
        self.say(world, mood, text, Self::facts(kind, detail, 1, ""));
    }

    /// The line for a power just used: the count toward the win it serves.
    fn power_line(&mut self, world: &World, power: &str) -> Option<(Mood, String)> {
        let good = world.good_progress(self.me);
        let evil = world.evil_progress(self.me);
        Some(match power {
            "terraform" => {
                let g = good?;
                (
                    Mood::Proud,
                    format!(
                        "Another world lives: {} of {}. Then I may create.",
                        g.terraformed, g.terraform_needed
                    ),
                )
            }
            "create_body" => {
                let g = good?;
                (
                    Mood::Proud,
                    format!(
                        "A new world is born by my hand: {} of {}.",
                        g.created_living, g.create_needed
                    ),
                )
            }
            "create_star" => {
                let g = good?;
                (
                    Mood::Excited,
                    format!(
                        "I light a new star! {} of {} wins the match.",
                        g.stars, g.stars_needed
                    ),
                )
            }
            "destroy_city" => {
                let e = evil?;
                (
                    Mood::Alarmed,
                    format!(
                        "A city falls by my hand: {} of {}.",
                        e.cities, e.cities_needed
                    ),
                )
            }
            "destroy_planet" => {
                let e = evil?;
                (
                    Mood::Alarmed,
                    format!(
                        "A whole world is gone: {} of {}.",
                        e.planets, e.planets_needed
                    ),
                )
            }
            "destroy_system" => {
                let e = evil?;
                (
                    Mood::Alarmed,
                    format!(
                        "A star system is gone! {} of {} wins the match.",
                        e.systems, e.systems_needed
                    ),
                )
            }
            _ => return None,
        })
    }

    fn fighters_now(&self, world: &World) -> usize {
        world
            .entities()
            .filter(|e| {
                e.owner == self.me
                    && world
                        .rules()
                        .entity_types
                        .get(&e.type_id)
                        .is_some_and(|t| t.class == EntityClass::Unit && !t.weapons.is_empty())
            })
            .count()
    }

    /// A battle that has died down is won or lost by what is left of the player's fighters.
    pub fn calm(&mut self, world: &World) {
        if !std::mem::take(&mut self.fighting) {
            return;
        }
        let left = self.fighters_now(world);
        if left * 2 < self.fighters {
            self.say(
                world,
                Mood::Alarmed,
                "We lost that battle.".into(),
                Self::facts("battle_lost", "", left as u32, ""),
            );
        } else {
            self.say(
                world,
                Mood::Proud,
                "We held the line and won the battle!".into(),
                Self::facts("battle_won", "", left as u32, ""),
            );
        }
    }
}

/// The text with its first letter in capitals.
fn capital_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// "a" or "an".
fn article(name: &str) -> &'static str {
    if name
        .chars()
        .next()
        .is_some_and(|c| "AEIOUaeiou".contains(c))
    {
        "an"
    } else {
        "a"
    }
}

/// Whether a name from the rules is a plural already ("Citizens", "Spearmen").
fn is_plural_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with('s') || lower.ends_with("men")
}

/// The plural of a name from the rules.
fn plural(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with('s') || lower.ends_with("men") {
        lower
    } else if let Some(stem) = lower.strip_suffix('y')
        && !lower.ends_with("ay")
        && !lower.ends_with("ey")
    {
        format!("{stem}ies")
    } else if lower.ends_with("ch") || lower.ends_with('x') || lower.ends_with("sh") {
        format!("{lower}es")
    } else {
        format!("{lower}s")
    }
}

fn number_word(n: u32) -> String {
    const WORDS: [&str; 11] = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    WORDS
        .get(n as usize)
        .map_or_else(|| n.to_string(), |w| (*w).to_owned())
}

/// The first sentence of a description, lowercased at its start unless it is a name, without its
/// full stop; `None` when there is none or it is long.
fn sentence(text: &str) -> Option<String> {
    let first = text.split(['.', '\n']).next()?.trim();
    if first.is_empty() || first.chars().count() > 60 {
        return None;
    }
    let mut chars = first.chars();
    let head = chars.next()?;
    let rest = chars.as_str();
    // A capital that starts a word of ordinary letters is lowercased; "HP" or "A2" stay.
    let second_lower = rest.chars().next().is_none_or(|c| c.is_lowercase());
    let head = if second_lower {
        head.to_lowercase().to_string()
    } else {
        head.to_string()
    };
    Some(format!("{head}{rest}"))
}

fn finish(mut text: String) -> String {
    if !text.ends_with(['.', '!', '?']) {
        text.push('.');
    }
    if let Some(first) = text.chars().next() {
        let rest: String = text.chars().skip(1).collect();
        text = format!("{}{rest}", first.to_uppercase());
    }
    text
}

/// What a unit is good at, from its weapons: its reach.
fn strength(rules: &Rules, id: rom_rules::DefId, single: bool) -> Option<String> {
    let weapon = rules
        .entity_types
        .get(&id)?
        .weapons
        .iter()
        .max_by_key(|w| w.range_max)?;
    let tiles = weapon.range_max / 1000;
    let (who, strike, fight) = if single {
        ("it", "strikes", "fights")
    } else {
        ("they", "strike", "fight")
    };
    if tiles >= 2 {
        Some(format!("{who} {strike} from {tiles} tiles away"))
    } else {
        Some(format!("{who} {fight} hand to hand"))
    }
}

/// What a technology does, in the words of the tooltip (`effects::effect_lines`, which reads its
/// modifiers): its first line, e.g. "+5 population cap". Left out when any of its modifiers is on
/// a stat the tooltip has no words for (it would read as a raw key).
fn effect(world: &World, me: PlayerId, id: rom_rules::DefId) -> Option<String> {
    let rules = world.rules();
    let modifiers = rules.modifiers.get(&id)?;
    if modifiers
        .iter()
        .any(|m| !crate::effects::stat_has_words(rules, &m.stat_key))
    {
        return None;
    }
    let faction = world.players().find(|p| p.id == me)?.faction;
    let lines = crate::effects::effect_lines(rules, faction, &world.active_sources(me), id);
    // "+25 % hit points: line ship" reads "+25 % hit points for line ship".
    let line = lines.into_iter().next()?.replacen(": ", " for ", 1);
    (line.chars().count() <= 48).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_made_from_names() {
        assert_eq!(plural("Archer"), "archers");
        assert_eq!(plural("Cavalry"), "cavalries");
        assert_eq!(plural("Pikemen"), "pikemen");
        assert!(
            is_plural_name("Spearmen") && is_plural_name("Slingers") && !is_plural_name("Archer")
        );
        assert_eq!(article("Archery range"), "an");
        assert_eq!(number_word(5), "five");
        assert_eq!(
            sentence("Strong against horses. Slow."),
            Some("strong against horses".into())
        );
        assert_eq!(sentence(""), None);
        assert_eq!(finish("the end".into()), "The end.");
    }

    /// Every building, unit and technology the rules have is worded without a raw key, a bad
    /// article or plural, or a long line.
    #[test]
    fn every_line_reads_well() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let world = &game.world;
        let path = std::env::temp_dir().join(format!("rom-narr-all-{}.jsonl", std::process::id()));
        let mut narrator = Narrator::open(&path, crate::selection::PLAYER, 7).unwrap();
        let rules = world.rules();
        let mut lines = Vec::new();
        for (&id, kind) in &rules.entity_types {
            let name = rules.def(id).name.clone();
            match kind.class {
                EntityClass::Building => lines.push(narrator.building(world, id, &name).1),
                EntityClass::Unit => {
                    lines.push(narrator.training(world, id, &name, 1).1);
                    lines.push(narrator.training(world, id, &name, 3).1);
                }
                _ => {}
            }
        }
        for &id in rules.techs.keys() {
            let name = rules.def(id).name.clone();
            lines.push(narrator.research(world, id, &name).1);
        }
        std::fs::remove_file(&path).ok();
        assert!(lines.len() > 300);
        for line in &lines {
            assert!(line.chars().count() <= MAX_CHARS, "{line}");
            assert!(!line.contains('_') && !line.contains("  "), "{line}");
            assert!(
                !line.contains("a Soldiers") && !line.contains(" a citizens"),
                "{line}"
            );
        }
        for line in lines.iter().step_by(lines.len() / 24) {
            eprintln!("{line}");
        }
    }

    /// An autopilot's game is narrated with spaced lines, each short.
    #[test]
    fn a_game_is_narrated_in_the_first_person_with_pauses() {
        let (_, mut game) = crate::match_setup::universe_game_for_tests();
        let path = std::env::temp_dir().join(format!("rom-narration-{}.jsonl", std::process::id()));
        let mut narrator = Narrator::open(&path, crate::selection::PLAYER, 3).unwrap();
        let rules = std::sync::Arc::clone(game.world.rules());
        let spec = crate::computer::Spec::parse("balanced:easiest").unwrap();
        let mut pilot =
            crate::autopilot::Autopilot::new(&rules, crate::selection::PLAYER, &spec, 5).unwrap();
        for _ in 0..4_000 {
            let given = pilot.turn(&mut crate::selection::OrderSink::Lead(&mut game.world));
            narrator.commands(&game.world, &given);
            game.world.step();
            std::thread::sleep(std::time::Duration::from_micros(2_500));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(!lines.is_empty(), "nothing was said");
        for line in &lines {
            let said = line["text"].as_str().unwrap();
            assert!(said.chars().count() <= MAX_CHARS, "{said}");
            assert!(!said.starts_with("The "), "first person, not third: {said}");
            assert!(line["facts"]["kind"].is_string());
        }
        for pair in lines.windows(2) {
            let gap = pair[1]["wall"].as_f64().unwrap() - pair[0]["wall"].as_f64().unwrap();
            assert!(gap >= 3.0, "{gap}");
        }
    }

    /// The moments of the space ages are told in the first person, in short lines.
    #[test]
    fn the_space_moments_are_told_in_the_first_person() {
        let (_, game) = crate::match_setup::universe_game_for_tests();
        let path =
            std::env::temp_dir().join(format!("rom-narr-space-{}.jsonl", std::process::id()));
        let mut narrator = Narrator::open(&path, crate::selection::PLAYER, 9).unwrap();
        let moments = [
            ("starship", "colony ship launched"),
            ("jump", "jump to Alpha Centauri"),
            ("colony", "colony on Kepler"),
            ("claim", "claimed Ceres"),
            ("ascend", "ascended"),
            ("avatar", "my avatar, a guardian"),
            ("avatar", "avatar fight"),
            ("power", "terraform"),
            ("stellarator", "placed"),
            ("stellarator", "travelled"),
        ];
        for (kind, detail) in moments {
            // A fresh slot each time: the pacing is not what is tested.
            (narrator.began, narrator.ended) = (0.0, 0.0);
            narrator.event(&game.world, kind, detail);
        }
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let lines: Vec<serde_json::Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        // The terraform line needs an ascended player: it is left out here.
        assert_eq!(lines.len(), moments.len() - 1, "{text}");
        for line in &lines {
            let said = line["text"].as_str().unwrap();
            assert!(
                said.chars().count() <= MAX_CHARS && !said.contains('_'),
                "{said}"
            );
            assert!(!said.starts_with("The player"), "{said}");
        }
        assert!(text.contains("colony ship") && text.contains("Alpha Centauri"));
    }
}
