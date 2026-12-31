// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The match report (task 117): the players ranked across several aspects, their history over
//! game time and the facts of the match, read from a world. The app shows it, the server writes
//! it as `report.json` and `rom report` prints it.

use rom_save::{Controller, MatchInfo};
use rom_sim::{CityArea, EconomyPace, EndReason, MatchEnd, Outcome, PlayerId, PlayerStatus, World};

/// An aspect the players are ranked in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Aspect {
    /// The score ([`World::score`]).
    Overall,
    /// Kills, then fewer losses.
    Military,
    /// Resources gathered, then spent.
    Economy,
    /// Cities founded and captured, then the most land held.
    Expansion,
    /// Technologies researched, then the highest age and how early it was reached.
    Technology,
    /// Ascensions.
    Ascension,
}

impl Aspect {
    /// Every aspect, in the report's column order.
    pub const ALL: [Self; 6] = [
        Self::Overall,
        Self::Military,
        Self::Economy,
        Self::Expansion,
        Self::Technology,
        Self::Ascension,
    ];

    /// The column heading.
    pub fn label(self) -> &'static str {
        match self {
            Self::Overall => "Overall",
            Self::Military => "Military",
            Self::Economy => "Economy",
            Self::Expansion => "Expansion",
            Self::Technology => "Technology",
            Self::Ascension => "Ascension",
        }
    }
}

/// How a player stands at the report's tick.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Its team completed the first victory.
    Won,
    /// Defeated at a tick, by the player that took its capital when one did.
    Defeated {
        /// The tick.
        tick: u64,
        /// The capturer.
        by: Option<PlayerId>,
    },
    /// Out of the material plane.
    Ascended,
    /// Still playing.
    Playing,
}

/// One player's line of the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportPlayer {
    /// The player.
    pub id: PlayerId,
    /// Its seat's name, or "Player n".
    pub name: String,
    /// Its starting nation's name.
    pub nation: String,
    /// Its race's name.
    pub race: String,
    /// Whether people play it.
    pub human: bool,
    /// Its team.
    pub team: u32,
    /// How it stands.
    pub standing: Standing,
    /// Its score.
    pub score: i64,
    /// Enemies it destroyed.
    pub kills: u64,
    /// What it lost in combat.
    pub losses: u64,
    /// Resources gathered (income and trade).
    pub gathered: i64,
    /// Resources paid for orders.
    pub spent: i64,
    /// Units trained.
    pub units_trained: u64,
    /// Buildings completed.
    pub buildings: u64,
    /// Cities founded.
    pub cities_founded: u64,
    /// Enemy cities captured.
    pub cities_captured: u64,
    /// Own cities lost.
    pub cities_lost: u64,
    /// The most tiles it held.
    pub peak_land: u64,
    /// The largest army it had.
    pub peak_army: u64,
    /// Technologies researched.
    pub techs: u64,
    /// The highest age reached: its name and when.
    pub age: (String, u64),
    /// Ordinal of that age.
    pub age_ordinal: i64,
    /// Ascensions.
    pub ascensions: u32,
    /// The name of its capital, while the capital stands (task 144).
    pub capital: Option<String>,
    /// The names of the cities it holds at the report's tick, in founding (id) order (task 144).
    pub cities: Vec<String>,
    /// Its rank in every aspect, in [`Aspect::ALL`] order: 1 for the leaders.
    pub ranks: Vec<u32>,
}

/// One player's curve of a chart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    /// The player.
    pub player: PlayerId,
    /// (tick, value) points in tick order.
    pub points: Vec<(u64, i64)>,
}

/// A chart over game time from the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    /// Its title.
    pub title: &'static str,
    /// One curve per player.
    pub series: Vec<Series>,
}

/// The whole report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchReport {
    /// The tick the report describes.
    pub tick: u64,
    /// Simulation ticks per game second.
    pub ticks_per_second: u64,
    /// The map style's key.
    pub map_style: String,
    /// The seed.
    pub seed: u64,
    /// The setup's city area option (task 158).
    pub city_area: CityArea,
    /// The setup's economy pace (task 159).
    pub pace: EconomyPace,
    /// The setup's curfew roster (task 184); empty for none.
    pub curfew: String,
    /// Whether the setup let allies build in each other's territory (task 192).
    pub cooperative_building: bool,
    /// Whether the setup forbade switching teams during the match (task 196).
    pub fixed_teams: bool,
    /// The end, once reached.
    pub end: Option<MatchEnd>,
    /// An open world's ascended wins (task 260): the winner and the tick, in the order reached;
    /// such a world never ends.
    pub ascended_wins: Vec<(PlayerId, u64)>,
    /// The first victory: team, rule and tick.
    pub victory: Option<(u32, String, u64)>,
    /// The players, best overall score first.
    pub players: Vec<ReportPlayer>,
    /// Score, land, army and resources over time.
    pub charts: Vec<Chart>,
}

impl MatchReport {
    /// The report of `world` as it stands, named from the save's or setup's seats.
    pub fn of(world: &World, info: &MatchInfo) -> Self {
        let rules = world.rules();
        let seat = |id: PlayerId| info.seats.iter().find(|s| s.player == id);
        // Saves made before the match knew its humans say it in the seats.
        let known = world.humans().next().is_some();
        let mut players: Vec<ReportPlayer> = world
            .players()
            // A dormant slot of an open world (task 260) is nobody yet.
            .filter(|p| p.id != PlayerId(0) && !world.is_dormant(p.id))
            .map(|p| {
                let tally = world.tally(p.id).cloned().unwrap_or_default();
                let origin = world.origin_faction(p.id).unwrap_or(p.faction);
                let (age, reached) = tally
                    .ages
                    .iter()
                    .chain([(&p.age, &world.tick())])
                    .filter_map(|(age, tick)| rules.ages.get(age).map(|a| (a, *tick)))
                    .max_by_key(|(a, tick)| (a.ordinal, std::cmp::Reverse(*tick)))
                    .expect("a player has an age");
                // The winner of an ascended victory (task 233) won, ascended as it is.
                let ascended_winner = world
                    .match_end()
                    .is_some_and(|end| end.reason == EndReason::AscendedVictory { player: p.id })
                    || world.open_world().wins.iter().any(|(w, _)| *w == p.id);
                let standing = match world.player_status(p.id) {
                    _ if ascended_winner => Standing::Won,
                    Some(PlayerStatus::Won) => Standing::Won,
                    Some(PlayerStatus::Ascended) => Standing::Ascended,
                    Some(PlayerStatus::Defeated) => {
                        let (tick, by) = tally.defeated.unwrap_or((world.tick(), None));
                        Standing::Defeated { tick, by }
                    }
                    _ => Standing::Playing,
                };
                ReportPlayer {
                    id: p.id,
                    name: seat(p.id)
                        .map(|s| s.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| format!("Player {}", p.id.0)),
                    nation: rules.def(origin).name.clone(),
                    race: rules.def(rules.race_of(origin)).name.clone(),
                    human: if known {
                        world.is_human(p.id)
                    } else {
                        seat(p.id).is_some_and(|s| {
                            matches!(s.controller, Controller::Human | Controller::Remote)
                        })
                    },
                    team: p.team,
                    standing,
                    score: world.score(p.id),
                    kills: world.stats().kills.get(&p.id).copied().unwrap_or(0),
                    losses: world.stats().losses.get(&p.id).copied().unwrap_or(0),
                    gathered: tally.gathered_total(),
                    spent: tally.spent,
                    units_trained: tally.units_trained,
                    buildings: tally.buildings_completed,
                    cities_founded: tally.cities_founded,
                    cities_captured: tally.cities_captured,
                    cities_lost: tally.cities_lost,
                    peak_land: tally.peak_land,
                    peak_army: tally.peak_army,
                    techs: tally.techs_researched,
                    age: (rules.def(age.id).name.clone(), reached),
                    age_ordinal: age.ordinal,
                    ascensions: world.ascensions(p.id),
                    capital: world
                        .capital(p.id)
                        .and_then(|c| world.city_name(c))
                        .map(str::to_owned),
                    cities: world
                        .city_names()
                        .filter(|(id, _)| world.entity(*id).is_some_and(|e| e.owner == p.id))
                        .map(|(_, name)| name.to_owned())
                        .collect(),
                    ranks: Vec::new(),
                }
            })
            .collect();
        let keys: Vec<Vec<[i128; 3]>> = Aspect::ALL
            .iter()
            .map(|aspect| players.iter().map(|p| key(*aspect, p)).collect())
            .collect();
        for (index, player) in players.iter_mut().enumerate() {
            player.ranks = keys
                .iter()
                .map(|column| 1 + column.iter().filter(|k| **k > column[index]).count() as u32)
                .collect();
        }
        players.sort_by_key(|p| (p.ranks[0], p.id));
        let victory = match world.outcome() {
            Outcome::Won { team, rule, tick } => {
                Some((*team, rom_sim::victory_rule_key(*rule).to_owned(), *tick))
            }
            Outcome::Playing => None,
        };
        let chart = |title, value: fn(&rom_sim::HistorySample) -> i64| Chart {
            title,
            series: players
                .iter()
                .map(|p| Series {
                    player: p.id,
                    points: world
                        .history()
                        .iter()
                        .filter(|s| s.player == p.id)
                        .map(|s| (s.tick, value(s)))
                        .collect(),
                })
                .collect(),
        };
        let charts = vec![
            chart("Score", |s| s.score),
            chart("Land (tiles)", |s| s.land as i64),
            chart("Army", |s| s.army as i64),
            chart("Resources in store", |s| s.stock),
        ];
        Self {
            tick: world.tick(),
            ticks_per_second: rules.constant("sim.ticks_per_second").unwrap_or(20).max(1) as u64,
            map_style: info.map_style.clone(),
            seed: info.seed,
            city_area: world.match_options().city_area,
            pace: world.pace(),
            curfew: world.curfew_roster().to_owned(),
            cooperative_building: world.match_options().cooperative_building,
            fixed_teams: !world.team_switching(),
            end: world.match_end(),
            ascended_wins: world.open_world().wins.clone(),
            victory,
            players,
            charts,
        }
    }

    /// Whether `p` leads the aspect of [`Aspect::ALL`] at `index`: ranked first while someone
    /// ranks below it (nobody leads when everyone is equal).
    pub fn leads(&self, p: &ReportPlayer, index: usize) -> bool {
        p.ranks[index] == 1 && self.players.iter().any(|q| q.ranks[index] > 1)
    }

    /// The map style's key without its prefix, in words.
    pub fn map_style_name(&self) -> String {
        match self.map_style.rsplit('.').next() {
            Some(name) if !name.is_empty() => name.replace('_', " "),
            _ => "default".to_owned(),
        }
    }

    /// The city area option in words: "limits building" or "building anywhere in the borders".
    pub fn city_area_text(&self) -> &'static str {
        match self.city_area {
            CityArea::LimitsBuilding => "limits building",
            CityArea::Free => "building anywhere in the borders",
        }
    }

    /// The economy pace in words: "gathering 25 % · research speed 25 %".
    pub fn pace_text(&self) -> String {
        format!(
            "gathering {} % · research speed {} %",
            self.pace.gather_rate,
            self.pace.research_speed()
        )
    }

    /// The curfew roster in words (task 184): "mon-fri 22:00-07:00 UTC", or "none".
    pub fn curfew_text(&self) -> String {
        if self.curfew.is_empty() {
            "none".to_owned()
        } else {
            format!("{} UTC", self.curfew)
        }
    }

    /// The cooperative building option in words (task 192): "on" or "off".
    pub fn cooperative_building_text(&self) -> &'static str {
        if self.cooperative_building {
            "on"
        } else {
            "off"
        }
    }

    /// The team switching option in words (task 196): "allowed" or "forbidden".
    pub fn team_switching_text(&self) -> &'static str {
        if self.fixed_teams {
            "forbidden"
        } else {
            "allowed"
        }
    }

    /// The team a player shares with another player (task 195), or none when it plays alone.
    pub fn shared_team(&self, p: &ReportPlayer) -> Option<u32> {
        self.players
            .iter()
            .any(|q| q.id != p.id && q.team == p.team)
            .then_some(p.team)
    }

    /// Whether some players share a team (task 195).
    pub fn has_teams(&self) -> bool {
        self.players.iter().any(|p| self.shared_team(p).is_some())
    }

    /// The players grouped by team (task 195): each team that holds more than one player with
    /// its players, a player alone in its team on its own (`None`); groups in the order of
    /// their best player, players in report order.
    pub fn team_groups(&self) -> Vec<(Option<u32>, Vec<&ReportPlayer>)> {
        let mut groups: Vec<(Option<u32>, Vec<&ReportPlayer>)> = Vec::new();
        for p in &self.players {
            match self.shared_team(p) {
                Some(team) => match groups.iter_mut().find(|(t, _)| *t == Some(team)) {
                    Some((_, members)) => members.push(p),
                    None => groups.push((Some(team), vec![p])),
                },
                None => groups.push((None, vec![p])),
            }
        }
        groups
    }

    /// The teams in words (task 195): "Team 1: Ann (Romans), Bob (Greeks) · Team 2: …"; empty
    /// when nobody shares a team.
    pub fn teams_text(&self) -> String {
        self.team_groups()
            .into_iter()
            .filter_map(|(team, members)| {
                let names: Vec<String> = members.iter().map(|p| p.label()).collect();
                team.map(|team| format!("{}: {}", crate::team_name(team), names.join(", ")))
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// A player's line.
    pub fn player(&self, id: PlayerId) -> Option<&ReportPlayer> {
        self.players.iter().find(|p| p.id == id)
    }

    /// Game ticks as hours, minutes and seconds: "1:02:05" or "02:05".
    pub fn clock(&self, ticks: u64) -> String {
        let seconds = ticks / self.ticks_per_second.max(1);
        let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }

    /// The length of the match: to its end, or to the report's tick.
    pub fn length(&self) -> u64 {
        self.end.map_or(self.tick, |end| end.tick)
    }

    /// One line on why the match ended, for `me` (a player of the report, or nobody).
    pub fn end_line(&self, me: Option<PlayerId>) -> Option<String> {
        let end = self.end?;
        let mine = me.and_then(|id| self.player(id));
        Some(match end.reason {
            EndReason::NoHumanLeft => match mine {
                Some(p) if matches!(p.standing, Standing::Defeated { .. }) => match &p.standing {
                    Standing::Defeated { by: Some(by), .. } => format!(
                        "You were defeated by {}.",
                        self.player(*by)
                            .map_or_else(|| "an enemy".to_owned(), ReportPlayer::label)
                    ),
                    _ => "You were defeated.".to_owned(),
                },
                _ => "No human player is left.".to_owned(),
            },
            EndReason::LastStanding { team } => match mine {
                Some(p) if p.team == team => "Your team is the last standing.".to_owned(),
                _ => format!("Team {team} is the last standing."),
            },
            EndReason::AscendedVictory { player } => match mine {
                Some(p) if p.id == player => {
                    "You have created the stars: an ascended victory.".to_owned()
                }
                _ => format!(
                    "{} has won by ascension.",
                    self.player(player)
                        .map_or_else(|| format!("Player {}", player.0), ReportPlayer::label)
                ),
            },
        })
    }

    /// Who won, for the dialog: the first victory's team, or the last standing team.
    pub fn winner_line(&self) -> Option<String> {
        let team = match (&self.victory, self.end.map(|e| e.reason)) {
            (Some((team, rule, tick)), _) => {
                return Some(format!(
                    "{} won by {} at {}.",
                    self.team_names(*team),
                    rule.replace('_', " "),
                    self.clock(*tick)
                ));
            }
            (None, Some(EndReason::LastStanding { team })) => team,
            (None, Some(EndReason::AscendedVictory { player })) => {
                return Some(format!(
                    "{} won by ascension at {}.",
                    self.player(player)
                        .map_or_else(|| format!("Player {}", player.0), ReportPlayer::label),
                    self.clock(self.length())
                ));
            }
            _ => return None,
        };
        Some(format!("{} remain.", self.team_names(team)))
    }

    fn team_names(&self, team: u32) -> String {
        let names: Vec<String> = self
            .players
            .iter()
            .filter(|p| p.team == team)
            .map(ReportPlayer::label)
            .collect();
        // A team of several is named as the setup named it (task 195).
        if names.len() > 1 {
            format!("{} ({})", crate::team_name(team), names.join(", "))
        } else {
            names.join(", ")
        }
    }

    /// The standing of a player as a word or two.
    pub fn standing_text(&self, p: &ReportPlayer) -> String {
        match &p.standing {
            Standing::Won => "won".to_owned(),
            Standing::Defeated { tick, .. } => format!("defeated at {}", self.clock(*tick)),
            Standing::Ascended => "ascended".to_owned(),
            Standing::Playing => "playing".to_owned(),
        }
    }

    /// The end reason as text.
    pub fn end_text(&self) -> String {
        match self.end.map(|e| e.reason) {
            None => "not ended".to_owned(),
            Some(EndReason::NoHumanLeft) => "no human player is left".to_owned(),
            Some(EndReason::LastStanding { team }) => format!("team {team} is the last standing"),
            Some(EndReason::AscendedVictory { player }) => {
                format!("player {} won by ascension", player.0)
            }
        }
    }

    /// What a cell of the ranking table shows for an aspect.
    pub fn cell(&self, p: &ReportPlayer, aspect: Aspect) -> String {
        match aspect {
            Aspect::Overall => p.score.to_string(),
            Aspect::Military => format!("{} kills, {} lost", p.kills, p.losses),
            Aspect::Economy => format!("{} gathered, {} spent", p.gathered, p.spent),
            Aspect::Expansion => format!(
                "{} cities, {} land",
                p.cities_founded + p.cities_captured,
                p.peak_land
            ),
            Aspect::Technology => {
                format!("{} techs, {} at {}", p.techs, p.age.0, self.clock(p.age.1))
            }
            Aspect::Ascension => p.ascensions.to_string(),
        }
    }

    /// The ranking table and the facts as text (`rom report`).
    pub fn to_text(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        let _ = writeln!(out, "match report at {}", self.clock(self.tick));
        let _ = writeln!(
            out,
            "map style {} · seed {} · city area: {} · {}{}{}{} · length {} · end: {}",
            self.map_style_name(),
            self.seed,
            self.city_area_text(),
            self.pace_text(),
            if self.curfew.is_empty() {
                String::new()
            } else {
                format!(" · curfew: {}", self.curfew_text())
            },
            if self.cooperative_building {
                " · cooperative building"
            } else {
                ""
            },
            if self.fixed_teams {
                " · fixed teams"
            } else {
                ""
            },
            self.clock(self.length()),
            self.end_text()
        );
        let _ = writeln!(
            out,
            "first victory: {}",
            self.victory.as_ref().map_or_else(
                || "none".to_owned(),
                |(team, rule, tick)| format!("team {team}, {rule}, at {}", self.clock(*tick))
            )
        );
        if self.has_teams() {
            let _ = writeln!(out, "teams: {}", self.teams_text());
        }
        let teams = self.has_teams();
        let mut rows = vec![{
            let mut head = vec![
                "player".to_owned(),
                "race".to_owned(),
                "who".to_owned(),
                "standing".to_owned(),
            ];
            if teams {
                head.insert(1, "team".to_owned());
            }
            head.extend(Aspect::ALL.iter().map(|a| a.label().to_owned()));
            head
        }];
        for p in &self.players {
            let mut row = vec![
                format!("{} ({})", p.name, p.nation),
                p.race.clone(),
                if p.human { "human" } else { "computer" }.to_owned(),
                self.standing_text(p),
            ];
            if teams {
                row.insert(
                    1,
                    self.shared_team(p)
                        .map_or_else(|| "-".to_owned(), crate::team_name),
                );
            }
            for (i, aspect) in Aspect::ALL.iter().enumerate() {
                let rank = p.ranks[i];
                let lead = if self.leads(p, i) { "*" } else { "" };
                row.push(format!("{lead}{} {}", ordinal(rank), self.cell(p, *aspect)));
            }
            rows.push(row);
        }
        let widths: Vec<usize> = (0..rows[0].len())
            .map(|c| rows.iter().map(|r| r[c].chars().count()).max().unwrap_or(0))
            .collect();
        for row in rows {
            let line: Vec<String> = row
                .iter()
                .zip(&widths)
                .map(|(cell, w)| format!("{cell:<w$}"))
                .collect();
            let _ = writeln!(out, "{}", line.join(" | ").trim_end());
        }
        let _ = writeln!(out, "cities:");
        for p in &self.players {
            let _ = writeln!(out, "  {}: {}", p.label(), self.cities_text(p));
        }
        out
    }

    /// The cities a player holds, its capital first and marked: "Roma (capital), Ostia"; "none".
    pub fn cities_text(&self, p: &ReportPlayer) -> String {
        let capital = p.capital.as_ref().filter(|c| p.cities.contains(c));
        let mut names: Vec<String> = capital
            .map(|c| format!("{c} (capital)"))
            .into_iter()
            .collect();
        names.extend(p.cities.iter().filter(|c| Some(*c) != capital).cloned());
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    }
}

impl ReportPlayer {
    /// "name (nation)".
    pub fn label(&self) -> String {
        format!("{} ({})", self.name, self.nation)
    }
}

/// 1st, 2nd, 3rd, 4th … 11th, 12th, 13th, 21st.
pub fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// What ranks a player in an aspect: bigger is better, compared in order.
fn key(aspect: Aspect, p: &ReportPlayer) -> [i128; 3] {
    let n = |v: u64| i128::from(v);
    match aspect {
        Aspect::Overall => [i128::from(p.score), 0, 0],
        Aspect::Military => [n(p.kills), -n(p.losses), 0],
        Aspect::Economy => [i128::from(p.gathered), i128::from(p.spent), 0],
        Aspect::Expansion => [n(p.cities_founded + p.cities_captured), n(p.peak_land), 0],
        Aspect::Technology => [n(p.techs), i128::from(p.age_ordinal), -n(p.age.1)],
        Aspect::Ascension => [i128::from(p.ascensions), 0, 0],
    }
}

#[cfg(test)]
mod tests {
    use super::ordinal;

    #[test]
    fn ordinals_read_as_english() {
        let words: Vec<String> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 103, 111]
            .map(ordinal)
            .into();
        assert_eq!(
            words,
            [
                "1st", "2nd", "3rd", "4th", "11th", "12th", "13th", "21st", "22nd", "103rd",
                "111th"
            ]
        );
    }
}
