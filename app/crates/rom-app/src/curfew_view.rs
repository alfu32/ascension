// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The curfew as the person sees it (task 184): the HUD's panel and the four cues, both from the
//! roster and this machine's UTC clock (presentation only). The switch itself is the leader's
//! journalled entry; the panel shows the state the match is in.

use rom_match::Roster;
use rom_match::curfew::{Cue, cues_between, panel};
use rom_render::{HudCurfew, HudSnapshot};
use rom_sim::World;

/// Remembers the roster whose cues it plays and how far this machine's clock has been heard, so
/// each cue plays once.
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

    /// The cues of the roster in force in the world (`roster`, its text as the world keeps it)
    /// whose moments passed since the last look at `now` (UTC seconds). None at the first look,
    /// so a match opened inside a warning's minute does not announce it late. A roster the
    /// operator changed during play (task 188) replaces the schedule from this look on: nothing
    /// is announced at that look, and no moment before it plays, of the old roster or the new.
    pub fn cues(&mut self, roster: &str, now: i64) -> Vec<Cue> {
        let changed = roster != self.roster.text();
        if changed {
            // The world only holds rosters that read; one that does not is no curfew.
            self.roster = Roster::parse(roster).unwrap_or_default();
        }
        let cues = match self.heard {
            Some(heard) if !changed => cues_between(&self.roster, heard, now),
            _ => Vec::new(),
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
        let text = "tue 22:00-07:00";
        let roster = Roster::parse(text).unwrap();
        let mut watch = CurfewWatch::new(&roster);
        // Opened inside the warning's minute: nothing is announced late.
        assert!(watch.cues(text, START - 299).is_empty());
        let mut heard = Vec::new();
        // The loop looks a few times a second; the clock may stand still or step back.
        for at in (START - 299..START + 9 * 3600 + 5).step_by(1) {
            heard.extend(watch.cues(text, at).into_iter().map(|cue| (at, cue)));
            if at == START + 10 {
                assert!(watch.cues(text, at - 5).is_empty(), "a clock stepping back");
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

    /// The cues heard looking once a second from `from` to `to` while the world's roster is
    /// `roster_at(at)`.
    fn listen(
        watch: &mut CurfewWatch,
        from: i64,
        to: i64,
        roster_at: impl Fn(i64) -> &'static str,
    ) -> Vec<(i64, Cue)> {
        let mut heard = Vec::new();
        for at in from..to {
            heard.extend(watch.cues(roster_at(at), at).into_iter().map(|c| (at, c)));
        }
        heard
    }

    #[test]
    fn a_roster_changed_mid_match_gives_its_cues_and_none_of_the_old() {
        // Task 188. The match starts with "tue 22:00-07:00"; at 21:50 the operator puts
        // "tue 23:00-01:00" in force. The old roster's warning (21:55) and start (22:00) never
        // play; the new one's four cues do.
        let old = "tue 22:00-07:00";
        let new = "tue 23:00-01:00";
        let change = START - 600;
        let mut watch = CurfewWatch::new(&Roster::parse(old).unwrap());
        let heard = listen(&mut watch, START - 900, START + 4 * 3600, |at| {
            if at < change { old } else { new }
        });
        let (eleven, one) = (START + 3600, START + 3 * 3600);
        assert_eq!(
            heard,
            vec![
                (eleven - 300, Cue::StartsSoon),
                (eleven, Cue::Started { until: one }),
                (one - 300, Cue::EndsSoon),
                (one, Cue::Ended),
            ]
        );
        // A roster put in force inside one of its periods (22:02, in "tue 21:00-23:00")
        // announces no start that has passed: the panel shows it; its end's cues play.
        let mut watch = CurfewWatch::new(&Roster::default());
        let heard = listen(&mut watch, START - 60, START + 3601, |at| {
            if at < START + 120 {
                ""
            } else {
                "tue 21:00-23:00"
            }
        });
        assert_eq!(
            heard,
            vec![
                (START + 3600 - 300, Cue::EndsSoon),
                (START + 3600, Cue::Ended)
            ]
        );
    }

    #[test]
    fn a_match_without_a_roster_gets_cues_once_one_arrives() {
        let mut watch = CurfewWatch::new(&Roster::default());
        let heard = listen(&mut watch, START - 3600, START + 2 * 3600, |at| {
            if at < START - 1800 {
                ""
            } else {
                "tue 22:00-23:00"
            }
        });
        let end = START + 3600;
        assert_eq!(
            heard,
            vec![
                (START - 300, Cue::StartsSoon),
                (START, Cue::Started { until: end }),
                (end - 300, Cue::EndsSoon),
                (end, Cue::Ended),
            ]
        );
        // Emptied again: no more cues.
        let quiet = listen(&mut watch, START + 2 * 3600, START + 26 * 3600, |_| "");
        assert!(quiet.is_empty(), "{quiet:?}");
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
