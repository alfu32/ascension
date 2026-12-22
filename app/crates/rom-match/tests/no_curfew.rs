// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Task 184: a match of computer players without a curfew roster plays exactly as it did before
//! the curfew existed. The hash was recorded with 0.163.0 and re-pinned in task 205, whose rivers
//! change the map (0xec90_8382_e19e_f879 before), in task 214, whose content and computer
//! player change the match (0xe20c_0329_abde_2bde before), and in task 215, whose new
//! definitions (the space centre and its satellites) change it again (0x7ce6_bd70_243c_4b5a
//! before), and in task 221, whose capital succession (conquest the default, the capital's
//! rows, the computer player's home after its capital) changes it once more
//! (0x8b1b_68c6_f875_0aec before), and in task 227, which removes enemy-territory attrition (no
//! longer hashed per unit) and lets every unit take on what its weapons reach
//! (0xedd3_4b4a_c82c_1a7c before), and in task 235, whose new definitions (the stellarator and
//! its survey research) move later ids (0xeb38_6d2d_6d4d_aa3c before), and in task 257, whose
//! jump inhibitor field researches move them again (0x36c9_ac22_230e_c2d6 before).

use rom_match::{ContentRequest, MapKind, MatchSettings};

/// The state hash this match reaches without a roster (0.163.0's, with rivers since task 205 and
/// the late economy since task 214, the space centre since task 215 and the capital succession
/// since task 221, without attrition since task 227, the stellarator's definitions since task 235,
/// the inhibitor field researches since task 257).
const BEFORE_THE_CURFEW: u64 = 0x6c73_3804_fd1c_f3dd;

#[test]
fn a_computer_match_without_a_roster_keeps_its_hash() {
    let settings = MatchSettings {
        content: ContentRequest {
            seed: 5,
            players: 3,
            ..ContentRequest::default()
        },
        map: MapKind::Flat,
        ai: Some(Vec::new()),
        ..MatchSettings::default()
    };
    let mut leader = settings.build().expect("match").leader();
    for _ in 0..3_000 {
        leader.lead(Vec::new());
    }
    assert_eq!(leader.world().hash(), BEFORE_THE_CURFEW);
}
