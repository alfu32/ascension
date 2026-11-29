// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The curfew as the person sees it (task 184): the HUD's panel and the four cues, both from the
//! roster and this machine's UTC clock (presentation only). The switch itself is the leader's
//! journalled entry; the panel shows the state the match is in.

use rom_match::Roster;
use rom_match::curfew::{Cue, cues_between, panel};
use rom_render::{HudCurfew, HudSnapshot};
use rom_sim::World;

/// Remembers how far this machine's clock has been heard, so each cue plays once.
#[derive(Debug, Default)]
pub struct CurfewWatch {
    roster: Roster,
    heard: Option<i64>,
}

impl CurfewWatch {
    /// Watches the match's roster.
    pub fn new(roster: &Roster) -> Self {
        Self {
            roster: roster.clone(),
            heard: None,
        }
    }

    /// The cues whose moments passed since the last look at `now` (UTC seconds); none at the
    /// first look, so a match opened inside a warning's minute does not announce it late.
    pub fn cues(&mut self, now: i64) -> Vec<Cue> {
        let cues = match self.heard {
            Some(heard) => cues_between(&self.roster, heard, now),
            None => Vec::new(),
        };
        self.heard = Some(self.heard.map_or(now, |heard| heard.max(now)));
        cues
    }
}

/// Puts the curfew panel in the HUD when the match has a roster: the match's state, the
/// roster's times at `now`.
pub fn fill_hud(world: &World, now: i64, hud: &mut HudSnapshot) {
    let Ok(roster) = Roster::parse(world.curfew_roster()) else {
        return;
    };
    hud.curfew = panel(&roster, world.curfew(), now).map(|p| HudCurfew {
        on: p.on,
        text: p.text,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tuesday 2026-11-24 22:00 UTC.
    const START: i64 = 1_795_392_000 + 24 * 3600 + 22 * 3600;

    #[test]
    fn each_cue_plays_once_and_none_at_the_first_look() {
        let roster = Roster::parse("tue 22:00-07:00").unwrap();
        let mut watch = CurfewWatch::new(&roster);
        // Opened inside the warning's minute: nothing is announced late.
        assert!(watch.cues(START - 299).is_empty());
        let mut heard = Vec::new();
        // The loop looks a few times a second; the clock may stand still or step back.
        for at in (START - 299..START + 9 * 3600 + 5).step_by(1) {
            heard.extend(watch.cues(at).into_iter().map(|cue| (at, cue)));
            if at == START + 10 {
                assert!(watch.cues(at - 5).is_empty(), "a clock stepping back");
            }
        }
        let end = START + 9 * 3600;
        assert_eq!(
            heard,
            vec![
                (START, Cue::Started { until: end }),
                (end - 300, Cue::EndsSoon),
                (end, Cue::Ended),
            ]
        );
    }

    #[test]
    fn the_panel_follows_the_match_state_and_the_clock() {
        let roster = Roster::parse("tue 22:00-07:00").unwrap();
        let on = panel(&roster, true, START + 3600).unwrap();
        assert!(on.on);
        assert_eq!(
            on.text,
            "CURFEW · Tue 22:00 – Wed 07:00 UTC · 8 h 0 min left"
        );
        let off = panel(&roster, false, START - 3600).unwrap();
        assert!(!off.on);
        assert_eq!(
            off.text,
            "Next curfew · Tue 22:00 – Wed 07:00 UTC · in 1 h 0 min"
        );
    }
}
