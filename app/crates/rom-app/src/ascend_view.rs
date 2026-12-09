// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The ascension dialog (task 232): once the person's player has ascended it chooses good or
//! evil and one land unit type as its avatar on Empyrean. The dialog stays over the world until
//! the choice is given; the simulation checks it again (`ascend_good`, `ascend_evil`).

use rom_render::{HudAscendChoice, HudAscendDialog, HudSnapshot};
use rom_rules::DefId;
use rom_sim::{Command, EntityId, PlayerId, Side, World};

/// What the person has picked in the dialog so far.
#[derive(Clone, Debug, Default)]
pub struct AscendPick {
    /// The side picked.
    side: Option<Side>,
    /// The avatar picked.
    avatar: Option<DefId>,
    /// The avatars as the dialog showed them last, in button order.
    shown: Vec<DefId>,
    /// The simulation's refusal of the last confirm.
    refusal: Option<String>,
}

/// What a press on the dialog does.
pub enum Press {
    /// A side: 0 good, 1 evil.
    Side(usize),
    /// An avatar by button.
    Avatar(usize),
    /// The confirm button.
    Confirm,
}

impl AscendPick {
    /// Puts the dialog in the HUD while `me` has its side and avatar to choose; forgets the
    /// picks once it has none to choose (a later ascension chooses again).
    pub fn fill(&mut self, world: &World, me: PlayerId, hud: &mut HudSnapshot) {
        if !world.choosing_path(me) {
            if !world.is_ascended(me) {
                *self = Self::default();
            }
            return;
        }
        let rules = world.rules();
        let faction = world.players().find(|p| p.id == me).map(|p| p.faction);
        let avatars = if world.empyrean().is_some() {
            world.avatar_choices(me)
        } else {
            Vec::new()
        };
        if self.avatar.is_some_and(|a| !avatars.contains(&a)) {
            self.avatar = None;
        }
        let side = |s: Side, label: &str, detail: &str| HudAscendChoice {
            label: label.into(),
            detail: detail.into(),
            chosen: self.side == Some(s),
        };
        let choices = avatars
            .iter()
            .map(|id| {
                let et = &rules.entity_types[id];
                let weapon = et
                    .weapons
                    .iter()
                    .map(|w| w.damage * w.shots.max(1))
                    .max()
                    .unwrap_or(0);
                HudAscendChoice {
                    label: faction
                        .map_or_else(String::new, |f| rules.display_name(*id, f).to_owned()),
                    detail: if weapon > 0 {
                        format!("{} hp · {} damage", et.hp, weapon)
                    } else {
                        format!("{} hp · unarmed", et.hp)
                    },
                    chosen: self.avatar == Some(*id),
                }
            })
            .collect();
        let ready = self.side.is_some() && (avatars.is_empty() || self.avatar.is_some());
        let hint = match (&self.refusal, self.side, self.avatar) {
            (Some(why), _, _) => why.clone(),
            (None, None, _) => "Choose a side".to_owned(),
            (None, Some(_), None) if !avatars.is_empty() => "Choose your avatar".to_owned(),
            _ => "Confirm: the choice holds until you descend".to_owned(),
        };
        hud.ascend_dialog = Some(HudAscendDialog {
            title: "THE ASCENSION".into(),
            text: "You have left the material world. Choose your side and the form you take on \
                   Empyrean: only other ascended beings can harm it, the planet heals it, and \
                   if it falls you are defeated."
                .into(),
            sides: vec![
                side(Side::Good, "GOOD", "the path of creation"),
                side(Side::Evil, "EVIL", "the path of ruin"),
            ],
            avatars_heading: if avatars.is_empty() {
                "No Empyrean in this match: no avatar to take".into()
            } else {
                "YOUR AVATAR: A LAND UNIT YOUR PEOPLE COULD TRAIN".into()
            },
            avatars: choices,
            confirm: "ASCEND".into(),
            ready,
            hint,
        });
        self.shown = avatars;
    }

    /// Takes a press on the dialog; on confirm, returns the order that gives the choice.
    pub fn press(&mut self, me: PlayerId, press: Press) -> Option<Command> {
        self.refusal = None;
        match press {
            Press::Side(0) => self.side = Some(Side::Good),
            Press::Side(_) => self.side = Some(Side::Evil),
            Press::Avatar(i) => self.avatar = self.shown.get(i).copied().or(self.avatar),
            Press::Confirm => {
                let side = self.side?;
                if !self.shown.is_empty() && self.avatar.is_none() {
                    return None;
                }
                return Some(Command {
                    player: me,
                    executor: EntityId(0),
                    kind: side.order_kind().into(),
                    subject: self.avatar,
                    target_entity: None,
                    target_pos: None,
                    queue: false,
                    text: None,
                    facing: None,
                });
            }
        }
        None
    }

    /// Keeps the simulation's refusal of the choice for the dialog's hint.
    pub fn refused(&mut self, why: String) {
        self.refusal = Some(why);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_confirm_needs_a_side_and_an_avatar_when_there_are_avatars() {
        let mut pick = AscendPick {
            shown: vec![DefId(7), DefId(9)],
            ..AscendPick::default()
        };
        let me = PlayerId(1);
        assert!(pick.press(me, Press::Confirm).is_none());
        pick.press(me, Press::Side(1));
        assert!(pick.press(me, Press::Confirm).is_none());
        pick.press(me, Press::Avatar(1));
        let order = pick.press(me, Press::Confirm).unwrap();
        assert_eq!(order.kind, rom_sim::ASCEND_EVIL);
        assert_eq!(order.subject, Some(DefId(9)));
        // Without Empyrean a side is enough.
        let mut alone = AscendPick::default();
        alone.press(me, Press::Side(0));
        let order = alone.press(me, Press::Confirm).unwrap();
        assert_eq!(
            (order.kind.as_str(), order.subject),
            (rom_sim::ASCEND_GOOD, None)
        );
    }
}
