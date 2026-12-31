// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! `--script`: replay pick events on the simulation thread, one per line with a tick number, so
//! a screenshot can show a selection, an open palette or a placement preview without a mouse.
//!
//! ```text
//! # tick command arguments
//! 5   box builders            # box-select the starting builders
//! 8   hud tab 0               # open the BUILD tab
//! 10  hud slot 0              # press the first palette slot
//! 12  hover @8,0              # hover a point relative to the city (tiles)
//! 14  click #7 shift          # click entity 7 with Shift held
//! ```
//!
//! Entities are `city`, `builder1`..`builderN`, `builders` (in `box`) or `#id`; points are
//! `@dx,dy` (tiles from the city centre, across face edges on a sphere) or `x,y` (tiles on the
//! city's face). Other commands: `rclick`,
//! `key <char> [ctrl] [shift] [alt]` (`key delete` presses the Delete key: the chat's when it has the
//! keyboard, else it deletes the selection, task 142), `escape`;
//! `hud` takes `tab`, `arrow`, `slot`, `queue`, `tile`, `family` (a brush family listed beside
//! the palette, task 114), `name` (the selected own city's name: opens its rename field, which
//! then takes `type` and `key` as the chat does, task 144), `top` (the buttons beside the clock:
//! `top 0` opens the diplomacy panel), `diplomacy` (the n-th button of the diplomacy panel),
//! `diplomacy-close` (task 196), `assist` (the n-th toggle of the assistant's panel),
//! `assist-fold` (task 193), `find-avatar` (the "Find my avatar" button, task 253) and `notice`
//! (the n-th button of the enemy jump inhibitor notice, task 257; `hud inhibitor-notice` opens
//! that notice for the first enemy field that holds player one). `brush-down <point>`, `brush-move <point>` and `brush-up` press,
//! drag and release the left button with a brush in hand (task 150).
//!
//! Live names (resolved at the step, in entity id order): `relicN` = free carry nodes,
//! `templeN` = own completed keepers, `marketN` = own completed buildings training route
//! traders, `cityN` = own completed cities, `carrierN` = own claim-tag units,
//! `traderN` = own route traders, `gatherN` = own completed gather buildings, `shipN` = own orbiting ships, `landedN` = own landed ships, `enemyN` = enemy non-city buildings
//! on the home planet, `foecityN` = enemy cities there (task 75), `armyN` = own armed units that
//! do not build and `foeN` = enemy units on the home planet (task 125), `transportN` = own sea
//! transports (task 167). `click` and `rclick`
//! support these names and Shift. `box-near <live name> <tiles> [ctrl]` box-selects whatever
//! stands within that many tiles of the named entity, as a mouse box would (task 140).
//! These component-based aliases replace a dependency on the last trained type.
//!
//! Space commands: `ships` selects every ship of player one, `producers` its finished
//! training buildings (not cities), `orbit <rockN|planetN|home|=body>` and
//! `travel <systemN|outsideN|=system>` order the selected ships (`rockN` is the N-th nearest
//! resource body of the home system, `systemN` the N-th nearest neighbouring system,
//! `outsideN` the N-th nearest system of another star cluster, task 163), `speed <percent>` sets
//! the game speed. Test-only setup lines take effect before the match starts, whatever their tick:
//! `grant-age <age key>`, `grant <resource key> <amount>` and `drain <resource key>` (none of
//! it, task 156) for player one,
//! `team <owner id> <team>` to put a player in another team (task 192: two players made allies),
//! `ask-team <owner id> <player id>` for the owner to ask to join that player's team (task 196,
//! an ordinary order before tick one),
//! `place <owner id> <entity key> @dx,dy` to place a test scene before tick one, and
//! `place-space <owner id> <entity key> dx,dy` to place a ship in the plane of player one's home
//! system, `dx`, `dy` tiles from its star, and `place-orbit <owner id> <entity key> @dx,dy` to
//! put a ship into the orbit of player one's home planet above that point (an ordinary `orbit`
//! order given before tick one; an orbital craft is placed there and ordered to climb);
//! `jump-in <owner id> <entity key>` places a ship at the rim of the system nearest to player
//! one's home system by route, on its side, and orders it to player one's home planet along the
//! route (an ordinary `travel` order given before tick one: it charges, jumps and arrives beside
//! the planet, tasks 104 and 111);
//! `colony <owner id>` founds a city for that owner on the nearest other habitable planet of
//! player one's home system, generating the planet first (task 68's freighter route), and
//! `auto-colony <owner id>` puts a finished automated colony there instead (task 73). `craft` selects player one's orbital craft that are not
//! aboard a carrier; `craftN` names the N-th of them for `click` and `rclick`, `aircraftN` the N-th
//! of player one's aircraft (task 123). `touchdownN` names a point where the N-th of player
//! one's buildings in the air may land beside its own city on the planet it is bound for (task
//! 170b), for `click` with the landing ghost armed.
//!
//! `point <entity> [dx,dy]` moves the pointer onto an entity as it is drawn now (the centre of
//! its pick box, offset by `dx`, `dy` canvas pixels), on the planet, in orbit or in space, so a
//! screenshot shows what hovering it shows (task 151); `<entity>` is `city`, `builderN`, `#id`
//! or a live name.
//!
//! `good <player id>` has that ascended player take the good with its first avatar choice, and
//! `stellarator <player id> <point> [facing]` has it place a stellarator there on player one's
//! home planet (ordinary orders, task 235); `stellaratorN` names the N-th stellarator, whoever
//! placed it, for `click`, `rclick` and `point`; `inhibitorN` the N-th jump inhibitor, whoever
//! built it (task 257).
//!
//! `rankings` shows or hides the rankings panel, as F8 does (task 160). `age-close` closes the
//! new-age dialog if it is open, as a click does (task 193).
//!
//! `save <name>`, `quicksave` and `menu [main|save|load]` write a save or open the in-match menu;
//! `end-page report` opens the match report instead of the end dialog when the match ends
//! (task 117).
//!
//! Camera commands replay input on the render thread exactly as the window would send it
//! (positions in canvas pixels): `cam wheel <steps> [x,y] [ctrl]` (each step glides, as one
//! notch of the wheel does; with `ctrl` it turns a building being placed instead, task 165), `cam drag x,y x,y [shift]` (middle-button drag; `shift`, or the older
//! `rotate`, holds Shift: since task 74 the plain drag turns the view in space and the Shift
//! drag pans it), `cam dblclick x,y`, `cam click x,y`, `cam point
//! x,y` (move the pointer only), `cam key <name> <down|up>` (a camera key by name: the arrows
//! `up`, `down`, `left`, `right`, `shift+up` and `shift+down` to fly up and down the star
//! map's screen, `f4` to level the star-map view, `end`, `home`, `f2`, `f3`), `cam turn
//! <degrees a second|off>`, `cam dolly <ln ratio a second|off>` and `cam pan <right,forward tiles a
//! second|off>` (steady moves for slow shots, as the camera director makes them, task 247), `cam home`,
//! `cam focus` and `cam follow` (the focus and follow keys), `cam sky` (F2, the "Sky from the
//! Sun" preset of the star map) and `cam lines` (F3, the constellation figures).
//!
//! Direct control (task 200): `key h` takes control of the one unit selected and hands it
//! back; under control `cam key <w|a|s|d|q|e|use> <down|up>` hold and let go of the movement,
//! turn and ability keys, `cam point x,y` moves the pointer (the reticle, which turns the view
//! outside the centre), `point <entity>` puts it on an entity (through the chase camera, for a
//! spaceship, task 201) and `cam click x,y` fires.

use rom_render::{HudRegionKind, Modifiers, PickEvent, PointerButton, SurfacePos};

use crate::match_setup::PlayerStart;

/// A steady camera move a script sets (`cam turn|dolly|pan`, task 247); `None` stops it.
#[derive(Clone, Debug, PartialEq)]
pub enum CameraMotion {
    /// Turn about the target, degrees a second (positive turns one way, negative the other).
    Turn(Option<f32>),
    /// Change the distance by this `ln` ratio a second (negative pushes in).
    Dolly(Option<f32>),
    /// Pan, tiles a second to the right and forward of the camera's heading.
    Pan(Option<(f32, f32)>),
}

/// Reads `cam turn <degrees/s|off>`, `cam dolly <ln/s|off>` and `cam pan <right,forward|off>`;
/// `None` when `words` is another camera command.
fn camera_motion(words: &[&str]) -> Option<Result<CameraMotion, String>> {
    let kind = *words.first()?;
    if !matches!(kind, "turn" | "dolly" | "pan") {
        return None;
    }
    let value = words.get(1).copied().unwrap_or("");
    let number = |text: &str| {
        text.parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| format!("cam {kind} takes a number or off, not {text:?}"))
    };
    let off = value == "off";
    Some(match kind {
        "turn" if off => Ok(CameraMotion::Turn(None)),
        "turn" => number(value).map(|v| CameraMotion::Turn(Some(v))),
        "dolly" if off => Ok(CameraMotion::Dolly(None)),
        "dolly" => number(value).map(|v| CameraMotion::Dolly(Some(v))),
        _ if off => Ok(CameraMotion::Pan(None)),
        _ => value
            .split_once(',')
            .ok_or_else(|| format!("cam pan takes right,forward or off, not {value:?}"))
            .and_then(|(r, f)| Ok(CameraMotion::Pan(Some((number(r)?, number(f)?))))),
    })
}

/// What the script may refer to by name.
#[derive(Clone, Debug)]
pub struct ScriptContext {
    /// The starting city's entity id.
    pub city: u32,
    /// The city centre in tiles.
    pub city_pos: (f32, f32),
    /// The face the city stands on (0 on a flat map).
    pub city_face: u8,
    /// The starting builders' entity ids.
    pub builders: Vec<u32>,
    /// Resource bodies of the home system, nearest to the home planet first (universe worlds).
    pub rocks: Vec<u32>,
    /// Systems joined to the home system by a route, shortest route first (universe worlds).
    pub systems: Vec<u32>,
    /// The other habitable planets of the home system, nearest to the home planet first.
    pub planets: Vec<u32>,
    /// The home planet (universe worlds; task 170b).
    pub home: Option<u32>,
    /// Empyrean, the celestial planet (universe worlds; task 232): `visit empyrean`.
    pub empyrean: Option<u32>,
    /// Systems of other star clusters than the home's, nearest to the home system first (task
    /// 163; universe worlds).
    pub outside: Vec<u32>,
}

pub use rom_match::ScriptSetup;

/// A script step that is not a pick.
#[derive(Clone, Debug, PartialEq)]
pub enum ScriptAction {
    /// Select all of player one's ships.
    SelectShips,
    /// Select player one's orbital craft that are not aboard a carrier.
    SelectCraft,
    /// Select player one's finished buildings that train units other than from a city.
    SelectProducers,
    /// Select finished producers that offer track research.
    SelectResearchers,
    /// Box-select everything within `tiles` of a named live entity (task 140).
    BoxNear {
        target: String,
        tiles: u32,
        ctrl: bool,
    },
    /// Resolve a named entity against the live world and replay a click.
    EntityPick {
        target: String,
        right: bool,
        shift: bool,
    },
    /// Set the game speed in percent.
    Speed(u32),
    /// Write a named save.
    Save(String),
    /// Write a quick save.
    QuickSave,
    /// Open a page of the in-match menu.
    Menu(crate::sim_thread::MenuPage),
    /// Input for the render thread, as the window would send it.
    Input(Vec<rom_render::InputEvent>),
    /// A steady camera move until changed or stopped (task 247): the camera director's turn,
    /// dolly and pan, for slow shots in a scripted run.
    CameraMotion(CameraMotion),
    /// Show or hide the rankings panel, as F8 does (task 160).
    ToggleRankings,
    /// Close the new-age dialog if it is open, as a click does (task 193's screenshot).
    CloseAgeDialog,
    /// Open the enemy jump inhibitor notice for the first enemy field that holds player one
    /// (task 257's picture): `hud inhibitor-notice`.
    InhibitorNotice,
    /// The player orders the ascension at its library (task 76).
    Ascend(rom_sim::PlayerId),
    /// The ascended player takes the good, with its first avatar choice (task 235).
    Good(rom_sim::PlayerId),
    /// The ascended player of the good places a stellarator at a point of player one's home
    /// planet, turned to a facing (task 235).
    Stellarator(rom_sim::PlayerId, SurfacePos, u16),
    /// The person writes a line to a channel (tasks 76 and 94).
    Chat(crate::chat::Channel, String),
    /// A line arrives from another player: sender, channel, words (task 94).
    ChatFrom(rom_sim::PlayerId, crate::chat::Channel, String),
    /// Keys for the chat: named keys, or the characters of a text (task 94).
    ChatKeys(Vec<crate::chat::ChatKey>),
    /// The camera flies to a body and down to its globe (`visit rockN|planetN|=id`, task 77).
    Visit(u32),
    /// The camera flies to the star of that name, in its system (`visit star:Alpha_Centauri`,
    /// underscores for spaces; task 162).
    VisitStar(String),
    /// The camera turns the planet shown to centre a tile (`look F:x,y`, task 77).
    Look(SurfacePos),
    /// The pointer moves onto an entity as it is drawn, offset by `dx`, `dy` canvas pixels
    /// (`point <entity> [dx,dy]`, task 151). `target` is `#id` or a live name.
    PointAt { target: String, dx: f32, dy: f32 },
}

/// Has ascended `player` take the good with its first avatar choice (task 235): an ordinary
/// order.
pub fn take_good(
    world: &mut crate::selection::OrderSink<'_>,
    player: rom_sim::PlayerId,
) -> Result<(), String> {
    let avatar = world.avatar_choices(player).first().copied();
    world
        .submit(rom_sim::Command {
            player,
            executor: rom_sim::EntityId(0),
            kind: rom_sim::ASCEND_GOOD.into(),
            subject: avatar,
            target_entity: None,
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        })
        .map(|_| ())
        .map_err(|e| format!("good: {e}"))
}

/// Has ascended `player` of the good place a stellarator at `at` of `me`'s home planet (where
/// the script's points are), turned to `facing` (task 235): an ordinary order.
pub fn place_stellarator(
    world: &mut crate::selection::OrderSink<'_>,
    player: rom_sim::PlayerId,
    me: rom_sim::PlayerId,
    at: SurfacePos,
    facing: u16,
) -> Result<(), String> {
    let body = world.home_body(me).ok_or("stellarator: no home planet")?;
    let at = rom_sim::Pos {
        x: i32::try_from(at.x).map_err(|e| e.to_string())?,
        y: i32::try_from(at.y).map_err(|e| e.to_string())?,
        face: at.face,
        body,
    };
    world
        .submit(crate::stellarator_view::place_order(player, at, facing))
        .map(|_| ())
        .map_err(|e| format!("stellarator: {e}"))
}

/// Orders the ascension at a finished library of `player` (task 76): what pressing the button
/// does.
pub fn ascend(
    world: &mut crate::selection::OrderSink<'_>,
    player: rom_sim::PlayerId,
) -> Result<(), String> {
    let rules = std::sync::Arc::clone(world.rules());
    let (library, tech) = world
        .entities()
        .filter(|e| e.owner == player && e.build_progress.is_none())
        .find_map(|e| {
            let row = rules
                .production
                .get(&e.type_id)?
                .iter()
                .find(|p| rules.ascends(p.product_def_id))?;
            Some((e.id, row.product_def_id))
        })
        .ok_or("ascend: the player has no library")?;
    world
        .submit(rom_sim::Command {
            player,
            executor: library,
            kind: "research".into(),
            subject: Some(tech),
            target_entity: None,
            target_pos: None,
            queue: false,
            text: None,
            facing: None,
        })
        .map(|_| ())
        .map_err(|e| format!("ascend: {e}"))
}

impl ScriptContext {
    /// The names of one player's start.
    pub fn of(start: &PlayerStart) -> Self {
        Self {
            city: start.city.0,
            city_pos: (
                start.city_pos.x as f32 / 1000.0,
                start.city_pos.y as f32 / 1000.0,
            ),
            city_face: start.city_pos.face,
            builders: start.builders.iter().map(|b| b.0).collect(),
            rocks: Vec::new(),
            systems: Vec::new(),
            planets: Vec::new(),
            home: None,
            empyrean: None,
            outside: Vec::new(),
        }
    }
}

/// A parsed script: pick events in tick order.
#[derive(Clone, Debug, Default)]
pub struct Script {
    events: Vec<(u64, PickEvent)>,
    next: usize,
    actions: Vec<(u64, ScriptAction)>,
    next_action: usize,
    /// When the match ends, open the report at once instead of the end dialog (task 117).
    pub end_report: bool,
}

impl Script {
    /// Parses a script; an error names the line.
    pub fn parse(
        text: &str,
        context: &ScriptContext,
        offset: &dyn Fn(i64, i64) -> SurfacePos,
    ) -> Result<Self, String> {
        let mut events = Vec::new();
        let mut actions = Vec::new();
        let mut end_report = false;
        for (number, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let words: Vec<&str> = line.split_whitespace().collect();
            let tick = words.first().and_then(|t| t.parse::<u64>().ok());
            match (tick, words.get(1).copied()) {
                (
                    Some(_),
                    Some(
                        "grant-age" | "grant" | "drain" | "grant-tech" | "place" | "place-space"
                        | "place-orbit" | "colony" | "colony-far" | "auto-colony"
                        | "ascension-ready" | "research-all" | "jump-in" | "team" | "ask-team",
                    ),
                ) => {
                    continue;
                }
                (Some(_), Some("end-page")) => {
                    end_report = match words.get(2).copied() {
                        Some("report") => true,
                        Some("dialog") => false,
                        other => {
                            return Err(format!(
                                "line {}: end-page takes dialog or report, not {other:?}",
                                number + 1
                            ));
                        }
                    };
                    continue;
                }
                (Some(tick), Some("cam")) => {
                    if let Some(motion) = camera_motion(&words[2..]) {
                        let motion =
                            motion.map_err(|error| format!("line {}: {error}", number + 1))?;
                        actions.push((tick, ScriptAction::CameraMotion(motion)));
                        continue;
                    }
                    let input = camera_input(&words[2..])
                        .map_err(|error| format!("line {}: {error}", number + 1))?;
                    actions.push((tick, ScriptAction::Input(input)));
                    continue;
                }
                (Some(tick), Some("ships")) => {
                    actions.push((tick, ScriptAction::SelectShips));
                    continue;
                }
                (Some(tick), Some("craft")) => {
                    actions.push((tick, ScriptAction::SelectCraft));
                    continue;
                }
                (Some(tick), Some("rankings")) => {
                    actions.push((tick, ScriptAction::ToggleRankings));
                    continue;
                }
                (Some(tick), Some("age-close")) => {
                    actions.push((tick, ScriptAction::CloseAgeDialog));
                    continue;
                }
                (Some(tick), Some("hud")) if words.get(2) == Some(&"inhibitor-notice") => {
                    actions.push((tick, ScriptAction::InhibitorNotice));
                    continue;
                }
                (Some(tick), Some("researchers")) => {
                    actions.push((tick, ScriptAction::SelectResearchers));
                    continue;
                }
                (Some(tick), Some("producers")) => {
                    actions.push((tick, ScriptAction::SelectProducers));
                    continue;
                }
                (Some(tick), Some("save")) => {
                    let name = words[2..].join(" ");
                    actions.push((tick, ScriptAction::Save(name)));
                    continue;
                }
                (Some(tick), Some("menu")) => {
                    use crate::sim_thread::MenuPage;
                    let page = match words.get(2).copied() {
                        None | Some("main") => MenuPage::Main,
                        Some("save") => MenuPage::Save,
                        Some("load") => MenuPage::Load,
                        Some(other) => {
                            return Err(format!(
                                "line {}: unknown menu page {other:?}",
                                number + 1
                            ));
                        }
                    };
                    actions.push((tick, ScriptAction::Menu(page)));
                    continue;
                }
                (Some(tick), Some("ascend")) => {
                    let player = words
                        .get(2)
                        .and_then(|p| p.parse::<u32>().ok())
                        .ok_or_else(|| format!("line {}: ascend needs a player id", number + 1))?;
                    actions.push((tick, ScriptAction::Ascend(rom_sim::PlayerId(player))));
                    continue;
                }
                (Some(tick), Some("good")) => {
                    let player = words
                        .get(2)
                        .and_then(|p| p.parse::<u32>().ok())
                        .ok_or_else(|| format!("line {}: good needs a player id", number + 1))?;
                    actions.push((tick, ScriptAction::Good(rom_sim::PlayerId(player))));
                    continue;
                }
                (Some(tick), Some("stellarator")) => {
                    let at_line = |error: String| format!("line {}: {error}", number + 1);
                    let player = words
                        .get(2)
                        .and_then(|p| p.parse::<u32>().ok())
                        .ok_or_else(|| at_line("stellarator needs a player id".into()))?;
                    let (_, at) = point(words.get(3).copied().unwrap_or(""), context, offset)
                        .map_err(at_line)?;
                    let facing = match words.get(4) {
                        Some(f) => f
                            .parse::<u16>()
                            .map_err(|_| at_line(format!("bad facing {f}")))?,
                        None => 0,
                    };
                    actions.push((
                        tick,
                        ScriptAction::Stellarator(rom_sim::PlayerId(player), at, facing),
                    ));
                    continue;
                }
                (Some(tick), Some("look")) => {
                    let (_, at) = point(words.get(2).copied().unwrap_or(""), context, offset)
                        .map_err(|error| format!("line {}: {error}", number + 1))?;
                    actions.push((tick, ScriptAction::Look(at)));
                    continue;
                }
                (Some(tick), Some("point")) => {
                    let at_line = |error: String| format!("line {}: {error}", number + 1);
                    let word = words
                        .get(2)
                        .copied()
                        .ok_or_else(|| at_line("point needs an entity".into()))?;
                    let target = if dynamic_name(word) {
                        word.to_owned()
                    } else {
                        format!("#{}", entity(word, context).map_err(at_line)?)
                    };
                    let (dx, dy) = match words.get(3) {
                        Some(pair) => pixel_pair(pair).map_err(at_line)?,
                        None => (0.0, 0.0),
                    };
                    actions.push((tick, ScriptAction::PointAt { target, dx, dy }));
                    continue;
                }
                (Some(tick), Some("visit")) => {
                    let word = words.get(2).copied().unwrap_or("");
                    if let Some(name) = word.strip_prefix("star:") {
                        actions.push((tick, ScriptAction::VisitStar(name.replace('_', " "))));
                        continue;
                    }
                    let nth = |prefix: &str, list: &[u32]| {
                        word.strip_prefix(prefix)
                            .and_then(|n| n.parse::<usize>().ok())
                            .and_then(|n| list.get(n.wrapping_sub(1)).copied())
                    };
                    let body = word
                        .strip_prefix('=')
                        .and_then(|n| n.parse().ok())
                        .or(context.empyrean.filter(|_| word == "empyrean"))
                        .or_else(|| nth("rock", &context.rocks))
                        .or_else(|| nth("planet", &context.planets))
                        .ok_or_else(|| {
                            format!(
                                "line {}: visit needs rockN, planetN, empyrean or =id",
                                number + 1
                            )
                        })?;
                    actions.push((tick, ScriptAction::Visit(body)));
                    continue;
                }
                (Some(tick), Some("chat")) => {
                    // `chat [all|allies|celestial] words`; without a channel, the celestial one.
                    let (channel, rest) =
                        match words.get(2).and_then(|w| crate::chat::Channel::from_key(w)) {
                            Some(channel) => (channel, &words[3..]),
                            None => (crate::chat::Channel::Celestial, &words[2..]),
                        };
                    actions.push((tick, ScriptAction::Chat(channel, rest.join(" "))));
                    continue;
                }
                (Some(tick), Some("chatfrom")) => {
                    let from = words.get(2).and_then(|p| p.parse::<u32>().ok());
                    let channel = words.get(3).and_then(|w| crate::chat::Channel::from_key(w));
                    let (Some(from), Some(channel)) = (from, channel) else {
                        return Err(format!(
                            "line {}: chatfrom needs a player id, a channel and words",
                            number + 1
                        ));
                    };
                    actions.push((
                        tick,
                        ScriptAction::ChatFrom(
                            rom_sim::PlayerId(from),
                            channel,
                            words[4..].join(" "),
                        ),
                    ));
                    continue;
                }
                // `type words`: the characters go to the chat as key presses.
                (Some(tick), Some("type")) => {
                    let keys = words[2..]
                        .join(" ")
                        .chars()
                        .map(crate::chat::ChatKey::Char)
                        .collect();
                    actions.push((tick, ScriptAction::ChatKeys(keys)));
                    continue;
                }
                // `key enter|escape|tab|backspace|left|right|home|end|f7|...`: a named key.
                (Some(tick), Some("key"))
                    if words.get(2).is_some_and(|w| {
                        w.chars().count() > 1 && crate::chat::ChatKey::from_name(w).is_some()
                    }) =>
                {
                    let key = crate::chat::ChatKey::from_name(words[2]).expect("checked above");
                    actions.push((tick, ScriptAction::ChatKeys(vec![key])));
                    continue;
                }
                (Some(tick), Some("box-near")) => {
                    let target = words.get(2).filter(|w| dynamic_name(w));
                    let tiles = words.get(3).and_then(|t| t.parse::<u32>().ok());
                    let (Some(target), Some(tiles)) = (target, tiles) else {
                        return Err(format!(
                            "line {}: box-near needs a live name and a number of tiles",
                            number + 1
                        ));
                    };
                    actions.push((
                        tick,
                        ScriptAction::BoxNear {
                            target: (*target).to_owned(),
                            tiles,
                            ctrl: words.contains(&"ctrl"),
                        },
                    ));
                    continue;
                }
                (Some(tick), Some("quicksave")) => {
                    actions.push((tick, ScriptAction::QuickSave));
                    continue;
                }
                (Some(tick), Some("speed")) => {
                    let percent = words
                        .get(2)
                        .and_then(|p| p.parse::<u32>().ok())
                        .filter(|p| (1..=10_000).contains(p))
                        .ok_or_else(|| format!("line {}: speed takes 1 to 10000", number + 1))?;
                    actions.push((tick, ScriptAction::Speed(percent)));
                    continue;
                }
                _ => {}
            }
            if let (Some(tick), Some(command @ ("click" | "rclick"))) =
                (tick, words.get(1).copied())
                && let Some(target) = words.get(2).filter(|word| dynamic_name(word))
            {
                actions.push((
                    tick,
                    ScriptAction::EntityPick {
                        target: (*target).to_owned(),
                        right: command == "rclick",
                        shift: words.contains(&"shift"),
                    },
                ));
                continue;
            }
            let event = parse_line(line, context, offset)
                .map_err(|error| format!("line {}: {error}", number + 1))?;
            events.push(event);
        }
        events.sort_by_key(|(tick, _)| *tick);
        actions.sort_by_key(|(tick, _)| *tick);
        Ok(Self {
            events,
            next: 0,
            actions,
            next_action: 0,
            end_report,
        })
    }

    /// Non-pick steps whose tick has come, each returned once.
    pub fn due_actions(&mut self, tick: u64) -> Vec<ScriptAction> {
        let mut out = Vec::new();
        while let Some((at, action)) = self.actions.get(self.next_action) {
            if *at > tick {
                break;
            }
            out.push(action.clone());
            self.next_action += 1;
        }
        out
    }

    /// Events whose tick has come, each returned once.
    pub fn due(&mut self, tick: u64) -> Vec<PickEvent> {
        let mut out = Vec::new();
        while let Some((at, event)) = self.events.get(self.next) {
            if *at > tick {
                break;
            }
            out.push(event.clone());
            self.next += 1;
        }
        out
    }
}

fn entity(word: &str, context: &ScriptContext) -> Result<u32, String> {
    if word == "city" {
        return Ok(context.city);
    }
    if let Some(n) = word.strip_prefix("builder") {
        let n: usize = n
            .parse()
            .map_err(|_| format!("bad builder number in {word:?}"))?;
        return context
            .builders
            .get(n.wrapping_sub(1))
            .copied()
            .ok_or_else(|| format!("there is no {word}"));
    }
    word.strip_prefix('#')
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| format!("expected an entity (city, builderN, #id), got {word:?}"))
}

fn point(
    word: &str,
    context: &ScriptContext,
    offset: &dyn Fn(i64, i64) -> SurfacePos,
) -> Result<((f32, f32), SurfacePos), String> {
    let (relative, rest) = match word.strip_prefix('@') {
        Some(rest) => (true, rest),
        None => (false, word),
    };
    // `F:x,y`: tile x, y of face F of the planet shown (task 77).
    let (face, rest) = match rest.split_once(':') {
        Some((face, rest)) if !relative => (
            Some(
                face.parse::<u8>()
                    .ok()
                    .filter(|f| *f < 6)
                    .ok_or_else(|| format!("bad face in {word:?}"))?,
            ),
            rest,
        ),
        _ => (None, rest),
    };
    let (x, y) = rest
        .split_once(',')
        .ok_or_else(|| format!("expected a point x,y or @dx,dy, got {word:?}"))?;
    let parse = |t: &str| {
        t.parse::<f32>()
            .map_err(|_| format!("bad number {t:?} in {word:?}"))
    };
    let (x, y) = (parse(x)?, parse(y)?);
    if relative {
        let surface = offset((x * 1000.0).round() as i64, (y * 1000.0).round() as i64);
        Ok((
            (surface.x as f32 / 1000.0, surface.y as f32 / 1000.0),
            surface,
        ))
    } else {
        let surface = SurfacePos {
            face: face.unwrap_or(context.city_face),
            x: (x * 1000.0).round() as i64,
            y: (y * 1000.0).round() as i64,
        };
        Ok(((x, y), surface))
    }
}

fn parse_line(
    line: &str,
    context: &ScriptContext,
    offset: &dyn Fn(i64, i64) -> SurfacePos,
) -> Result<(u64, PickEvent), String> {
    let mut words = line.split_whitespace();
    let tick: u64 = words
        .next()
        .and_then(|t| t.parse().ok())
        .ok_or("a line starts with a tick number")?;
    let command = words.next().ok_or("missing command")?;
    let rest: Vec<&str> = words.collect();
    let mut modifiers = Modifiers::default();
    let mut double = false;
    let mut button = PointerButton::Left;
    let mut args = Vec::new();
    for word in &rest {
        match *word {
            "shift" => modifiers.shift = true,
            "ctrl" => modifiers.ctrl = true,
            "alt" => modifiers.alt = true,
            "double" => double = true,
            "left" => button = PointerButton::Left,
            "right" => button = PointerButton::Right,
            other => args.push(other),
        }
    }
    let arg = |n: usize| {
        args.get(n)
            .copied()
            .ok_or_else(|| format!("{command} needs more arguments"))
    };
    let event = match command {
        "box" => {
            let list = arg(0)?;
            let entities = if list == "builders" {
                context.builders.clone()
            } else {
                list.split(',')
                    .map(|w| entity(w, context))
                    .collect::<Result<_, _>>()?
            };
            PickEvent::BoxSelect {
                entities,
                modifiers,
            }
        }
        "click" | "rclick" => {
            let target = arg(0)?;
            let ((world_point, surface), entity) = match entity(target, context) {
                Ok(id) => (
                    (
                        context.city_pos,
                        SurfacePos {
                            face: context.city_face,
                            x: (context.city_pos.0 * 1000.0).round() as i64,
                            y: (context.city_pos.1 * 1000.0).round() as i64,
                        },
                    ),
                    Some(id),
                ),
                Err(_) => (point(target, context, offset)?, None),
            };
            if command == "click" {
                PickEvent::Click {
                    world_point,
                    surface,
                    entity,
                    modifiers,
                    double,
                    on_screen: Vec::new(),
                    place: false,
                }
            } else {
                PickEvent::RightClick {
                    world_point,
                    surface,
                    entity,
                    modifiers,
                }
            }
        }
        "hud" => {
            let region = match arg(0)? {
                "tab" => HudRegionKind::PaletteTab,
                "data" => HudRegionKind::DataTab,
                "top" => HudRegionKind::TopButton,
                "diplomacy" => HudRegionKind::DiplomacyButton,
                "diplomacy-close" => HudRegionKind::DiplomacyClose,
                "diplomacy-page" => HudRegionKind::DiplomacyPage,
                "rankings-page" => HudRegionKind::RankingsPage,
                "ascend-side" => HudRegionKind::AscendSide,
                "ascend-avatar" => HudRegionKind::AscendAvatar,
                "ascend-confirm" => HudRegionKind::AscendConfirm,
                "find-avatar" => HudRegionKind::FindAvatar,
                "notice" => HudRegionKind::NoticeButton,
                "assist" => HudRegionKind::AssistButton,
                "assist-fold" => HudRegionKind::AssistFold,
                "chat" => HudRegionKind::ChatLine,
                "arrow" => HudRegionKind::PaletteArrow,
                "slot" => HudRegionKind::CommandSlot,
                "queue" => HudRegionKind::QueueItem,
                "family" => HudRegionKind::PaletteGroup,
                "tile" => HudRegionKind::SelectionTile,
                "inside" => HudRegionKind::InsideWorker,
                "insideall" => HudRegionKind::InsideWorkerAll,
                "name" => HudRegionKind::CityName,
                other => return Err(format!("unknown HUD region {other:?}")),
            };
            let index = arg(1)?
                .parse()
                .map_err(|_| "the HUD index must be a number".to_owned())?;
            PickEvent::HudClick {
                region,
                index,
                button,
                modifiers,
            }
        }
        "brush-down" | "brush-move" => {
            let (world_point, surface) = point(arg(0)?, context, offset)?;
            PickEvent::Stroke {
                world_point,
                surface,
                start: command == "brush-down",
            }
        }
        "brush-up" => PickEvent::StrokeEnd,
        "hover" => {
            let (world_point, surface) = point(arg(0)?, context, offset)?;
            PickEvent::Hover {
                entity: None,
                world_point,
                surface,
            }
        }
        "key" => {
            let mut chars = arg(0)?.chars();
            match (chars.next(), chars.next()) {
                (Some(ch), None) => PickEvent::Hotkey {
                    ch: ch.to_ascii_lowercase(),
                    modifiers,
                },
                _ => return Err("key takes one character".into()),
            }
        }
        "escape" => PickEvent::Escape,
        "orbit" | "travel" => {
            let word = arg(0)?;
            let (prefix, list) = if command == "orbit" {
                ("rock", &context.rocks)
            } else {
                ("system", &context.systems)
            };
            let nth = |prefix: &str, list: &[u32]| {
                word.strip_prefix(prefix)
                    .and_then(|n| n.parse::<usize>().ok())
                    .and_then(|n| list.get(n.wrapping_sub(1)).copied())
            };
            let id = match word.strip_prefix('=') {
                Some(n) => n.parse().ok(),
                None if command == "orbit" && word.starts_with("planet") => {
                    nth("planet", &context.planets)
                }
                // Task 170b: the home planet, whose orbit a building in the air climbs to.
                None if command == "orbit" && word == "home" => context.home,
                None if command == "travel" && word.starts_with("outside") => {
                    nth("outside", &context.outside)
                }
                None => nth(prefix, list),
            }
            .ok_or_else(|| format!("{command} needs {prefix}N or =id, got {word:?}"))?;
            PickEvent::SpaceRightClick {
                surface: SurfacePos {
                    face: 0,
                    x: 0,
                    y: 0,
                },
                entity: None,
                body: (command == "orbit").then_some(id),
                system: (command == "travel").then_some(id),
                map_point: None,
                modifiers,
            }
        }
        // Task 233: a right click at a point of the system's plane (`plane x,y`, system units
        // east and south of the star) or of the star map (`starmap x,y,z`, catalogue map
        // units), where the powers of the good create a planet body or a star.
        "plane" => {
            let (x, y) = pixel_pair(arg(0)?)?;
            PickEvent::SpaceRightClick {
                surface: SurfacePos {
                    face: 0,
                    x: (x * 1000.0).round() as i64,
                    y: (y * 1000.0).round() as i64,
                },
                entity: None,
                body: None,
                system: None,
                map_point: None,
                modifiers,
            }
        }
        "starmap" => {
            let word = arg(0)?;
            let point = rom_sim::parse_map_point(word)
                .and_then(|[x, y, z]| {
                    Some([
                        i32::try_from(x).ok()?,
                        i32::try_from(y).ok()?,
                        i32::try_from(z).ok()?,
                    ])
                })
                .ok_or_else(|| format!("starmap takes x,y,z in map units, got {word:?}"))?;
            PickEvent::SpaceRightClick {
                surface: SurfacePos {
                    face: 0,
                    x: 0,
                    y: 0,
                },
                entity: None,
                body: None,
                system: None,
                map_point: Some(point),
                modifiers,
            }
        }
        other => return Err(format!("unknown command {other:?}")),
    };
    Ok((tick, event))
}

/// A pair of pixel numbers, `x,y`.
fn pixel_pair(word: &str) -> Result<(f32, f32), String> {
    let (x, y) = word
        .split_once(',')
        .ok_or_else(|| format!("expected x,y in pixels, got {word:?}"))?;
    let parse = |t: &str| {
        t.parse::<f32>()
            .map_err(|_| format!("bad number {t:?} in {word:?}"))
    };
    Ok((parse(x)?, parse(y)?))
}

/// The input events of a `cam` line.
fn camera_input(words: &[&str]) -> Result<Vec<rom_render::InputEvent>, String> {
    use rom_render::{InputEvent, Key};
    let pixel = pixel_pair;
    let shift = Modifiers {
        shift: words.contains(&"shift") || words.contains(&"rotate"),
        ..Modifiers::default()
    };
    let at = |n: usize| {
        words
            .get(n)
            .copied()
            .ok_or_else(|| "cam needs more arguments".to_owned())
            .and_then(pixel)
    };
    Ok(match words.first().copied() {
        Some("wheel") => {
            let steps = words
                .get(1)
                .and_then(|w| w.parse::<f32>().ok())
                .ok_or("cam wheel needs a number of steps")?;
            // `ctrl` last holds Ctrl: the wheel turns a building being placed (task 165).
            let ctrl = words.last() == Some(&"ctrl");
            let point = words.len() - usize::from(ctrl) > 2;
            let mut events = Vec::new();
            if point {
                let (x, y) = at(2)?;
                events.push(InputEvent::PointerMoved { x, y });
            }
            events.push(if ctrl {
                InputEvent::TurnWheel { steps }
            } else {
                InputEvent::Wheel { steps }
            });
            events
        }
        Some("drag") => {
            let ((x0, y0), (x1, y1)) = (at(1)?, at(2)?);
            let mut events = vec![
                InputEvent::PointerMoved { x: x0, y: y0 },
                InputEvent::ButtonDown {
                    button: PointerButton::Middle,
                    x: x0,
                    y: y0,
                    mods: shift,
                },
            ];
            for step in 1..=8 {
                let t = step as f32 / 8.0;
                events.push(InputEvent::PointerMoved {
                    x: x0 + (x1 - x0) * t,
                    y: y0 + (y1 - y0) * t,
                });
            }
            events.push(InputEvent::ButtonUp {
                button: PointerButton::Middle,
                x: x1,
                y: y1,
                mods: shift,
            });
            events
        }
        Some("dblclick") => {
            let (x, y) = at(1)?;
            let mods = Modifiers::default();
            let button = PointerButton::Left;
            vec![
                InputEvent::PointerMoved { x, y },
                InputEvent::ButtonDown { button, x, y, mods },
                InputEvent::ButtonUp { button, x, y, mods },
                InputEvent::ButtonDown { button, x, y, mods },
                InputEvent::ButtonUp { button, x, y, mods },
            ]
        }
        Some("key") => {
            // Under direct control (task 200) the letters steer: `w a s d`, `q e` turn, `use`
            // is the ability key (Space), `land` and `lift` (or `l` and `t`) land and take off
            // (task 230) and `v` the pilot's view (task 211).
            let key = words
                .get(1)
                .and_then(|w| match *w {
                    "use" => Some(Key::DriveUse),
                    "land" => Some(Key::DriveLand),
                    "lift" => Some(Key::DriveLift),
                    w => Key::from_name(w).or_else(|| Key::drive_key(w)),
                })
                .ok_or(
                    "cam key needs a camera key: up, down, left, right, shift+up, shift+down, f4, \
                     or under direct control w, a, s, d, q, e, v, use",
                )?;
            match words.get(2).copied() {
                Some("down") => vec![InputEvent::KeyDown(key)],
                Some("up") => vec![InputEvent::KeyUp(key)],
                _ => return Err("cam key needs down or up".into()),
            }
        }
        Some("point") => {
            let (x, y) = at(1)?;
            vec![InputEvent::PointerMoved { x, y }]
        }
        Some("click") => {
            let (x, y) = at(1)?;
            let button = PointerButton::Left;
            vec![
                InputEvent::PointerMoved { x, y },
                InputEvent::ButtonDown {
                    button,
                    x,
                    y,
                    mods: shift,
                },
                InputEvent::ButtonUp {
                    button,
                    x,
                    y,
                    mods: shift,
                },
            ]
        }
        Some("home") => vec![InputEvent::KeyDown(Key::FrameMap)],
        Some("focus") => vec![InputEvent::KeyDown(Key::FocusSelection)],
        Some("follow") => vec![InputEvent::KeyDown(Key::FollowSelection)],
        Some("sky") => vec![InputEvent::KeyDown(Key::SkyFromSun)],
        Some("lines") => vec![InputEvent::KeyDown(Key::ToggleConstellations)],
        other => return Err(format!("unknown camera command {other:?}")),
    })
}

fn dynamic_name(word: &str) -> bool {
    [
        "relic",
        "temple",
        "market",
        "city",
        "carrier",
        "trader",
        "ship",
        "enemy",
        "gather",
        "landing",
        "touchdown",
        "colony",
        "landed",
        "foecity",
        "foeship",
        "aircraft",
        "army",
        "foe",
        "transport",
        "avatar",
        "rival",
        "stellarator",
        "inhibitor",
    ]
    .iter()
    .any(|prefix| {
        word.strip_prefix(prefix)
            .is_some_and(|n| n.parse::<usize>().is_ok())
    })
}

/// Ground points named by the live world: `landingN` is open ground near the point below
/// player one's N-th carrier in orbit (within forty tiles), `colonyN` a city site nearest its N-th landed ship.
fn live_point(
    world: &rom_sim::World,
    player: rom_sim::PlayerId,
    target: &str,
) -> Result<Option<rom_sim::Pos>, String> {
    let nth = |prefix: &str, pick: &dyn Fn(&rom_sim::Entity) -> bool| {
        let n: usize = target.strip_prefix(prefix)?.parse().ok()?;
        world
            .entities()
            .filter(|e| e.owner == player && pick(e))
            .nth(n.wrapping_sub(1))
            .map(|e| e.id)
    };
    if target.starts_with("landing") {
        let ship = nth("landing", &|e| {
            world.is_carrier_type(e.type_id) && world.orbit(e.id).is_some()
        })
        .ok_or_else(|| format!("there is no {target}"))?;
        let below = world.orbit(ship).expect("orbiting carrier").pos;
        // Below it, else the nearest open ground up to forty tiles away (the ship moves there
        // within its orbit before it lands).
        let rings = [(0, 0)].into_iter().chain((1..=4).flat_map(|r| {
            let d = r * 10_000;
            [
                (d, 0),
                (-d, 0),
                (0, d),
                (0, -d),
                (d, d),
                (-d, d),
                (d, -d),
                (-d, -d),
            ]
        }));
        return rings
            .filter_map(|(dx, dy)| world.landing_site(ship, world.offset(below, dx, dy)))
            .next()
            .map(Some)
            .ok_or_else(|| format!("no open ground below {target}"));
    }
    // Task 170b: where the N-th own building in the air may land beside an own city of the
    // planet it is bound for, orbits or flies over: the city's centre or the first point on
    // the rings about it where the landing check passes.
    if target.starts_with("touchdown") {
        let building = nth("touchdown", &|e| world.airborne(e.id))
            .ok_or_else(|| format!("there is no {target}"))?;
        let flight = world
            .building_flight(building)
            .expect("building in the air");
        let planet = flight
            .target()
            .map(|t| t.body)
            .filter(|b| world.system_space(*b).is_none())
            .or_else(|| world.flight_planet(building))
            .ok_or_else(|| format!("{target} is bound for no planet"))?;
        let city = world
            .entities()
            .filter(|e| e.owner == player && e.pos.body == planet)
            .find(|e| {
                world.rules().entity_types[&e.type_id]
                    .territory
                    .as_ref()
                    .is_some_and(|t| t.is_city)
            })
            .map(|e| e.pos)
            .ok_or_else(|| format!("no own city where {target} is bound"))?;
        let rings = (6..=20).step_by(2).flat_map(|r| {
            let d = r * 1000;
            [
                (d, 0),
                (-d, 0),
                (0, d),
                (0, -d),
                (d, d),
                (-d, d),
                (d, -d),
                (-d, -d),
            ]
        });
        return rings
            .map(|(dx, dy)| world.offset(city, dx, dy))
            .find(|at| world.check_touch_down(building, *at, 0).is_ok())
            .map(Some)
            .ok_or_else(|| format!("no room to land {target}"));
    }
    if target.starts_with("colony") {
        let ship = nth("colony", &|e| world.is_landed(e.id))
            .ok_or_else(|| format!("there is no {target}"))?;
        let at = world.entity(ship).expect("landed ship").pos;
        return world
            .find_city_site(player, at.body, at)
            .map(Some)
            .ok_or_else(|| format!("no city site near {target}"));
    }
    Ok(None)
}

/// Resolve a screenshot alias using components, without bypassing normal pick/order handling.
/// A box over everything within `tiles` of a named live entity, on its body (task 140).
pub fn live_box(
    world: &rom_sim::World,
    player: rom_sim::PlayerId,
    target: &str,
    tiles: u32,
    ctrl: bool,
) -> Result<PickEvent, String> {
    let PickEvent::Click {
        entity: Some(centre),
        ..
    } = live_pick(world, player, target, false, false)?
    else {
        return Err(format!("{target} is not an entity"));
    };
    let at = world
        .entity(rom_sim::EntityId(centre))
        .ok_or_else(|| format!("there is no {target}"))?
        .pos;
    let reach = u64::from(tiles) * 1000;
    let entities = world
        .entities()
        .filter(|e| e.container_id.is_none())
        .filter(|e| world.distance(at, e.pos).is_some_and(|d| d <= reach))
        .map(|e| e.id.0)
        .collect();
    Ok(PickEvent::BoxSelect {
        entities,
        modifiers: Modifiers {
            ctrl,
            ..Modifiers::default()
        },
    })
}

pub fn live_pick(
    world: &rom_sim::World,
    player: rom_sim::PlayerId,
    target: &str,
    right: bool,
    shift: bool,
) -> Result<PickEvent, String> {
    use rom_rules::{ClaimMode, EntityClass, ProductionMode};
    let rules = world.rules();
    let modifiers = Modifiers {
        shift,
        ..Modifiers::default()
    };
    if let Some(pos) = live_point(world, player, target)? {
        let surface = SurfacePos {
            face: pos.face,
            x: i64::from(pos.x),
            y: i64::from(pos.y),
        };
        let world_point = (pos.x as f32 / 1000.0, pos.y as f32 / 1000.0);
        return Ok(if right {
            PickEvent::RightClick {
                surface,
                world_point,
                entity: None,
                modifiers,
            }
        } else {
            PickEvent::Click {
                surface,
                world_point,
                entity: None,
                modifiers,
                double: false,
                on_screen: Vec::new(),
                place: false,
            }
        });
    }
    let (name, n) = [
        "relic",
        "temple",
        "market",
        "city",
        "carrier",
        "trader",
        "ship",
        "enemy",
        "gather",
        "craft",
        "landed",
        "foecity",
        "foeship",
        "aircraft",
        "army",
        "foe",
        "transport",
        "avatar",
        "rival",
        "stellarator",
        "inhibitor",
    ]
    .iter()
    .find_map(|name| {
        target
            .strip_prefix(name)
            .and_then(|n| n.parse::<usize>().ok())
            .map(|n| (*name, n))
    })
    .ok_or_else(|| format!("unknown live entity {target}"))?;
    let trader = |id| {
        rules.entity_types[&id]
            .trader
            .as_ref()
            .is_some_and(|t| t.runs_routes)
    };
    let entity = world
        .entities()
        .filter(|e| e.container_id.is_none())
        .filter(|e| {
            let et = &rules.entity_types[&e.type_id];
            if name == "relic" {
                return et
                    .node
                    .as_ref()
                    .is_some_and(|n| n.claim_mode == ClaimMode::Carry);
            }
            // Task 235: any stellarator, whoever placed it.
            if name == "stellarator" {
                return world.is_stellarator(e.id);
            }
            // Task 257: any jump inhibitor, whoever built it.
            if name == "inhibitor" {
                return et.inhibitor.is_some();
            }
            // Task 232: another player's avatar on Empyrean.
            if name == "rival" {
                return e.owner != player && world.is_avatar(e.id);
            }
            if name == "foeship" {
                let own = world.players().find(|p| p.id == player).map(|p| p.team);
                return e.owner != rom_sim::PlayerId(0)
                    && world.is_spacecraft_type(e.type_id)
                    && world
                        .players()
                        .find(|p| p.id == e.owner)
                        .is_some_and(|p| Some(p.team) != own);
            }
            if name == "enemy" || name == "foecity" || name == "foe" {
                let own = world.players().find(|p| p.id == player).map(|p| p.team);
                let city = et.territory.as_ref().is_some_and(|t| t.is_city);
                let hostile = Some(e.pos.body) == world.home_body(player)
                    && e.owner != rom_sim::PlayerId(0)
                    && world
                        .players()
                        .find(|p| p.id == e.owner)
                        .is_some_and(|p| Some(p.team) != own);
                if name == "foe" {
                    return hostile && et.class == EntityClass::Unit;
                }
                return hostile && et.class == EntityClass::Building && city == (name == "foecity");
            }
            if e.owner != player || e.build_progress.is_some() {
                return false;
            }
            match name {
                "ship" => world.orbit(e.id).is_some(),
                "landed" => world.is_landed(e.id),
                "transport" => world.is_sea_carrier_type(e.type_id),
                "craft" => world.is_craft_type(e.type_id),
                "aircraft" => world.is_aircraft_type(e.type_id),
                "avatar" => world.is_avatar(e.id),
                "temple" => et.keeper.is_some(),
                "gather" => et.gather_site.is_some() && et.class == EntityClass::Building,
                "market" => {
                    et.class == EntityClass::Building
                        && rules
                            .production
                            .get(&et.id)
                            .into_iter()
                            .flatten()
                            .any(|r| r.mode == ProductionMode::Train && trader(r.product_def_id))
                }
                "city" => et.territory.as_ref().is_some_and(|t| t.is_city),
                "army" => {
                    et.class == EntityClass::Unit && !et.weapons.is_empty() && et.builder.is_none()
                }
                "trader" => trader(et.id),
                "carrier" => {
                    et.class == EntityClass::Unit
                        && rules.entity_types.values().any(|node| {
                            node.node.as_ref().is_some_and(|node| {
                                node.claim_mode == ClaimMode::Carry
                                    && node
                                        .claim_tag_id
                                        .is_some_and(|tag| rules.has_tag(et.id, tag))
                            })
                        })
                }
                _ => false,
            }
        })
        .nth(n.wrapping_sub(1))
        .ok_or_else(|| format!("there is no {target}"))?;
    let pos = world.orbit(entity.id).map_or(entity.pos, |orbit| orbit.pos);
    let surface = SurfacePos {
        face: pos.face,
        x: i64::from(pos.x),
        y: i64::from(pos.y),
    };
    let world_point = (pos.x as f32 / 1000.0, pos.y as f32 / 1000.0);
    Ok(if right {
        PickEvent::RightClick {
            surface,
            world_point,
            entity: Some(entity.id.0),
            modifiers,
        }
    } else {
        PickEvent::Click {
            surface,
            world_point,
            entity: Some(entity.id.0),
            modifiers,
            double: false,
            on_screen: Vec::new(),
            place: false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> ScriptContext {
        ScriptContext {
            city: 1,
            city_pos: (100.0, 50.0),
            city_face: 0,
            builders: vec![2, 3, 4],
            rocks: vec![40, 41],
            systems: vec![7],
            planets: vec![9],
            home: None,
            empyrean: None,
            outside: vec![12],
        }
    }

    /// A flat map: offsets from the city at (100, 50) tiles.
    fn offset(dx: i64, dy: i64) -> SurfacePos {
        SurfacePos {
            face: 0,
            x: 100_000 + dx,
            y: 50_000 + dy,
        }
    }

    #[test]
    fn parses_events_and_replays_each_once_in_tick_order() {
        let text = "
            # comment
            12 hover @8,-2
            5 box builders shift
            8 hud slot 3 right
            9 click city double
            10 key Q ctrl
            11 escape
        ";
        let mut script = Script::parse(text, &context(), &offset).expect("script");
        assert!(script.due(4).is_empty());
        assert_eq!(
            script.due(5),
            vec![PickEvent::BoxSelect {
                entities: vec![2, 3, 4],
                modifiers: Modifiers {
                    shift: true,
                    ..Modifiers::default()
                },
            }]
        );
        let later = script.due(100);
        assert_eq!(later.len(), 5);
        assert_eq!(
            later[0],
            PickEvent::HudClick {
                region: HudRegionKind::CommandSlot,
                index: 3,
                button: PointerButton::Right,
                modifiers: Modifiers::default(),
            }
        );
        assert!(matches!(
            later[1],
            PickEvent::Click {
                entity: Some(1),
                double: true,
                ..
            }
        ));
        assert_eq!(
            later[4],
            PickEvent::Hover {
                entity: None,
                world_point: (108.0, 48.0),
                surface: SurfacePos {
                    face: 0,
                    x: 108_000,
                    y: 48_000,
                },
            }
        );
        assert!(script.due(1000).is_empty());
    }

    #[test]
    fn space_commands_and_setup_lines() {
        let text = "
            0 grant-age age.starfaring
            0 grant res.metal 900
            5 ships
            6 speed 400
            7 orbit rock2
            8 travel system1
            9 orbit =12
        ";
        let setup = ScriptSetup::scan(text).unwrap();
        assert_eq!(setup.age.as_deref(), Some("age.starfaring"));
        assert_eq!(setup.grants, vec![("res.metal".to_owned(), 900)]);
        let mut script = Script::parse(text, &context(), &offset).unwrap();
        assert_eq!(
            script.due_actions(100),
            vec![ScriptAction::SelectShips, ScriptAction::Speed(400)]
        );
        let events = script.due(100);
        assert!(matches!(
            events[0],
            PickEvent::SpaceRightClick {
                body: Some(41),
                system: None,
                ..
            }
        ));
        assert!(matches!(
            events[1],
            PickEvent::SpaceRightClick {
                body: None,
                system: Some(7),
                ..
            }
        ));
        assert!(matches!(
            events[2],
            PickEvent::SpaceRightClick { body: Some(12), .. }
        ));
        assert!(Script::parse("1 orbit rock9", &context(), &offset).is_err());
        assert!(ScriptSetup::scan("1 grant res.food").is_err());
        // Task 104: ships sent to jump into the home system are set up, not replayed.
        let jump = "0 jump-in 2 unit.corvette";
        assert_eq!(
            ScriptSetup::scan(jump).unwrap().jump_ins,
            vec![(2, "unit.corvette".to_owned())]
        );
        assert!(Script::parse(jump, &context(), &offset).is_ok());
        assert!(ScriptSetup::scan("0 jump-in 2").is_err());
    }

    #[test]
    fn camera_motion_lines_set_steady_moves() {
        let text = "
            2 cam turn 6
            3 cam dolly -0.05
            4 cam pan 1.5,-2
            5 cam turn off
            6 cam pan off
        ";
        let mut script = Script::parse(text, &context(), &offset).unwrap();
        let motion = |actions: Vec<ScriptAction>| match actions.as_slice() {
            [ScriptAction::CameraMotion(motion)] => motion.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(motion(script.due_actions(2)), CameraMotion::Turn(Some(6.0)));
        assert_eq!(
            motion(script.due_actions(3)),
            CameraMotion::Dolly(Some(-0.05))
        );
        assert_eq!(
            motion(script.due_actions(4)),
            CameraMotion::Pan(Some((1.5, -2.0)))
        );
        assert_eq!(motion(script.due_actions(5)), CameraMotion::Turn(None));
        assert_eq!(motion(script.due_actions(6)), CameraMotion::Pan(None));
        assert!(Script::parse("1 cam turn fast", &context(), &offset).is_err());
        assert!(Script::parse("1 cam pan 3", &context(), &offset).is_err());
    }

    #[test]
    fn camera_lines_replay_window_input_and_space_ships_are_set_up() {
        use rom_render::{InputEvent, Key};
        let text = "
            0 place-space 1 unit.corvette 30,-5
            3 cam wheel -2 640,360
            4 cam drag 100,100 300,100 rotate
            5 cam dblclick 50,60
            6 cam key left down
            7 cam focus
            8 cam wheel 1 ctrl
            9 cam wheel -1 640,360 ctrl
        ";
        let setup = ScriptSetup::scan(text).unwrap();
        assert_eq!(
            setup.space_placements,
            vec![(1, "unit.corvette".to_owned(), 30_000, -5_000)]
        );
        let mut script = Script::parse(text, &context(), &offset).unwrap();
        let input = |actions: Vec<ScriptAction>| match actions.as_slice() {
            [ScriptAction::Input(events)] => events.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            input(script.due_actions(3)),
            vec![
                InputEvent::PointerMoved { x: 640.0, y: 360.0 },
                InputEvent::Wheel { steps: -2.0 }
            ]
        );
        let drag = input(script.due_actions(4));
        assert!(matches!(
            drag.first(),
            Some(InputEvent::PointerMoved { x: 100.0, .. })
        ));
        assert!(matches!(
            drag[1],
            InputEvent::ButtonDown {
                button: PointerButton::Middle,
                mods: Modifiers { shift: true, .. },
                ..
            }
        ));
        assert!(matches!(
            drag.last(),
            Some(InputEvent::ButtonUp { x: 300.0, .. })
        ));
        let presses = input(script.due_actions(5))
            .iter()
            .filter(|e| matches!(e, InputEvent::ButtonDown { .. }))
            .count();
        assert_eq!(presses, 2);
        assert_eq!(
            input(script.due_actions(6)),
            vec![InputEvent::KeyDown(Key::PanLeft)]
        );
        assert_eq!(
            input(script.due_actions(7)),
            vec![InputEvent::KeyDown(Key::FocusSelection)]
        );
        assert_eq!(
            input(script.due_actions(8)),
            vec![InputEvent::TurnWheel { steps: 1.0 }]
        );
        assert_eq!(
            input(script.due_actions(9)),
            vec![
                InputEvent::PointerMoved { x: 640.0, y: 360.0 },
                InputEvent::TurnWheel { steps: -1.0 }
            ]
        );
        assert!(Script::parse("1 cam spin", &context(), &offset).is_err());
        assert!(ScriptSetup::scan("0 place-space 1 unit.corvette 30").is_err());
    }

    #[test]
    fn errors_name_the_line() {
        let error = Script::parse("1 escape\n2 frobnicate", &context(), &offset).unwrap_err();
        assert!(error.starts_with("line 2:"), "{error}");
        assert!(Script::parse("x escape", &context(), &offset).is_err());
        assert!(Script::parse("3 click builder9", &context(), &offset).is_err());
    }
}
