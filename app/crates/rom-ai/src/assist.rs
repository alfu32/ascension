// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Computer-assisted affairs (task 193): chosen managers of the computer player run for a
//! person's own seat, each switched on and off at any time.
//!
//! - **Civilian affairs:** the economy (workers to resources, training workers), the buildings
//!   (houses, production, storage, gather sites, lost buildings put back; new cities and
//!   colonies only when the person allows) and, when ticked, research and the ages.
//! - **Defense affairs:** the fighters standing at home answer intruders inside the person's
//!   territory and come back when they are gone, never following anyone out of it; raided
//!   towns call up their militia; damaged defences and cities are repaired; towers, batteries,
//!   walls and minefields are built where the computer player would build them.
//!
//! The assistant is a [`Brain`] whose difficulty sets only the pace (thought interval, orders
//! a minute, reaction and decision time); it makes no mistakes on purpose, sees only what the
//! person sees and gets no income bonus. It returns ordinary orders for the person's player,
//! which the host gives like the person's clicks (AGENTS.md hard rule 3). It leaves alone
//! everything the person ordered in the last game minute and everything in a control group,
//! never spends below the person's reserve, and disbands or pulls down nothing.

use crate::{
    AiError, Brain, army,
    brain::{heed_failures, minute_of, reaction_wait, weights_for},
    construction, economy, fortify, militia,
    plan::{Act, Plan, Wish},
    rebuild, research,
    view::{self, View, operational},
};
use rom_rules::{AiDifficulty, DefId, Rules};
use rom_sim::{Command, Entity, EntityId, PlayerId, PlayerStatus, Pos, SimError, SimRng, World};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Repairs started in one thought at most.
const REPAIRS_PER_THOUGHT: usize = 2;
/// How far from the intruders a fighter standing at home is called to answer, milli-tiles.
const ANSWER_REACH: u64 = 60_000;
/// How near the place it was called from a defender counts as back, milli-tiles.
const BACK_SLACK: u64 = 3_000;

/// Which affairs the assistant runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Duties {
    /// The economy and the buildings.
    pub civilian: bool,
    /// Research and the ages too (with `civilian`).
    pub research: bool,
    /// New cities and colonies too (with `civilian`).
    pub cities: bool,
    /// The defence of the person's territory.
    pub defense: bool,
}

impl Duties {
    /// Whether any affair is on.
    pub fn any(self) -> bool {
        self.civilian || self.defense
    }
}

/// A computer assistant for one person's player.
#[derive(Debug, Clone)]
pub struct Assistant {
    brain: Brain,
    profile: String,
    duties: Duties,
    reserve: i64,
    /// Own entities the person gave an order to, with the tick of the last one.
    touched: BTreeMap<u32, u64>,
    /// Defenders sent against intruders, with the place each was called from.
    sent: BTreeMap<u32, Pos>,
    /// The last thought found the town stuck for want of a new city it may not found.
    wants_city: bool,
}

/// The pace a difficulty row gives an assistant: its thought interval, orders a minute,
/// reaction and decision times; no mistakes, no sight through the fog, no income bonus, the
/// whole economy of the profile.
fn pace_of(row: &AiDifficulty) -> AiDifficulty {
    AiDifficulty {
        mistake_pct: 0,
        sees_all: false,
        income_bonus_pct: 0,
        handicap_tech_id: None,
        economy_pct: 100,
        ..row.clone()
    }
}

impl Assistant {
    /// An assistant for `player` playing by `profile` at the pace of `difficulty`, with every
    /// affair off and no reserve; `seed` seeds its random generator.
    pub fn new(
        rules: Arc<Rules>,
        player: PlayerId,
        profile: &str,
        difficulty: &str,
        seed: u64,
    ) -> Result<Self, AiError> {
        let mut brain = Brain::new(rules, player, profile, difficulty, seed)?;
        brain.difficulty = pace_of(&brain.difficulty);
        brain.weights = weights_for(&brain.rules, profile, &brain.difficulty)?;
        Ok(Self {
            brain,
            profile: profile.to_owned(),
            duties: Duties::default(),
            reserve: 0,
            touched: BTreeMap::new(),
            sent: BTreeMap::new(),
            wants_city: false,
        })
    }

    /// The player it assists.
    pub fn player(&self) -> PlayerId {
        self.brain.player
    }

    /// The affairs it runs.
    pub fn duties(&self) -> Duties {
        self.duties
    }

    /// Switches affairs on or off; an affair switched off gives no further order. Nothing it
    /// began is undone.
    pub fn set_duties(&mut self, duties: Duties) {
        if !duties.defense {
            self.sent.clear();
        }
        self.duties = duties;
    }

    /// Key of the difficulty whose pace it keeps.
    pub fn pace(&self) -> &str {
        &self.brain.difficulty.key
    }

    /// Keeps the pace of another difficulty from now on.
    pub fn set_pace(&mut self, difficulty: &str) -> Result<(), AiError> {
        let row = self
            .brain
            .rules
            .ai_difficulties
            .get(difficulty)
            .ok_or_else(|| AiError::UnknownDifficulty(difficulty.into()))?;
        let pace = pace_of(row);
        self.brain.weights = weights_for(&self.brain.rules, &self.profile, &pace)?;
        self.brain.difficulty = pace;
        Ok(())
    }

    /// The amount of every resource it does not spend.
    pub fn reserve(&self) -> i64 {
        self.reserve
    }

    /// Sets the amount of every resource it does not spend.
    pub fn set_reserve(&mut self, amount: i64) {
        self.reserve = amount.max(0);
    }

    /// Whether civilian affairs are stuck for want of a new city the person has not allowed: a
    /// resource has no room for another gather site around the cities (the farms of a town are
    /// limited), and wealth comes only from trade routes between cities or the market.
    pub fn wants_city(&self) -> bool {
        self.wants_city && self.duties.civilian && !self.duties.cities
    }

    /// Activity counters.
    pub fn stats(&self) -> crate::BrainStats {
        self.brain.stats()
    }

    /// Takes note of an order the person gave at `tick`: its executor is left alone for a
    /// game minute.
    pub fn heard(&mut self, command: &Command, tick: u64) {
        if command.player == self.brain.player {
            self.touched.insert(command.executor.0, tick);
        }
    }

    /// What it gives no order to at `tick`: what the person ordered in the last game minute,
    /// and `reserved` (the person's control groups).
    pub fn hands_off(&self, tick: u64, reserved: &BTreeSet<EntityId>) -> BTreeSet<EntityId> {
        let minute = minute_of(&self.brain.rules) as u64;
        self.touched
            .iter()
            .filter(|(_, at)| tick < **at + minute)
            .map(|(id, _)| EntityId(*id))
            .chain(reserved.iter().copied())
            .collect()
    }

    /// Tells it that the simulation accepted one of its orders.
    pub fn accepted(&mut self) {
        self.brain.accepted();
    }

    /// Tells it that the simulation refused one of its orders.
    pub fn rejected(&mut self, command: &Command, error: &SimError, tick: u64) {
        self.brain.rejected(command, error, tick);
    }

    /// Whether it will think at this tick.
    pub fn thinks_at(&self, tick: u64) -> bool {
        self.duties.any() && self.brain.thinks_at(tick)
    }

    /// The orders for this tick, none while every affair is off or between thoughts.
    /// `reserved` are the person's control groups.
    pub fn think(
        &mut self,
        world: &World,
        tick: u64,
        reserved: &BTreeSet<EntityId>,
    ) -> Vec<Command> {
        let minute_ticks = minute_of(&self.brain.rules) as u64;
        self.touched.retain(|_, at| tick < *at + minute_ticks);
        if !self.thinks_at(tick) {
            return Vec::new();
        }
        let hands_off = self.hands_off(tick, reserved);
        let duties = self.duties;
        let reserve = self.reserve;
        let minute = minute_of(world.rules());
        let last_thought = self.brain.begin_thought(tick, minute);
        let me = self.brain.player;
        if !matches!(
            world.player_status(me),
            Some(PlayerStatus::Playing | PlayerStatus::Won)
        ) {
            return Vec::new();
        }
        let Brain {
            catalogue,
            memory,
            weights,
            difficulty: d,
            ..
        } = &mut self.brain;
        let Some(view) = View::new(world, catalogue, me) else {
            return Vec::new();
        };
        memory.stats.thinks += 1;
        let mut rng = SimRng::new(memory.rng);
        let allowed = memory.credit / minute;

        // Its eyes are the person's: what the fog of war shows.
        view::remember(&mut memory.enemies, world, me, false);
        let hurt: BTreeSet<u32> = view
            .cities
            .iter()
            .filter(|c| {
                world
                    .entity(c.id)
                    .is_some_and(|e| memory.city_hp.get(&c.id.0).is_some_and(|hp| e.hp < *hp))
            })
            .map(|c| c.id.0)
            .collect();
        memory.city_hp = view
            .cities
            .iter()
            .filter_map(|c| world.entity(c.id).map(|e| (c.id.0, e.hp)))
            .collect();
        memory.blocked.retain(|_, until| *until > tick);
        heed_failures(world, catalogue, me, memory, last_thought, tick);
        if memory.age != view.age.0 {
            memory.age = view.age.0;
            memory.age_since = tick;
        }
        rebuild::notice(&view, memory);

        let mut plan = Plan::new(view, allowed, memory);
        plan.decision_ticks = d.decision_ticks.max(0) as u64;
        plan.last_thought = last_thought;
        plan.gentle = true;
        plan.view.busy.extend(hands_off.iter().copied());
        plan.hands_off = hands_off;
        // The person's reserve is not there to spend.
        for amount in plan.view.purse.values_mut() {
            *amount -= reserve;
        }

        let mut wishes: Vec<Wish> = Vec::new();
        if duties.defense {
            militia::command(&mut plan, memory, d, &hurt);
            defend(&mut plan, memory, d, &mut self.sent);
            repair(&mut plan);
            fortify::wishes(&plan.view, weights, memory, &mut wishes);
        }
        let mut eco = economy::assess(&plan.view, weights, memory);
        let mut researches = Vec::new();
        let in_age = tick.saturating_sub(memory.age_since);
        let needed = research::wishes(
            &plan.view,
            weights,
            &eco,
            &memory.enemies,
            in_age,
            false,
            &mut researches,
        );
        if duties.civilian {
            economy::wishes(&plan.view, &eco, false, &mut wishes);
            // Traders for the routes between the person's cities: the only wealth there is
            // without the market, which the assistant leaves to the person.
            crate::production::trader_wishes(&plan.view, &mut wishes);
            if duties.research {
                wishes.extend(researches);
            }
            plan.city_terrains = eco.stuck_terrains(&plan.view);
        }
        let mut buildings = Vec::new();
        construction::wishes(&plan.view, weights, &eco, &needed, &mut buildings);
        if duties.civilian {
            economy::unattended_wishes(&plan.view, &eco, memory, &mut buildings);
        }
        rebuild::wishes(&plan.view, weights, &needed, memory, &mut buildings);
        // A resource with no room for another site around the cities (five farms a town)
        // waits for a new city, as does wealth, which only routes between cities bring.
        self.wants_city = duties.civilian
            && !duties.cities
            && eco.stuck()
            && buildings
                .iter()
                .any(|w| affair_of(&plan.view, w.act) == Some(Affair::Cities));
        wishes.extend(
            buildings
                .into_iter()
                .filter(|w| affair_of(&plan.view, w.act).is_some_and(|a| a.on(duties))),
        );
        wishes.sort_by_key(|w| std::cmp::Reverse(w.score));
        for wish in &wishes {
            plan.serve(wish, memory, &mut rng);
        }
        if duties.civilian {
            let pace = economy::pace(d);
            let paced = tick < memory.economy_tick || tick >= memory.economy_tick + pace;
            let unreachable: BTreeSet<u32> = memory
                .unreachable
                .iter()
                .filter(|(_, until)| **until > tick)
                .map(|(id, _)| *id)
                .collect();
            economy::assign(&mut plan, &mut eco, paced, &unreachable);
            economy::update_demand(memory, &plan.shortfall, tick, pace);
        }
        memory.decisions.retain(|_, (_, seen)| *seen == tick);
        memory.credit -= plan.charged * minute;
        memory.stats.orders += plan.out.len() as u64;
        memory.rng = rng.state();
        plan.out
    }
}

/// Which affair a purchase belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Affair {
    /// Buildings and workers.
    Civilian,
    /// Technologies and ages.
    Research,
    /// Cities and colonies.
    Cities,
    /// Towers, batteries, walls and minefields.
    Defense,
}

impl Affair {
    fn on(self, duties: Duties) -> bool {
        match self {
            Affair::Civilian => duties.civilian,
            Affair::Research => duties.civilian && duties.research,
            Affair::Cities => duties.civilian && duties.cities,
            Affair::Defense => duties.defense,
        }
    }
}

/// The affair of a purchase, read from its rows: a city or colony; a building that fights,
/// guards the orbit, holds territory without being a city, or is a wall or a minefield; a
/// technology; anything else is civilian. `None` for what the assistant never buys (soldiers).
fn affair_of(view: &View<'_>, act: Act) -> Option<Affair> {
    let rules = view.rules;
    match act {
        Act::Research(_) => Some(Affair::Research),
        Act::Line(_) | Act::Minefield(_) | Act::Ring(_) => Some(Affair::Defense),
        Act::Train(unit) => {
            (!crate::production::is_military(rules, unit)).then_some(Affair::Civilian)
        }
        Act::Construct(building) => Some(if view.is_city(building) || view.is_colony(building) {
            Affair::Cities
        } else if defensive(view, building) {
            Affair::Defense
        } else {
            Affair::Civilian
        }),
    }
}

/// Whether a building type is a defence: it carries weapons, fires at the orbit, holds
/// territory without being a city (a tower), or is a wall, gate or minefield.
fn defensive(view: &View<'_>, building: DefId) -> bool {
    let rules = view.rules;
    rules.entity_types.get(&building).is_some_and(|et| {
        !et.weapons.is_empty()
            || et.territory.as_ref().is_some_and(|t| !t.is_city)
            || et.fortification.is_some()
            || et.minefield.is_some()
            || view::guards_orbit(rules, building)
    })
}

/// Whether a place is the player's: inside its territory or a city's economic radius.
fn at_home(view: &View<'_>, pos: Pos) -> bool {
    view.world.territory_owner_on_body(
        pos.body,
        pos.face,
        pos.x.div_euclid(1000),
        pos.y.div_euclid(1000),
    ) == Some(view.me)
        || view
            .cities
            .iter()
            .any(|c| c.pos.body == pos.body && view.distance(c.pos, pos) <= c.radius.max(0) as u64)
}

/// Whether a unit is walking or fighting towards a goal of its own.
fn engaged(e: &Entity) -> bool {
    e.orders()
        .iter()
        .any(|o| matches!(o.kind.as_str(), "attack" | "attack_move"))
}

/// The defence of the territory for one thought. Intruders seen inside it, once the reaction
/// time has passed, are met by the fighters standing idle at home within `ANSWER_REACH`, with an
/// attack move to the one nearest a city. A defender that strays out of the territory, and every
/// defender once the intruders are gone, walks back to where it was called from. Fighters away
/// from home, busy with the person's orders or kept by the person are not taken.
fn defend(
    plan: &mut Plan<'_>,
    memory: &mut crate::memory::Memory,
    difficulty: &AiDifficulty,
    sent: &mut BTreeMap<u32, Pos>,
) {
    let tick = plan.view.tick;
    let intruder = army::intruders(&plan.view, memory);
    if intruder.is_some() {
        memory.intruded_since.get_or_insert(tick);
    } else {
        memory.intruded_since = None;
    }
    let answer = intruder.filter(|_| {
        memory
            .intruded_since
            .is_some_and(|since| tick >= since + reaction_wait(difficulty))
    });
    let fighters: Vec<&Entity> = army::fighters(&plan.view)
        .into_iter()
        .filter(|e| !plan.hands_off.contains(&e.id))
        .collect();
    let by_id: BTreeMap<u32, &Entity> = fighters.iter().map(|e| (e.id.0, *e)).collect();
    // Defenders that fell, or that the person took over, are no longer the assistant's.
    sent.retain(|id, _| by_id.contains_key(id));
    let mut orders: Vec<(EntityId, &str, Pos)> = Vec::new();
    match answer {
        Some((at, _)) => {
            let mut called: Vec<&Entity> = fighters
                .iter()
                .copied()
                .filter(|e| {
                    e.pos.body == at.body
                        && at_home(&plan.view, e.pos)
                        && plan.view.distance(e.pos, at) <= ANSWER_REACH
                        && (plan.view.is_idle(e) || sent.contains_key(&e.id.0) && !engaged(e))
                })
                .collect();
            called.sort_by_key(|e| (plan.view.distance(e.pos, at), e.id));
            for e in called {
                sent.entry(e.id.0).or_insert(e.pos);
                orders.push((e.id, "attack_move", at));
            }
            // No one follows an enemy out of the territory.
            for (id, home) in sent.iter() {
                let e = by_id[id];
                if !at_home(&plan.view, e.pos) && !orders.iter().any(|(o, ..)| o.0 == *id) {
                    orders.push((e.id, "move", *home));
                }
            }
        }
        None => {
            for (id, home) in sent.iter() {
                let e = by_id[id];
                let back =
                    e.pos.body == home.body && plan.view.distance(e.pos, *home) <= BACK_SLACK;
                if !back && (plan.view.is_idle(e) || engaged(e)) {
                    orders.push((e.id, "move", *home));
                }
            }
            sent.clear();
        }
    }
    for (id, kind, at) in orders {
        if !plan.order(id, kind, None, None, Some(at)) {
            break;
        }
    }
}

/// Sends builders to mend damaged defences and cities (a city struck down is raised again),
/// `REPAIRS_PER_THOUGHT` at most: the nearest builder on the same body that is not building
/// or mending, an idle one first.
fn repair(plan: &mut Plan<'_>) {
    let view = &plan.view;
    let damaged: Vec<&Entity> = view
        .own
        .iter()
        .copied()
        .filter(|e| {
            e.build_progress.is_none()
                && view.is_building(e.type_id)
                && (e.hp < e.max_hp || e.neutralised)
                && (view.is_city(e.type_id) || defensive(view, e.type_id))
                && !view.tended.contains(&e.id)
                && !view.world.airborne(e.id)
        })
        .collect();
    // Each repair is ordered or the search stops: at most `REPAIRS_PER_THOUGHT` are started.
    for building in damaged.into_iter().take(REPAIRS_PER_THOUGHT) {
        let builder = plan
            .view
            .own
            .iter()
            .filter(|w| {
                let et = &plan.view.rules.entity_types[&w.type_id];
                et.builder.is_some()
                    && et.movement.is_some()
                    && operational(w)
                    && w.container_id.is_none()
                    && w.pos.body == building.pos.body
                    && !plan.view.busy.contains(&w.id)
                    && !w
                        .orders()
                        .iter()
                        .any(|o| matches!(o.kind.as_str(), "construct" | "repair"))
            })
            .min_by_key(|w| {
                (
                    !plan.view.is_idle(w),
                    plan.view.distance(w.pos, building.pos),
                    w.id,
                )
            })
            .map(|w| w.id);
        let Some(builder) = builder else {
            break;
        };
        if !plan.order(builder, "repair", None, Some(building.id), None) {
            break;
        }
    }
}
