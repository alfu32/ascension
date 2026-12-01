// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Teams chosen at setup (task 195): a team for each seat, or none.
//!
//! A choice is a number per player in player order: 0 for none (a team of one, the default),
//! otherwise a team from 1 to [`MAX_TEAMS`]. When nobody chose a team every player keeps the
//! team setup gives it (its own id), so such a match is the match of before. Otherwise the
//! simulation's team of a player is its chosen number, and a player without one gets
//! `MAX_TEAMS + id`, a team of its own that no choice can name. Teammates are allies
//! (`World::allied`): they share vision, do not harm each other and win together.

use std::collections::BTreeMap;

use rom_sim::{PlayerId, World};

/// The most teams a setup offers; the simulation gives a player who leaves its team during the
/// match the team of one setup would (task 196).
pub use rom_sim::MAX_TEAMS;

/// Checks a setup's choices for a match of `players` players: at most one per player, each
/// none or a team from 1 to [`MAX_TEAMS`].
pub fn check_teams(choices: &[u32], players: u32) -> Result<(), String> {
    if choices.len() > players as usize {
        return Err(format!(
            "teams names {} players but the match has {players}",
            choices.len()
        ));
    }
    if let Some(bad) = choices.iter().find(|t| **t > MAX_TEAMS) {
        return Err(format!(
            "team {bad}: a team is none or a number from 1 to {MAX_TEAMS}"
        ));
    }
    Ok(())
}

/// Whether any player chose a team.
pub fn any_team(choices: &[u32]) -> bool {
    choices.iter().any(|t| *t > 0)
}

/// The simulation team of every player of a match of `players` players from the choices,
/// in player order; empty when nobody chose a team (every player keeps its own).
pub fn team_values(choices: &[u32], players: u32) -> Result<Vec<(PlayerId, u32)>, String> {
    check_teams(choices, players)?;
    if !any_team(choices) {
        return Ok(Vec::new());
    }
    Ok((1..=players)
        .map(|id| {
            let chosen = choices.get(id as usize - 1).copied().unwrap_or(0);
            let team = if chosen > 0 { chosen } else { MAX_TEAMS + id };
            (PlayerId(id), team)
        })
        .collect())
}

/// Puts the players of a world not yet started in the teams the setup chose.
pub fn apply_teams(world: &mut World, choices: &[u32]) -> Result<(), String> {
    let players = world.players().filter(|p| p.id != PlayerId(0)).count() as u32;
    for (player, team) in team_values(choices, players)? {
        world
            .set_team_for_setup(player, team)
            .map_err(|error| format!("team of player {}: {error}", player.0))?;
    }
    Ok(())
}

/// Reads a team list as the command line spells it: comma-separated, `-` or `0` (or nothing)
/// for none, otherwise a team number; `none` or blank for no teams at all. Trailing nones are
/// dropped.
pub fn parse_teams(text: &str) -> Result<Vec<u32>, String> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("none") {
        return Ok(Vec::new());
    }
    let mut teams = text
        .split(',')
        .map(|word| match word.trim() {
            "" | "-" | "0" => Ok(0),
            word => word
                .parse::<u32>()
                .ok()
                .filter(|t| (1..=MAX_TEAMS).contains(t))
                .ok_or_else(|| {
                    format!("team {word:?}: - for none or a number from 1 to {MAX_TEAMS}")
                }),
        })
        .collect::<Result<Vec<_>, _>>()?;
    while teams.last() == Some(&0) {
        teams.pop();
    }
    Ok(teams)
}

/// A team list as [`parse_teams`] reads it: `1,2,-,2`; empty for none.
pub fn teams_text(choices: &[u32]) -> String {
    if !any_team(choices) {
        return String::new();
    }
    let mut list: Vec<u32> = choices.to_vec();
    while list.last() == Some(&0) {
        list.pop();
    }
    list.iter()
        .map(|t| {
            if *t == 0 {
                "-".to_owned()
            } else {
                t.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The teams of a world that hold more than one player (nature left out): each team and its
/// players in id order, teams in the order of their first player. A player alone in its team
/// is in none of them.
pub fn shared_teams(world: &World) -> Vec<(u32, Vec<PlayerId>)> {
    let mut by_team: BTreeMap<u32, Vec<PlayerId>> = BTreeMap::new();
    for p in world.players().filter(|p| p.id != PlayerId(0)) {
        by_team.entry(p.team).or_default().push(p.id);
    }
    let mut teams: Vec<(u32, Vec<PlayerId>)> = by_team
        .into_iter()
        .filter(|(_, members)| members.len() > 1)
        .collect();
    teams.sort_by_key(|(_, members)| members[0]);
    teams
}

/// A team's name as the screens show it: "Team 2".
pub fn team_name(team: u32) -> String {
    format!("Team {team}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_parse_spell_and_map_to_simulation_teams() {
        assert_eq!(parse_teams("").unwrap(), Vec::<u32>::new());
        assert_eq!(parse_teams("none").unwrap(), Vec::<u32>::new());
        assert_eq!(parse_teams("1, 2,-,2,0,-").unwrap(), vec![1, 2, 0, 2]);
        assert!(parse_teams("5").is_err());
        assert!(parse_teams("one").is_err());
        assert_eq!(teams_text(&[1, 2, 0, 2, 0]), "1,2,-,2");
        assert_eq!(teams_text(&[0, 0]), "");
        assert_eq!(parse_teams(&teams_text(&[0, 3, 1])).unwrap(), vec![0, 3, 1]);
        // Nobody chose: every player keeps its own team.
        assert!(team_values(&[], 4).unwrap().is_empty());
        assert!(team_values(&[0, 0], 4).unwrap().is_empty());
        // Chosen teams keep their number; the others are alone, out of reach of any choice.
        assert_eq!(
            team_values(&[1, 2, 0, 2], 5).unwrap(),
            vec![
                (PlayerId(1), 1),
                (PlayerId(2), 2),
                (PlayerId(3), 7),
                (PlayerId(4), 2),
                (PlayerId(5), 9),
            ]
        );
        assert!(team_values(&[1, 1, 1], 2).is_err());
        assert!(check_teams(&[5], 2).is_err());
        assert_eq!(team_name(2), "Team 2");
    }
}
