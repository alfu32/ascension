// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! What the person sees of the ascension (task 76): the event lines when a player starts the
//! project, ascends or descends, the countdowns at the top of the screen, on the star map and in
//! the diplomacy tab, the notice to the last material power, and the celestial home's panel with
//! its residents and the chat channel of the ascended players (computer players included).
//!
//! The chat is the application's, not the simulation's: like a chat between people, it changes
//! nothing in the match. Its log lives here (see `chat.rs`) and a save keeps it beside the
//! match settings, outside the simulation state and its hash.

use std::collections::{BTreeMap, BTreeSet};

use rom_ai::ChatTopic;
use rom_render::{CountdownView, HudPanel, HudSnapshot, ResidenceSide, ResidenceView, owner_color};
use rom_rules::BodyKind;
use rom_sim::{PlayerId, PlayerStatus, World};

use crate::chat::{self, Channel, ChatInput, ChatLine, ChatLog, ChatSink};

/// The name a player goes by in the event line, the diplomacy tab and the chat.
pub fn player_name(world: &World, me: PlayerId, id: PlayerId) -> String {
    if id == me {
        return "You".to_owned();
    }
    world.players().find(|p| p.id == id).map_or_else(
        || format!("Player {}", id.0),
        |p| format!("{} ({})", world.rules().def(p.faction).name, id.0),
    )
}

/// A player's colour, opaque.
pub fn colour_of(id: PlayerId) -> [u8; 4] {
    let [r, g, b] = owner_color(u8::try_from(id.0).unwrap_or(u8::MAX))
        .map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8);
    [r, g, b, 255]
}

/// Game ticks as minutes and seconds, "04:10".
pub fn clock(world: &World, ticks: u64) -> String {
    let rate = world
        .rules()
        .constant("sim.ticks_per_second")
        .unwrap_or(20)
        .max(1) as u64;
    let seconds = ticks.div_ceil(rate);
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

/// The celestial home's system, if the universe has one.
pub fn celestial_system(world: &World) -> Option<u32> {
    world
        .bodies()
        .iter()
        .find(|b| b.kind == BodyKind::BlackHole)
        .map(|b| b.system)
}

/// "Your ascension" or "Ascension of Romans (2)".
fn project_name(world: &World, me: PlayerId, player: PlayerId) -> String {
    if player == me {
        "Your ascension".to_owned()
    } else {
        format!("Ascension of {}", player_name(world, me, player))
    }
}

/// The ascensions under way, for the star map: beside the system of each library.
pub fn countdowns(world: &World, me: PlayerId) -> Vec<CountdownView> {
    let mut out: Vec<CountdownView> = world
        .ascension_projects()
        .into_iter()
        .filter_map(|p| {
            let library = world.entity(p.library)?;
            let system = world.body(library.pos.body)?.system;
            Some(CountdownView {
                system,
                owner: u8::try_from(p.player.0).unwrap_or(u8::MAX),
                text: format!(
                    "{} {}",
                    project_name(world, me, p.player),
                    clock(world, p.remaining())
                ),
            })
        })
        .collect();
    out.extend(destruction_traces(world, me));
    out
}

/// Game ticks a destruction stays written on the star map (task 234): two game minutes.
pub const TRACE_TICKS: u64 = 2400;

/// The traces of the evil's recent destructions on the star map (task 234), beside the system
/// where each happened (a destroyed system stays on the map, dark): what was destroyed and by
/// whom, in the destroyer's colour.
pub fn destruction_traces(world: &World, me: PlayerId) -> Vec<CountdownView> {
    let recent = |tick: u64| world.tick() < tick + TRACE_TICKS;
    let trace = |system: u32, by: PlayerId, what: String| CountdownView {
        system,
        owner: u8::try_from(by.0).unwrap_or(u8::MAX),
        text: format!("{what} destroyed by {}", player_name(world, me, by)),
    };
    let mut out = Vec::new();
    for (_, city) in world.destroyed_cities().filter(|(_, c)| recent(c.tick)) {
        if let Some(info) = world.body(city.pos.body) {
            out.push(trace(info.system, city.by, format!("City {}", city.name)));
        }
    }
    for (_, body) in world
        .destroyed_bodies()
        .filter(|(_, b)| b.target && recent(b.tick))
    {
        out.push(trace(body.system, body.by, body.name.clone()));
    }
    for (id, system) in world.destroyed_systems().filter(|(_, s)| recent(s.tick)) {
        out.push(trace(id, system.by, format!("System {}", system.name)));
    }
    out
}

/// The ascended players living on the celestial home, by player.
pub fn residences(world: &World, me: PlayerId) -> Vec<ResidenceView> {
    world
        .players()
        .filter(|p| world.is_ascended(p.id))
        .map(|p| ResidenceView {
            owner: u8::try_from(p.id.0).unwrap_or(u8::MAX),
            name: player_name(world, me, p.id),
            side: world.side(p.id).map(|side| match side {
                rom_sim::Side::Good => ResidenceSide::Good,
                rom_sim::Side::Evil => ResidenceSide::Evil,
            }),
        })
        .collect()
}

/// What changed of the ascension since the last look, and the chat of the celestial home.
#[derive(Debug)]
pub struct AscensionView {
    started: bool,
    /// Projects under way: player and the tick each was ordered.
    projects: BTreeSet<(PlayerId, u64)>,
    ascended: BTreeSet<PlayerId>,
    standing: Option<u32>,
    /// Bodies brought to life (task 77).
    living: BTreeSet<rom_sim::BodyId>,
    /// Times each living body was generated at random, as last seen (task 258).
    generations: BTreeMap<rom_sim::BodyId, u64>,
    /// Who held each resource body at the last look.
    claims: BTreeMap<rom_sim::BodyId, PlayerId>,
    /// Players whose avatar stood at the last look (task 232).
    avatars: BTreeSet<PlayerId>,
    /// Bodies and stars created (task 233).
    created: (BTreeSet<rom_sim::BodyId>, BTreeSet<u32>),
    /// The powers of the ascended open at the last look: (player, 1 bodies / 2 stars of the
    /// good, 3 planets / 4 systems of the evil).
    powers: BTreeSet<(PlayerId, u8)>,
    /// Cities, bodies and systems destroyed (task 234).
    destroyed: (
        BTreeSet<rom_sim::EntityId>,
        BTreeSet<rom_sim::BodyId>,
        BTreeSet<u32>,
    ),
    /// Whether the match had ended at the last look.
    ended: bool,
    /// The stellarators and their links at the last look (task 235).
    stellarators: crate::stellarator_view::LinkWatch,
    /// The players a computer plays: they speak in the channel.
    computers: BTreeSet<PlayerId>,
    /// Every line the person has seen, oldest first.
    chat: ChatLog,
    /// The keyboard side of the chat, as the window left it.
    pub input: ChatInput,
    /// The person's player.
    me: PlayerId,
}

impl AscensionView {
    /// A view of a match whose `computers` speak for themselves in the channel.
    pub fn new(computers: BTreeSet<PlayerId>, me: PlayerId) -> Self {
        Self {
            started: false,
            projects: BTreeSet::new(),
            ascended: BTreeSet::new(),
            standing: None,
            living: BTreeSet::new(),
            generations: BTreeMap::new(),
            claims: BTreeMap::new(),
            avatars: BTreeSet::new(),
            created: (BTreeSet::new(), BTreeSet::new()),
            powers: BTreeSet::new(),
            destroyed: Default::default(),
            ended: false,
            stellarators: Default::default(),
            computers,
            chat: ChatLog::for_player(me),
            input: ChatInput::default(),
            me,
        }
    }

    /// The lines the person has seen, oldest first.
    pub fn chat(&self) -> &[ChatLine] {
        self.chat.lines()
    }

    /// The log, to save.
    pub fn log(&self) -> &ChatLog {
        &self.chat
    }

    /// Takes back the log a save kept.
    pub fn restore(&mut self, log: ChatLog) {
        self.chat = log.with_player(self.me);
    }

    /// A line the application speaks into the celestial channel (computer players).
    fn post(&mut self, world: &World, player: PlayerId, text: impl AsRef<str>) {
        chat::deliver(
            world,
            &mut self.chat,
            player,
            Channel::Celestial,
            text.as_ref(),
        );
    }

    /// The person's line to `channel`. Only the celestial channel gets an answer, from the first
    /// ascended computer player. Returns whether it was sent.
    pub fn say(&mut self, world: &World, channel: Channel, text: &str) -> bool {
        self.say_with(world, channel, text, None)
    }

    /// [`Self::say`], also handing the line to `sink` (network play relays it there).
    pub fn say_with(
        &mut self,
        world: &World,
        channel: Channel,
        text: &str,
        sink: Option<&mut dyn ChatSink>,
    ) -> bool {
        if !chat::send(world, &mut self.chat, self.me, channel, text) {
            return false;
        }
        if let Some(sink) = sink {
            chat::send(world, sink, self.me, channel, text);
        }
        if channel == Channel::Celestial
            && let Some(&other) = self.computers.iter().find(|id| world.is_ascended(**id))
        {
            self.post(
                world,
                other,
                rom_ai::chat_line(other, ChatTopic::Reply, world.tick()),
            );
        }
        true
    }

    /// A line arriving from another player, as the network will deliver it.
    pub fn hear(&mut self, world: &World, from: PlayerId, channel: Channel, text: &str) {
        chat::deliver(world, &mut self.chat, from, channel, text);
    }

    /// Event lines for what changed since the last call (the first call only remembers); the
    /// computer players' lines go to the channel.
    pub fn update(&mut self, world: &World) -> Vec<String> {
        let mut lines = Vec::new();
        let projects: BTreeMap<(PlayerId, u64), u64> = world
            .ascension_projects()
            .into_iter()
            .map(|p| ((p.player, p.issued), p.remaining()))
            .collect();
        let ascended: BTreeSet<PlayerId> = world
            .players()
            .filter(|p| world.is_ascended(p.id))
            .map(|p| p.id)
            .collect();
        let standing = world.last_standing();
        if self.started {
            for (&(player, _), &left) in &projects {
                if self.projects.iter().any(|(p, _)| *p == player) {
                    continue;
                }
                lines.push(if player == self.me {
                    format!(
                        "You have begun the Ascension: {} left. Every player is told; hold your library",
                        clock(world, left)
                    )
                } else {
                    format!(
                        "{} has begun the Ascension: {} left. Defeat them first to stop it",
                        player_name(world, self.me, player),
                        clock(world, left)
                    )
                });
            }
            for &(player, _) in &self.projects {
                if projects.keys().any(|(p, _)| *p == player) || ascended.contains(&player) {
                    continue;
                }
                let name = player_name(world, self.me, player);
                lines.push(match world.player_status(player) {
                    Some(PlayerStatus::Defeated) => {
                        format!("{name} fell before the Ascension was complete")
                    }
                    _ => format!("The Ascension of {name} was stopped"),
                });
            }
            let arrived: Vec<PlayerId> = ascended.difference(&self.ascended).copied().collect();
            let left: Vec<PlayerId> = self.ascended.difference(&ascended).copied().collect();
            for player in arrived {
                lines.push(if player == self.me {
                    "You have ascended: your possessions left the material plane. Explore freely; \
                     Descend from the command panel when you wish"
                        .to_owned()
                } else {
                    format!(
                        "{} has ascended and left the material plane",
                        player_name(world, self.me, player)
                    )
                });
                if self.computers.contains(&player) {
                    let line = rom_ai::chat_line(player, ChatTopic::Arrived, world.tick());
                    self.post(world, player, line);
                }
                let greeters: Vec<PlayerId> = self
                    .computers
                    .iter()
                    .copied()
                    .filter(|id| *id != player && self.ascended.contains(id))
                    .collect();
                for greeter in greeters {
                    let line = rom_ai::chat_line(greeter, ChatTopic::Welcome, world.tick());
                    self.post(world, greeter, line);
                }
            }
            for player in left {
                let planet = world
                    .home_body(player)
                    .and_then(|b| world.body(b))
                    .map_or_else(|| "the ground".to_owned(), |b| b.name.clone());
                lines.push(if player == self.me {
                    format!("You have descended on {planet}: a city, citizens and the first age")
                } else {
                    format!(
                        "{} has descended on {planet}",
                        player_name(world, self.me, player)
                    )
                });
                if self.computers.contains(&player) {
                    let line = rom_ai::chat_line(player, ChatTopic::Farewell, world.tick());
                    self.post(world, player, line);
                }
            }
            if standing.is_some() && standing != self.standing {
                let team = world.players().find(|p| p.id == self.me).map(|p| p.team);
                // First, so the news of an ascension or a descent stays on the event line.
                lines.insert(
                    0,
                    if standing == team {
                        "Every rival is defeated or ascended: you are the last material power. The \
                     match goes on: keep playing, ascend at the library, or leave"
                            .to_owned()
                    } else {
                        let names: Vec<String> = world
                            .players()
                            .filter(|p| p.id != PlayerId(0) && Some(p.team) == standing)
                            .map(|p| player_name(world, self.me, p.id))
                            .collect();
                        format!("{} remain the last material power", names.join(", "))
                    },
                );
            }
        }
        // Task 77: a moon or asteroid brought to life; whoever held it is told.
        let living: BTreeSet<rom_sim::BodyId> = world.living_bodies().map(|(b, _)| b).collect();
        if self.started {
            for &body in living.difference(&self.living) {
                let Some(life) = world.living(body) else {
                    continue;
                };
                let name = world
                    .body(body)
                    .map_or_else(|| "a moon".to_owned(), |b| b.name.clone());
                let who = if life.by == self.me {
                    "You have".to_owned()
                } else {
                    format!("{} has", player_name(world, self.me, life.by))
                };
                let claim = match self.claims.get(&body) {
                    Some(&holder) if holder == self.me => ": your claim on it has ended".to_owned(),
                    Some(&holder) => {
                        format!(
                            ": the claim of {} on it has ended",
                            player_name(world, self.me, holder)
                        )
                    }
                    None => ": its resources are gone, its ground is open".to_owned(),
                };
                lines.push(format!("{who} brought {name} to life{claim}"));
            }
        }
        self.living = living;
        // Task 258: a planet generated at random, its world counted.
        let generations: BTreeMap<rom_sim::BodyId, u64> = world
            .living_bodies()
            .map(|(b, l)| (b, l.generations))
            .collect();
        if self.started {
            for (body, &n) in &generations {
                if n > self.generations.get(body).copied().unwrap_or(0) {
                    let name = world
                        .body(*body)
                        .map_or_else(|| "A planet".to_owned(), |b| b.name.clone());
                    lines.push(format!("{name} regenerated (world {n})"));
                }
            }
        }
        self.generations = generations;
        self.good_path_lines(world, &mut lines);
        lines.extend(self.stellarators.lines(world, self.me));
        self.claims = world.claims().collect();
        self.projects = projects.into_keys().collect();
        self.ascended = ascended;
        self.standing = standing;
        self.started = true;
        lines
    }

    /// Event lines of the ascended paths (tasks 232 and 233): an avatar fallen, a body or a
    /// star created, a power of the good opened, the ascended victory.
    fn good_path_lines(&mut self, world: &World, lines: &mut Vec<String>) {
        let avatars: BTreeSet<PlayerId> = world.avatars().map(|(p, _)| p).collect();
        let bodies: BTreeSet<rom_sim::BodyId> = world.created_bodies().map(|(b, _)| b).collect();
        let stars: BTreeSet<u32> = world.created_stars().map(|(s, _)| s).collect();
        let powers: BTreeSet<(PlayerId, u8)> = world
            .players()
            .filter_map(|p| Some((p.id, world.good_progress(p.id)?)))
            .flat_map(|(id, g)| {
                [(g.bodies_open(), 1), (g.stars_open(), 2)]
                    .into_iter()
                    .filter(|(open, _)| *open)
                    .map(move |(_, n)| (id, n))
            })
            .chain(
                world
                    .players()
                    .filter_map(|p| Some((p.id, world.evil_progress(p.id)?)))
                    .flat_map(|(id, g)| {
                        [(g.planets_open(), 3), (g.systems_open(), 4)]
                            .into_iter()
                            .filter(|(open, _)| *open)
                            .map(move |(_, n)| (id, n))
                    }),
            )
            .collect();
        let destroyed = (
            world.destroyed_cities().map(|(c, _)| c).collect(),
            world.destroyed_bodies().map(|(b, _)| b).collect(),
            world.destroyed_systems().map(|(s, _)| s).collect(),
        );
        let ended = world.match_end().is_some();
        if self.started {
            let me = self.me;
            let who = |player: PlayerId| {
                if player == me {
                    "You have".to_owned()
                } else {
                    format!("{} has", player_name(world, me, player))
                }
            };
            for &player in self.avatars.difference(&avatars) {
                let Some((_, killer)) = world.tally(player).and_then(|t| t.defeated) else {
                    continue;
                };
                let whose = if player == me {
                    "Your".to_owned()
                } else {
                    format!("{}'s", player_name(world, me, player))
                };
                lines.push(match killer {
                    Some(k) => format!(
                        "{whose} avatar has fallen to {}",
                        if k == me {
                            "you".to_owned()
                        } else {
                            player_name(world, me, k)
                        }
                    ),
                    None => format!("{whose} avatar has fallen"),
                });
            }
            for &body in bodies.difference(&self.created.0) {
                let (Some(info), Some((_, made))) = (
                    world.body(body),
                    world.created_bodies().find(|(b, _)| *b == body),
                ) else {
                    continue;
                };
                let system = world
                    .systems()
                    .iter()
                    .find(|s| s.id == info.system)
                    .map_or("a system", |s| s.name.as_str());
                lines.push(format!(
                    "{} created the planet body {} in {system}{}",
                    who(made.by),
                    info.name,
                    if made.by == me {
                        ": bring it to life"
                    } else {
                        ""
                    }
                ));
            }
            for &system in stars.difference(&self.created.1) {
                let (Some(info), Some(made)) = (
                    world.systems().iter().find(|s| s.id == system),
                    world.created_star(system),
                ) else {
                    continue;
                };
                let progress = world
                    .ascended_path(made.by)
                    .zip(world.good_progress(made.by))
                    .map_or_else(String::new, |(path, g)| {
                        format!(" ({} of {})", path.stars, g.stars_needed)
                    });
                lines.push(format!(
                    "{} created the star {}{progress}",
                    who(made.by),
                    info.name
                ));
            }
            self.evil_path_lines(world, lines);
            for &(player, power) in powers.difference(&self.powers) {
                let what = match power {
                    1 => "create planet bodies",
                    2 => "create stars",
                    3 => "destroy planets",
                    _ => "destroy star systems",
                };
                lines.push(if player == me {
                    format!("You may now {what}")
                } else {
                    format!("{} may now {what}", player_name(world, me, player))
                });
            }
            if ended
                && !self.ended
                && let Some(rom_sim::EndReason::AscendedVictory { player }) =
                    world.match_end().map(|e| e.reason)
            {
                let evil = world.side(player) == Some(rom_sim::Side::Evil);
                lines.push(match (player == me, evil) {
                    (true, false) => "You have created the stars: an ascended victory".to_owned(),
                    (true, true) => {
                        "You have destroyed the star systems: an ascended victory".to_owned()
                    }
                    (false, false) => format!(
                        "{} has created the stars and won by ascension",
                        player_name(world, me, player)
                    ),
                    (false, true) => format!(
                        "{} has destroyed the star systems and won by ascension",
                        player_name(world, me, player)
                    ),
                });
            }
        }
        self.avatars = avatars;
        self.created = (bodies, stars);
        self.destroyed = destroyed;
        self.powers = powers;
        self.ended = ended;
    }

    /// Event lines of the evil path (task 234): a city, a planet or a star system destroyed,
    /// told to every player.
    fn evil_path_lines(&self, world: &World, lines: &mut Vec<String>) {
        let me = self.me;
        let who = |player: PlayerId| {
            if player == me {
                "You have".to_owned()
            } else {
                format!("{} has", player_name(world, me, player))
            }
        };
        let system_name = |id: u32| {
            world
                .systems()
                .iter()
                .find(|s| s.id == id)
                .map(|s| s.name.clone())
                .or_else(|| {
                    world
                        .destroyed_systems()
                        .find(|(s, _)| *s == id)
                        .map(|(_, s)| s.name.clone())
                })
                .unwrap_or_else(|| "a system".to_owned())
        };
        let count = |by: PlayerId, n: fn(&rom_sim::EvilProgress) -> (u32, u32)| {
            world.evil_progress(by).map_or_else(String::new, |g| {
                let (done, needed) = n(&g);
                format!(" ({done} of {needed})")
            })
        };
        for (_, city) in world
            .destroyed_cities()
            .filter(|(c, _)| !self.destroyed.0.contains(c))
        {
            let whose = if city.owner == me {
                "your city".to_owned()
            } else {
                format!("the city of {}", player_name(world, me, city.owner))
            };
            lines.push(format!(
                "{} destroyed {whose} {}{}",
                who(city.by),
                city.name,
                count(city.by, |g| (g.cities, g.cities_needed))
            ));
        }
        for (_, body) in world
            .destroyed_bodies()
            .filter(|(b, r)| r.target && !self.destroyed.1.contains(b))
        {
            lines.push(format!(
                "{} destroyed {} in {}: everything on it is lost{}",
                who(body.by),
                body.name,
                system_name(body.system),
                count(body.by, |g| (g.planets, g.planets_needed))
            ));
        }
        for (_, system) in world
            .destroyed_systems()
            .filter(|(s, _)| !self.destroyed.2.contains(s))
        {
            lines.push(format!(
                "{} destroyed the star system {}: it has gone dark{}",
                who(system.by),
                system.name,
                count(system.by, |g| (g.systems, g.systems_needed))
            ));
        }
    }

    /// The countdowns at the top, the diplomacy tab, the chat line and, while the camera is in
    /// the celestial home's system (`celestial_in_view`), its panel.
    pub fn fill(&self, world: &World, hud: &mut HudSnapshot, celestial_in_view: bool) {
        let projects = world.ascension_projects();
        hud.banner = projects
            .iter()
            .map(|p| {
                (
                    format!(
                        "{}  {}",
                        project_name(world, self.me, p.player).to_uppercase(),
                        clock(world, p.remaining())
                    ),
                    colour_of(p.player),
                )
            })
            .collect();
        // A free slot of an open world (task 260) is nobody yet: left out (task 262).
        hud.diplomacy = world
            .players()
            .filter(|p| p.id != PlayerId(0) && !world.is_dormant(p.id))
            .flat_map(|p| {
                let state = match (
                    world.player_status(p.id),
                    projects.iter().find(|q| q.player == p.id),
                ) {
                    (_, Some(q)) => format!("ascending {}", clock(world, q.remaining())),
                    (Some(PlayerStatus::Ascended), _) => format!(
                        "ascended{}{}",
                        match world.ascensions(p.id) {
                            1 => String::new(),
                            n => format!(" ({n}x)"),
                        },
                        side_note(world, p.id)
                    ),
                    (Some(PlayerStatus::Defeated), _) => "defeated".to_owned(),
                    (Some(PlayerStatus::Won), _) => "victorious".to_owned(),
                    _ => "playing".to_owned(),
                };
                [
                    (player_name(world, self.me, p.id), colour_of(p.id)),
                    (format!("  {state}"), [232, 201, 138, 255]),
                ]
            })
            .collect();
        let ascended = world.is_ascended(self.me);
        hud.chat = self.chat.view(world, &self.input);
        if !celestial_in_view {
            return;
        }
        let mut lines: Vec<(String, [u8; 4])> = Vec::new();
        let residents: Vec<PlayerId> = world
            .players()
            .filter(|p| world.is_ascended(p.id))
            .map(|p| p.id)
            .collect();
        if residents.is_empty() {
            lines.push(("No one lives here yet".to_owned(), [151, 165, 177, 255]));
        } else {
            lines.push(("Residents:".to_owned(), [151, 165, 177, 255]));
            for id in &residents {
                lines.push((
                    format!(
                        "  {}{}",
                        player_name(world, self.me, *id),
                        side_note(world, *id)
                    ),
                    colour_of(*id),
                ));
            }
        }
        if ascended {
            lines.push((
                "Chat: Enter to write, Tab for channels, Enter to send".to_owned(),
                [151, 165, 177, 255],
            ));
            let spoken: Vec<&ChatLine> = self
                .chat
                .lines()
                .iter()
                .filter(|l| l.channel == Channel::Celestial)
                .collect();
            for line in &spoken[spoken.len().saturating_sub(8)..] {
                lines.push((
                    format!(
                        "{}: {}",
                        player_name(world, self.me, line.player),
                        line.text
                    ),
                    colour_of(line.player),
                ));
            }
        } else {
            lines.push((
                "Only the ascended reach it: no route leads here".to_owned(),
                [151, 165, 177, 255],
            ));
        }
        hud.panel = Some(HudPanel {
            title: "EMPYREAN · THE CELESTIAL HOME".to_owned(),
            lines,
        });
    }
}

/// The counters of the good path (task 233): "terraformed 3/5", then "created 2/5" once
/// planet creation opens, then "stars 1/5" once star creation opens.
pub fn good_counters(g: &rom_sim::GoodProgress) -> String {
    if g.stars_open() {
        format!("stars {}/{}", g.stars, g.stars_needed)
    } else if g.bodies_open() {
        format!("created {}/{}", g.created_living, g.create_needed)
    } else {
        format!("terraformed {}/{}", g.terraformed, g.terraform_needed)
    }
}

/// The counter of the evil's current power (task 234), as the diplomacy tab shows it.
pub fn evil_counters(g: &rom_sim::EvilProgress) -> String {
    if g.systems_open() {
        format!("systems {}/{}", g.systems, g.systems_needed)
    } else if g.planets_open() {
        format!("planets {}/{}", g.planets, g.planets_needed)
    } else {
        format!("cities {}/{}", g.cities, g.cities_needed)
    }
}

/// An ascended player's side as the diplomacy tab and the residents show it (task 232):
/// " · good" with its counters (task 233), " · evil", or " · choosing" before the choice.
fn side_note(world: &World, player: PlayerId) -> String {
    match world.side(player) {
        Some(rom_sim::Side::Good) => match world.good_progress(player) {
            Some(g) => format!(" · good · {}", good_counters(&g)),
            None => " · good".to_owned(),
        },
        Some(rom_sim::Side::Evil) => match world.evil_progress(player) {
            Some(g) => format!(" · evil · {}", evil_counters(&g)),
            None => " · evil".to_owned(),
        },
        None if world.choosing_path(player) => " · choosing".to_owned(),
        None => String::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::match_setup::build_universe_match;

    use crate::script::ScriptSetup;
    use crate::selection::PLAYER;
    use rom_sim::{Command, EntityId, Pos};

    /// A universe match with player one ready to ascend and a library beside its city.
    fn ready() -> (World, BTreeSet<PlayerId>) {
        let (world, computers, _) = ready_with_universe();
        (world, computers)
    }

    /// [`ready`] with the generated universe.
    fn ready_with_universe() -> (World, BTreeSet<PlayerId>, rom_mapgen::Universe) {
        let options = crate::args::Options {
            universe: true,
            players: 2,
            seed: 1,
            ..crate::args::Options::default()
        };
        let content = crate::terrain::generate_universe_content(&options).expect("universe");
        // The last age by ordinal (task 164), where the ascension is researched.
        let last = content
            .rules
            .ages
            .values()
            .max_by_key(|a| a.ordinal)
            .unwrap();
        let setup = ScriptSetup {
            age: Some(content.rules.key(last.id).to_owned()),
            ascension_ready: vec![1, 2],
            ..ScriptSetup::default()
        };
        let mut game = build_universe_match(
            &content.rules,
            &content.universe,
            &content.factions,
            1,
            None,
            &setup,
        )
        .expect("match");
        let library = content.rules.id_of("bld.library").unwrap();
        for start in &game.starts {
            let at = game.world.offset(start.city_pos, 12_000, 0);
            game.world
                .place_for_setup(library, start.player, at)
                .expect("a library");
        }
        (game.world, [PlayerId(2)].into(), content.universe)
    }

    /// Task 253: player one ascended, still choosing its side and avatar.
    pub(crate) fn ascended_choosing() -> World {
        let (mut world, _, _) = ready_with_universe();
        crate::script::ascend(&mut crate::selection::OrderSink::Lead(&mut world), PLAYER).unwrap();
        while !world.is_ascended(PLAYER) {
            world.step();
            assert!(world.tick() < 20_000);
        }
        world
    }

    /// Task 232: the person ascends; the dialog stands over the world until it has chosen;
    /// the good and an avatar picked and confirmed, the avatar stands on Empyrean and the
    /// diplomacy tab names the side.
    #[test]
    fn the_ascended_person_chooses_its_side_and_avatar_in_the_dialog() {
        use crate::ascend_view::{AscendPick, Press};
        let (mut world, computers, _) = ready_with_universe();
        for player in [PLAYER, PlayerId(2)] {
            crate::script::ascend(&mut crate::selection::OrderSink::Lead(&mut world), player)
                .unwrap();
        }
        while !(world.is_ascended(PLAYER) && world.is_ascended(PlayerId(2))) {
            world.step();
            assert!(world.tick() < 20_000);
        }
        // The computer player chooses by its rule.
        let order = rom_ai::choose_path(&world, PlayerId(2)).expect("its choice");
        world.submit(order).unwrap();
        let mut pick = AscendPick::default();
        let mut hud = rom_render::HudSnapshot::default();
        pick.fill(&world, PLAYER, &mut hud);
        let dialog = hud.ascend_dialog.clone().expect("the dialog");
        assert!(!dialog.ready && dialog.avatars.len() > 4);
        assert!(pick.press(PLAYER, Press::Confirm).is_none());
        pick.press(PLAYER, Press::Side(0));
        pick.press(PLAYER, Press::Avatar(7));
        let mut hud = rom_render::HudSnapshot::default();
        pick.fill(&world, PLAYER, &mut hud);
        assert!(hud.ascend_dialog.as_ref().is_some_and(|d| d.ready));
        world
            .submit(pick.press(PLAYER, Press::Confirm).unwrap())
            .unwrap();
        world.step();
        let empyrean = world.empyrean().expect("Empyrean");
        let avatar = world.avatar(PLAYER).expect("an avatar");
        let rival = world.avatar(PlayerId(2)).expect("its avatar");
        assert_eq!(world.entity(avatar).unwrap().pos.body, empyrean);
        assert_eq!(world.entity(rival).unwrap().pos.body, empyrean);
        let mut hud = rom_render::HudSnapshot::default();
        pick.fill(&world, PLAYER, &mut hud);
        assert!(hud.ascend_dialog.is_none(), "chosen: the dialog closes");
        let mut view = AscensionView::new(computers, PLAYER);
        view.update(&world);
        let mut hud = rom_render::HudSnapshot::default();
        view.fill(&world, &mut hud, false);
        assert!(
            hud.diplomacy
                .iter()
                .any(|(l, _)| l.contains("ascended · good"))
        );
    }

    /// Task 77: the person ascends, presses Bring life and right-clicks a rock of its home
    /// system; the rock lives, the event line says so; on its globe the Build tab holds the
    /// brushes and a click paints.
    #[test]
    fn the_ascended_person_brings_a_rock_to_life_and_paints_it() {
        use crate::selection::{Controller, ViewCtx};
        use rom_render::{HudRegionKind, Modifiers, PickEvent, PointerButton, SurfacePos};
        let (mut world, computers, universe) = ready_with_universe();
        let mut view = AscensionView::new(computers, PLAYER);
        view.update(&world);
        crate::script::ascend(&mut crate::selection::OrderSink::Lead(&mut world), PLAYER).unwrap();
        while !world.is_ascended(PLAYER) {
            world.step();
            assert!(world.tick() < 20_000);
        }
        view.update(&world);
        // Terraforming is for the good (task 233): the person takes it with the first avatar.
        let avatar = world.avatar_choices(PLAYER).first().copied();
        world
            .submit(Command {
                player: PLAYER,
                executor: EntityId(0),
                kind: rom_sim::ASCEND_GOOD.into(),
                subject: avatar,
                target_entity: None,
                target_pos: None,
                queue: false,
                text: None,
                facing: None,
            })
            .expect("the good");
        world.step();
        let home = world.home_body(PLAYER).unwrap();
        let system = world.body(home).unwrap().system;
        let rock = world
            .dormant_bodies()
            .map(|(b, _)| b)
            .find(|b| world.body(*b).is_some_and(|i| i.system == system))
            .expect("a rock at home");
        let mut ctl = Controller::new();
        let press = |ctl: &mut Controller, world: &mut World, region, index| {
            ctl.handle(
                world,
                PickEvent::HudClick {
                    region,
                    index,
                    button: PointerButton::Left,
                    modifiers: Modifiers::default(),
                },
            );
        };
        ctl.set_view(ViewCtx {
            planet: home,
            system: Some(system),
            in_space: true,
            frame: None,
        });
        press(&mut ctl, &mut world, HudRegionKind::CommandSlot, 1);
        ctl.handle(
            &mut world,
            PickEvent::SpaceRightClick {
                surface: SurfacePos {
                    face: 0,
                    x: 0,
                    y: 0,
                },
                entity: None,
                body: Some(rock.0),
                system: None,
                map_point: None,
                modifiers: Modifiers::default(),
            },
        );
        world.step();
        assert!(world.living(rock).is_some());
        let lines = view.update(&world);
        assert!(
            lines.iter().any(|l| l.starts_with("You have brought")),
            "{lines:?}"
        );
        let barren = crate::terrain::living_scene(&world, &universe, rock).expect("a scene");
        assert_eq!(barren.sea_level, Some(world.sea_height()));
        // Task 233: the good's powers stand beside, locked until enough is terraformed, and
        // the counters are shown.
        let palette = ctl.hud_palette(&world).expect("the ascended palette");
        let names: Vec<&str> = palette.buttons.iter().map(|b| b.name.as_str()).collect();
        // Task 235: the stellarator is the good's fifth power.
        assert_eq!(names.len(), 5, "{names:?}");
        assert_eq!(names[4], "Place a stellarator");
        let needed = world.good_progress(PLAYER).unwrap().terraform_needed;
        assert_eq!(palette.buttons[1].price, format!("Terraformed 1/{needed}"));
        assert_eq!(
            palette.buttons[2].state.reason(),
            format!("Terraform {} more bodies first (1/{needed})", needed - 1)
        );
        let mut hud = rom_render::HudSnapshot::default();
        view.fill(&world, &mut hud, false);
        assert!(
            hud.diplomacy
                .iter()
                .any(|(l, _)| l.contains(&format!("good · terraformed 1/{needed}"))),
            "{:?}",
            hud.diplomacy
        );
        // On its globe: the Build tab's first page, "Land, continent", one click.
        ctl.set_view(ViewCtx {
            planet: rock,
            system: Some(system),
            in_space: false,
            frame: None,
        });
        press(&mut ctl, &mut world, HudRegionKind::PaletteTab, 0);
        press(&mut ctl, &mut world, HudRegionKind::CommandSlot, 2);
        ctl.handle(
            &mut world,
            PickEvent::Click {
                world_point: (32.0, 32.0),
                surface: SurfacePos {
                    face: 0,
                    x: 32_000,
                    y: 32_000,
                },
                entity: None,
                modifiers: Modifiers::default(),
                double: false,
                on_screen: Vec::new(),
                place: false,
            },
        );
        world.step();
        assert_eq!(world.living(rock).unwrap().strokes, 1);
        let painted = crate::terrain::living_scene(&world, &universe, rock).expect("a scene");
        let changed = painted
            .kinds
            .iter()
            .zip(&barren.kinds)
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 400, "{changed} tiles painted");
        // Task 150: with the brush still in hand a press, a drag and a release lay a dab every
        // brush size along the path: no gaps, and going back over it gives no repeats.
        let brush = ctl.brush_in_hand().expect("the brush stays in hand");
        let spacing = world.rules().brushes[&brush].radius.max(1000);
        let first = 4_000;
        let end = first + 2 * spacing + 500;
        let at = |x: i64| PickEvent::Stroke {
            world_point: (x as f32 / 1000.0, 32.0),
            surface: SurfacePos {
                face: 0,
                x,
                y: 32_000,
            },
            start: x == first,
        };
        let before = world.living(rock).unwrap().strokes;
        for event in [
            at(first),
            at(end),
            at(end),
            at(first + 1),
            PickEvent::StrokeEnd,
        ] {
            ctl.handle(&mut world, event);
        }
        world.step();
        let laid = world.living(rock).unwrap().strokes - before;
        assert_eq!(laid, 3, "the press and one dab per {spacing}");
        assert!(!ctl.stroking(), "the release ends the stroke");
    }

    /// Task 234: the person ascends and takes the evil, presses Destroy a city and
    /// right-clicks the ground of the other player's city; the city falls, both players are
    /// told, the star map carries the trace, and the next power waits for more cities.
    #[test]
    fn the_evil_destroys_a_city_and_everyone_is_told() {
        use crate::selection::{Controller, ViewCtx};
        use rom_render::{HudRegionKind, Modifiers, PickEvent, PointerButton, SurfacePos};
        let (mut world, computers, _) = ready_with_universe();
        let mut mine = AscensionView::new(computers.clone(), PLAYER);
        let mut theirs = AscensionView::new(computers, PlayerId(2));
        crate::script::ascend(&mut crate::selection::OrderSink::Lead(&mut world), PLAYER).unwrap();
        while !world.is_ascended(PLAYER) {
            world.step();
            assert!(world.tick() < 20_000);
        }
        let avatar = world.avatar_choices(PLAYER).first().copied();
        world
            .submit(Command {
                player: PLAYER,
                executor: EntityId(0),
                kind: rom_sim::ASCEND_EVIL.into(),
                subject: avatar,
                target_entity: None,
                target_pos: None,
                queue: false,
                text: None,
                facing: None,
            })
            .expect("the evil");
        world.step();
        mine.update(&world);
        theirs.update(&world);
        let rival = world
            .entities()
            .find(|e| e.owner == PlayerId(2) && world.is_city_type(e.type_id))
            .map(|e| (e.id, e.pos))
            .expect("the other player's city");
        let mut ctl = Controller::new();
        let palette = ctl.hud_palette(&world).expect("the ascended palette");
        let needed = world.evil_progress(PLAYER).unwrap().cities_needed;
        assert_eq!(palette.buttons.len(), 4);
        assert_eq!(palette.buttons[1].price, format!("Cities 0/{needed}"));
        assert_eq!(
            palette.buttons[2].state.reason(),
            format!("Destroy {needed} more cities first (0/{needed})")
        );
        ctl.set_view(ViewCtx {
            planet: rival.1.body,
            system: world.body(rival.1.body).map(|b| b.system),
            in_space: false,
            frame: None,
        });
        ctl.handle(
            &mut world,
            PickEvent::HudClick {
                region: HudRegionKind::CommandSlot,
                index: 1,
                button: PointerButton::Left,
                modifiers: Modifiers::default(),
            },
        );
        // The ground a few tiles from the city: the city whose area holds it.
        let at = world.offset(rival.1, 3_000, 0);
        ctl.handle(
            &mut world,
            PickEvent::RightClick {
                world_point: (at.x as f32 / 1000.0, at.y as f32 / 1000.0),
                surface: SurfacePos {
                    face: at.face,
                    x: i64::from(at.x),
                    y: i64::from(at.y),
                },
                entity: None,
                modifiers: Modifiers::default(),
            },
        );
        world.step();
        assert!(world.entity(rival.0).is_none(), "the city is gone");
        let lines = mine.update(&world);
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("You have destroyed the city of")
                    && l.ends_with(&format!("(1 of {needed})"))),
            "{lines:?}"
        );
        let lines = theirs.update(&world);
        assert!(
            lines.iter().any(|l| l.contains("destroyed your city")),
            "{lines:?}"
        );
        let traces = countdowns(&world, PlayerId(2));
        assert!(
            traces
                .iter()
                .any(|t| t.text.starts_with("City ") && t.owner == 1),
            "{traces:?}"
        );
        let palette = ctl.hud_palette(&world).expect("the ascended palette");
        assert_eq!(palette.buttons[1].price, format!("Cities 1/{needed}"));
        assert!(
            palette.buttons[1]
                .state
                .reason()
                .starts_with("Ready again in"),
            "{:?}",
            palette.buttons[1].state
        );
        let mut hud = rom_render::HudSnapshot::default();
        mine.fill(&world, &mut hud, false);
        assert!(
            hud.diplomacy
                .iter()
                .any(|(l, _)| l.contains(&format!("evil · cities 1/{needed}"))),
            "{:?}",
            hud.diplomacy
        );
    }

    /// Task 235: the person ascends and takes the good, presses Place a stellarator and clicks
    /// open land; the stellarator stands and both players are told. The other player inspects
    /// it: its address book has nobody to dial yet and no link to close; units sent into it are
    /// told to dial first, and the order ends.
    #[test]
    fn the_good_places_a_stellarator_and_anyone_inspects_it() {
        use crate::selection::{Controller, ViewCtx};
        use rom_render::{HudRegionKind, Modifiers, PickEvent, PointerButton, SurfacePos};
        let (mut world, computers, _) = ready_with_universe();
        let mut mine = AscensionView::new(computers.clone(), PLAYER);
        let mut theirs = AscensionView::new(computers, PlayerId(2));
        crate::script::ascend(&mut crate::selection::OrderSink::Lead(&mut world), PLAYER).unwrap();
        while !world.is_ascended(PLAYER) {
            world.step();
            assert!(world.tick() < 20_000);
        }
        crate::script::take_good(&mut crate::selection::OrderSink::Lead(&mut world), PLAYER)
            .expect("the good");
        world.step();
        mine.update(&world);
        theirs.update(&world);
        let rival = world
            .entities()
            .find(|e| e.owner == PlayerId(2) && world.is_city_type(e.type_id))
            .map(|e| e.pos)
            .expect("the other player's city");
        // Open land some way from the other player's city.
        let site = (1..12)
            .flat_map(|n| {
                [
                    (n * 4_000, 0),
                    (0, n * 4_000),
                    (-n * 4_000, 0),
                    (0, -n * 4_000),
                ]
            })
            .map(|(dx, dy)| world.offset(rival, dx, dy))
            .find(|at| world.stellarator_site(PLAYER, *at, 0).is_ok())
            .expect("open land");
        let mut ctl = Controller::new();
        let palette = ctl.hud_palette(&world).expect("the ascended palette");
        assert_eq!(palette.buttons.len(), 5);
        assert_eq!(palette.buttons[4].name, "Place a stellarator");
        ctl.set_view(ViewCtx {
            planet: site.body,
            system: world.body(site.body).map(|b| b.system),
            in_space: false,
            frame: None,
        });
        let click = |at: rom_sim::Pos, entity: Option<u32>| PickEvent::Click {
            world_point: (at.x as f32 / 1000.0, at.y as f32 / 1000.0),
            surface: SurfacePos {
                face: at.face,
                x: i64::from(at.x),
                y: i64::from(at.y),
            },
            entity,
            modifiers: Modifiers::default(),
            double: false,
            on_screen: Vec::new(),
            place: false,
        };
        ctl.handle(
            &mut world,
            PickEvent::HudClick {
                region: HudRegionKind::CommandSlot,
                index: 4,
                button: PointerButton::Left,
                modifiers: Modifiers::default(),
            },
        );
        ctl.handle(&mut world, click(site, None));
        let ring = world
            .stellarators()
            .map(|(id, _)| id)
            .next()
            .expect("placed");
        world.step();
        let lines = theirs.update(&world);
        // Task 255: the lines and the label name the stellarator.
        let name = world.stellarator_name(ring).expect("a name");
        let address = world.stellarator_address(ring).expect("an address");
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with(&format!("Stellarator placed: {name} ({address})"))),
            "{lines:?}"
        );
        assert_eq!(
            crate::stellarator_view::label(&world, ring),
            Some(format!("{name} \u{b7} {address}"))
        );
        assert_eq!(crate::stellarator_view::names_at(&world, address), name);
        let pos = world.entity(ring).unwrap().pos;
        let shown = crate::stellarator_view::shown_labels(&world, PLAYER, pos.body);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].owner, 0);
        assert_eq!(shown[0].name, format!("{name} \u{b7} {address}"));
        assert!(
            crate::stellarator_view::shown_labels(&world, PLAYER, rom_sim::BodyId(u32::MAX))
                .is_empty()
        );
        let palette = ctl.hud_palette(&world).expect("the ascended palette");
        // No wait since task 254: the button stays ready.
        assert!(
            !palette.buttons[4]
                .state
                .reason()
                .starts_with("Ready again in"),
            "{:?}",
            palette.buttons[4].state
        );
        // The other player inspects it.
        let mut other = Controller::for_player(PlayerId(2));
        other.set_view(ViewCtx {
            planet: site.body,
            system: world.body(site.body).map(|b| b.system),
            in_space: false,
            frame: None,
        });
        let at = world.entity(ring).unwrap().pos;
        other.handle(&mut world, click(at, Some(ring.0)));
        let pad = other.hud_palette(&world).expect("the dial pad");
        assert_eq!(pad.page_name, "Dial pad 0-B · ___");
        assert_eq!(pad.pages, 4);
        assert_eq!(pad.buttons.len(), 15);
        assert_eq!(pad.buttons[0].state.reason(), "No link is open here");
        assert!(!pad.buttons[1].state.enabled());
        assert_eq!(pad.buttons[3].name, "0");
        // Its own system's address, typed on the keyboard (a slip erased): the only
        // stellarator there is the one dialing, so none answers.
        let address = world.stellarator_address(ring).expect("an address");
        let key = |ch: char| PickEvent::Hotkey {
            ch,
            modifiers: Modifiers::default(),
        };
        other.handle(&mut world, key('q'));
        other.handle(&mut world, key(crate::selection::DELETE_KEY));
        for ch in address.to_string().chars() {
            other.handle(&mut world, key(ch.to_ascii_lowercase()));
        }
        let pad = other.hud_palette(&world).expect("the dial pad");
        assert_eq!(pad.page_name, format!("Dial pad 0-B · {address}"));
        assert_eq!(pad.buttons[1].name, format!("Dial {address}"));
        other.handle(
            &mut world,
            PickEvent::HudClick {
                region: HudRegionKind::CommandSlot,
                index: 1,
                button: PointerButton::Left,
                modifiers: Modifiers::default(),
            },
        );
        world.step();
        let lines = mine.update(&world);
        assert!(
            lines
                .iter()
                .any(|l| l.contains(&format!("dialed {address}"))),
            "{lines:?}"
        );
        for _ in 0..world.stellarator_dial_ticks() {
            world.step();
        }
        let lines = mine.update(&world);
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with(&format!("No stellarator answered at {address}"))),
            "{lines:?}"
        );
        // Nothing answered, so nothing was found; the ascended player sees every address.
        assert!(world.stellarator_book(PlayerId(2)).is_empty());
        assert_eq!(world.stellarator_book(PLAYER).len(), 1);
        // Task 255: the book entry keeps "Dial XYZ" and names the stellarators there.
        let (found, system) = world.stellarator_book(PLAYER)[0];
        let mut button = rom_render::HudButton {
            slot: 1,
            icon: String::new(),
            model: None,
            mark: rom_render::IconMark::None,
            name: String::new(),
            price: String::new(),
            state: rom_render::ButtonState::Ready,
            armed: false,
            effects: Vec::new(),
        };
        crate::stellarator_view::dial_button(
            &world,
            PLAYER,
            ring,
            Some((found, Some(system))),
            &mut button,
        );
        assert_eq!(button.name, format!("Dial {found}"));
        assert_eq!(button.price, world.stellarator_name(ring).unwrap());
    }

    #[test]
    fn everyone_is_told_of_the_project_and_the_ascension() {
        let (mut world, computers) = ready();
        let mut view = AscensionView::new(computers, PLAYER);
        view.update(&world);
        crate::script::ascend(&mut crate::selection::OrderSink::Lead(&mut world), PLAYER).unwrap();
        world.step();
        let lines = view.update(&world);
        assert!(
            lines[0].starts_with("You have begun the Ascension"),
            "{lines:?}"
        );
        let mut hud = HudSnapshot::default();
        view.fill(&world, &mut hud, false);
        assert_eq!(hud.banner.len(), 1);
        assert!(
            hud.diplomacy[1].0.contains("ascending"),
            "{:?}",
            hud.diplomacy
        );
        let celestial = celestial_system(&world).expect("a celestial home");
        assert_eq!(
            countdowns(&world, PLAYER)[0].system,
            world.body(world.home_body(PLAYER).unwrap()).unwrap().system
        );
        // Everyone may look at the celestial home; only the ascended know every system.
        assert!(crate::space_view::known_systems(PLAYER, &world).contains(&celestial));
        crate::script::ascend(
            &mut crate::selection::OrderSink::Lead(&mut world),
            PlayerId(2),
        )
        .unwrap();
        let mut told = Vec::new();
        while !(world.is_ascended(PLAYER) && world.is_ascended(PlayerId(2))) {
            world.step();
            told.extend(view.update(&world));
            assert!(world.tick() < 20_000);
        }
        assert!(
            told.iter().any(|l| l.starts_with("You have ascended")),
            "{told:?}"
        );
        assert_eq!(residences(&world, PLAYER).len(), 2);
        assert_eq!(
            crate::space_view::known_systems(PLAYER, &world).len(),
            world.systems().len()
        );
        // The computer player greets the channel and answers the person.
        assert!(view.chat().iter().any(|l| l.player == PlayerId(2)));
        let before = view.chat().len();
        assert!(view.say(&world, Channel::Celestial, "Hello"));
        assert_eq!(view.chat().len(), before + 2);
        let mut hud = HudSnapshot::default();
        view.fill(&world, &mut hud, true);
        let panel = hud.panel.expect("the celestial panel");
        assert!(panel.lines.iter().any(|(l, _)| l.contains("Hello")));
        assert_eq!(hud.chat.channel, "[Celestial]");
        // Then the descent where its city stood.
        let home = world.home_body(PLAYER).unwrap();
        let site = world
            .ascension_projects()
            .first()
            .map(|p| p.library)
            .and_then(|id| world.entity(id))
            .map(|e| e.pos);
        assert!(site.is_none(), "no project is left");
        let at = (0..6)
            .find_map(|face| {
                let n = world.body(home)?.n? as i32;
                world.find_city_site(PLAYER, home, Pos::on(home, face, n * 500, n * 500))
            })
            .expect("open land");
        world
            .submit(Command {
                player: PLAYER,
                executor: EntityId(0),
                kind: "descend".into(),
                subject: None,
                target_entity: None,
                target_pos: Some(at),
                queue: false,
                text: None,
                facing: None,
            })
            .unwrap();
        world.step();
        let lines = view.update(&world);
        assert!(
            lines.iter().any(|l| l.starts_with("You have descended")),
            "{lines:?}"
        );
        assert_eq!(world.cities(PLAYER).len(), 1);
    }
}
