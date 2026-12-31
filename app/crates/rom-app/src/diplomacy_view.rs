// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The DIPLOMACY panel (task 196): the button beside the clock opens it where the rankings
//! stand. It lists the requests to join the person's team, with ACCEPT and DECLINE; the
//! person's team, with LEAVE; any truce with former teammates; and the other teams, each with
//! ASK TO JOIN. Every edition shows all of it (docs/editions.md). A button gives the person's
//! ordinary order; the simulation decides.

use crate::ascension_view::{clock, colour_of, player_name};
use rom_render::{HudDiplomacy, HudDiplomacyLine};
use rom_sim::{
    ACCEPT_TEAM, Command, DECLINE_TEAM, EntityId, LEAVE_TEAM, MAX_TEAMS, PlayerId, PlayerStatus,
    REQUEST_TEAM, World,
};

const MUTED: [u8; 4] = [151, 165, 177, 255];
const WHITE: [u8; 4] = [242, 242, 242, 255];
const AMBER: [u8; 4] = [255, 196, 92, 255];

/// What a button of the panel does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiplomacyAction {
    /// Ask to join this team.
    Ask(u32),
    /// Bring this player into the person's team.
    Accept(PlayerId),
    /// Decline this player's request.
    Decline(PlayerId),
    /// Leave the person's team.
    Leave,
}

impl DiplomacyAction {
    /// The person's order.
    pub fn command(&self, me: PlayerId) -> Command {
        let (kind, text) = match self {
            Self::Ask(team) => (REQUEST_TEAM, Some(team.to_string())),
            Self::Accept(player) => (ACCEPT_TEAM, Some(player.0.to_string())),
            Self::Decline(player) => (DECLINE_TEAM, Some(player.0.to_string())),
            Self::Leave => (LEAVE_TEAM, None),
        };
        Command {
            player: me,
            executor: EntityId(0),
            kind: kind.into(),
            subject: None,
            target_entity: None,
            target_pos: None,
            queue: false,
            text,
            facing: None,
        }
    }

    /// The event line once the order is given.
    pub fn given(&self, world: &World, me: PlayerId) -> String {
        match self {
            Self::Ask(team) => format!("You asked to join {}", team_label(world, me, *team)),
            Self::Accept(player) => {
                format!("{} joins your team", player_name(world, me, *player))
            }
            Self::Decline(player) => format!(
                "You declined the request of {}",
                player_name(world, me, *player)
            ),
            Self::Leave => "You left your team".to_owned(),
        }
    }
}

/// The panel on the simulation thread: open or not, and what each button shown last does.
#[derive(Debug, Default)]
pub struct DiplomacyState {
    /// Whether the person has it open.
    pub open: bool,
    /// The action of each button, in panel order.
    pub actions: Vec<DiplomacyAction>,
    /// The first line shown when they do not all fit (task 262).
    pub start: usize,
}

/// Whether a player still plays: may ask, answer and leave.
fn plays(world: &World, player: PlayerId) -> bool {
    matches!(
        world.player_status(player),
        Some(PlayerStatus::Playing | PlayerStatus::Won)
    )
}

/// The players of a team who still play, in id order.
fn members(world: &World, team: u32) -> Vec<PlayerId> {
    world
        .team_members(team)
        .into_iter()
        .filter(|p| plays(world, *p))
        .collect()
}

/// A team as the panel names it: "Team 2" for a team the setup offers, the names of its
/// players for a team of its own.
fn team_label(world: &World, me: PlayerId, team: u32) -> String {
    let names: Vec<String> = members(world, team)
        .into_iter()
        .map(|p| player_name(world, me, p))
        .collect();
    let names = if names.is_empty() {
        "nobody".to_owned()
    } else {
        names.join(", ")
    };
    if (1..=MAX_TEAMS).contains(&team) {
        format!("Team {team}: {names}")
    } else {
        names
    }
}

fn line(text: String, colour: [u8; 4], buttons: &[&str]) -> HudDiplomacyLine {
    HudDiplomacyLine {
        text,
        colour,
        heading: false,
        buttons: buttons.iter().map(|b| (*b).to_owned()).collect(),
    }
}

fn heading(text: &str) -> HudDiplomacyLine {
    HudDiplomacyLine {
        text: text.to_owned(),
        colour: WHITE,
        heading: true,
        buttons: Vec::new(),
    }
}

/// The panel for `me`, and the action of each of its buttons in order.
pub fn panel(world: &World, me: PlayerId) -> (HudDiplomacy, Vec<DiplomacyAction>) {
    let mut lines = Vec::new();
    let mut actions = Vec::new();
    let switching = world.team_switching();
    let active = plays(world, me);
    if !switching {
        lines.push(line(
            "Teams are fixed for this match".to_owned(),
            MUTED,
            &[],
        ));
    } else if !active {
        lines.push(line(
            "Only players in the match switch teams".to_owned(),
            MUTED,
            &[],
        ));
    }
    let can = switching && active;
    // Requests to the person's team.
    let requests = world.team_requests_to(me);
    if !requests.is_empty() {
        lines.push(heading("REQUESTS TO YOUR TEAM"));
        for request in requests {
            let left = (request.tick + world.team_request_ticks()).saturating_sub(world.tick());
            lines.push(line(
                format!(
                    "{} asks to join · {}",
                    player_name(world, me, request.player),
                    clock(world, left)
                ),
                colour_of(request.player),
                &["ACCEPT", "DECLINE"],
            ));
            actions.push(DiplomacyAction::Accept(request.player));
            actions.push(DiplomacyAction::Decline(request.player));
        }
    }
    // The person's team.
    let Some(mine) = world.team_of(me) else {
        return (
            HudDiplomacy {
                lines,
                ..HudDiplomacy::default()
            },
            actions,
        );
    };
    lines.push(heading("YOUR TEAM"));
    let leave = can && world.can_leave_team(me);
    lines.push(line(
        team_label(world, me, mine),
        colour_of(me),
        if leave { &["LEAVE"] } else { &[] },
    ));
    if leave {
        actions.push(DiplomacyAction::Leave);
    }
    let asked = world.team_request_of(me);
    if let Some(request) = asked {
        let left = (request.tick + world.team_request_ticks()).saturating_sub(world.tick());
        lines.push(line(
            format!(
                "You asked to join {} · {}",
                team_label(world, me, request.team),
                clock(world, left)
            ),
            AMBER,
            &[],
        ));
    }
    // Former teammates while the grace time runs.
    for p in world
        .players()
        .filter(|p| p.id != PlayerId(0) && p.id != me)
    {
        if let Some(until) = world.grace_until(me, p.id) {
            lines.push(line(
                format!(
                    "Truce with {}: {}",
                    player_name(world, me, p.id),
                    clock(world, until.saturating_sub(world.tick()))
                ),
                AMBER,
                &[],
            ));
        }
    }
    // The other teams, in the order of their first player.
    let mut others: Vec<u32> = Vec::new();
    for p in world
        .players()
        .filter(|p| p.id != PlayerId(0) && p.team != mine)
    {
        if plays(world, p.id) && !others.contains(&p.team) {
            others.push(p.team);
        }
    }
    if !others.is_empty() {
        lines.push(heading("OTHER TEAMS"));
    }
    for team in others {
        let first = members(world, team).first().copied().unwrap_or(me);
        let pending = asked.is_some_and(|r| r.team == team);
        let text = if pending {
            format!("{} · asked", team_label(world, me, team))
        } else {
            team_label(world, me, team)
        };
        if can && !pending {
            lines.push(line(text, colour_of(first), &["ASK TO JOIN"]));
            actions.push(DiplomacyAction::Ask(team));
        } else {
            lines.push(line(text, colour_of(first), &[]));
        }
    }
    (
        HudDiplomacy {
            lines,
            ..HudDiplomacy::default()
        },
        actions,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_give_the_persons_orders() {
        let me = PlayerId(1);
        let ask = DiplomacyAction::Ask(3).command(me);
        assert_eq!(
            (ask.kind.as_str(), ask.text.as_deref()),
            ("request_team", Some("3"))
        );
        assert_eq!(ask.executor, EntityId(0));
        let accept = DiplomacyAction::Accept(PlayerId(4)).command(me);
        assert_eq!(
            (accept.kind.as_str(), accept.text.as_deref()),
            ("accept_team", Some("4"))
        );
        let decline = DiplomacyAction::Decline(PlayerId(4)).command(me);
        assert_eq!(decline.kind, "decline_team");
        let leave = DiplomacyAction::Leave.command(me);
        assert_eq!((leave.kind.as_str(), leave.text), ("leave_team", None));
    }
}
