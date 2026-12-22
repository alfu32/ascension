// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Ships, claims and transits in space: the plain data the simulation publishes, where each of
//! them stands in the system frame and the star-map frame, and picking among them. Nothing here
//! touches raylib.
//!
//! A ship stands in system space. When it holds a body (it is within orbit reach of one) its
//! position is the offset from that body in units of the orbit reach, so ships cluster around the
//! body however the frame is scaled; otherwise it is the offset from the star in orbit-radius
//! units, the units of [`crate::universe::BodyView::orbit_radius`]. The system frame maps both to
//! the same layout the bodies use.

use rom_geo::SurfacePos;

use crate::camera::{InputEvent, Modifiers, PointerButton};
use crate::entities::owner_color;
use crate::hud_layout::Rect;
use crate::overlay::Tri3;
use crate::pick::{DOUBLE_CLICK_MS, DRAG_PIXELS, PickEvent, View};
use crate::universe::{PlacedBody, UniverseScene, frame_to_orbit, orbit_to_frame};
use crate::zoom::Target;

/// Radius of the ring ships hold around a body, in radii of that body, at one orbit reach.
pub const CLUSTER_RADII: f32 = 1.9;
/// Least distance of a ship holding a body from that body's centre, in its radii.
pub const CLEAR_RADII: f32 = 1.3;
/// Smallest body radius the cluster ring is reckoned from, in system units: small moons and
/// asteroids still hold their ships clear of the body.
pub const CLUSTER_MIN_RADIUS: f32 = 100.0;
use crate::layers::SHIP_PICK_PIXELS;

/// A ship a click can pick: its id, its place in the frame and how it is drawn on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipPoint {
    /// Entity id.
    pub id: u32,
    /// Its place in the frame of the view.
    pub at: [f32; 3],
    /// Radius of its pick box on screen, in pixels: at least half its drawn length, never
    /// under [`SHIP_PICK_PIXELS`].
    pub reach: f32,
    /// Half its drawn length on screen, in pixels: a dragged box that touches it takes it.
    pub half: f32,
}

impl ShipPoint {
    /// A ship marked at `at` with the least pick box (a mark on the star map).
    pub fn mark(id: u32, at: [f32; 3]) -> Self {
        Self {
            id,
            at,
            reach: SHIP_PICK_PIXELS,
            half: 0.0,
        }
    }
}

/// One ship in system space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipView {
    /// Entity id.
    pub id: u32,
    /// Entity type id.
    pub kind: u16,
    /// Owning player.
    pub owner: u8,
    /// The system whose plane it is in (an id).
    pub system: u32,
    /// The body it holds, if any: then `x`, `y` are in orbit reaches from that body.
    pub body: Option<u32>,
    /// East offset, see the module documentation.
    pub x: f32,
    /// South offset, see the module documentation.
    pub y: f32,
    /// Heading in degrees clockwise from east.
    pub facing_deg: f32,
    /// Health 0..=1.
    pub hp_frac: f32,
    /// The composed model it is drawn with (its owner's faction and age); `None` keeps the
    /// plain hull.
    pub model: Option<crate::entities::ModelRef>,
}

/// A claimed resource body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClaimView {
    /// The body.
    pub body: u32,
    /// The claimant.
    pub owner: u8,
}

/// A capital as the player knows it (task 131): its system always, its planet from the planet
/// level on. The star map marks the system, the system view the planet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CapitalView {
    /// Whose capital it is.
    pub owner: u8,
    /// Its star system.
    pub system: u32,
    /// Its planet, when known.
    pub body: Option<u32>,
}

/// A habitable planet where a player has a city.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ColonyView {
    /// Its system.
    pub system: u32,
    /// The planet.
    pub body: u32,
    /// The player with a city there.
    pub owner: u8,
}

/// Who holds a resource body, as player one hears of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimState {
    /// Nobody keeps station there.
    Unclaimed,
    /// Player one, or an ally of player one, holds it and is paid.
    Yours,
    /// Another player holds it.
    Other(u8),
    /// Rivals keep station there together; nobody is paid.
    Contested,
}

/// What a resource body holds and what it pays, as the simulation reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceBodyView {
    /// The body.
    pub body: u32,
    /// Display name of the kind of body ("Tar Moon").
    pub kind_name: String,
    /// Display name of the resource it yields.
    pub resource_name: String,
    /// HUD atlas icon of the resource (`icons/res_...`).
    pub icon: String,
    /// The resource's colour, which tints the body and its marker.
    pub colour: [u8; 3],
    /// What holding it pays player one per income period, with player one's modifiers.
    pub per_period: i64,
    /// Length of the income period in game seconds.
    pub period_secs: i64,
    /// Who holds it.
    pub claim: ClaimState,
}

impl ResourceBodyView {
    /// "Oil +42 / 30 s": the resource and its yield.
    pub fn yield_text(&self) -> String {
        format!(
            "{} +{} / {} s",
            self.resource_name, self.per_period, self.period_secs
        )
    }
}

/// A ship between two systems.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransitView {
    /// Entity id.
    pub id: u32,
    /// Entity type id.
    pub kind: u16,
    /// Owning player.
    pub owner: u8,
    /// The system it left.
    pub from: u32,
    /// The system it is bound for.
    pub to: u32,
    /// Fraction of the leg flown, 0..=1.
    pub progress: f32,
    /// Whether the voyage is charting a route its player did not know (it takes longer).
    pub charting: bool,
}

/// A ship of player one or an ally charging its jump, where it stands in its system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChargeView {
    /// Entity id.
    pub id: u32,
    /// Fraction of the charge done, 0..=1.
    pub fraction: f32,
}

/// A star system where a jump inhibitor stands that player one knows of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldView {
    /// The system.
    pub system: u32,
    /// The inhibitor's owner.
    pub owner: u8,
    /// The owner's name, "Romans (2)", or "You" for player one's own.
    pub owner_name: String,
    /// Whether it holds player one's ships (an enemy's); otherwise it is player one's or an
    /// ally's and holds their enemies.
    pub enemy: bool,
    /// Hit points an enemy ship loses on jumping in near its planet (task 104); 0 strikes none.
    pub arrival_damage: u32,
    /// How much longer enemy ships charge in the system, percent.
    pub charge_pct: u32,
    /// Its field (task 257), as a phrase: "a 12-tile field around Sol III (wider orbit)".
    pub field: String,
}

/// A jump inhibitor's field the player knows of (task 257): a faint ring in the owner's colour
/// about its planet in the system view, or the ring at the rim for a field over the whole
/// system.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldView {
    /// The system.
    pub system: u32,
    /// The planet the inhibitor stands on.
    pub planet: u32,
    /// The inhibitor's owner.
    pub owner: u8,
    /// Whether it holds player one's ships (an enemy's).
    pub enemy: bool,
    /// Its radius in orbit reaches (`space.orbit_reach`): the unit of a ship's offset beside a
    /// body ([`ShipView::x`]).
    pub reaches: f32,
    /// Whether it covers the whole system (the solar tier).
    pub solar: bool,
    /// The words on hover: "Jump inhibitor field (Romans): wider orbit, 12 tiles".
    pub label: String,
}

/// A jump inhibitor's blow on a ship that jumped into its system (task 104), seen as a flash
/// where the ship arrived at the rim of the system's plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrikeView {
    /// The system.
    pub system: u32,
    /// East offset of the ship in the system's plane, as [`ShipView::x`] with no body.
    pub x: f32,
    /// South offset, as [`ShipView::y`] with no body.
    pub y: f32,
    /// Game ticks since it struck.
    pub age_ticks: u32,
    /// Whether the blow destroyed the ship: a larger flash.
    pub destroyed: bool,
}

/// An alert seen in space (task 118): a pulsing ring at the system on the star map, and at the
/// planet or the arrival point in the system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertView {
    /// The system.
    pub system: u32,
    /// The planet it happened on, if on a planet's surface; else it is at `x`, `y`.
    pub body: Option<u32>,
    /// East offset in the system's plane, as [`StrikeView::x`].
    pub x: f32,
    /// South offset, as [`StrikeView::y`].
    pub y: f32,
    /// Game ticks since it was raised.
    pub age_ticks: u32,
    /// Game ticks the marker lasts.
    pub life_ticks: u32,
    /// Attack or arrival.
    pub kind: crate::AlertMark,
}

impl AlertView {
    /// How strongly the marker shows now, 1 when fresh and fading out over its last quarter.
    pub fn strength(&self) -> f32 {
        let left = self.life_ticks.saturating_sub(self.age_ticks) as f32;
        (left / (self.life_ticks.max(4) as f32 / 4.0)).clamp(0.0, 1.0)
    }
}

/// The phase of an alert marker's pulse, 0..1, from the wall clock (one pulse a second).
pub fn alert_pulse() -> f32 {
    if let Some(still) = crate::scene::still_clock() {
        return still.fract();
    }
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f32()
        .fract()
}

/// A blast of an area weapon on a planet, seen from space as a flash on its globe (task 75).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlashView {
    /// The planet's body id.
    pub body: u32,
    /// Unit direction from the planet's centre to the blast, in the render frame of its globe.
    pub dir: [f32; 3],
    /// Game ticks since it struck.
    pub age_ticks: u32,
}

/// An ascension under way (task 76), shown to every player beside the system it runs in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountdownView {
    /// The system of the player's library.
    pub system: u32,
    /// The player ascending.
    pub owner: u8,
    /// "Ascension of Rome 04:10".
    pub text: String,
}

/// An ascended player's residence on the celestial home's planet (task 76).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidenceView {
    /// The player; its colour marks the residence.
    pub owner: u8,
    /// Its name.
    pub name: String,
    /// The side its player chose (task 232), marked beside the dome; `None` before the choice.
    pub side: Option<ResidenceSide>,
}

/// The side of an ascended player's residence (task 232).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidenceSide {
    /// The good: a pale gold mark.
    Good,
    /// The evil: a dark red mark.
    Evil,
}

impl ResidenceSide {
    /// The colour of its mark.
    pub fn colour(self) -> [u8; 3] {
        match self {
            Self::Good => [255, 232, 150],
            Self::Evil => [150, 20, 30],
        }
    }

    /// The word added to the residence's label.
    pub fn word(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Evil => "evil",
        }
    }
}

/// Game ticks a flash on a planet stays visible from space.
pub const FLASH_TICKS: u32 = 40;

/// Game ticks a jump inhibitor's strike on an arriving ship flashes (task 104).
pub const STRIKE_FLASH_TICKS: u32 = 80;

/// What the render thread draws in space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpaceSnapshot {
    /// Tick of the simulation the data stems from.
    pub tick: u64,
    /// The system whose claims are listed.
    pub system: Option<u32>,
    /// Ships the player sees in the space of every system, ascending by id.
    pub ships: Vec<ShipView>,
    /// Claimed bodies of that system.
    pub claims: Vec<ClaimView>,
    /// The resource bodies of that system with what they hold, ascending by body id.
    pub resources: Vec<ResourceBodyView>,
    /// Ships in transit anywhere on the star map.
    pub transits: Vec<TransitView>,
    /// Planets with cities, anywhere, that the player knows of; by system, body and owner.
    pub colonies: Vec<ColonyView>,
    /// The capitals the player knows, by owner (task 131).
    pub capitals: Vec<CapitalView>,
    /// The systems the player knows, ascending ids; `None` before the first report (all shown).
    pub known: Option<Vec<u32>>,
    /// The routes the player has charted, as system pairs (lower id first), ascending; `None`
    /// before the first report (all drawn).
    pub charted: Option<Vec<(u32, u32)>>,
    /// Ships of the player and its allies charging a jump, ascending by id.
    pub charges: Vec<ChargeView>,
    /// Systems with a jump inhibitor the player knows of, ascending by system.
    pub holds: Vec<HoldView>,
    /// The fields of the jump inhibitors the player knows of (task 257), by system.
    pub fields: Vec<FieldView>,
    /// Blasts on planets the player sees, newest last (task 75).
    pub flashes: Vec<FlashView>,
    /// Blows of jump inhibitors on arriving ships the player sees, oldest first (task 104).
    pub strikes: Vec<StrikeView>,
    /// The player's recent alerts, oldest first (task 118).
    pub alerts: Vec<AlertView>,
    /// Ascensions under way anywhere, by player (task 76).
    pub countdowns: Vec<CountdownView>,
    /// The ascended players living on the celestial home, by player (task 76).
    pub residences: Vec<ResidenceView>,
}

impl SpaceSnapshot {
    /// What the resource body `id` holds, if it is listed.
    pub fn resource_body(&self, id: u32) -> Option<&ResourceBodyView> {
        self.resources.iter().find(|r| r.body == id)
    }

    /// Whether the player knows system `id`: its bodies are drawn and named.
    pub fn knows(&self, id: u32) -> bool {
        self.known
            .as_ref()
            .is_none_or(|known| known.binary_search(&id).is_ok())
    }

    /// Whether the player has charted the route between systems `a` and `b`.
    pub fn charts(&self, a: u32, b: u32) -> bool {
        self.charted
            .as_ref()
            .is_none_or(|known| known.binary_search(&(a.min(b), a.max(b))).is_ok())
    }

    /// How far the ship `id` has charged its jump, if it is charging.
    pub fn charge_of(&self, id: u32) -> Option<f32> {
        self.charges.iter().find(|c| c.id == id).map(|c| c.fraction)
    }

    /// The jump inhibitor the player knows of in system `id`: an enemy's first.
    pub fn hold_of(&self, id: u32) -> Option<&HoldView> {
        self.holds
            .iter()
            .filter(|h| h.system == id)
            .max_by_key(|h| h.enemy)
    }
}

/// How a route of the star map is drawn for the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RouteSight {
    /// Charted: the whole line.
    Charted,
    /// Not charted: a faint stub leaving each end the player has seen, this share of the way.
    Stub {
        /// A stub leaves the first system.
        from_a: bool,
        /// A stub leaves the second system.
        from_b: bool,
    },
    /// Neither charted nor leaving a system the player has seen: not drawn.
    Hidden,
}

/// Share of an uncharted route's length its stub covers.
pub const ROUTE_STUB_SHARE: f32 = 0.33;

/// How the route between systems `a` and `b` is shown in `snapshot`.
pub fn route_sight(snapshot: &SpaceSnapshot, a: u32, b: u32) -> RouteSight {
    if snapshot.charts(a, b) {
        return RouteSight::Charted;
    }
    let (from_a, from_b) = (snapshot.knows(a), snapshot.knows(b));
    if from_a || from_b {
        RouteSight::Stub { from_a, from_b }
    } else {
        RouteSight::Hidden
    }
}

/// What a line of the star map stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapLineKind {
    /// A charted route: the whole line between two systems.
    Route,
    /// An uncharted route: a faint stub leaving a system the player has seen.
    Stub,
    /// A dash of a constellation's stick figure.
    Figure,
}

/// A charted route of the star map.
pub const ROUTE_LINE: [u8; 4] = [110, 140, 200, 110];
/// A route the player has not charted: a faint stub leaving the systems it has seen.
pub const ROUTE_STUB: [u8; 4] = [150, 175, 225, 120];
/// A constellation's stick figure on the star map, and in the sky from the Sun: a warm sand
/// that no route style uses, dashed, thin and under the routes.
pub const FIGURE_LINE: [u8; 4] = [225, 180, 110, 160];
pub const FIGURE_LINE_SKY: [u8; 4] = [230, 190, 120, 160];
/// Length of a dash of a constellation figure (and of the gap after it) as a share of the camera
/// distance: about ten pixels of a 720-pixel picture at the focus's depth.
pub const FIGURE_DASH: f32 = 0.012;

impl MapLineKind {
    /// The line's colour before the depth fade; `from_sun` for the sky seen from the Sun.
    pub fn colour(self, from_sun: bool) -> [u8; 4] {
        match self {
            Self::Route => ROUTE_LINE,
            Self::Stub => ROUTE_STUB,
            Self::Figure if from_sun => FIGURE_LINE_SKY,
            Self::Figure => FIGURE_LINE,
        }
    }
}

/// A line of the star map, in the star-map frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapLine {
    /// One end.
    pub a: [f32; 3],
    /// The other end.
    pub b: [f32; 3],
    /// What it stands for.
    pub kind: MapLineKind,
    /// The point whose depth fades it.
    pub at: [f32; 3],
}

/// Every line the star map draws between systems, in drawing order: the constellation figures
/// first when `figures` is on (dashed, dashes and gaps `dash` map units long, so they never read
/// as routes, and under them), then the routes as the player sees them (none from the Sun). Nothing else: the star map has no plane,
/// no rings and no drop lines (task 79); height and distance read from the stars themselves.
pub fn star_map_lines(
    scene: &UniverseScene,
    positions: &[[f32; 3]],
    shown: &[crate::zoom::MapShown],
    snapshot: &SpaceSnapshot,
    figures: bool,
    from_sun: bool,
    dash: f32,
) -> Vec<MapLine> {
    let mut lines = Vec::new();
    // Task 162: a route is drawn where both its ends reach (in the cluster view, the cluster's
    // routes and those leaving it, to their exits); a figure where both its stars show. An empty
    // `shown` shows everything.
    let place_if = |id: u32, least: &dyn Fn(&crate::zoom::MapShown) -> f32| {
        scene.system_index(id).and_then(|i| {
            shown
                .get(i)
                .is_none_or(|s| least(s) >= 0.5)
                .then(|| positions.get(i).copied())
                .flatten()
        })
    };
    let place = |id: u32| place_if(id, &|s| s.reach);
    if figures {
        for &(a, b) in &scene.figure {
            let star = |id: u32| place_if(id, &|s| s.opacity);
            let (Some(pa), Some(pb)) = (star(a), star(b)) else {
                continue;
            };
            let way = [0, 1, 2].map(|i| pb[i] - pa[i]);
            let length = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
            let dashes = (length / (2.0 * dash.max(1e-3))).round().clamp(2.0, 400.0) as u32;
            let point = |t: f32| [0, 1, 2].map(|i| pa[i] + way[i] * t);
            for dash in 0..dashes {
                let from = dash as f32 / dashes as f32;
                let to = (dash as f32 + 0.5) / dashes as f32;
                lines.push(MapLine {
                    a: point(from),
                    b: point(to),
                    kind: MapLineKind::Figure,
                    at: point(from),
                });
            }
        }
    }
    if from_sun {
        return lines;
    }
    for &(id_a, id_b) in &scene.routes {
        let (Some(pa), Some(pb)) = (place(id_a), place(id_b)) else {
            continue;
        };
        let along = |from: [f32; 3], to: [f32; 3]| {
            [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * ROUTE_STUB_SHARE)
        };
        match route_sight(snapshot, id_a, id_b) {
            RouteSight::Charted => lines.push(MapLine {
                a: pa,
                b: pb,
                kind: MapLineKind::Route,
                at: [0, 1, 2].map(|i| (pa[i] + pb[i]) / 2.0),
            }),
            RouteSight::Stub { from_a, from_b } => {
                for (from, to, shown) in [(pa, pb, from_a), (pb, pa, from_b)] {
                    if shown {
                        lines.push(MapLine {
                            a: from,
                            b: along(from, to),
                            kind: MapLineKind::Stub,
                            at: from,
                        });
                    }
                }
            }
            RouteSight::Hidden => {}
        }
    }
    lines
}

/// Flat marks built in the plane `y = centre.y` about `centre` (rings, arcs, diamonds), turned
/// to face a camera whose unit right and up are given: the plane's `x` becomes the screen's
/// right and its `-z` the screen's up. The star map has no plane to lay them in, so its marks
/// face the camera and never collapse into lines that could pass for routes.
pub fn facing(tris: Vec<Tri3>, centre: [f32; 3], right: [f32; 3], up: [f32; 3]) -> Vec<Tri3> {
    let toward = [
        right[1] * up[2] - right[2] * up[1],
        right[2] * up[0] - right[0] * up[2],
        right[0] * up[1] - right[1] * up[0],
    ];
    tris.into_iter()
        .map(|tri| Tri3 {
            v: tri.v.map(|p| {
                let d = [p[0] - centre[0], p[1] - centre[1], p[2] - centre[2]];
                [0, 1, 2].map(|i| centre[i] + right[i] * d[0] + toward[i] * d[1] - up[i] * d[2])
            }),
            colour: tri.colour,
        })
        .collect()
}

/// An arc of a flat annulus in the plane `y = centre.y`: `fraction` of the turn from the
/// direction `-z` (the top as the map is seen), clockwise seen from above.
pub fn arc(
    centre: [f32; 3],
    radius: f32,
    thickness: f32,
    fraction: f32,
    colour: [u8; 4],
    segments: u32,
) -> Vec<Tri3> {
    let steps = ((segments as f32 * fraction.clamp(0.0, 1.0)).ceil() as u32).max(1);
    let (inner, outer) = (radius - thickness / 2.0, radius + thickness / 2.0);
    let span = fraction.clamp(0.0, 1.0) * std::f32::consts::TAU;
    let point = |i: u32, r: f32| {
        let a = -std::f32::consts::FRAC_PI_2 + span * i as f32 / steps as f32;
        [centre[0] + r * a.cos(), centre[1], centre[2] + r * a.sin()]
    };
    if fraction <= 0.0 {
        return Vec::new();
    }
    (0..steps)
        .flat_map(|i| {
            let (a, b, c, d) = (
                point(i, inner),
                point(i, outer),
                point(i + 1, outer),
                point(i + 1, inner),
            );
            [
                Tri3 {
                    v: [a, b, c],
                    colour,
                },
                Tri3 {
                    v: [a, c, d],
                    colour,
                },
            ]
        })
        .collect()
}

/// The words for a system's jump inhibitor in the pointer's tooltip, if it has one (task 257:
/// the rule in one line, then the strike).
pub fn hold_text(hold: &HoldView) -> (String, String) {
    let strike = |whose: &str| match hold.arrival_damage {
        0 => String::new(),
        damage => format!(
            " · {whose} ships jumping in near its planet are struck for {damage} hit points"
        ),
    };
    let charge = hold.charge_pct;
    if hold.enemy {
        (
            format!(
                "{} hold {} with a jump inhibitor",
                hold.owner_name, hold.field
            ),
            format!(
                "Your ships fly out of it to jump and come in at its edge, charging {charge} % \
                 longer here{}",
                strike("Your")
            ),
        )
    } else {
        (
            match hold.owner_name.as_str() {
                "You" | "" => format!("Your jump inhibitor holds {}", hold.field),
                ally => format!(
                    "{ally}, your ally, hold {} with a jump inhibitor",
                    hold.field
                ),
            },
            format!(
                "Enemy ships fly out of it to jump and come in at its edge, charging {charge} % \
                 longer here{}",
                strike("Enemy")
            ),
        )
    }
}

/// How large a field's ring is drawn about its planet placed as `at`: its radius in orbit
/// reaches at the scale ships beside the planet are drawn ([`ship_frame_pos`]), and never inside
/// the planet's clear zone.
pub fn field_ring_radius(at: &PlacedBody, reaches: f32) -> f32 {
    let step = at.radius.max(CLUSTER_MIN_RADIUS) * CLUSTER_RADII;
    (reaches * step).max(at.radius * CLEAR_RADII * 1.1)
}

/// The field whose ring the frame point `point` (on the system plane) lies on, in system
/// `system` laid out as `placed`: within `slack` system units of the ring, or of the rim for a
/// field over the whole system (drawn at [`FIELD_RIM`] times the system's radius).
pub fn field_at<'a>(
    scene: &UniverseScene,
    placed: &[PlacedBody],
    fields: &'a [FieldView],
    system: u32,
    point: [f32; 3],
    slack: f32,
) -> Option<&'a FieldView> {
    fields.iter().filter(|f| f.system == system).find(|f| {
        let (centre, radius) = if f.solar {
            ([0.0; 3], crate::universe::SYSTEM_RADIUS * FIELD_RIM)
        } else {
            let Some(at) = scene
                .body_index(f.planet)
                .and_then(|index| placed.iter().find(|p| p.body == index))
            else {
                return false;
            };
            (at.pos, field_ring_radius(at, f.reaches))
        };
        let d = (point[0] - centre[0]).hypot(point[2] - centre[2]);
        (d - radius).abs() <= slack.max(radius * 0.08)
    })
}

/// The share of the system's radius at which the ring of a field over the whole system is
/// drawn.
pub const FIELD_RIM: f32 = 1.06;

/// [`hover_help`] with what the snapshot adds: a system with a jump inhibitor, or a star in
/// one, says what it does.
pub fn space_hover_help(
    scene: &UniverseScene,
    hover: SpaceHover,
    loaded: Option<usize>,
    ships: bool,
    snapshot: &SpaceSnapshot,
) -> (String, String) {
    let help = hover_help(
        scene,
        hover,
        loaded,
        ships,
        |id| snapshot.knows(id),
        |id| snapshot.resource_body(id).cloned(),
    );
    let system = match hover {
        SpaceHover::Target(Target::System(i)) => scene.systems.get(i).map(|s| s.id),
        SpaceHover::Target(Target::Cluster(_)) => None,
        SpaceHover::Target(Target::Body(i)) => scene
            .bodies
            .get(i)
            .filter(|b| b.kind == crate::universe::BodyViewKind::Star)
            .map(|b| b.system),
        _ => None,
    };
    match system.and_then(|id| snapshot.hold_of(id)) {
        Some(hold) => {
            let (held, what) = hold_text(hold);
            (format!("{} · {held}", help.0), what)
        }
        None => help,
    }
}

/// Where a ship stands in the system frame. `placed` are the bodies of the system as laid out by
/// [`UniverseScene::place_system`] and `outermost` its [`UniverseScene::system_outermost`].
pub fn ship_frame_pos(
    scene: &UniverseScene,
    placed: &[PlacedBody],
    outermost: f32,
    ship: &ShipView,
) -> [f32; 3] {
    if let Some(body) = ship.body.and_then(|id| scene.body_index(id))
        && let Some(at) = placed.iter().find(|p| p.body == body)
    {
        let step = at.radius.max(CLUSTER_MIN_RADIUS) * CLUSTER_RADII;
        // Never inside the body: a ship near its middle stands off at its rim (task 96, where
        // ships drawn at their true size beside a moon would vanish into it).
        let off = ship.x.hypot(ship.y) * step;
        let least = at.radius * CLEAR_RADII;
        let (dx, dy) = if off >= least {
            (ship.x * step, ship.y * step)
        } else if off > f32::EPSILON {
            (ship.x * step / off * least, ship.y * step / off * least)
        } else {
            (least, 0.0)
        };
        return [at.pos[0] + dx, at.pos[1], at.pos[2] + dy];
    }
    free_frame_pos(ship.x, ship.y, outermost)
}

/// Where a point of a system's plane held by no body (`x`, `y` as [`ShipView`]'s with no
/// body) stands in the system frame.
pub fn free_frame_pos(x: f32, y: f32, outermost: f32) -> [f32; 3] {
    let radius = x.hypot(y);
    if radius <= f32::EPSILON {
        return [0.0; 3];
    }
    let frame = orbit_to_frame(radius, outermost);
    [x / radius * frame, 0.0, y / radius * frame]
}

/// The direction in a system's plane (x east, y south, in any unit) that moves `ship`, drawn at
/// `at` in the system frame, along the frame direction `dir` there (task 201). Near a body a
/// ship's offset is drawn to scale, so the direction is the frame's; in open space the plane is
/// drawn stretched along the radius from the star, and the direction is turned back.
pub fn frame_dir_to_plane(
    ship: &ShipView,
    at: [f32; 3],
    dir: [f32; 3],
    outermost: f32,
) -> (f32, f32) {
    let flat = (dir[0], dir[2]);
    if ship.body.is_some() || at[0].hypot(at[2]) <= crate::universe::STAR_CLEAR {
        return flat;
    }
    let step = 10.0;
    let from = frame_to_orbit_point(at, outermost);
    let to = frame_to_orbit_point(
        [at[0] + dir[0] * step, at[1], at[2] + dir[2] * step],
        outermost,
    );
    let moved = (to.0 - from.0, to.1 - from.1);
    if moved.0.hypot(moved.1) <= f32::EPSILON {
        flat
    } else {
        moved
    }
}

/// The orbit-radius-unit offset from the star of a point of the system plane.
pub fn frame_to_orbit_point(frame: [f32; 3], outermost: f32) -> (f32, f32) {
    let radius = frame[0].hypot(frame[2]);
    if radius <= f32::EPSILON {
        return (0.0, 0.0);
    }
    let orbit = frame_to_orbit(radius, outermost);
    (frame[0] / radius * orbit, frame[2] / radius * orbit)
}

/// The place of a transit on the star map: `progress` of the way from `from` to `to`.
pub fn transit_point(from: [f32; 3], to: [f32; 3], progress: f32) -> [f32; 3] {
    let t = progress.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * t)
}

/// A ship, or the ships of one owner in one system, marked on the star map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapShipMark {
    /// The ships it stands for, ascending.
    pub ids: Vec<u32>,
    /// Owning player.
    pub owner: u8,
    /// Place on the star map.
    pub at: [f32; 3],
    /// Unit direction of travel along the lane in 3D, for a ship in transit.
    pub heading: Option<[f32; 3]>,
    /// The system it is bound for (an index of the scene's systems), for a ship in transit.
    pub bound_for: Option<usize>,
    /// The system it is in (an index), for ships in a system's space.
    pub system: Option<usize>,
    /// For a ship in transit, whether it is charting its route.
    pub charting: bool,
    /// How far the least charged of its ships charging a jump has charged, if any is.
    pub charge: Option<f32>,
}

/// Ships in transit whose progress along one lane differs by no more than this share of it
/// are drawn as one mark.
pub const TOGETHER_PROGRESS: f32 = 0.01;

/// The ship marks of the star map: every ship in transit at its place on its lane, heading for
/// its destination, and the ships in each system's space grouped by owner beside the system,
/// `beside` map units apart (a step toward the screen's right).
pub fn map_ship_marks(
    scene: &UniverseScene,
    positions: &[[f32; 3]],
    shown: &[crate::zoom::MapShown],
    snapshot: &SpaceSnapshot,
    beside: [f32; 3],
) -> Vec<MapShipMark> {
    // A ship shows where its system, or both ends of its route, are drawn (task 162: the cluster
    // view shows one cluster and the exits of its routes); an empty `shown` shows every ship.
    let reach = |i: usize| shown.get(i).map_or(1.0, |s| s.reach);
    let opacity = |i: usize| shown.get(i).map_or(1.0, |s| s.opacity);
    let mut marks: Vec<MapShipMark> = Vec::new();
    // Ships of one owner on one lane, side by side, are one mark that counts them (task 96).
    let mut lanes: Vec<(u8, u32, u32, bool, f32, usize)> = Vec::new();
    for transit in &snapshot.transits {
        let (Some(a), Some(b)) = (
            scene.system_index(transit.from),
            scene.system_index(transit.to),
        ) else {
            continue;
        };
        if reach(a).min(reach(b)) < 0.5 {
            continue;
        }
        if let Some(&(.., mark)) = lanes.iter().find(|l| {
            (l.0, l.1, l.2, l.3) == (transit.owner, transit.from, transit.to, transit.charting)
                && (l.4 - transit.progress).abs() <= TOGETHER_PROGRESS
        }) {
            let ids = &mut marks[mark].ids;
            ids.push(transit.id);
            ids.sort_unstable();
            continue;
        }
        lanes.push((
            transit.owner,
            transit.from,
            transit.to,
            transit.charting,
            transit.progress,
            marks.len(),
        ));
        let (from, to) = (positions[a], positions[b]);
        let way = [0, 1, 2].map(|i| to[i] - from[i]);
        let length = (way[0] * way[0] + way[1] * way[1] + way[2] * way[2]).sqrt();
        marks.push(MapShipMark {
            ids: vec![transit.id],
            owner: transit.owner,
            at: transit_point(from, to, transit.progress),
            heading: (length > 1e-3).then(|| way.map(|c| c / length)),
            bound_for: Some(b),
            system: None,
            charting: transit.charting,
            charge: None,
        });
    }
    let mut groups: std::collections::BTreeMap<(usize, u8), Vec<u32>> = Default::default();
    for ship in &snapshot.ships {
        if let Some(system) = scene
            .system_index(ship.system)
            .filter(|&i| opacity(i) >= 0.5)
        {
            groups
                .entry((system, ship.owner))
                .or_default()
                .push(ship.id);
        }
    }
    let mut slot: std::collections::BTreeMap<usize, f32> = Default::default();
    for ((system, owner), mut ids) in groups {
        ids.sort_unstable();
        let n = slot.entry(system).or_insert(0.0);
        let step = 1.0 + *n;
        *n += 1.0;
        let base = positions[system];
        let charge = ids
            .iter()
            .filter_map(|id| snapshot.charge_of(*id))
            .min_by(f32::total_cmp);
        marks.push(MapShipMark {
            ids,
            owner,
            at: [0, 1, 2].map(|i| base[i] + beside[i] * step),
            heading: None,
            bound_for: None,
            system: Some(system),
            charting: false,
            charge,
        });
    }
    marks
}

/// The size of a ship mark on the star map seen through `view` from camera distance `distance`,
/// in map units (a fixed share of the picture's height, about five pixels of 720), and the step
/// between the marks beside a system, toward the screen's right.
pub fn map_mark_scale(view: &crate::zoom::SpaceView, distance: f32) -> (f32, [f32; 3]) {
    let per_pixel = distance * 2.0 * 22.5_f32.to_radians().tan() / 720.0;
    let icon = per_pixel * 5.0;
    let f = [
        view.target[0] - view.eye[0],
        view.target[1] - view.eye[1],
        view.target[2] - view.eye[2],
    ];
    let u = view.up;
    // The camera's own right: horizontal for an upright camera, turned with a free one.
    let right = [
        f[1] * u[2] - f[2] * u[1],
        f[2] * u[0] - f[0] * u[2],
        f[0] * u[1] - f[1] * u[0],
    ];
    let length = (right[0] * right[0] + right[1] * right[1] + right[2] * right[2])
        .sqrt()
        .max(1e-6);
    (icon, right.map(|c| c / length * icon * 4.5))
}

/// Where a ship between systems shows in the plane of system `index`: at the rim, toward the
/// other end of its lane, with the direction it moves (outward when it left this system, inward
/// when it is bound for it). `None` for a transit that does not touch the system.
pub fn transit_at_rim(
    scene: &UniverseScene,
    positions: &[[f32; 3]],
    index: usize,
    transit: &TransitView,
) -> Option<([f32; 3], [f32; 3])> {
    let (a, b) = (
        scene.system_index(transit.from)?,
        scene.system_index(transit.to)?,
    );
    let (other, outward) = if a == index {
        (b, true)
    } else if b == index {
        (a, false)
    } else {
        return None;
    };
    let way = [
        positions[other][0] - positions[index][0],
        0.0,
        positions[other][2] - positions[index][2],
    ];
    let length = way[0].hypot(way[2]);
    if length <= 1e-3 {
        return None;
    }
    let toward = way.map(|c| c / length);
    let at = toward.map(|c| c * crate::universe::SYSTEM_RADIUS * 1.12);
    Some((at, if outward { toward } else { toward.map(|c| -c) }))
}

/// A flat arrowhead in the plane `y = at.y`, `size` units long, pointing along `dir`.
pub fn chevron(at: [f32; 3], dir: [f32; 3], size: f32, colour: [u8; 4]) -> Vec<Tri3> {
    let side = [-dir[2], 0.0, dir[0]];
    let point = |along: f32, across: f32| {
        [
            at[0] + dir[0] * along * size + side[0] * across * size,
            at[1],
            at[2] + dir[2] * along * size + side[2] * across * size,
        ]
    };
    let (tip, notch) = (point(0.75, 0.0), point(-0.2, 0.0));
    let (left, right) = (point(-0.6, -0.6), point(-0.6, 0.6));
    vec![
        Tri3 {
            v: [tip, left, notch],
            colour,
        },
        Tri3 {
            v: [tip, notch, right],
            colour,
        },
    ]
}

/// An arrowhead pointing along the 3D direction `dir`: two flat heads crossed at right angles
/// (one in the plane of `dir` and the horizontal, one perpendicular to it), so a ship climbing
/// between systems reads from above and from the side.
pub fn chevron3(at: [f32; 3], dir: [f32; 3], size: f32, colour: [u8; 4]) -> Vec<Tri3> {
    let cross = |a: [f32; 3], b: [f32; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let unit = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
        v.map(|c| c / l)
    };
    let dir = unit(dir);
    let reference = if dir[1].abs() < 0.95 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let side = unit(cross(reference, dir));
    let normal = unit(cross(dir, side));
    let mut out = Vec::new();
    for across in [side, normal] {
        let point = |along: f32, wide: f32| {
            [0, 1, 2].map(|i| at[i] + (dir[i] * along + across[i] * wide) * size)
        };
        let (tip, notch) = (point(0.75, 0.0), point(-0.2, 0.0));
        let (left, right) = (point(-0.6, -0.6), point(-0.6, 0.6));
        out.push(Tri3 {
            v: [tip, left, notch],
            colour,
        });
        out.push(Tri3 {
            v: [tip, notch, right],
            colour,
        });
    }
    out
}

/// A flat diamond of half-diagonal `size` in the plane `y = at.y`.
pub fn diamond(at: [f32; 3], size: f32, colour: [u8; 4]) -> Vec<Tri3> {
    let p = |dx: f32, dz: f32| [at[0] + dx * size, at[1], at[2] + dz * size];
    vec![
        Tri3 {
            v: [p(1.0, 0.0), p(0.0, 1.0), p(-1.0, 0.0)],
            colour,
        },
        Tri3 {
            v: [p(1.0, 0.0), p(-1.0, 0.0), p(0.0, -1.0)],
            colour,
        },
    ]
}

/// A ship's class marker (task 96) at `at`, `size` long, its nose along the unit vector
/// `along`, spread along the unit vector `across` (the marker lies in their plane, which the
/// caller turns toward the eye): a chevron, or for a capital ship a diamond drawn long.
pub fn class_marker(
    at: [f32; 3],
    along: [f32; 3],
    across: [f32; 3],
    size: f32,
    capital: bool,
    colour: [u8; 4],
) -> Vec<Tri3> {
    let point = |a: f32, c: f32| [0, 1, 2].map(|i| at[i] + (along[i] * a + across[i] * c) * size);
    let (nose, notch, left, right) = if capital {
        (
            point(1.0, 0.0),
            point(-0.7, 0.0),
            point(-0.1, -0.55),
            point(-0.1, 0.55),
        )
    } else {
        (
            point(0.75, 0.0),
            point(-0.2, 0.0),
            point(-0.6, -0.6),
            point(-0.6, 0.6),
        )
    };
    vec![
        Tri3 {
            v: [nose, left, notch],
            colour,
        },
        Tri3 {
            v: [nose, notch, right],
            colour,
        },
    ]
}

/// What the pointer rests on in space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpaceHover {
    /// A ship, by entity id.
    Ship(u32),
    /// A body or a system.
    Target(Target),
}

/// The two lines of help for what the pointer rests on: its name, then what can be done with it.
/// `loaded` is the planet whose globe is loaded; `ships` tells whether ships are selected;
/// `known` tells whether the player knows a system (by id).
pub fn hover_help(
    scene: &UniverseScene,
    hover: SpaceHover,
    loaded: Option<usize>,
    ships: bool,
    known: impl Fn(u32) -> bool,
    resource: impl Fn(u32) -> Option<ResourceBodyView>,
) -> (String, String) {
    let send = if ships {
        " · right-click: send the selected ships"
    } else {
        ""
    };
    match hover {
        SpaceHover::Ship(_) => (
            "Ship".to_owned(),
            "Click to select · Space flies to the selection, Shift + Space follows it".to_owned(),
        ),
        SpaceHover::Target(Target::System(i)) => match scene.systems.get(i) {
            Some(system) if known(system.id) => (
                format!("{} (star system)", system.name),
                format!("Double-click or scroll in to enter{send}"),
            ),
            // A jump into a system the player has not explored ends at its edge (task 111).
            Some(system) => (
                format!("{} (unexplored)", system.name),
                format!(
                    "Send a ship to learn what it holds{}",
                    if ships {
                        " · right-click: send the selected ships (they arrive at the edge)"
                    } else {
                        ""
                    }
                ),
            ),
            None => Default::default(),
        },
        // Named by the caller, who has the clusters ([`cluster_help`]).
        SpaceHover::Target(Target::Cluster(_)) => Default::default(),
        SpaceHover::Target(Target::Body(i)) => {
            let Some(body) = scene.bodies.get(i) else {
                return Default::default();
            };
            match body.kind {
                crate::universe::BodyViewKind::Star
                    if scene
                        .systems
                        .iter()
                        .any(|s| s.id == body.system && s.celestial) =>
                {
                    (
                        format!("{} (black hole at the galactic centre)", body.name),
                        "Double-click to centre the view on it".to_owned(),
                    )
                }
                crate::universe::BodyViewKind::Star => (
                    format!("{} (star)", body.name),
                    "Double-click to centre the view on the star".to_owned(),
                ),
                crate::universe::BodyViewKind::Celestial => (
                    format!("{} (the celestial home)", body.name),
                    "Ascended players live here; no ship can reach it".to_owned(),
                ),
                crate::universe::BodyViewKind::Habitable => (
                    format!("{} (planet)", body.name),
                    if loaded == Some(i) {
                        format!("Double-click or scroll in to land the camera{send}")
                    } else {
                        format!("Double-click or scroll in to fly there and land the camera{send}")
                    },
                ),
                crate::universe::BodyViewKind::Resource => {
                    let action = if ships {
                        "Double-click to fly there · right-click: orbit and claim it"
                    } else {
                        "Double-click to fly there · ships orbiting it claim it"
                    };
                    match resource(body.id) {
                        Some(r) => (
                            format!("{} · {}", r.kind_name, r.yield_text()),
                            format!("{} · {action}", claim_text(r.claim)),
                        ),
                        None => (format!("{} (resource body)", body.name), action.to_owned()),
                    }
                }
            }
        }
    }
}

/// The tooltip of a cluster on the disk, or of a route's exit toward it in the cluster view
/// (task 162): its name, its systems and what a double click does.
pub fn cluster_help(layout: &crate::galaxy::GalaxyLayout, group: usize) -> (String, String) {
    let Some(g) = layout.groups.get(group) else {
        return Default::default();
    };
    if g.celestial {
        return (
            format!("{} (the celestial home)", g.name),
            "Double-click to fly there".to_owned(),
        );
    }
    let systems = match g.members.len() {
        1 => "1 system".to_owned(),
        n => format!("{n} systems"),
    };
    (
        format!("{} ({systems})", g.name),
        "Double-click or scroll in to see its systems".to_owned(),
    )
}

/// The claim state in words for the tooltip.
pub fn claim_text(claim: ClaimState) -> String {
    match claim {
        ClaimState::Unclaimed => "Unclaimed".to_owned(),
        ClaimState::Yours => "Claimed by you".to_owned(),
        ClaimState::Other(player) => format!("Claimed by player {player}"),
        ClaimState::Contested => "Contested".to_owned(),
    }
}

/// The help lines of a level when the pointer rests on nothing: where the camera is and how to
/// move about and between levels. `cap` is the farthest level the player may reach;
/// `middle_pans` is the setting that gives the middle button the pan and Shift + middle the turn.
pub fn level_help(
    level: crate::zoom::Level,
    cap: crate::zoom::Level,
    middle_pans: bool,
) -> Option<(String, String)> {
    use crate::zoom::Level;
    let (turn, pan) = if middle_pans {
        ("Shift + middle-drag", "middle-drag")
    } else {
        ("Middle-drag", "Shift + middle-drag")
    };
    match level {
        Level::Surface | Level::Globe if cap >= Level::System => Some((
            "Planet: scroll out past the globe to see the star system".to_owned(),
            if middle_pans {
                "Middle-drag moves over the globe · Shift + middle-drag turns · Home: your planet"
                    .to_owned()
            } else {
                "Middle-drag turns the globe · Shift + middle-drag turns the view · Home: your planet"
                    .to_owned()
            },
        )),
        Level::Surface | Level::Globe => None,
        Level::System => Some((
            "Star system: scroll zooms to the cursor; double-click a planet to land".to_owned(),
            format!(
                "{turn} turns and tilts · {pan} pans · Home: your planet{}",
                if cap >= Level::Cluster {
                    " · scroll out: the cluster view"
                } else {
                    ""
                }
            ),
        )),
        Level::Cluster => Some((
            "Cluster view: scroll in on a system, or double-click it, to enter · a line leaving \
             the cluster is a route to the cluster named at its end · short stubs are routes not \
             yet charted: a first voyage charts them, slowly"
                .to_owned(),
            format!(
                "{turn} turns freely · {pan} pans · arrows fly, Shift + up/down rise and sink · \
                 F4 levels the view · scroll out: the clusters on the disk · Home: your planet"
            ),
        )),
        Level::Quadrant | Level::Galaxy => Some((
            format!(
                "{}: the star clusters on the galactic disk · scroll in on a cluster, or \
                 double-click it, to see its systems",
                level.title()
            ),
            format!(
                "{turn} turns freely · {pan} pans · arrows fly · F4 levels the view · Home: your \
                 planet"
            ),
        )),
    }
}

/// A ring around a claimed body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClaimRing {
    /// The body's id.
    pub body: u32,
    /// Centre in the system frame.
    pub centre: [f32; 3],
    /// Radius of the ring's middle in system units.
    pub radius: f32,
    /// Colour of the claimant.
    pub colour: [u8; 3],
}

/// The rings of the claimed bodies of the system laid out as `placed`, each in its claimant's
/// colour; claims of bodies outside the system are left out.
pub fn claim_rings(
    scene: &UniverseScene,
    placed: &[PlacedBody],
    claims: &[ClaimView],
) -> Vec<ClaimRing> {
    claims
        .iter()
        .filter_map(|claim| {
            let index = scene.body_index(claim.body)?;
            let at = placed.iter().find(|p| p.body == index)?;
            let [r, g, b] = owner_color(claim.owner);
            Some(ClaimRing {
                body: claim.body,
                centre: at.pos,
                radius: at.radius.max(CLUSTER_MIN_RADIUS) * CLUSTER_RADII * 1.2,
                colour: [r, g, b].map(|c| (c * 255.0).round() as u8),
            })
        })
        .collect()
}

/// The rings around the planets of `system` laid out as `placed` where players have cities,
/// one per owner in the owner's colour, each owner's a little wider than the one before.
pub fn colony_rings(
    scene: &UniverseScene,
    placed: &[PlacedBody],
    colonies: &[ColonyView],
    system: u32,
) -> Vec<ClaimRing> {
    let mut out: Vec<ClaimRing> = Vec::new();
    for colony in colonies.iter().filter(|c| c.system == system) {
        let Some(at) = scene
            .body_index(colony.body)
            .and_then(|index| placed.iter().find(|p| p.body == index))
        else {
            continue;
        };
        let rank = out.iter().filter(|r| r.body == colony.body).count() as f32;
        let [r, g, b] = owner_color(colony.owner);
        out.push(ClaimRing {
            body: colony.body,
            centre: at.pos,
            radius: at.radius * (COLONY_RING + COLONY_RING_STEP * rank),
            colour: [r, g, b].map(|c| (c * 255.0).round() as u8),
        });
    }
    out
}

/// The thin rings round the planets of `system` that hold a known capital (task 131), one per
/// owner, in the owner's colour, inside the colony rings.
pub fn capital_rings(
    scene: &UniverseScene,
    placed: &[PlacedBody],
    capitals: &[CapitalView],
    system: u32,
) -> Vec<ClaimRing> {
    let mut out: Vec<ClaimRing> = Vec::new();
    for (body, owner) in capitals
        .iter()
        .filter(|c| c.system == system)
        .filter_map(|c| Some((c.body?, c.owner)))
    {
        let Some(at) = scene
            .body_index(body)
            .and_then(|index| placed.iter().find(|p| p.body == index))
        else {
            continue;
        };
        let rank = out.iter().filter(|r| r.body == body).count() as f32;
        let [r, g, b] = owner_color(owner);
        out.push(ClaimRing {
            body,
            centre: at.pos,
            radius: at.radius * (CAPITAL_RING + CAPITAL_RING_STEP * rank),
            colour: [r, g, b].map(|c| (c * 255.0).round() as u8),
        });
    }
    out
}

/// Radius of a capital's ring in planet radii: inside the colony rings.
pub const CAPITAL_RING: f32 = 1.4;
/// How much wider each further capital's ring on the same planet is, in planet radii.
pub const CAPITAL_RING_STEP: f32 = 0.12;

/// Radius of a colony ring in planet radii.
pub const COLONY_RING: f32 = 1.8;
/// How much wider each further owner's ring on the same planet is, in planet radii.
pub const COLONY_RING_STEP: f32 = 0.45;

/// For the star map: each system with colonies, as `(system index, owner, rank)`, the rank
/// counting the owners already ringed around that system.
pub fn map_colony_rings(scene: &UniverseScene, colonies: &[ColonyView]) -> Vec<(usize, u8, u8)> {
    let mut out: Vec<(usize, u8, u8)> = Vec::new();
    for colony in colonies {
        let Some(index) = scene.system_index(colony.system) else {
            continue;
        };
        if out
            .iter()
            .any(|(i, o, _)| *i == index && *o == colony.owner)
        {
            continue;
        }
        let rank = out.iter().filter(|(i, _, _)| *i == index).count() as u8;
        out.push((index, colony.owner, rank));
    }
    out
}

/// A flat annulus in the plane `y = centre.y` as triangles of `segments` steps.
pub fn annulus(
    centre: [f32; 3],
    radius: f32,
    thickness: f32,
    colour: [u8; 4],
    segments: u32,
) -> Vec<Tri3> {
    let (inner, outer) = (radius - thickness / 2.0, radius + thickness / 2.0);
    let point = |i: u32, r: f32| {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        [centre[0] + r * a.cos(), centre[1], centre[2] + r * a.sin()]
    };
    (0..segments)
        .flat_map(|i| {
            let (a, b, c, d) = (
                point(i, inner),
                point(i, outer),
                point(i + 1, outer),
                point(i + 1, inner),
            );
            [
                Tri3 {
                    v: [a, b, c],
                    colour,
                },
                Tri3 {
                    v: [a, c, d],
                    colour,
                },
            ]
        })
        .collect()
}

/// Where the ray through pixel (`px`, `py`) meets the system plane `y = 0`, seen from above or
/// below it.
pub fn plane_point(view: &View, px: f32, py: f32) -> Option<[f32; 3]> {
    let dir = view.ray(px, py);
    let eye = view.eye();
    if dir[1].abs() <= 1e-5 {
        return None;
    }
    let t = -eye[1] / dir[1];
    (t > 0.0).then(|| [eye[0] + dir[0] * t, 0.0, eye[2] + dir[2] * t])
}

/// The ship nearest to `cursor` among `ships` whose pick box reaches it: within its
/// [`ShipPoint::reach`] on screen (the drawn size, never under [`SHIP_PICK_PIXELS`]), plus
/// `slack` pixels that forgive a pointer just beside it (task 151); nearest first, ties by id.
pub fn nearest_ship(
    view: &View,
    ships: &[ShipPoint],
    cursor: (f32, f32),
    slack: f32,
) -> Option<u32> {
    ships
        .iter()
        .filter_map(|ship| {
            let (x, y, _) = view.project(ship.at)?;
            let reach = ship.reach.max(SHIP_PICK_PIXELS) + slack.max(0.0);
            let (dx, dy) = ((x - cursor.0).abs(), (y - cursor.1).abs());
            // The pick box is square about the ship's centre.
            (dx <= reach && dy <= reach).then_some((dx.hypot(dy), ship.id))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, id)| id)
}

/// The ships a dragged `rect` takes, in id order: those whose drawn length on screen reaches
/// into it (their centre inside it, for a ship drawn small).
pub fn ships_in_rect(view: &View, ships: &[ShipPoint], rect: Rect) -> Vec<u32> {
    let mut ids: Vec<u32> = ships
        .iter()
        .filter(|ship| {
            view.project(ship.at).is_some_and(|(x, y, _)| {
                let dx = (rect.x - x).max(x - (rect.x + rect.w)).max(0.0);
                let dy = (rect.y - y).max(y - (rect.y + rect.h)).max(0.0);
                rect.contains(x, y) || dx.hypot(dy) <= ship.half
            })
        })
        .map(|ship| ship.id)
        .collect();
    ids.sort_unstable();
    ids
}

/// The groups of ship markers that overlap on screen. `marks` are each marker's owner, place in
/// pixels and radius in pixels, in id order; a marker joins the first group of its owner whose
/// first marker lies within the larger of their radii, else starts a group. Indices into
/// `marks`, each group in order.
pub fn overlapping_marks(marks: &[(u8, f32, f32, f32)]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (i, &(owner, x, y, radius)) in marks.iter().enumerate() {
        let joined = groups.iter_mut().find(|group| {
            let (o, gx, gy, gr) = marks[group[0]];
            o == owner && (x - gx).hypot(y - gy) <= radius.max(gr)
        });
        match joined {
            Some(group) => group.push(i),
            None => groups.push(vec![i]),
        }
    }
    groups
}

/// How much farther than its own overlap two ships stay together if they were last frame.
const GROUP_HOLD: f32 = 1.4;

/// The groups of ships that overlap on screen, steady from frame to frame (task 105). `ships`
/// are each ship's id, owner, place in pixels and radius in pixels, in id order; `held` maps a
/// ship to the leader of the group it was in last frame. Ships of one owner whose centres lie
/// within the larger of their radii are linked, and a chain of links is one group, so a tight
/// fleet is one count. Two ships that were in one group stay linked while they lie within
/// [`GROUP_HOLD`] times as far, so a pair drifting across the edge of overlap does not flicker.
/// Indices into `ships`: each group in order, groups by their first ship.
pub fn sticky_groups(
    ships: &[(u32, u8, f32, f32, f32)],
    held: &std::collections::BTreeMap<u32, u32>,
) -> Vec<Vec<usize>> {
    let mut root: Vec<usize> = (0..ships.len()).collect();
    fn find(root: &mut [usize], mut i: usize) -> usize {
        while root[i] != i {
            root[i] = root[root[i]];
            i = root[i];
        }
        i
    }
    for (i, &(id_a, owner_a, ax, ay, ra)) in ships.iter().enumerate() {
        for (j, &(id_b, owner_b, bx, by, rb)) in ships.iter().enumerate().skip(i + 1) {
            if owner_a != owner_b {
                continue;
            }
            let together = held.get(&id_a).is_some_and(|l| held.get(&id_b) == Some(l));
            let reach = ra.max(rb) * if together { GROUP_HOLD } else { 1.0 };
            if (ax - bx).hypot(ay - by) <= reach {
                let (x, y) = (find(&mut root, i), find(&mut root, j));
                root[x.max(y)] = x.min(y);
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut slot = vec![usize::MAX; ships.len()];
    for i in 0..ships.len() {
        let r = find(&mut root, i);
        if slot[r] == usize::MAX {
            slot[r] = groups.len();
            groups.push(Vec::new());
        }
        groups[slot[r]].push(i);
    }
    groups
}

/// What a space pick needs to know about the frame.
pub struct SpaceContext<'a> {
    /// View of the canvas through the active space camera.
    pub view: View,
    /// True at the star-map level, false at the system level.
    pub star_map: bool,
    /// Ships of the system with their frame positions and pick boxes (system level), or their
    /// marks (star map).
    pub ships: &'a [ShipPoint],
    /// What a click can hit: bodies at the system level, systems on the star map, with screen
    /// markers as in [`crate::zoom::ZoomCamera::markers`].
    pub markers: &'a [(Target, (f32, f32, f32))],
    /// The universe, to turn markers into ids.
    pub scene: &'a UniverseScene,
    /// The system's outermost orbit, for ground points.
    pub outermost: f32,
    /// Pixels beyond a ship's pick box that still take it ([`crate::PICK_SLACK`] at the HUD's
    /// scale).
    pub slack: f32,
    /// The camera, whose [`crate::zoom::ZoomCamera::target_at`] finds the place under the
    /// pointer exactly as a double click does; without it, the nearest of `markers`.
    pub zoom: Option<&'a crate::zoom::ZoomCamera>,
}

impl SpaceContext<'_> {
    /// The place under `cursor` that a double click would fly to.
    fn target_at(&self, cursor: (f32, f32)) -> Option<Target> {
        if let Some(zoom) = self.zoom {
            return zoom.target_at(&self.view, cursor.0, cursor.1);
        }
        let rects: Vec<(f32, f32, f32)> = self.markers.iter().map(|m| m.1).collect();
        crate::zoom::nearest_marker(&rects, cursor).map(|i| self.markers[i].0)
    }

    fn ship_at(&self, cursor: (f32, f32)) -> Option<u32> {
        nearest_ship(&self.view, self.ships, cursor, self.slack)
    }

    /// Every ship drawn at the same mark as `id` (a fleet beside a system on the star map).
    fn mark_of(&self, id: u32) -> Vec<u32> {
        let Some(at) = self.ships.iter().find(|s| s.id == id).map(|s| s.at) else {
            return vec![id];
        };
        let mut ids: Vec<u32> = self
            .ships
            .iter()
            .filter(|s| s.at == at)
            .map(|s| s.id)
            .collect();
        ids.sort_unstable();
        ids
    }

    fn ground(&self, cursor: (f32, f32)) -> (f32, f32) {
        plane_point(&self.view, cursor.0, cursor.1)
            .map_or((0.0, 0.0), |p| frame_to_orbit_point(p, self.outermost))
    }
}

fn surface_of(point: (f32, f32)) -> SurfacePos {
    SurfacePos {
        face: 0,
        x: (point.0 * 1000.0).round() as i64,
        y: (point.1 * 1000.0).round() as i64,
    }
}

#[derive(Clone, Copy, Debug)]
struct Press {
    x: f32,
    y: f32,
    mods: Modifiers,
    dragging: bool,
}

/// Turns pointer input over system space into pick events: clicks select ships, drags box-select
/// them, and a right click names a ship, a body, a system or a point to order against.
#[derive(Clone, Debug, Default)]
pub struct SpacePicker {
    pointer: Option<(f32, f32)>,
    press: Option<Press>,
    last_click: Option<(u64, f32, f32)>,
}

impl SpacePicker {
    /// The box being dragged, in canvas pixels.
    pub fn drag_rect(&self) -> Option<Rect> {
        let press = self.press.filter(|p| p.dragging)?;
        let (x, y) = self.pointer?;
        Some(Rect::new(
            press.x.min(x),
            press.y.min(y),
            (x - press.x).abs(),
            (y - press.y).abs(),
        ))
    }

    /// Records the pointer without picking (it moves a camera drag).
    pub fn track(&mut self, x: f32, y: f32) {
        self.pointer = Some((x, y));
    }

    /// Drops a press in progress (a double click started a flight).
    pub fn cancel(&mut self) {
        self.press = None;
    }

    /// Applies one input event over the space view (not over the HUD); the returned events go to
    /// the simulation thread.
    pub fn handle(&mut self, event: InputEvent, ctx: &SpaceContext, now_ms: u64) -> Vec<PickEvent> {
        let mut out = Vec::new();
        match event {
            InputEvent::PointerMoved { x, y } => {
                self.pointer = Some((x, y));
                if let Some(press) = &mut self.press
                    && (x - press.x).hypot(y - press.y) > DRAG_PIXELS
                {
                    press.dragging = true;
                }
            }
            InputEvent::PointerLeft => self.pointer = None,
            InputEvent::ButtonDown {
                button: PointerButton::Left,
                x,
                y,
                mods,
            } => {
                self.pointer = Some((x, y));
                self.press = Some(Press {
                    x,
                    y,
                    mods,
                    dragging: false,
                });
            }
            InputEvent::ButtonDown {
                button: PointerButton::Right,
                x,
                y,
                mods,
            } => {
                self.pointer = Some((x, y));
                out.push(self.right_click(ctx, (x, y), mods));
            }
            InputEvent::ButtonUp {
                button: PointerButton::Left,
                x,
                y,
                mods,
            } => {
                self.pointer = Some((x, y));
                if let Some(press) = self.press.take() {
                    out.extend(self.finish(press, ctx, (x, y), mods, now_ms));
                }
            }
            InputEvent::ReleaseAll => self.press = None,
            _ => {}
        }
        out
    }

    fn right_click(&self, ctx: &SpaceContext, cursor: (f32, f32), mods: Modifiers) -> PickEvent {
        let entity = ctx.ship_at(cursor);
        let (mut body, mut system) = (None, None);
        match ctx.target_at(cursor) {
            Some(Target::Body(i)) if entity.is_none() => {
                body = ctx
                    .scene
                    .bodies
                    .get(i)
                    .filter(|b| b.kind != crate::universe::BodyViewKind::Star)
                    .map(|b| b.id);
            }
            Some(Target::System(i)) => system = ctx.scene.systems.get(i).map(|s| s.id),
            _ => {}
        }
        let map_point = ctx
            .zoom
            .and_then(|zoom| zoom.map_point_at(&ctx.view, cursor.0, cursor.1));
        PickEvent::SpaceRightClick {
            surface: surface_of(ctx.ground(cursor)),
            entity,
            body,
            system,
            map_point,
            modifiers: mods,
        }
    }

    fn finish(
        &mut self,
        press: Press,
        ctx: &SpaceContext,
        (x, y): (f32, f32),
        mods: Modifiers,
        now_ms: u64,
    ) -> Option<PickEvent> {
        let mods = Modifiers {
            shift: mods.shift || press.mods.shift,
            ctrl: mods.ctrl || press.mods.ctrl,
            alt: mods.alt || press.mods.alt,
        };
        if press.dragging {
            self.last_click = None;
            let rect = Rect::new(
                press.x.min(x),
                press.y.min(y),
                (x - press.x).abs(),
                (y - press.y).abs(),
            );
            return Some(PickEvent::BoxSelect {
                entities: ships_in_rect(&ctx.view, ctx.ships, rect),
                modifiers: mods,
            });
        }
        // A click on a place in space keeps the selection (task 176): its double click flies
        // the camera there, and the selected ships wait for a right click.
        let place = ctx.target_at((x, y)).is_some();
        if ctx.star_map {
            // On the star map a click takes the ships of the mark under it: a ship between
            // systems, or the fleet beside a system. A click on a system, a cluster or a
            // route's end with no ship there gives nothing.
            let ship = ctx.ship_at((x, y));
            if ship.is_none() && place {
                return None;
            }
            let entities = ship.map_or_else(Vec::new, |id| ctx.mark_of(id));
            return Some(PickEvent::BoxSelect {
                entities,
                modifiers: mods,
            });
        }
        let double = self.last_click.is_some_and(|(at, lx, ly)| {
            now_ms.saturating_sub(at) <= DOUBLE_CLICK_MS && (lx - x).hypot(ly - y) <= DRAG_PIXELS
        });
        self.last_click = if double { None } else { Some((now_ms, x, y)) };
        let point = ctx.ground((x, y));
        let on_screen = if double {
            let (w, h) = ctx.view.size();
            ships_in_rect(&ctx.view, ctx.ships, Rect::new(0.0, 0.0, w, h))
        } else {
            Vec::new()
        };
        Some(PickEvent::Click {
            world_point: point,
            surface: surface_of(point),
            entity: ctx.ship_at((x, y)),
            modifiers: mods,
            double,
            on_screen,
            place,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::universe::{BodyViewKind, SYSTEM_RADIUS, sample_scene};

    /// Distance from `p` to the segment from `a` to `b`.
    fn off_segment(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
        let ab = [0, 1, 2].map(|i| b[i] - a[i]);
        let ap = [0, 1, 2].map(|i| p[i] - a[i]);
        let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
        let t = (dot(ap, ab) / dot(ab, ab).max(1e-9)).clamp(0.0, 1.0);
        let d = [0, 1, 2].map(|i| ap[i] - ab[i] * t);
        dot(d, d).sqrt()
    }

    /// Hue of a colour in degrees.
    fn hue(c: [u8; 4]) -> f32 {
        let [r, g, b] = [c[0], c[1], c[2]].map(|v| f32::from(v) / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let h = if max == r {
            (g - b) / (max - min)
        } else if max == g {
            2.0 + (b - r) / (max - min)
        } else {
            4.0 + (r - g) / (max - min)
        };
        (h * 60.0).rem_euclid(360.0)
    }

    #[test]
    fn the_star_map_draws_routes_and_dashed_figures_and_no_plane() {
        let mut scene = sample_scene();
        scene.figure = vec![(2, 3)];
        // Systems at different heights: a plane's rings or drop lines would show.
        let mut positions = scene.place_systems();
        positions[1][1] += 9_000.0;
        positions[2][1] -= 6_000.0;
        let routes: Vec<([f32; 3], [f32; 3])> = scene
            .routes
            .iter()
            .map(|&(a, b)| {
                let at = |id| positions[scene.system_index(id).unwrap()];
                (at(a), at(b))
            })
            .collect();
        // Charted routes, uncharted stubs (only system 1 known, nothing charted), figures on and
        // off, and from the Sun.
        let charted = SpaceSnapshot::default();
        let stubs = SpaceSnapshot {
            known: Some(vec![1]),
            charted: Some(vec![]),
            ..SpaceSnapshot::default()
        };
        for snapshot in [&charted, &stubs] {
            for figures in [false, true] {
                for from_sun in [false, true] {
                    let dash = 300.0;
                    let lines =
                        star_map_lines(&scene, &positions, &[], snapshot, figures, from_sun, dash);
                    let mut seen_route = false;
                    for (i, line) in lines.iter().enumerate() {
                        match line.kind {
                            MapLineKind::Route | MapLineKind::Stub => {
                                seen_route = true;
                                // Every solid line runs along a route between two systems: no
                                // reference rings, no drop lines, no feet.
                                assert!(!from_sun);
                                assert!(
                                    routes.iter().any(|&(a, b)| {
                                        off_segment(line.a, a, b) < 1.0
                                            && off_segment(line.b, a, b) < 1.0
                                    }),
                                    "{line:?}"
                                );
                                // Figures lie under the routes: drawn before them.
                                assert!(lines[i..].iter().all(|l| l.kind != MapLineKind::Figure));
                            }
                            MapLineKind::Figure => assert!(figures),
                        }
                    }
                    assert_eq!(seen_route, !from_sun);
                    let dashes: Vec<&MapLine> = lines
                        .iter()
                        .filter(|l| l.kind == MapLineKind::Figure)
                        .collect();
                    assert_eq!(dashes.is_empty(), !figures);
                    if figures {
                        // A figure is dashed: half its length drawn, in short pieces, along
                        // the line between its stars.
                        let (a, b) = (positions[1], positions[2]);
                        let length = |p: [f32; 3], q: [f32; 3]| {
                            [0, 1, 2]
                                .map(|i| (p[i] - q[i]) * (p[i] - q[i]))
                                .iter()
                                .sum::<f32>()
                                .sqrt()
                        };
                        let drawn: f32 = dashes.iter().map(|d| length(d.a, d.b)).sum();
                        assert!((drawn / length(a, b) - 0.5).abs() < 0.01);
                        assert!(dashes.len() >= 2);
                        for d in &dashes {
                            assert!(off_segment(d.a, a, b) < 1.0 && off_segment(d.b, a, b) < 1.0);
                            assert!(length(d.a, d.b) <= 2.0 * dash);
                        }
                    }
                }
            }
        }
        // Figures take a hue that no route style uses.
        for figure in [FIGURE_LINE, FIGURE_LINE_SKY] {
            for route in [ROUTE_LINE, ROUTE_STUB] {
                let apart = (hue(figure) - hue(route)).abs();
                assert!(apart.min(360.0 - apart) > 60.0, "{figure:?} {route:?}");
            }
        }
    }

    #[test]
    fn star_map_marks_face_the_camera() {
        // A ring built flat, turned to face a camera looking along +x with z up: it stands in
        // the plane x = 1, and the map's -z (the arc's start) is the screen's up.
        let centre = [1.0, 2.0, 3.0];
        let ring = facing(
            annulus(centre, 5.0, 1.0, [255; 4], 16),
            centre,
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
        );
        for tri in &ring {
            for p in tri.v {
                assert!((p[0] - 1.0).abs() < 1e-4, "{p:?}");
            }
        }
        let start = facing(
            arc(centre, 5.0, 1.0, 0.1, [255; 4], 16),
            centre,
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
        );
        assert!(start[0].v.iter().all(|p| p[2] > centre[2] + 3.0));
    }

    fn ship(id: u32, body: Option<u32>, x: f32, y: f32) -> ShipView {
        ShipView {
            id,
            kind: 1,
            owner: 1,
            system: 1,
            body,
            x,
            y,
            facing_deg: 0.0,
            hp_frac: 1.0,
            model: None,
        }
    }

    #[test]
    fn claimed_body_ring_takes_the_claimants_colour() {
        let scene = sample_scene();
        let placed = scene.place_system(1);
        let claims = [
            ClaimView { body: 3, owner: 1 },
            ClaimView { body: 4, owner: 2 },
            // A body of another system has no ring here.
            ClaimView { body: 6, owner: 3 },
        ];
        let rings = claim_rings(&scene, &placed, &claims);
        assert_eq!(rings.len(), 2);
        let colour_of = |owner: u8| owner_color(owner).map(|c| (c * 255.0).round() as u8);
        assert_eq!(rings[0].colour, colour_of(1));
        assert_eq!(rings[1].colour, colour_of(2));
        assert_ne!(rings[0].colour, rings[1].colour);
        // The ring is centred on its body and wider than the body.
        for ring in &rings {
            let index = scene.body_index(ring.body).unwrap();
            let at = placed.iter().find(|p| p.body == index).unwrap();
            assert_eq!(ring.centre, at.pos);
            assert!(ring.radius > at.radius);
        }
        // The annulus triangles carry the colour.
        let tris = annulus(rings[0].centre, rings[0].radius, 10.0, [1, 2, 3, 255], 24);
        assert_eq!(tris.len(), 48);
        assert!(tris.iter().all(|t| t.colour == [1, 2, 3, 255]));
        assert!(claim_rings(&scene, &placed, &[]).is_empty());
    }

    /// Task 131: a capital known by its planet rings that planet in its owner's colour, inside
    /// the colony rings, one ring per owner; one known only by its system rings nothing.
    #[test]
    fn a_capital_planet_wears_a_thin_ring_per_owner() {
        let scene = sample_scene();
        let placed = scene.place_system(1);
        let capitals = [
            CapitalView {
                owner: 1,
                system: 1,
                body: Some(2),
            },
            CapitalView {
                owner: 3,
                system: 1,
                body: Some(2),
            },
            // Known by its system only: no planet to ring.
            CapitalView {
                owner: 2,
                system: 1,
                body: None,
            },
            // Another system's planet.
            CapitalView {
                owner: 4,
                system: 2,
                body: Some(6),
            },
        ];
        let rings = capital_rings(&scene, &placed, &capitals, 1);
        assert_eq!(rings.len(), 2, "{rings:?}");
        let at = placed
            .iter()
            .find(|p| p.body == scene.body_index(2).unwrap())
            .unwrap();
        let colour_of = |owner: u8| owner_color(owner).map(|c| (c * 255.0).round() as u8);
        assert_eq!(rings[0].colour, colour_of(1));
        assert_eq!(rings[1].colour, colour_of(3));
        for ring in &rings {
            assert_eq!(ring.centre, at.pos);
            assert!(ring.radius > at.radius && ring.radius < at.radius * COLONY_RING);
        }
        assert!(
            rings[1].radius > rings[0].radius,
            "side by side, not on top"
        );
        assert!(capital_rings(&scene, &placed, &capitals[2..3], 1).is_empty());
    }

    fn transit(id: u32, from: u32, to: u32, progress: f32) -> TransitView {
        TransitView {
            id,
            kind: 1,
            owner: 1,
            from,
            to,
            progress,
            charting: false,
        }
    }

    #[test]
    fn a_ship_on_a_climbing_lane_heads_up_along_it() {
        let scene = sample_scene();
        let mut positions = scene.place_systems();
        positions[1][1] += 90_000.0;
        let snapshot = SpaceSnapshot {
            transits: vec![transit(20, 1, 2, 0.5)],
            ..SpaceSnapshot::default()
        };
        let marks = map_ship_marks(&scene, &positions, &[], &snapshot, [0.0; 3]);
        let heading = marks[0].heading.unwrap();
        let way: Vec<f32> = (0..3).map(|i| positions[1][i] - positions[0][i]).collect();
        let length = way.iter().map(|c| c * c).sum::<f32>().sqrt();
        assert!(heading[1] > 0.3, "{heading:?}");
        for i in 0..3 {
            assert!((heading[i] - way[i] / length).abs() < 1e-4);
        }
        // Its arrowhead has a point on the lane ahead and lies along the heading.
        let tris = chevron3(marks[0].at, heading, 100.0, [1, 2, 3, 4]);
        assert_eq!(tris.len(), 4);
        let tip = tris[0].v[0];
        let ahead: Vec<f32> = (0..3).map(|i| tip[i] - marks[0].at[i]).collect();
        let dot: f32 = (0..3).map(|i| ahead[i] * heading[i]).sum();
        assert!(dot > 70.0, "{dot}");
    }

    #[test]
    fn star_map_marks_every_transit_and_every_fleet() {
        let scene = sample_scene();
        let positions = scene.place_systems();
        let mut snapshot = SpaceSnapshot {
            transits: vec![transit(20, 1, 2, 0.25)],
            ships: vec![ship(10, None, 100.0, 0.0), ship(11, Some(3), 0.5, 0.0)],
            ..SpaceSnapshot::default()
        };
        let mut enemy = ship(12, None, 0.0, 0.0);
        enemy.owner = 2;
        enemy.system = 2;
        snapshot.ships.push(enemy);
        let marks = map_ship_marks(&scene, &positions, &[], &snapshot, [500.0, 0.0, 0.0]);
        assert_eq!(marks.len(), 3);
        // The ship in transit stands on its lane, a quarter of the way, heading for system 2.
        let lane = &marks[0];
        assert_eq!(lane.ids, vec![20]);
        assert_eq!(lane.bound_for, Some(1));
        assert_eq!(lane.at, transit_point(positions[0], positions[1], 0.25));
        let heading = lane.heading.unwrap();
        let way = [
            positions[1][0] - positions[0][0],
            positions[1][2] - positions[0][2],
        ];
        assert!((heading[0] * way[1] - heading[2] * way[0]).abs() < 1e-2);
        assert!(heading[0] * way[0] + heading[2] * way[1] > 0.0);
        // The two ships of player one in system 1 are one mark beside it; the enemy another.
        let home = marks.iter().find(|m| m.system == Some(0)).unwrap();
        assert_eq!(home.ids, vec![10, 11]);
        assert_eq!(
            home.at,
            [positions[0][0] + 500.0, positions[0][1], positions[0][2]]
        );
        let far = marks.iter().find(|m| m.system == Some(1)).unwrap();
        assert_eq!((far.owner, far.ids.clone()), (2, vec![12]));
        // In the system plane the transit shows at the rim: outward from 1, inward to 2.
        let t = transit(20, 1, 2, 0.5);
        let (at, dir) = transit_at_rim(&scene, &positions, 0, &t).unwrap();
        assert!((at[0].hypot(at[2]) - crate::universe::SYSTEM_RADIUS * 1.12).abs() < 1.0);
        assert!(dir[0] * at[0] + dir[2] * at[2] > 0.0);
        let (at, dir) = transit_at_rim(&scene, &positions, 1, &t).unwrap();
        assert!(dir[0] * at[0] + dir[2] * at[2] < 0.0);
        assert!(transit_at_rim(&scene, &positions, 2, &t).is_none());
        assert_eq!(
            chevron([0.0; 3], [1.0, 0.0, 0.0], 10.0, [1, 2, 3, 4]).len(),
            2
        );
    }

    #[test]
    fn hover_help_names_the_object_and_its_actions() {
        use crate::zoom::Level;
        let scene = sample_scene();
        let (name, action) = hover_help(
            &scene,
            SpaceHover::Target(Target::System(1)),
            None,
            true,
            |_| true,
            |_| None,
        );
        assert_eq!(name, "S2 (star system)");
        assert!(action.contains("Double-click or scroll in to enter"));
        assert!(action.contains("send the selected ships"));
        let (name, action) = hover_help(
            &scene,
            SpaceHover::Target(Target::Body(1)),
            Some(1),
            false,
            |_| true,
            |_| None,
        );
        assert_eq!(name, "B2 (planet)");
        assert!(action.contains("land the camera") && !action.contains("send"));
        let (_, action) = hover_help(
            &scene,
            SpaceHover::Target(Target::Body(5)),
            Some(1),
            false,
            |_| true,
            |_| None,
        );
        assert!(action.contains("fly there and land"));
        let (name, _) = hover_help(
            &scene,
            SpaceHover::Target(Target::Body(2)),
            None,
            false,
            |_| true,
            |_| None,
        );
        assert!(name.contains("resource body"));
        assert_eq!(
            hover_help(&scene, SpaceHover::Ship(9), None, false, |_| true, |_| None).0,
            "Ship"
        );
        let (name, action) = hover_help(
            &scene,
            SpaceHover::Target(Target::System(1)),
            None,
            false,
            |id| id != 2,
            |_| None,
        );
        assert_eq!(name, "S2 (unexplored)");
        assert!(action.contains("Send a ship") && !action.contains("right-click"));
        // Task 111: with ships selected it says they will come out at the edge.
        let (_, action) = hover_help(
            &scene,
            SpaceHover::Target(Target::System(1)),
            None,
            true,
            |id| id != 2,
            |_| None,
        );
        assert!(action.contains("right-click: send the selected ships (they arrive at the edge)"));
        // A listed resource body names its kind, resource, yield and claim state.
        let listed = |claim| {
            Some(ResourceBodyView {
                body: 3,
                kind_name: "Tar Moon".into(),
                resource_name: "Oil".into(),
                icon: "icons/res_oil".into(),
                colour: [200, 160, 60],
                per_period: 42,
                period_secs: 30,
                claim,
            })
        };
        for (claim, words) in [
            (ClaimState::Unclaimed, "Unclaimed"),
            (ClaimState::Yours, "Claimed by you"),
            (ClaimState::Other(2), "Claimed by player 2"),
            (ClaimState::Contested, "Contested"),
        ] {
            let (name, action) = hover_help(
                &scene,
                SpaceHover::Target(Target::Body(2)),
                None,
                true,
                |_| true,
                |id| listed(claim).filter(|r| r.body == id),
            );
            assert_eq!(name, "Tar Moon · Oil +42 / 30 s");
            assert!(action.starts_with(words), "{action}");
            assert!(action.contains("orbit and claim it"));
        }
        assert!(level_help(Level::Globe, Level::Globe, false).is_none());
        assert!(
            level_help(Level::Globe, Level::System, false)
                .unwrap()
                .0
                .contains("scroll out")
        );
        assert!(
            !level_help(Level::System, Level::System, false)
                .unwrap()
                .1
                .contains("cluster view")
        );
        assert!(
            level_help(Level::System, Level::Cluster, false)
                .unwrap()
                .1
                .contains("cluster view")
        );
        // Task 162: the levels beyond a system name themselves.
        for level in [Level::Quadrant, Level::Galaxy] {
            let (first, _) = level_help(level, Level::Galaxy, false).unwrap();
            assert!(first.starts_with(level.title()), "{first}");
        }
        assert!(
            level_help(Level::Cluster, Level::Cluster, false)
                .unwrap()
                .0
                .contains("enter")
        );
        // The help names the level and follows the middle-button setting.
        for level in [Level::Globe, Level::System, Level::Cluster] {
            let (first, _) = level_help(level, Level::Cluster, false).unwrap();
            assert!(first.contains(':'), "{first}");
        }
        assert!(
            level_help(Level::System, Level::Cluster, false)
                .unwrap()
                .1
                .starts_with("Middle-drag turns")
        );
        assert!(
            level_help(Level::Cluster, Level::Cluster, true)
                .unwrap()
                .1
                .starts_with("Shift + middle-drag turns")
        );
        // On the star map the help names the flying keys and the level key (task 79).
        let (_, keys) = level_help(Level::Cluster, Level::Cluster, false).unwrap();
        for words in ["arrows fly", "Shift + up/down", "F4 levels the view"] {
            assert!(keys.contains(words), "{keys}");
        }
    }

    #[test]
    fn transit_point_moves_along_its_route() {
        let from = [-1000.0, 0.0, 200.0];
        let to = [3000.0, 0.0, -600.0];
        assert_eq!(transit_point(from, to, 0.0), from);
        assert_eq!(transit_point(from, to, 1.0), to);
        assert_eq!(transit_point(from, to, 0.5), [1000.0, 0.0, -200.0]);
        let mut last = 0.0_f32;
        for step in 0..=10 {
            let p = transit_point(from, to, step as f32 / 10.0);
            let travelled = (p[0] - from[0]).hypot(p[2] - from[2]);
            assert!(travelled >= last, "the point only advances");
            last = travelled;
            // It stays on the straight line between the systems.
            let cross = (p[0] - from[0]) * (to[2] - from[2]) - (p[2] - from[2]) * (to[0] - from[0]);
            assert!(cross.abs() < 1.0);
        }
        assert_eq!(transit_point(from, to, 2.0), to);
        assert_eq!(transit_point(from, to, -1.0), from);
    }

    #[test]
    fn ships_cluster_around_their_body_and_free_ones_follow_the_layout() {
        let scene = sample_scene();
        let placed = scene.place_system(1);
        let outermost = scene.system_outermost(1);
        let body = placed
            .iter()
            .find(|p| scene.bodies[p.body].id == 3)
            .unwrap();
        let held = ship_frame_pos(&scene, &placed, outermost, &ship(10, Some(3), 1.0, 0.0));
        let distance = (held[0] - body.pos[0]).hypot(held[2] - body.pos[2]);
        assert!((distance - body.radius.max(CLUSTER_MIN_RADIUS) * CLUSTER_RADII).abs() < 1e-2);
        // A free ship at the orbit radius of body 3 is on that body's orbit ring.
        let orbit = f32::from(2000_u16);
        let free = ship_frame_pos(&scene, &placed, outermost, &ship(11, None, orbit, 0.0));
        assert!((free[0].hypot(free[2]) - body.orbit).abs() < 1e-2);
        // The inverse maps a frame point back to orbit units.
        let (x, y) = frame_to_orbit_point(free, outermost);
        assert!((x - orbit).abs() < 1e-2 && y.abs() < 1e-2);
        assert!(placed.iter().all(|p| p.orbit <= SYSTEM_RADIUS + 0.5));
        assert_eq!(
            ship_frame_pos(&scene, &placed, outermost, &ship(12, None, 0.0, 0.0)),
            [0.0; 3]
        );
        assert_eq!(scene.bodies[body.body].kind, BodyViewKind::Resource);
        // A ship near the middle of the body it holds stands off at its rim, never inside it.
        for (x, y) in [(0.1, 0.05), (0.0, 0.0), (-0.2, 0.3)] {
            let near = ship_frame_pos(&scene, &placed, outermost, &ship(13, Some(3), x, y));
            let distance = (near[0] - body.pos[0]).hypot(near[2] - body.pos[2]);
            assert!(
                (distance - body.radius * CLEAR_RADII).abs() < 1e-2,
                "{x},{y}: {distance}"
            );
        }
    }

    #[test]
    fn picker_selects_ships_and_names_orders() {
        let scene = sample_scene();
        let placed = scene.place_system(1);
        let outermost = scene.system_outermost(1);
        let view = View::looking(
            [0.0, 7000.0, 6000.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            (1280.0, 720.0),
            0.0,
        );
        let ships = [
            ShipPoint::mark(
                10,
                ship_frame_pos(&scene, &placed, outermost, &ship(10, None, 1200.0, 300.0)),
            ),
            ShipPoint::mark(
                11,
                ship_frame_pos(&scene, &placed, outermost, &ship(11, None, -1500.0, -900.0)),
            ),
        ];
        let at = |id: u32| {
            let p = ships.iter().find(|s| s.id == id).unwrap().at;
            let (x, y, _) = view.project(p).unwrap();
            (x, y)
        };
        let markers: Vec<_> = placed
            .iter()
            .filter_map(|p| {
                let (x, y, depth) = view.project(p.pos)?;
                Some((
                    Target::Body(p.body),
                    (x, y, p.radius / depth * 720.0 / (2.0 * view.tan())),
                ))
            })
            .collect();
        let ctx = SpaceContext {
            view,
            star_map: false,
            ships: &ships,
            markers: &markers,
            scene: &scene,
            outermost,
            slack: 0.0,
            zoom: None,
        };
        let mut picker = SpacePicker::default();
        let (x, y) = at(10);
        let down = InputEvent::ButtonDown {
            button: PointerButton::Left,
            x,
            y,
            mods: Modifiers::default(),
        };
        let up = InputEvent::ButtonUp {
            button: PointerButton::Left,
            x,
            y,
            mods: Modifiers::default(),
        };
        assert!(picker.handle(down, &ctx, 0).is_empty());
        let events = picker.handle(up, &ctx, 10);
        assert!(matches!(
            events.as_slice(),
            [PickEvent::Click {
                entity: Some(10),
                double: false,
                ..
            }]
        ));
        // A drag over both ships box-selects them.
        let (x2, y2) = at(11);
        let drag_down = InputEvent::ButtonDown {
            button: PointerButton::Left,
            x: x.min(x2) - 40.0,
            y: y.min(y2) - 40.0,
            mods: Modifiers::default(),
        };
        picker.handle(drag_down, &ctx, 100);
        picker.handle(
            InputEvent::PointerMoved {
                x: x.max(x2) + 40.0,
                y: y.max(y2) + 40.0,
            },
            &ctx,
            110,
        );
        assert!(picker.drag_rect().is_some());
        let events = picker.handle(
            InputEvent::ButtonUp {
                button: PointerButton::Left,
                x: x.max(x2) + 40.0,
                y: y.max(y2) + 40.0,
                mods: Modifiers::default(),
            },
            &ctx,
            120,
        );
        assert!(matches!(
            events.as_slice(),
            [PickEvent::BoxSelect { entities, .. }] if entities == &vec![10, 11]
        ));
        // A right click on a rock names its body; on empty space a point.
        let rock = placed
            .iter()
            .find(|p| scene.bodies[p.body].id == 3)
            .unwrap();
        let (rx, ry, _) = ctx.view.project(rock.pos).unwrap();
        let right = |x: f32, y: f32| InputEvent::ButtonDown {
            button: PointerButton::Right,
            x,
            y,
            mods: Modifiers::default(),
        };
        let events = picker.handle(right(rx, ry), &ctx, 200);
        assert!(matches!(
            events.as_slice(),
            [PickEvent::SpaceRightClick {
                body: Some(3),
                system: None,
                entity: None,
                ..
            }]
        ));
        let events = picker.handle(right(20.0, 700.0), &ctx, 210);
        assert!(matches!(
            events.as_slice(),
            [PickEvent::SpaceRightClick {
                body: None,
                system: None,
                entity: None,
                ..
            }]
        ));
        // On a ship, it names the ship.
        let events = picker.handle(right(x, y), &ctx, 220);
        assert!(matches!(
            events.as_slice(),
            [PickEvent::SpaceRightClick {
                entity: Some(10),
                ..
            }]
        ));
    }

    /// Task 176: a click on a place in space (a planet, a star, a system, a cluster or a route's
    /// end) is told apart from a click on empty space, so it keeps the selection; on the star
    /// map it gives nothing at all.
    #[test]
    fn a_click_on_a_place_is_told_from_empty_space() {
        let click = |picker: &mut SpacePicker, ctx: &SpaceContext, (x, y): (f32, f32), t: u64| {
            let mods = Modifiers::default();
            let button = PointerButton::Left;
            let mut out = picker.handle(InputEvent::ButtonDown { button, x, y, mods }, ctx, t);
            out.extend(picker.handle(InputEvent::ButtonUp { button, x, y, mods }, ctx, t + 5));
            out
        };
        // The system level: the star and a planet of system 1.
        let scene = sample_scene();
        let placed = scene.place_system(1);
        let view = View::looking(
            [0.0, 7000.0, 6000.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            (1280.0, 720.0),
            0.0,
        );
        let markers: Vec<_> = placed
            .iter()
            .filter_map(|p| {
                let (x, y, _) = view.project(p.pos)?;
                Some((Target::Body(p.body), (x, y, 12.0)))
            })
            .collect();
        let ctx = SpaceContext {
            view,
            star_map: false,
            ships: &[],
            markers: &markers,
            scene: &scene,
            outermost: scene.system_outermost(1),
            slack: 0.0,
            zoom: None,
        };
        let pixel_of = |id: u32| {
            let p = placed
                .iter()
                .find(|p| scene.bodies[p.body].id == id)
                .unwrap();
            let (x, y, _) = view.project(p.pos).unwrap();
            (x, y)
        };
        let mut picker = SpacePicker::default();
        for (body, t) in [(1, 0), (2, 1000)] {
            // A single click, then the second click of a double click.
            let first = click(&mut picker, &ctx, pixel_of(body), t);
            let second = click(&mut picker, &ctx, pixel_of(body), t + 100);
            assert!(
                matches!(
                    first.as_slice(),
                    [PickEvent::Click {
                        entity: None,
                        double: false,
                        place: true,
                        ..
                    }]
                ),
                "body {body}: {first:?}"
            );
            assert!(
                matches!(
                    second.as_slice(),
                    [PickEvent::Click {
                        entity: None,
                        double: true,
                        place: true,
                        ..
                    }]
                ),
                "body {body}: {second:?}"
            );
        }
        let empty = click(&mut picker, &ctx, (20.0, 700.0), 5000);
        assert!(matches!(
            empty.as_slice(),
            [PickEvent::Click {
                entity: None,
                place: false,
                ..
            }]
        ));
        // The star map: a system, and a route's end toward another cluster.
        let view = View::looking(
            [0.0, 60_000.0, 40_000.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            (1280.0, 720.0),
            0.0,
        );
        let positions = scene.place_systems();
        let (sx, sy, _) = view.project(positions[1]).unwrap();
        let markers = [
            (Target::System(1), (sx, sy, 14.0)),
            (Target::Cluster(1), (640.0, 60.0, 14.0)),
        ];
        let ctx = SpaceContext {
            view,
            star_map: true,
            ships: &[],
            markers: &markers,
            scene: &scene,
            outermost: 1.0,
            slack: 0.0,
            zoom: None,
        };
        let mut picker = SpacePicker::default();
        for (at, t) in [((sx, sy), 0), ((640.0, 60.0), 1000)] {
            assert!(click(&mut picker, &ctx, at, t).is_empty(), "{at:?}");
            assert!(click(&mut picker, &ctx, at, t + 100).is_empty(), "{at:?}");
        }
        let empty = click(&mut picker, &ctx, (20.0, 700.0), 5000);
        assert!(matches!(
            empty.as_slice(),
            [PickEvent::BoxSelect { entities, .. }] if entities.is_empty()
        ));
    }

    #[test]
    fn uncharted_routes_are_stubs_from_the_systems_seen() {
        let snapshot = SpaceSnapshot {
            known: Some(vec![1, 2]),
            charted: Some(vec![(1, 2)]),
            ..SpaceSnapshot::default()
        };
        assert_eq!(route_sight(&snapshot, 2, 1), RouteSight::Charted);
        assert_eq!(
            route_sight(&snapshot, 2, 3),
            RouteSight::Stub {
                from_a: true,
                from_b: false
            }
        );
        assert_eq!(route_sight(&snapshot, 3, 4), RouteSight::Hidden);
        // Before the first report every route is drawn.
        assert_eq!(
            route_sight(&SpaceSnapshot::default(), 3, 4),
            RouteSight::Charted
        );
    }

    #[test]
    fn a_charge_ring_fills_with_the_charge() {
        let empty = arc([0.0; 3], 10.0, 1.0, 0.0, [255; 4], 40);
        let half = arc([0.0; 3], 10.0, 1.0, 0.5, [255; 4], 40);
        let full = arc([0.0; 3], 10.0, 1.0, 1.0, [255; 4], 40);
        assert!(empty.is_empty());
        assert_eq!(half.len() * 2, full.len());
        // It starts at the top (-z) and runs clockwise seen from above.
        let first = half[0].v[0];
        assert!(first[0].abs() < 1e-3 && first[2] < 0.0);
    }

    #[test]
    fn a_held_system_says_what_its_inhibitor_does() {
        let scene = sample_scene();
        let id = scene.systems[1].id;
        let snapshot = SpaceSnapshot {
            holds: vec![HoldView {
                system: id,
                owner: 2,
                owner_name: "Romans (2)".into(),
                enemy: true,
                arrival_damage: 1000,
                charge_pct: 50,
                field: "a 12-tile field around S2 b (wider orbit)".into(),
            }],
            ..SpaceSnapshot::default()
        };
        let (name, action) = space_hover_help(
            &scene,
            SpaceHover::Target(Target::System(1)),
            None,
            true,
            &snapshot,
        );
        assert!(name.starts_with("S2 (star system)") && name.contains("jump inhibitor"));
        // Task 257: the field, its tier and the edge rule in one line.
        assert!(
            name.contains("Romans (2) hold a 12-tile field around S2 b (wider orbit)"),
            "{name}"
        );
        assert!(
            action.starts_with("Your ships fly out of it to jump and come in at its edge")
                && action.contains("charging 50 % longer"),
            "{action}"
        );
        // Task 104: and that ships jumping in are struck, for how much.
        assert!(action.contains("struck for 1000 hit points"));
        let (_, plain) = space_hover_help(
            &scene,
            SpaceHover::Target(Target::System(0)),
            None,
            true,
            &snapshot,
        );
        assert!(!plain.contains("inhibitor"));
    }

    #[test]
    fn star_map_marks_show_the_least_charged_ship_and_a_charting_voyage() {
        let scene = sample_scene();
        let positions: Vec<[f32; 3]> = scene
            .systems
            .iter()
            .enumerate()
            .map(|(i, _)| [i as f32 * 100.0, 0.0, 0.0])
            .collect();
        let (s1, s2) = (scene.systems[0].id, scene.systems[1].id);
        let snapshot = SpaceSnapshot {
            ships: vec![ship(1, None, 0.0, 0.0), ship(2, None, 1.0, 0.0)]
                .into_iter()
                .map(|s| ShipView { system: s1, ..s })
                .collect(),
            charges: vec![
                ChargeView {
                    id: 1,
                    fraction: 0.75,
                },
                ChargeView {
                    id: 2,
                    fraction: 0.25,
                },
            ],
            transits: vec![TransitView {
                charting: true,
                ..transit(9, s1, s2, 0.5)
            }],
            ..SpaceSnapshot::default()
        };
        let marks = map_ship_marks(&scene, &positions, &[], &snapshot, [1.0, 0.0, 0.0]);
        let fleet = marks.iter().find(|m| m.system == Some(0)).unwrap();
        assert_eq!(fleet.charge, Some(0.25));
        let voyage = marks.iter().find(|m| m.bound_for.is_some()).unwrap();
        assert!(voyage.charting && voyage.charge.is_none());
    }

    #[test]
    fn ships_travelling_together_are_one_mark_that_counts_them() {
        let scene = sample_scene();
        let positions: Vec<[f32; 3]> = scene
            .systems
            .iter()
            .enumerate()
            .map(|(i, _)| [i as f32 * 100.0, 0.0, 0.0])
            .collect();
        let (s1, s2) = (scene.systems[0].id, scene.systems[1].id);
        let snapshot = SpaceSnapshot {
            transits: vec![
                transit(7, s1, s2, 0.5),
                transit(5, s1, s2, 0.505),
                transit(6, s1, s2, 0.8),
                TransitView {
                    owner: 2,
                    ..transit(8, s1, s2, 0.5)
                },
            ],
            ..SpaceSnapshot::default()
        };
        let marks = map_ship_marks(&scene, &positions, &[], &snapshot, [1.0, 0.0, 0.0]);
        let ids: Vec<Vec<u32>> = marks.iter().map(|m| m.ids.clone()).collect();
        assert_eq!(ids, vec![vec![5, 7], vec![6], vec![8]]);
    }

    #[test]
    fn overlapping_markers_group_by_owner() {
        let marks = [
            (1, 100.0, 100.0, 7.0),
            (1, 104.0, 102.0, 7.0),
            (2, 101.0, 100.0, 7.0),
            (1, 300.0, 100.0, 7.0),
            (1, 99.0, 97.0, 7.0),
        ];
        assert_eq!(
            overlapping_marks(&marks),
            vec![vec![0, 1, 4], vec![2], vec![3]]
        );
        assert!(overlapping_marks(&[]).is_empty());
    }

    #[test]
    fn a_ship_is_picked_anywhere_on_its_drawn_hull_and_never_by_less_than_the_least_box() {
        let view = View::looking(
            [0.0, 2000.0, 1500.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            (1280.0, 720.0),
            0.0,
        );
        let at = [0.0, 0.0, 0.0];
        let (x, y, _) = view.project(at).unwrap();
        // Drawn 300 pixels long: a click 120 pixels off its centre still finds it.
        let big = ShipPoint {
            id: 4,
            at,
            reach: 150.0,
            half: 150.0,
        };
        assert_eq!(nearest_ship(&view, &[big], (x + 120.0, y), 0.0), Some(4));
        assert_eq!(nearest_ship(&view, &[big], (x + 160.0, y), 0.0), None);
        // Drawn small: the least box, 13 pixels either way, and no farther.
        let small = ShipPoint {
            reach: 2.0,
            half: 2.0,
            ..big
        };
        assert_eq!(
            nearest_ship(&view, &[small], (x + 12.0, y - 12.0), 0.0),
            Some(4)
        );
        assert_eq!(nearest_ship(&view, &[small], (x + 14.0, y), 0.0), None);
        // A pointer just beside the pick box takes it within the slack (task 151).
        assert_eq!(nearest_ship(&view, &[small], (x + 14.0, y), 8.0), Some(4));
        assert_eq!(
            nearest_ship(&view, &[small], (x + SHIP_PICK_PIXELS + 9.0, y), 8.0),
            None
        );
        // A dragged box that touches a large ship's hull takes it; a small one needs its centre.
        let touching = Rect::new(x + 100.0, y - 10.0, 80.0, 20.0);
        assert_eq!(ships_in_rect(&view, &[big], touching), vec![4]);
        assert!(ships_in_rect(&view, &[small], touching).is_empty());
    }

    #[test]
    fn floor_ships_group_steadily_and_without_flicker() {
        use std::collections::BTreeMap;
        // Two ships of one owner 6 px apart (radii 7): overlapping. A third of the other
        // owner on the same spot is a group of its own.
        let ships = |gap: f32| {
            vec![
                (1, 1, 100.0, 100.0, 7.0),
                (2, 1, 100.0 + gap, 100.0, 7.0),
                (3, 2, 100.0, 100.0, 7.0),
            ]
        };
        let first = sticky_groups(&ships(6.0), &BTreeMap::new());
        assert_eq!(first, vec![vec![0, 1], vec![2]]);
        // Drifting apart across the edge of overlap: held while within the hold, then freed.
        let held: BTreeMap<u32, u32> = [(1, 1), (2, 1)].into();
        assert_eq!(sticky_groups(&ships(9.0), &held).len(), 2);
        assert_eq!(sticky_groups(&ships(9.0), &held)[0], vec![0, 1]);
        assert_eq!(sticky_groups(&ships(12.0), &held)[0], vec![0]);
        // Without the hold, the same gap never joins them: no flicker back and forth.
        assert_eq!(sticky_groups(&ships(9.0), &BTreeMap::new())[0], vec![0]);
        // A chain of overlaps is one group: a tight fleet is one count.
        let chain = [
            (1, 1, 100.0, 100.0, 7.0),
            (2, 1, 106.0, 100.0, 7.0),
            (3, 1, 112.0, 100.0, 7.0),
            (4, 1, 118.0, 100.0, 7.0),
        ];
        assert_eq!(
            sticky_groups(&chain, &BTreeMap::new()),
            vec![vec![0, 1, 2, 3]]
        );
        // Same input, same groups.
        assert_eq!(first, sticky_groups(&ships(6.0), &BTreeMap::new()));
    }

    #[test]
    fn star_map_right_click_names_the_system() {
        let scene = sample_scene();
        let view = View::looking(
            [0.0, 60_000.0, 40_000.0],
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            (1280.0, 720.0),
            0.0,
        );
        let positions = scene.place_systems();
        let markers: Vec<_> = positions
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let (x, y, _) = view.project(*p)?;
                Some((Target::System(i), (x, y, 14.0)))
            })
            .collect();
        let ctx = SpaceContext {
            view,
            star_map: true,
            ships: &[],
            markers: &markers,
            scene: &scene,
            outermost: 1.0,
            slack: 0.0,
            zoom: None,
        };
        let (x, y, _) = view.project(positions[1]).unwrap();
        let mut picker = SpacePicker::default();
        let events = picker.handle(
            InputEvent::ButtonDown {
                button: PointerButton::Right,
                x,
                y,
                mods: Modifiers::default(),
            },
            &ctx,
            0,
        );
        assert!(matches!(
            events.as_slice(),
            [PickEvent::SpaceRightClick {
                system: Some(2),
                ..
            }]
        ));
    }
}
