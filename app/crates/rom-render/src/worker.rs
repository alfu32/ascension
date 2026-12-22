// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The render thread and the bridge other threads use to talk to it.

use std::cell::Cell;
use std::io;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use raylib::consts::PixelFormat;
use raylib::prelude::{
    RaylibRenderTexture2D, RaylibTexture2D, RaylibTextureModeExt, RenderTexture2D, TraceLogLevel,
};

use crate::camera::{Camera, CameraController, InputEvent, Key, PointerButton, TurnSettings};
use crate::direct::{Change, DriveCamera};
use crate::entities::{
    EntitySnapshot, EntityView, SnapshotPair, aloft_hulls, dress_ships, floor_ships, is_aloft_ship,
    lift_aircraft,
};
use crate::extension::{ExtensionFactory, bind_extension_textures};
use crate::globe::{Globe, PlanetScene};
use crate::gpu_census::Census;
use crate::grass::Detail;
use crate::hud::{HudOverlay, HudSnapshot};
use crate::hud_gpu::{HudGpu, MinimapGpu, MinimapOverlays, draw_level_pips, draw_space_minimap};
use crate::hud_layout::HudLayout;
use crate::hud_layout::Rect;
use crate::hud_minimap::{GLOBE_MINIMAP_SIZE, ndc_centre_y};
use crate::layers::{ShipScales, apparent_share, ship_on_screen, ship_true_length};
use crate::looks::SceneLooks;
use crate::mailbox::{Frame, FrameMailbox, FramePixels};
use crate::orbit::{
    HOME_DISTANCE, OrbitCamera, OrbitController, dir_from_lon_lat, lon_lat_of, pan_index,
};
use crate::pick::{
    HudRegionKind, PickContext, PickController, PickEvent, canvas_view, canvas_view_orbit,
};
use crate::pixels::rgba_to_bgra_flipped;
use crate::readback::{AsyncReadback, ReadyFrame};
use crate::response::{ResponseProbe, ResponseTimes};
use crate::review::{Review, sheet_cell};
use crate::scene::{BakeReport, OrbitalShip, Scene};
use crate::space::{
    ShipPoint, SpaceContext, SpaceHover, SpacePicker, SpaceSnapshot, level_help, ship_frame_pos,
    space_hover_help,
};
use crate::stats::{RenderStats, StatsWindow};
use crate::sun::SunClock;
use crate::terrain::{TerrainScene, home_camera, overview_camera};
use crate::universe::UniverseScene;
use crate::vision::VisionMap;
use crate::zoom::{FocusPlace, Home, Level, ZoomCamera, ZoomScale};
use rom_geo::SurfacePos;

/// Smallest internal render scale, in percent of the canvas size.
pub const MIN_RENDER_SCALE: u32 = 50;
/// Largest internal render scale, in percent of the canvas size.
pub const MAX_RENDER_SCALE: u32 = 100;

/// Most chunk meshes recoloured per frame after a vision update.
const SHADE_CHUNKS_PER_FRAME: usize = 24;
const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
const IDLE_WAIT: Duration = Duration::from_millis(16);
/// How often the listener for sound is published (task 125).
const EAR_INTERVAL: Duration = Duration::from_millis(50);

/// Size of the render target for a canvas of `layout` pixels at `percent` scale.
pub fn scaled_size(layout: (u32, u32), percent: u32) -> (u32, u32) {
    let percent = u64::from(percent.clamp(MIN_RENDER_SCALE, MAX_RENDER_SCALE));
    let scale = |extent: u32| {
        let scaled = (u64::from(extent) * percent + 50) / 100;
        u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
    };
    (scale(layout.0), scale(layout.1))
}

/// How much of the canvas's pixels a side the render target holds at `percent` scale.
pub fn render_per_canvas(layout: (u32, u32), percent: u32) -> f32 {
    scaled_size(layout, percent).1 as f32 / layout.1.max(1) as f32
}

/// How the orbit camera of a sphere planet starts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OrbitSettings {
    /// Largest camera distance in tiles; `None` means three planet radii.
    pub max_distance: Option<f32>,
    /// First view as longitude, latitude, distance and heading (degrees, tiles); `None` looks at
    /// the first player start.
    pub view: Option<[f32; 4]>,
    /// Where the camera starts looking when `view` is not given; `None` looks at the first
    /// start of the planet scene.
    pub home: Option<SurfacePos>,
    /// The universe body this planet is. With a universe already published, a planet with a body
    /// replaces the globe of the zoom camera in place (the camera keeps its place); without one,
    /// the planet is the first one.
    pub body: Option<u32>,
}

/// What the camera looks at, for the simulation thread to publish what it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewState {
    /// The level shown.
    pub level: Level,
    /// The star system the view is anchored to.
    pub system: Option<u32>,
    /// The planet whose globe is loaded.
    pub surface: Option<u32>,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            level: Level::Globe,
            system: None,
            surface: None,
        }
    }
}

/// How the zoom above the planet camera starts, for a published universe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UniverseSettings {
    /// Id of the home system and of the home planet, the one drawn as a globe.
    pub home: Option<(u32, u32)>,
    /// A level to start in, over the home planet (`--view`).
    pub view: Option<Level>,
}

/// A journey the camera is asked to make (task 253): to a point of a planet's surface, with a
/// caption naming where it goes.
#[derive(Clone, Debug, PartialEq)]
pub struct JourneyRequest {
    /// The planet: a universe body id.
    pub body: u32,
    /// The point of its surface the journey ends framed on.
    pub at: SurfacePos,
}

/// State shared between the render thread and its bridges.
#[derive(Debug)]
struct Shared {
    layout: Mutex<(u32, u32)>,
    render_scale: AtomicU32,
    camera: Mutex<Option<Camera>>,
    input: Mutex<Vec<InputEvent>>,
    mailbox: FrameMailbox,
    /// The newest finished frame kept for a recording (task 198), while `tap_on`.
    tap: Mutex<Option<Frame>>,
    tap_on: AtomicBool,
    terrain: Mutex<Option<Arc<TerrainScene>>>,
    planet: Mutex<Option<(Arc<PlanetScene>, OrbitSettings)>>,
    /// The loaded planet painted since (task 77): only what changed is re-baked.
    repaint: Mutex<Option<Arc<PlanetScene>>>,
    /// Bodies whose view changed (a moon brought to life), replaced by id, and bodies, systems
    /// and routes created (task 233), added.
    universe_change: Mutex<crate::universe::UniverseChange>,
    /// A body the camera is asked to fly to (scripts).
    fly_body: Mutex<Option<u32>>,
    /// A journey the camera is asked to make, a skip of the one under way, and whether one is
    /// under way (task 253).
    journey: Mutex<Option<JourneyRequest>>,
    journey_skip: AtomicBool,
    journey_on: AtomicBool,
    looks: Mutex<Arc<SceneLooks>>,
    universe: Mutex<Option<(Arc<UniverseScene>, UniverseSettings)>>,
    /// The match as the render extension sees it (task 207).
    world_info: Mutex<Option<Arc<crate::world_data::WorldInfo>>>,
    zoom_cap: AtomicU8,
    /// Ground half-width in milli-tiles the camera may show; `u32::MAX` until published.
    view_range: AtomicU32,
    /// Zoom out to the limit once, as soon as the view range is known.
    zoom_out: AtomicBool,
    /// A distance the orbit camera glides to (tiles; task 198's camera director), and the one it
    /// has now (f32 bits).
    zoom_target: Mutex<Option<f32>>,
    orbit_distance: AtomicU32,
    /// A zoom move is under way, and how often one turned back on itself (it never should).
    zoom_busy: AtomicBool,
    zoom_reversals: AtomicU32,
    /// The orbit camera's turn about its target, radians a second (f32 bits; 0 is none).
    turn_rate: AtomicU32,
    /// The director's steady dolly (ln of the distance ratio a second), pan (tiles a second,
    /// right and forward) and a cut (distance in tiles, heading in radians) to place at once
    /// (task 240).
    dolly_rate: AtomicU32,
    pan_right: AtomicU32,
    pan_forward: AtomicU32,
    cut: Mutex<Option<(f32, Option<f32>)>>,
    zoom_all: AtomicBool,
    /// Whether the pointer rests on something a double click enters (a hand cursor).
    pointer_hand: AtomicBool,
    /// Whether a right click where the pointer rests gives an attack (a crosshair, task 151).
    pointer_attack: AtomicBool,
    /// Whether the person hid the rankings panel (F8, task 160).
    rankings_hidden: AtomicBool,
    /// Whether a unit is under direct control (task 200): the window sends the movement keys
    /// as such, hides the pointer and Escape hands the unit back.
    in_control: AtomicBool,
    space: Mutex<Arc<SpaceSnapshot>>,
    ship_scales: Mutex<Arc<ShipScales>>,
    view_state: Mutex<ViewState>,
    /// The planet camera for sound (task 125); `None` away from a planet.
    ear: Mutex<Option<crate::ear::Ear>>,
    surface_request: Mutex<Option<u32>>,
    terrain_ready: AtomicBool,
    box_count: AtomicU32,
    snapshots: Mutex<SnapshotPair>,
    hud: Mutex<Arc<HudSnapshot>>,
    hud_visible: AtomicBool,
    hud_scale: AtomicU32,
    pick_tx: Mutex<Sender<PickEvent>>,
    pick_rx: Mutex<Receiver<PickEvent>>,
    focus: Mutex<Option<[f32; 2]>>,
    focus_surface: Mutex<Option<SurfacePos>>,
    vision: Mutex<Option<Arc<VisionMap>>>,
    hidden_terrain: Mutex<Option<Arc<Vec<crate::TileKind>>>>,
    start_markers: AtomicBool,
    graticule: AtomicBool,
    /// Whether grass blades are drawn near the camera (the graphics setting).
    grass: AtomicBool,
    /// The rendering detail level, by [`Detail::index`] (task 108).
    detail: AtomicU8,
    /// Whether projectiles in flight are drawn (task 95).
    projectiles: AtomicBool,
    /// The climate's graphics settings (task 222).
    climate: Mutex<crate::climate::ClimateSettings>,
    /// The player's turning preferences, packed by [`TurnSettings::bits`].
    turn: AtomicU8,
    snapshot_wanted: AtomicBool,
    /// Seconds between counts of the live GL objects; 0 counts none (task 121).
    census_seconds: AtomicU32,
    snapshot: Mutex<Option<Arc<FramePixels>>>,
    review: Mutex<Option<Arc<Review>>>,
    stats: Mutex<RenderStats>,
    /// Click-to-response time (task 108).
    response: Mutex<ResponseProbe>,
    /// Picks the simulation has taken and answered with a published snapshot.
    picks_answered: AtomicU64,
    /// Entity snapshots published so far.
    snapshots_published: AtomicU64,
    stop: AtomicBool,
    finished: (Mutex<bool>, Condvar),
}

/// Cloneable handle for publishing view state to, and taking frames from, the render thread.
#[derive(Clone, Debug)]
pub struct RenderBridge {
    shared: Arc<Shared>,
}

impl RenderBridge {
    /// Publishes a review layout (the model gallery) for the flat scene.
    pub fn publish_review(&self, review: Arc<Review>) {
        *lock(&self.shared.review) = Some(review);
    }

    /// Sets the canvas size in physical pixels.
    pub fn publish_layout(&self, width: u32, height: u32) {
        *lock(&self.shared.layout) = (width, height);
    }

    /// The canvas size last published, in physical pixels.
    pub fn layout(&self) -> (u32, u32) {
        *lock(&self.shared.layout)
    }

    /// Hands the render thread a terrain to mesh and draw, replacing any earlier one.
    ///
    /// The camera moves to the scene's first player start and is bounded by the map.
    pub fn publish_terrain(&self, scene: Arc<TerrainScene>) {
        self.shared.terrain_ready.store(false, Ordering::Release);
        *lock(&self.shared.terrain) = Some(scene);
    }

    /// Sets how terrains, feature objects and buildings look up close for the terrains and
    /// planets published after it; their feature objects are baked when each one arrives.
    pub fn publish_looks(&self, looks: Arc<SceneLooks>) {
        *lock(&self.shared.looks) = looks;
    }

    /// Hands the render thread a sphere planet to mesh and draw with an orbit camera, replacing
    /// any earlier terrain or planet.
    pub fn publish_planet(&self, scene: Arc<PlanetScene>, settings: OrbitSettings) {
        self.shared.terrain_ready.store(false, Ordering::Release);
        *lock(&self.shared.planet) = Some((scene, settings));
    }

    /// Hands the render thread the loaded planet as painted now (task 77): the chunks whose
    /// tiles changed and the feature objects are re-baked, the camera stays. Ignored when the
    /// planet shown is another one (its size differs) or none.
    pub fn publish_repaint(&self, scene: Arc<PlanetScene>) {
        *lock(&self.shared.repaint) = Some(scene);
    }

    /// Changes how bodies are drawn in the system view, by id (a moon brought to life is drawn
    /// as a small planet, task 77), and adds bodies, systems and routes an ascended player
    /// created (task 233).
    pub fn publish_universe_change(&self, change: crate::universe::UniverseChange) {
        lock(&self.shared.universe_change).extend(change);
    }

    /// Flies the camera to a body of the universe and down to its globe, as a double click on it
    /// in the system view would (scripts).
    pub fn fly_to_body(&self, body: u32) {
        *lock(&self.shared.fly_body) = Some(body);
    }

    /// Starts the journey of the camera to a point of a planet (task 253): out of the planet, across
    /// the star map and down to the point, in about eight seconds; any input skips it.
    pub fn start_journey(&self, journey: JourneyRequest) {
        *lock(&self.shared.journey) = Some(journey);
        self.shared.journey_on.store(true, Ordering::Release);
    }

    /// Skips the journey under way to its end (task 253).
    pub fn skip_journey(&self) {
        self.shared.journey_skip.store(true, Ordering::Release);
    }

    /// Whether a journey is under way or asked for (task 253).
    pub fn journey_active(&self) -> bool {
        self.shared.journey_on.load(Ordering::Acquire)
    }

    /// Hands the render thread the match as the render extension sees it (task 207): its seed
    /// and terrains. The same for every player of the match.
    pub fn publish_world(&self, world: Arc<crate::world_data::WorldInfo>) {
        *lock(&self.shared.world_info) = Some(world);
    }

    /// Hands the render thread the universe to zoom out into: the star map and the systems.
    /// Publish it before the home planet's [`PlanetScene`]; the zoom starts once both are there.
    pub fn publish_universe(&self, scene: Arc<UniverseScene>, settings: UniverseSettings) {
        *lock(&self.shared.universe) = Some((scene, settings));
    }

    /// A bridge with no render thread behind it, for tests of the other threads: everything
    /// published stays in it, nothing is drawn and no window opens.
    pub fn detached() -> Self {
        Self {
            shared: Arc::new(Shared::new()),
        }
    }

    /// Hands over what is in space: ships, claims and transits (the newest replaces the last).
    pub fn publish_space(&self, space: Arc<SpaceSnapshot>) {
        *lock(&self.shared.space) = space;
    }

    /// Hands over how large each ship type is drawn in the space views (from the rules).
    pub fn publish_ship_scales(&self, scales: Arc<ShipScales>) {
        *lock(&self.shared.ship_scales) = scales;
    }

    /// Whether the pointer rests on something a double click enters; the window shows a hand.
    pub fn pointer_hand(&self) -> bool {
        self.shared.pointer_hand.load(Ordering::Relaxed)
    }

    /// Whether a right click where the pointer rests attacks what is under it (task 151); the
    /// window shows a crosshair.
    pub fn pointer_attack(&self) -> bool {
        self.shared.pointer_attack.load(Ordering::Relaxed)
    }

    /// Whether a unit is under direct control (task 200), as the render thread last saw.
    pub fn in_control(&self) -> bool {
        self.shared.in_control.load(Ordering::Relaxed)
    }

    /// Shows the rankings panel if hidden, hides it if shown (F8, task 160).
    pub fn toggle_rankings(&self) {
        self.shared
            .rankings_hidden
            .fetch_xor(true, Ordering::Relaxed);
    }

    /// Whether the rankings panel is hidden (task 160).
    pub fn rankings_hidden(&self) -> bool {
        self.shared.rankings_hidden.load(Ordering::Relaxed)
    }

    /// What the camera looks at now.
    pub fn view_state(&self) -> ViewState {
        *lock(&self.shared.view_state)
    }

    /// The planet camera as sound places things (task 125): `None` in the system and star-map
    /// views and before a planet is shown.
    pub fn ear(&self) -> Option<crate::ear::Ear> {
        *lock(&self.shared.ear)
    }

    /// The planet whose globe the camera asked for since the last call, once per request.
    pub fn take_surface_request(&self) -> Option<u32> {
        lock(&self.shared.surface_request).take()
    }

    /// Asks for the globe of a planet as the camera would (tests and scripts).
    pub fn request_surface(&self, body: u32) {
        *lock(&self.shared.surface_request) = Some(body);
    }

    /// Sets the farthest level the zoom may reach (the player's age decides it).
    pub fn publish_zoom_cap(&self, level: Level) {
        self.shared.zoom_cap.store(level as u8, Ordering::Relaxed);
    }

    /// Sets the largest ground half-width, in milli-tiles, the camera may show (the player's age
    /// decides it); 0 allows the whole globe.
    pub fn publish_view_range(&self, milli_tiles: u32) {
        self.shared.view_range.store(milli_tiles, Ordering::Relaxed);
    }

    /// Asks the camera to zoom out to its limit once, when the view range is known.
    pub fn publish_zoom_out(&self) {
        self.shared.zoom_out.store(true, Ordering::Relaxed);
    }

    /// Lifts the zoom cap for testing (`--zoom-all`).
    pub fn publish_zoom_all(&self, all: bool) {
        self.shared.zoom_all.store(all, Ordering::Relaxed);
    }

    /// True once the render thread has built the meshes of the last published terrain or planet.
    pub fn terrain_ready(&self) -> bool {
        self.shared.terrain_ready.load(Ordering::Acquire)
    }

    /// Sets how many stress-test boxes are drawn (0 for none).
    pub fn publish_box_count(&self, count: u32) {
        self.shared.box_count.store(count, Ordering::Relaxed);
    }

    /// Hands over the newest entity snapshot; the render thread keeps the last two and
    /// interpolates between them by the wall-clock time since the newer one arrived.
    pub fn publish_snapshot(&self, snapshot: Arc<EntitySnapshot>) {
        lock(&self.shared.snapshots).push(snapshot, Instant::now());
        self.shared
            .snapshots_published
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Publishes the newest immutable interface snapshot.
    pub fn publish_hud(&self, snapshot: Arc<HudSnapshot>) {
        *lock(&self.shared.hud) = snapshot;
    }

    /// Configures HUD visibility and optional scale in percent of design pixels.
    pub fn publish_hud_options(&self, visible: bool, percent: Option<u32>) {
        self.shared.hud_visible.store(visible, Ordering::Relaxed);
        self.shared
            .hud_scale
            .store(percent.unwrap_or(0), Ordering::Relaxed);
    }

    /// Whether HUD drawing is enabled.
    pub fn hud_visible(&self) -> bool {
        self.shared.hud_visible.load(Ordering::Relaxed)
    }

    /// Shows or hides the player-start pillars (hidden by default).
    pub fn publish_start_markers(&self, visible: bool) {
        self.shared.start_markers.store(visible, Ordering::Relaxed);
    }

    /// Shows or hides the latitude and longitude lines of a sphere planet (shown by default; the
    /// `G` key toggles them when the command palette leaves it free; Shift+G always toggles).
    pub fn publish_graticule(&self, visible: bool) {
        self.shared.graticule.store(visible, Ordering::Relaxed);
    }

    /// Turns the grass blades near the camera on or off (on by default).
    pub fn publish_grass(&self, shown: bool) {
        self.shared.grass.store(shown, Ordering::Relaxed);
    }

    /// Sets the rendering detail level; it applies from the next frame, during a match too.
    pub fn publish_detail(&self, level: Detail) {
        self.shared.detail.store(level.index(), Ordering::Relaxed);
    }

    /// The rendering detail level last published.
    pub fn detail(&self) -> Detail {
        Detail::from_index(self.shared.detail.load(Ordering::Relaxed))
    }

    /// Turns the projectiles in flight on or off (on by default; task 95).
    pub fn publish_projectiles(&self, shown: bool) {
        self.shared.projectiles.store(shown, Ordering::Relaxed);
    }

    /// Sets the climate's graphics settings (task 222): the cloud layer and its shadows, the
    /// turning seasons (or a fixed one) and the winter lights; every part is on by default. The
    /// environment's `ROM_SEASON`, `ROM_CLOUDS` and `ROM_WINTER_LIGHTS` still override them.
    pub fn publish_climate(&self, settings: crate::climate::ClimateSettings) {
        *lock(&self.shared.climate) = settings.with_environment();
    }

    /// The climate's graphics settings in use (with the environment's overrides).
    pub fn climate(&self) -> crate::climate::ClimateSettings {
        *lock(&self.shared.climate)
    }

    /// Sets the player's turning preferences: which middle drag turns and which pans, and
    /// inverted turning drags.
    pub fn publish_turn(&self, turn: TurnSettings) {
        self.shared.turn.store(turn.bits(), Ordering::Relaxed);
    }

    /// Whether the latitude and longitude lines are shown.
    pub fn graticule(&self) -> bool {
        self.shared.graticule.load(Ordering::Relaxed)
    }

    /// Counts the live GL objects every `seconds` (0: never); the newest count is in
    /// [`RenderStats::gpu`]. A count takes a few milliseconds of the render thread.
    pub fn count_gpu_objects(&self, seconds: u32) {
        self.shared.census_seconds.store(seconds, Ordering::Relaxed);
    }

    /// Asks for a copy of the next finished frame; fetch it with [`Self::take_snapshot`].
    pub fn request_snapshot(&self) {
        *lock(&self.shared.snapshot) = None;
        self.shared.snapshot_wanted.store(true, Ordering::Release);
    }

    /// The frame requested by [`Self::request_snapshot`] (BGRA, top-down), once it exists.
    pub fn take_snapshot(&self) -> Option<Arc<FramePixels>> {
        lock(&self.shared.snapshot).take()
    }

    /// Replaces the render thread's camera. Its bounds stay those of the current terrain.
    pub fn publish_camera(&self, camera: Camera) {
        *lock(&self.shared.camera) = Some(camera);
    }

    /// Sets the internal render scale in percent, clamped to 50–100.
    pub fn publish_render_scale(&self, percent: u32) {
        self.shared.render_scale.store(
            percent.clamp(MIN_RENDER_SCALE, MAX_RENDER_SCALE),
            Ordering::Relaxed,
        );
    }

    /// The current internal render scale in percent.
    pub fn render_scale(&self) -> u32 {
        self.shared.render_scale.load(Ordering::Relaxed)
    }

    /// Queues an input event for the next frame; the render thread decides what the HUD
    /// consumes, what moves the camera and what becomes a pick event.
    pub fn push_input(&self, event: InputEvent) {
        if matches!(event, InputEvent::ButtonDown { .. }) {
            lock(&self.shared.response).pressed(Instant::now());
        }
        lock(&self.shared.input).push(event);
    }

    /// Says the simulation has taken `taken` picks in all and published what answers them.
    pub fn answer_picks(&self, taken: u64) {
        self.shared.picks_answered.store(taken, Ordering::Release);
    }

    /// The window shows the frame published as `sequence`.
    pub fn frame_shown(&self, sequence: u64) {
        lock(&self.shared.response).frame_shown(sequence, Instant::now());
    }

    /// Click-to-response times measured so far.
    pub fn response_times(&self) -> ResponseTimes {
        lock(&self.shared.response).times()
    }

    /// Entity snapshots published so far.
    pub fn snapshots_published(&self) -> u64 {
        self.shared.snapshots_published.load(Ordering::Relaxed)
    }

    /// Takes the pick events the render thread produced since the last call, oldest first.
    pub fn take_picks(&self) -> Vec<PickEvent> {
        lock(&self.shared.pick_rx).try_iter().collect()
    }

    /// Asks the render thread to centre the camera on tile (`x`, `y`).
    pub fn focus_camera(&self, x: f32, y: f32) {
        *lock(&self.shared.focus) = Some([x, y]);
    }

    /// Asks the render thread to centre the orbit camera on a surface position of a sphere planet.
    pub fn focus_surface(&self, at: SurfacePos) {
        *lock(&self.shared.focus_surface) = Some(at);
    }

    /// Hands the render thread the newest visibility and territory map; it dims every tile out
    /// of view (terrain is always known) and tints the borders. Replaces any map not yet taken.
    pub fn publish_vision(&self, vision: Arc<VisionMap>) {
        *lock(&self.shared.vision) = Some(vision);
    }

    /// Conceals terrain kinds as plain land, on every surface. The game draws every terrain kind
    /// from the start and no longer calls it (task 202): nothing is concealed unless it is.
    pub fn publish_hidden_terrain(&self, kinds: Arc<Vec<crate::TileKind>>) {
        *lock(&self.shared.hidden_terrain) = Some(kinds);
    }

    /// Takes the newest finished frame, if one arrived since the last call.
    ///
    /// The frame is rendered at the internal scale; the UI stretches it to the canvas.
    pub fn latest_frame(&self) -> Option<Frame> {
        self.shared.mailbox.take()
    }

    /// Starts keeping a copy of the newest finished frame for [`RenderBridge::tapped_frame`] (a
    /// recording of the game's own pixels, task 198).
    pub fn enable_frame_tap(&self) {
        self.shared.tap_on.store(true, Ordering::Release);
    }

    /// The newest finished frame, left in place (it can be read again until a newer one comes).
    pub fn tapped_frame(&self) -> Option<Frame> {
        lock(&self.shared.tap).clone()
    }

    /// Asks the orbit camera for one eased move to this distance from its target, in tiles
    /// (clamped to what the view allows): in one direction only, ended within 3 % of it, and
    /// not started when it is within 10 % already. `None` asks for nothing.
    pub fn set_zoom_target(&self, distance: Option<f32>) {
        if distance.is_some() {
            self.shared.zoom_busy.store(true, Ordering::Release);
        }
        *lock(&self.shared.zoom_target) = distance;
    }

    /// Turns the orbit camera about its target at this many radians a second (always the same
    /// way until it is set to `None`), by the camera's own rotate: the director's slow orbit.
    pub fn set_turn_rate(&self, radians_per_second: Option<f32>) {
        let bits = radians_per_second.unwrap_or(0.0).to_bits();
        self.shared.turn_rate.store(bits, Ordering::Relaxed);
    }

    /// A steady dolly of the orbit camera: the distance changes by this `ln` ratio a second
    /// (negative pushes in, positive pulls out); `None` stops it. The camera director's push
    /// and pull within a shot.
    pub fn set_dolly_rate(&self, ln_per_second: Option<f32>) {
        let bits = ln_per_second.unwrap_or(0.0).to_bits();
        self.shared.dolly_rate.store(bits, Ordering::Relaxed);
    }

    /// A steady pan of the orbit camera in tiles a second, `right` and `forward` of its heading;
    /// `None` stops it.
    pub fn set_pan_rate(&self, rate: Option<(f32, f32)>) {
        let (right, forward) = rate.unwrap_or((0.0, 0.0));
        self.shared
            .pan_right
            .store(right.to_bits(), Ordering::Relaxed);
        self.shared
            .pan_forward
            .store(forward.to_bits(), Ordering::Relaxed);
    }

    /// Places the orbit camera at once, as a film cut: this eye distance in tiles and, when
    /// given, this heading in degrees.
    pub fn cut_to(&self, distance: f32, heading_degrees: Option<f32>) {
        *lock(&self.shared.cut) = Some((distance, heading_degrees.map(f32::to_radians)));
    }

    /// Whether a zoom move asked for with [`RenderBridge::set_zoom_target`] is still under way.
    pub fn zoom_busy(&self) -> bool {
        self.shared.zoom_busy.load(Ordering::Acquire)
    }

    /// How many times a zoom move turned back on itself since the start (a fault if not 0).
    pub fn zoom_reversals(&self) -> u32 {
        self.shared.zoom_reversals.load(Ordering::Relaxed)
    }

    /// The orbit camera's distance from its target in tiles, once a frame has been drawn on a
    /// planet.
    pub fn orbit_distance(&self) -> Option<f32> {
        let bits = self.shared.orbit_distance.load(Ordering::Relaxed);
        (bits != 0).then(|| f32::from_bits(bits))
    }

    /// Timings of the last second.
    pub fn stats(&self) -> RenderStats {
        *lock(&self.shared.stats)
    }
}

/// Stops the render thread and waits until it has released every GPU object.
#[derive(Clone, Debug)]
pub struct ShutdownHandle {
    shared: Arc<Shared>,
}

impl ShutdownHandle {
    /// Asks the render thread to stop and blocks until it has finished.
    pub fn stop_and_wait(&self) {
        self.shared.stop.store(true, Ordering::Release);
        let (finished, changed) = &self.shared.finished;
        let finished = lock(finished);
        let _finished = changed
            .wait_while(finished, |finished| !*finished)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

/// Owns the render thread; dropping it stops and joins the thread.
#[derive(Debug)]
pub struct RenderWorker {
    shutdown: ShutdownHandle,
    thread: Option<JoinHandle<()>>,
}

impl RenderWorker {
    /// Spawns the render thread, which opens a hidden raylib window and renders continuously,
    /// as the community edition draws.
    pub fn start() -> io::Result<(Self, RenderBridge)> {
        Self::start_with(crate::extension::community())
    }

    /// [`RenderWorker::start`] with the render extension `factory` makes on the render thread
    /// (task 199).
    pub fn start_with(factory: ExtensionFactory) -> io::Result<(Self, RenderBridge)> {
        let shared = Arc::new(Shared::new());
        let worker_shared = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("rom-render".into())
            .spawn(move || render_loop(&worker_shared, &factory))?;
        let worker = Self {
            shutdown: ShutdownHandle {
                shared: Arc::clone(&shared),
            },
            thread: Some(thread),
        };
        Ok((worker, RenderBridge { shared }))
    }

    /// A handle that can stop the render thread from elsewhere (for example a window-close callback).
    pub fn shutdown_handle(&self) -> ShutdownHandle {
        self.shutdown.clone()
    }

    /// Stops the render thread and joins it. Safe to call more than once.
    pub fn stop(&mut self) {
        self.shutdown.stop_and_wait();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            eprintln!("rom-render: render thread panicked");
        }
    }
}

impl Shared {
    fn new() -> Self {
        let (pick_tx, pick_rx) = channel();
        Self {
            layout: Mutex::new((0, 0)),
            render_scale: AtomicU32::new(MAX_RENDER_SCALE),
            camera: Mutex::new(None),
            input: Mutex::new(Vec::new()),
            mailbox: FrameMailbox::default(),
            tap: Mutex::new(None),
            tap_on: AtomicBool::new(false),
            terrain: Mutex::new(None),
            planet: Mutex::new(None),
            repaint: Mutex::new(None),
            universe_change: Mutex::new(Default::default()),
            fly_body: Mutex::new(None),
            journey: Mutex::new(None),
            journey_skip: AtomicBool::new(false),
            journey_on: AtomicBool::new(false),
            looks: Mutex::new(Arc::new(SceneLooks::default())),
            universe: Mutex::new(None),
            world_info: Mutex::new(None),
            zoom_cap: AtomicU8::new(Level::Globe as u8),
            view_range: AtomicU32::new(u32::MAX),
            zoom_out: AtomicBool::new(false),
            zoom_target: Mutex::new(None),
            orbit_distance: AtomicU32::new(0),
            zoom_busy: AtomicBool::new(false),
            zoom_reversals: AtomicU32::new(0),
            turn_rate: AtomicU32::new(0),
            dolly_rate: AtomicU32::new(0),
            pan_right: AtomicU32::new(0),
            pan_forward: AtomicU32::new(0),
            cut: Mutex::new(None),
            zoom_all: AtomicBool::new(false),
            pointer_hand: AtomicBool::new(false),
            pointer_attack: AtomicBool::new(false),
            rankings_hidden: AtomicBool::new(false),
            in_control: AtomicBool::new(false),
            space: Mutex::new(Arc::new(SpaceSnapshot::default())),
            ship_scales: Mutex::new(Arc::new(ShipScales::default())),
            view_state: Mutex::new(ViewState::default()),
            ear: Mutex::new(None),
            surface_request: Mutex::new(None),
            terrain_ready: AtomicBool::new(false),
            box_count: AtomicU32::new(0),
            snapshots: Mutex::new(SnapshotPair::default()),
            hud: Mutex::new(Arc::new(HudSnapshot::default())),
            hud_visible: AtomicBool::new(true),
            hud_scale: AtomicU32::new(0),
            pick_tx: Mutex::new(pick_tx),
            pick_rx: Mutex::new(pick_rx),
            focus: Mutex::new(None),
            focus_surface: Mutex::new(None),
            vision: Mutex::new(None),
            hidden_terrain: Mutex::new(None),
            start_markers: AtomicBool::new(false),
            graticule: AtomicBool::new(true),
            grass: AtomicBool::new(true),
            detail: AtomicU8::new(Detail::Medium.index()),
            projectiles: AtomicBool::new(true),
            climate: Mutex::new(crate::climate::ClimateSettings::default().with_environment()),
            turn: AtomicU8::new(0),
            snapshot_wanted: AtomicBool::new(false),
            census_seconds: AtomicU32::new(0),
            snapshot: Mutex::new(None),
            review: Mutex::new(None),
            stats: Mutex::new(RenderStats::default()),
            response: Mutex::new(ResponseProbe::default()),
            picks_answered: AtomicU64::new(0),
            snapshots_published: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            finished: (Mutex::new(false), Condvar::new()),
        }
    }
}

impl Drop for RenderWorker {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Marks the render thread finished when dropped, including during a panic.
struct FinishedGuard<'a>(&'a Shared);

impl Drop for FinishedGuard<'_> {
    fn drop(&mut self) {
        let (finished, changed) = &self.0.finished;
        *lock(finished) = true;
        changed.notify_all();
    }
}

/// Prints what baking the feature objects of a planet (face size `n`) or map took.
fn report_bake(n: u32, bake: &BakeReport) {
    eprintln!(
        "feature-bake n={n} materials={} meshes={} vertices={} instances={} chunks={} bake_ms={:.1} upload_ms={:.1}",
        bake.slots,
        bake.meshes,
        bake.vertices,
        bake.instances,
        bake.chunks,
        bake.bake_ms,
        bake.upload_ms
    );
}

fn render_loop(shared: &Shared, factory: &ExtensionFactory) {
    let _finished = FinishedGuard(shared);
    let (mut rl, thread) = raylib::init()
        .log_level(TraceLogLevel::LOG_WARNING)
        .size(640, 480)
        .title("Ascension: Rise of Man renderer")
        .hidden()
        .build();
    let extension = factory(&mut rl, &thread);
    let mut scene = Scene::load(&mut rl, &thread, extension);
    let mut readback = match AsyncReadback::new(Instant::now()) {
        Ok(readback) => Some(readback),
        Err(missing) => {
            eprintln!(
                "rom-render: asynchronous read-back unavailable (missing {missing}); reading frames back synchronously"
            );
            None
        }
    };
    let mut hud: Option<HudGpu> = None;
    let mut minimap: Option<MinimapGpu> = None;
    let mut target: Option<(RenderTexture2D, (u32, u32))> = None;
    let mut camera = Camera::default();
    let mut controller = CameraController::default();
    let mut orbit: Option<OrbitCamera> = None;
    let mut orbit_controller = OrbitController::default();
    // The director's zoom move: target distance, direction (0 until the first frame), stalled frames.
    let mut zoom_goal: Option<(f32, f32, u32, f32)> = None;
    let mut globe: Option<Arc<Globe>> = None;
    let mut planet_scene: Option<Arc<PlanetScene>> = None;
    // The universe body of the loaded planet (0 on a map without a universe).
    let mut planet_body = 0u32;
    let mut terrain_scene: Option<Arc<TerrainScene>> = None;
    let mut hidden_terrain = Arc::new(Vec::new());
    let mut home_dir = [0.0, 0.0, 1.0];
    let mut sun_clock: Option<SunClock> = None;
    let mut pending_universe: Option<(Arc<UniverseScene>, UniverseSettings)> = None;
    let mut zoom: Option<ZoomCamera> = None;
    let mut surface_requested: Option<u32> = None;
    // When the listener for sound was last published (task 125).
    let mut ear_at: Option<Instant> = None;
    let mut space_picker = SpacePicker::default();
    // The entity the camera keeps centred (the follow toggle).
    let mut follow: Option<u32> = None;
    // The journey under way (task 253): where it ends.
    let mut journey: Option<JourneyRequest> = None;
    // The unit under direct control and its camera (task 200).
    let mut drive = DriveCamera::default();
    // The unit under control as the render extension sees it (task 207).
    let mut control_tracker = crate::controlled::ControlTracker::default();
    // The camera direct control drew the last frame with: a script points through it.
    let mut last_posed: Option<OrbitCamera> = None;
    // The zoom camera's copy that chased a spaceship under control the last frame (task 201).
    let mut last_chased: Option<ZoomCamera> = None;
    // Double clicks on the selection's portrait fly to the selection.
    let mut portrait_clicks = crate::zoom::ClickTracker::default();
    let mut shades: Vec<[f32; 3]> = Vec::new();
    // The visibility map the shades were made from, until the ground is drawn anew.
    let mut shaded_from: Option<Arc<VisionMap>> = None;
    let mut stats = StatsWindow::default();
    let mut census = Census::new();
    let mut counted_at: Option<Instant> = None;
    let mut blended: Vec<EntityView> = Vec::new();
    // The facings of units drawn turning to face what they shoot at (task 203).
    let mut aiming = crate::aim::Aiming::default();
    let mut picker = PickController::default();
    // The entity the simulation thread was last told the pointer rests on (task 151).
    let mut pointed_sent: Option<u32> = None;
    let mut over_hud = false;
    let mut map_size = (0_u32, 0_u32);
    let mut review: Option<Arc<Review>> = None;
    let mut sheet_target: Option<(RenderTexture2D, (u32, u32))> = None;
    let mut sequence = 0_u64;
    let mut picks_sent = 0_u64;
    let started = Instant::now();
    let mut last_frame = started;
    let mut deadline = started;

    while !shared.stop.load(Ordering::Acquire) {
        // Wait for the GPU rather than draw a frame no pack buffer could read back. The
        // read-back work this does (not the wait) counts towards the frame's timings.
        let size = target.as_ref().map(|(_, size)| *size);
        let room_start = Instant::now();
        let mut room_work = Duration::ZERO;
        if let (Some(gpu), Some(size)) = (readback.as_mut(), size) {
            match gpu.make_room(size, room_start) {
                Ok((ready, waited)) => {
                    if let Some(ready) = ready {
                        publish_frame(shared, &mut sequence, ready);
                    }
                    room_work = room_start.elapsed().saturating_sub(waited);
                }
                Err(error) => {
                    eprintln!("rom-render: {error}; reading frames back synchronously from now on");
                    readback = None;
                }
            }
        }
        crate::instancing::begin_frame();
        let frame_start = Instant::now();
        let real_seconds = frame_start.duration_since(last_frame).as_secs_f32();
        let seconds = real_seconds.min(0.1);
        last_frame = frame_start;

        let mut knowledge_dirty = false;
        let published_planet = lock(&shared.planet).take();
        if let Some((planet, settings)) = published_planet {
            knowledge_dirty = true;
            terrain_scene = None;
            // A planet with a body, published while the zoom camera exists, is another globe for
            // the same camera.
            let swap = settings.body.is_some() && zoom.is_some();
            orbit = None;
            globe = None;
            if !swap {
                zoom = None;
            }
            planet_scene = None;
            minimap = None;
            if planet.is_valid() {
                let started_at = Instant::now();
                let looks = Arc::clone(&lock(&shared.looks));
                let built_globe = Arc::new(Globe::new(&planet).with_rivers(&looks));
                let geometry_ms = millis(started_at.elapsed());
                let home_start = settings.home.or_else(|| planet.starts.first().copied());
                let clock = SunClock::new(planet.sun, home_start.map(|s| built_globe.dir_of(s)));
                let tick = lock(&shared.snapshots).latest_tick().unwrap_or(0);
                let (meshes, build_ms, upload_ms, bake) =
                    scene.set_planet(&thread, &planet, &built_globe, clock.light(tick), &looks);
                report_bake(planet.n, &bake);
                sun_clock = Some(clock);
                minimap = match MinimapGpu::load_planet(&mut rl, &thread, &planet, &built_globe) {
                    Ok(map) => Some(map),
                    Err(error) => {
                        eprintln!("rom-render: minimap: {error}");
                        None
                    }
                };
                let radius = built_globe.radius();
                let max = settings
                    .max_distance
                    .unwrap_or_else(|| OrbitCamera::default_max_distance(radius));
                let (lon, lat) = settings
                    .home
                    .or_else(|| planet.starts.first().copied())
                    .map_or((0.0, 0.0), |s| {
                        // A home position carries milli-tiles of its face.
                        lon_lat_of(built_globe.dir_of(s))
                    });
                let home = OrbitCamera::at(
                    lon.to_degrees(),
                    lat.to_degrees(),
                    HOME_DISTANCE,
                    0.0,
                    radius,
                    max,
                );
                orbit = Some(settings.view.map_or(home, |[lon, lat, distance, heading]| {
                    OrbitCamera::at(lon, lat, distance, heading, radius, max)
                }));
                // A fixed light stands over the first view, as the home start was before.
                sun_clock = sun_clock.map(|clock| clock.fixed_over(orbit.as_ref().map(|o| o.dir)));
                orbit_controller.set_home(home);
                home_dir = dir_from_lon_lat(lon, lat);
                planet_scene = Some(Arc::clone(&planet));
                planet_body = settings.body.unwrap_or(0);
                scene.planet_surface(planet_body, &planet);
                map_size = GLOBE_MINIMAP_SIZE;
                eprintln!(
                    "planet-mesh n={} meshes={meshes} build_ms={:.1} upload_ms={upload_ms:.1}",
                    planet.n,
                    build_ms + geometry_ms
                );
                globe = Some(built_globe);
                if let (true, Some(zoom_camera), Some(orbit_camera), Some(body)) =
                    (swap, zoom.as_mut(), orbit.as_mut(), settings.body)
                {
                    zoom_camera.surface_ready(body, radius, max, home_dir, orbit_camera);
                    scene.set_universe(
                        &mut rl,
                        &thread,
                        &zoom_camera.scene_arc(),
                        Some(body),
                        planet_scene.as_deref(),
                    );
                }
                surface_requested = None;
            } else {
                eprintln!("rom-render: ignoring a planet scene with inconsistent tile data");
            }
            shared.terrain_ready.store(true, Ordering::Release);
        }
        if let Some(painted) = lock(&shared.repaint).take()
            && painted.is_valid()
            && planet_scene.as_ref().is_some_and(|p| p.n == painted.n)
        {
            let built_at = Instant::now();
            let built = Arc::new(match &globe {
                Some(loaded) => loaded.repainted(&painted),
                None => Globe::new(&painted).with_rivers(&lock(&shared.looks)),
            });
            let geometry_ms = millis(built_at.elapsed());
            if let Some((chunks, ms)) = scene.repaint_planet(&thread, &painted, &built) {
                eprintln!(
                    "planet-repaint n={} chunks={chunks} geometry_ms={geometry_ms:.1} rebake_ms={ms:.1}",
                    painted.n
                );
                scene.planet_surface(planet_body, &painted);
                planet_scene = Some(painted);
                globe = Some(built);
                // The minimap and concealed terrain follow the new ground.
                knowledge_dirty = true;
            }
        }
        // The journey (task 253): asked for, skipped, and told where it ends once the planet's
        // globe is there.
        match (zoom.as_mut(), orbit.as_mut()) {
            (Some(zoom_camera), Some(orbit_camera)) => {
                if let Some(asked) = lock(&shared.journey).take() {
                    let dir = globe
                        .as_deref()
                        .filter(|_| planet_body == asked.body)
                        .map(|g| g.dir_of(asked.at));
                    if zoom_camera.start_journey(asked.body, dir, orbit_camera) {
                        journey = Some(asked);
                        follow = None;
                    }
                }
                if shared.journey_skip.swap(false, Ordering::AcqRel) {
                    zoom_camera.skip_journey(orbit_camera);
                }
                if let (Some(body), Some(asked), Some(g)) = (
                    zoom_camera.journey_needs_dir(),
                    journey.as_ref(),
                    globe.as_deref(),
                ) && body == planet_body
                    && body == asked.body
                {
                    zoom_camera.set_journey_dir(g.dir_of(asked.at));
                }
                if !zoom_camera.journey_active() {
                    journey = None;
                }
                shared
                    .journey_on
                    .store(zoom_camera.journey_active(), Ordering::Release);
            }
            _ => {
                // Without the zoom camera there is nowhere to fly.
                lock(&shared.journey).take();
                shared.journey_skip.store(false, Ordering::Release);
                shared.journey_on.store(false, Ordering::Release);
            }
        }
        if let (Some(zoom_camera), Some(orbit_camera)) = (zoom.as_mut(), orbit.as_mut())
            && let Some(body) = lock(&shared.fly_body).take()
            && let Some(index) = zoom_camera.scene().body_index(body)
        {
            let scene = zoom_camera.scene();
            let system = scene.bodies[index].system;
            let star = scene.bodies[index].kind == crate::universe::BodyViewKind::Star;
            if star && zoom_camera.system_id() != Some(system) {
                // The star of another system: across to it, the whole system in view.
                let place = FocusPlace::System {
                    system,
                    at: [0.0; 3],
                };
                let _ = zoom_camera.focus(place, orbit_camera);
            } else {
                zoom_camera.fly_to_target(crate::zoom::Target::Body(index), orbit_camera);
            }
        }
        if let Some(published) = lock(&shared.universe).take() {
            pending_universe = Some(published);
        }
        // Bodies drawn anew wait until there is a universe to change.
        if zoom.is_some() || pending_universe.is_some() {
            let change = std::mem::take(&mut *lock(&shared.universe_change));
            if !change.is_empty() {
                if let Some(zoom_camera) = zoom.as_mut() {
                    zoom_camera.merge(&change);
                    scene.replace_universe(&zoom_camera.scene_arc());
                }
                if let Some((universe, _)) = pending_universe.as_mut() {
                    let mut merged = (**universe).clone();
                    merged.merge(&change);
                    *universe = Arc::new(merged);
                }
            }
        }
        if let (Some(_), Some(globe), Some(orbit)) = (&pending_universe, &globe, &mut orbit)
            && let Some((universe, settings)) = pending_universe.take()
        {
            let scale = ZoomScale::new(globe.radius(), orbit.max_distance);
            scene.set_universe(
                &mut rl,
                &thread,
                &universe,
                settings.home.map(|(_, body)| body),
                planet_scene.as_deref(),
            );
            let home = settings.home.map(|(system, body)| Home {
                system,
                body,
                dir: home_dir,
            });
            let mut camera = ZoomCamera::new(universe, scale, home, Level::Globe);
            camera.set_cap(current_cap(shared));
            if let Some(level) = settings.view {
                camera.set_view(level, orbit);
            }
            zoom = Some(camera);
        }
        let published_terrain = lock(&shared.terrain).take();
        if let Some(terrain) = published_terrain {
            knowledge_dirty = true;
            planet_scene = None;
            terrain_scene = Some(Arc::clone(&terrain));
            orbit = None;
            globe = None;
            zoom = None;
            sun_clock = None;
            let looks = Arc::clone(&lock(&shared.looks));
            let (meshes, build_ms, upload_ms, bake) = scene.set_terrain(&thread, &terrain, &looks);
            report_bake(terrain.width, &bake);
            minimap = if terrain.is_valid() {
                match MinimapGpu::load(&mut rl, &thread, &terrain) {
                    Ok(map) => Some(map),
                    Err(error) => {
                        eprintln!("rom-render: minimap: {error}");
                        None
                    }
                }
            } else {
                None
            };
            let (home, overview) = (home_camera(&terrain), overview_camera(&terrain));
            controller.set_scene_cameras(home, overview);
            camera = home;
            map_size = (terrain.width, terrain.height);
            eprintln!(
                "terrain-mesh tiles={}x{} meshes={meshes} build_ms={build_ms:.1} upload_ms={upload_ms:.1}",
                terrain.width, terrain.height
            );
            shared.terrain_ready.store(true, Ordering::Release);
        }
        if let Some(hidden) = lock(&shared.hidden_terrain).take() {
            knowledge_dirty |= *hidden != *hidden_terrain;
            hidden_terrain = hidden;
        }
        if knowledge_dirty {
            shaded_from = None;
            if let Some(updated) = scene.set_hidden_terrain(&hidden_terrain) {
                globe = Some(updated);
            }
            // The same concealed kinds feed the terrain and minimap; fog and night are
            // applied again by the usual update path below.
            if let (Some(raw), Some(globe)) = (&planet_scene, &globe) {
                let mut visible = (**raw).clone();
                crate::vision::conceal_kinds(&mut visible.kinds, &hidden_terrain);
                minimap = match MinimapGpu::load_planet(&mut rl, &thread, &visible, globe) {
                    Ok(map) => Some(map),
                    Err(error) => {
                        eprintln!("rom-render: minimap: {error}");
                        None
                    }
                };
            } else if let Some(raw) = &terrain_scene {
                let mut visible = (**raw).clone();
                crate::vision::conceal_kinds(&mut visible.kinds, &hidden_terrain);
                minimap = match MinimapGpu::load(&mut rl, &thread, &visible) {
                    Ok(map) => Some(map),
                    Err(error) => {
                        eprintln!("rom-render: minimap: {error}");
                        None
                    }
                };
            }
            if let Some(map) = &mut minimap {
                map.apply_shades(&shades);
            }
        }
        if let Some(published) = lock(&shared.review).take() {
            scene.set_review(published.light, published.near_only, published.anim_time);
            scene.extra_lines = published.lines.clone();
            review = Some(published);
        }
        // A map like the last one changes nothing: the shades it makes are already applied.
        if let Some(vision) = lock(&shared.vision).take()
            && vision.is_valid()
            && shaded_from.as_deref() != Some(&*vision)
        {
            shaded_from = Some(Arc::clone(&vision));
            vision.tile_shades(&mut shades);
            scene.apply_shades(&shades);
            if let Some(map) = &mut minimap {
                map.apply_shades(&shades);
            }
        }
        scene.run_shade_queue(SHADE_CHUNKS_PER_FRAME);
        if let Some(published) = lock(&shared.camera).take()
            && orbit.is_none()
        {
            camera = Camera {
                bounds: camera.bounds,
                ..published
            }
            .limited();
        }
        if let Some([x, z]) = lock(&shared.focus).take()
            && orbit.is_none()
        {
            camera.target = [x, 0.0, z];
            camera.pan(0.0, 0.0);
        }
        if let Some(at) = lock(&shared.focus_surface).take()
            && let (Some(orbit), Some(globe)) = (orbit.as_mut(), globe.as_deref())
        {
            orbit.look_at(globe.dir_of(at));
        }
        if let Some(zoom) = zoom.as_mut() {
            zoom.set_cap(current_cap(shared));
            zoom.set_known(lock(&shared.space).known.as_deref());
        }
        let view_range = shared.view_range.load(Ordering::Relaxed);
        if view_range != u32::MAX {
            let all = shared.zoom_all.load(Ordering::Relaxed);
            let range = if all { 0 } else { view_range };
            let zoom_out = shared.terrain_ready.load(Ordering::Acquire)
                && shared.zoom_out.swap(false, Ordering::Relaxed);
            if let Some(orbit) = orbit.as_mut() {
                apply_orbit_limits(orbit, zoom.as_mut(), range, zoom_out);
            } else {
                let half_width = (range > 0).then(|| range as f32 / 1000.0);
                camera.limit_half_width(half_width);
                if zoom_out {
                    camera.distance = f32::MAX;
                    camera.limit_half_width(half_width);
                    camera = camera.limited();
                }
            }
        }
        let layout = *lock(&shared.layout);
        let hud_visible = shared.hud_visible.load(Ordering::Relaxed);
        let percent = shared.hud_scale.load(Ordering::Relaxed);
        // The simulation publishes its answer to a pick before it counts it answered.
        let answered = shared.picks_answered.load(Ordering::Acquire);
        lock(&shared.response).frame_started(
            answered,
            readback
                .as_ref()
                .map_or(u64::MAX, AsyncReadback::next_frame),
        );
        let hud_snapshot = Arc::clone(&lock(&shared.hud));
        let canvas = HudLayout::new(layout.0, layout.1, (percent > 0).then_some(percent));
        let space_snapshot = Arc::clone(&lock(&shared.space));
        let pair = lock(&shared.snapshots).clone();
        pair.blend_at_on(frame_start, globe.as_deref(), &mut blended);
        // Ships on and above the planet are drawn larger than true, by their type's scale, and
        // hold higher the bigger they are.
        let ship_scales = Arc::clone(&lock(&shared.ship_scales));
        if let Some(globe) = globe.as_deref() {
            dress_ships(&mut blended, &ship_scales, globe);
        }
        // Aircraft fly in the air above the planet, and circle while idle (task 123); the one
        // under direct control never circles: it holds its place and heading (task 202).
        let sim_seconds = (pair.render_tick(frame_start) / 20.0) as f32;
        let steered = hud_snapshot.direct.as_ref().map(|direct| direct.entity);
        match (globe.as_deref(), scene.surface()) {
            (Some(globe), _) => lift_aircraft(
                &mut blended,
                globe,
                sim_seconds,
                Some(globe.surface().n as f32),
                steered,
            ),
            (None, Some(surface)) => {
                lift_aircraft(&mut blended, surface, sim_seconds, None, steered)
            }
            _ => {}
        }
        // A unit standing to fire is drawn turning to face its target (task 203).
        let render_tick = pair.render_tick(frame_start);
        match (globe.as_deref(), scene.surface()) {
            (Some(globe), _) => aiming.apply(&mut blended, globe, render_tick, steered),
            (None, Some(surface)) => aiming.apply(&mut blended, surface, render_tick, steered),
            _ => {}
        }
        if let Some(clock) = &sun_clock {
            // Simulation time drives the light, so it follows game speed and pause.
            let tick = pair.latest_tick().unwrap_or(0);
            scene.set_sun(clock.light(tick));
            // The minimap shows the night side of the planet while the planet is in view.
            if let Some(map) = &mut minimap
                && zoom.as_ref().is_none_or(|z| z.level() <= Level::Globe)
            {
                map.set_light(clock.toward(tick));
            }
            if let Some(zoom) = zoom.as_mut() {
                zoom.follow_sun(clock.toward(tick));
            }
        }
        let events = std::mem::take(&mut *lock(&shared.input));
        // Direct control begins and ends with the simulation's say (task 200): the planet
        // camera stays where it was meanwhile, and lets go of held keys and the edge.
        if drive.sync(hud_snapshot.direct.as_ref()) == Some(Change::Began) {
            follow = None;
            // The zoom camera, too, stays where it was (task 201): no key held, no edge, no drag.
            if let Some(zoom) = zoom.as_mut() {
                for key in 0..6 {
                    zoom.hold(key, false);
                }
                zoom.set_pointer(None);
                zoom.drag_end();
            }
            for event in [InputEvent::ReleaseAll, InputEvent::PointerLeft] {
                steer(
                    event,
                    &mut orbit,
                    &mut orbit_controller,
                    &mut camera,
                    &mut controller,
                );
            }
        }
        shared.in_control.store(drive.active(), Ordering::Relaxed);
        let turn = TurnSettings::from_bits(shared.turn.load(Ordering::Relaxed));
        controller.set_turn(turn);
        orbit_controller.set_turn(turn);
        if let Some(zoom) = zoom.as_mut() {
            zoom.set_turn(turn);
        }
        {
            let surface = scene.surface();
            let ground = |x: f32, y: f32| surface.map_or(0.0, |s| s.height(x, y));
            let now_ms = frame_start.duration_since(started).as_millis() as u64;
            for event in events {
                // Any key, click or wheel step skips a journey under way to its end (task 253).
                if let (Some(zoom), Some(orbit)) = (zoom.as_mut(), orbit.as_mut())
                    && zoom.journey_active()
                    && skips_journey(&event)
                {
                    zoom.skip_journey(orbit);
                    continue;
                }
                // A script's pointer on an entity: wherever the entity is drawn now (task 151).
                let event = match event {
                    InputEvent::PointAt { entity, dx, dy } => {
                        // Under direct control of a spaceship, through the chase camera.
                        let pointed_zoom = last_chased
                            .as_ref()
                            .filter(|_| drive.in_space())
                            .or(zoom.as_ref());
                        let in_space = pointed_zoom
                            .is_some_and(|z| z.level() >= Level::System && !z.pans_planet());
                        let at = match (pointed_zoom, orbit.as_ref()) {
                            (Some(zoom), Some(orbit)) if in_space => {
                                let ships = ship_points(
                                    zoom,
                                    orbit,
                                    &space_snapshot,
                                    &ship_scales,
                                    (canvas.width, canvas.height),
                                    centre_of(&canvas, hud_visible),
                                    render_per_canvas(
                                        layout,
                                        shared.render_scale.load(Ordering::Relaxed),
                                    ),
                                );
                                let view = zoom.space_view_at(
                                    orbit,
                                    (canvas.width, canvas.height),
                                    centre_of(&canvas, hud_visible),
                                );
                                ships
                                    .iter()
                                    .find(|s| s.id == entity)
                                    .and_then(|s| view.project(s.at))
                                    .map(|(x, y, _)| (x, y))
                            }
                            _ => PickContext {
                                layout: canvas,
                                view: current_view(
                                    &camera,
                                    last_posed
                                        .as_ref()
                                        .filter(|_| drive.active())
                                        .or(orbit.as_ref()),
                                    &canvas,
                                    hud_visible,
                                ),
                                entities: &blended,
                                ground: &ground,
                                globe: globe.as_deref(),
                                hud: &hud_snapshot,
                                hud_visible,
                                map_size,
                                now_ms,
                            }
                            .screen_of(entity),
                        };
                        match at {
                            Some((x, y)) => InputEvent::PointerMoved {
                                x: x + dx,
                                y: y + dy,
                            },
                            None => {
                                eprintln!(
                                    "rom-render: entity {entity} is not on screen to point at"
                                );
                                continue;
                            }
                        }
                    }
                    other => crate::pick::turn_or_zoom(other, &hud_snapshot),
                };
                // Under direct control every key and the pointer steer the unit (task 200).
                if drive.active() {
                    if let Some(pick) = drive.input(event) {
                        picks_sent += 1;
                        lock(&shared.response).pick_sent(picks_sent);
                        let _ = lock(&shared.pick_tx).send(pick);
                    }
                    continue;
                }
                // With "middle drag: pan" the two middle-button jobs trade places everywhere.
                let event = turn.map_event(event);
                let mut ask = camera_request(event, &canvas, hud_visible, &hud_snapshot);
                if let InputEvent::ButtonDown {
                    button: PointerButton::Left,
                    x,
                    y,
                    ..
                } = event
                    && hud_visible
                    && canvas
                        .rect(crate::hud_layout::Region::Portrait)
                        .contains(x, y)
                    && portrait_clicks.press(now_ms, x, y)
                {
                    ask = Some(CameraAsk::Selection);
                }
                if let Some(ask) = ask {
                    let whereabouts = Whereabouts {
                        entities: &blended,
                        space: &space_snapshot,
                        globe: globe.as_deref(),
                    };
                    follow = steer_to(
                        ask,
                        follow,
                        &whereabouts,
                        &hud_snapshot,
                        (zoom.as_mut(), orbit.as_mut(), &mut camera),
                    );
                    continue;
                }
                // A click on the space minimap glides there.
                if let (
                    InputEvent::ButtonDown {
                        button: PointerButton::Left,
                        x,
                        y,
                        ..
                    },
                    Some(zoom),
                    Some(orbit),
                    true,
                ) = (event, zoom.as_mut(), orbit.as_mut(), hud_visible)
                    && zoom.level() >= Level::System
                    && !zoom.pans_planet()
                    && let Some((at, map)) =
                        crate::hud_minimap::space_minimap_point(zoom, &canvas, x, y)
                {
                    zoom.glide_to(at, map, orbit);
                    follow = None;
                    continue;
                }
                if matches!(
                    event,
                    InputEvent::KeyDown(
                        Key::PanForward
                            | Key::PanBack
                            | Key::PanLeft
                            | Key::PanRight
                            | Key::FlyUp
                            | Key::FlyDown
                    ) | InputEvent::ButtonDown {
                        button: PointerButton::Middle,
                        ..
                    }
                ) {
                    follow = None;
                }
                if graticule_key(event, &hud_snapshot) {
                    let shown = shared.graticule.load(Ordering::Relaxed);
                    shared.graticule.store(!shown, Ordering::Relaxed);
                    continue;
                }
                if let (Some(zoom), Some(orbit)) = (zoom.as_mut(), orbit.as_mut()) {
                    let mut space_events = Vec::new();
                    let consumed = zoom_event(
                        &mut ZoomInput {
                            zoom,
                            orbit,
                            picker: &mut space_picker,
                            space: &space_snapshot,
                            scales: &ship_scales,
                            render_per_canvas: render_per_canvas(
                                layout,
                                shared.render_scale.load(Ordering::Relaxed),
                            ),
                            out: &mut space_events,
                        },
                        event,
                        over_hud,
                        now_ms,
                        &canvas,
                        hud_visible,
                    );
                    for pick in space_events {
                        picks_sent += 1;
                        lock(&shared.response).pick_sent(picks_sent);
                        let _ = lock(&shared.pick_tx).send(pick);
                    }
                    if consumed {
                        continue;
                    }
                }
                let ctx = PickContext {
                    layout: canvas,
                    view: current_view(&camera, orbit.as_ref(), &canvas, hud_visible),
                    entities: &blended,
                    ground: &ground,
                    globe: globe.as_deref(),
                    hud: &hud_snapshot,
                    hud_visible,
                    map_size,
                    now_ms,
                };
                for pick in picker.handle_with_orbit(event, &ctx, &mut camera, orbit.as_mut()) {
                    picks_sent += 1;
                    lock(&shared.response).pick_sent(picks_sent);
                    let _ = lock(&shared.pick_tx).send(pick);
                }
                let position = match event {
                    InputEvent::PointerMoved { x, y }
                    | InputEvent::ButtonDown { x, y, .. }
                    | InputEvent::ButtonUp { x, y, .. } => Some((x, y)),
                    _ => None,
                };
                let mut at_edge = false;
                if let Some((x, y)) = position {
                    over_hud = hud_visible && canvas.contains_hud(x, y);
                    at_edge = canvas.at_edge(x, y);
                }
                match event {
                    // The outermost pixels pan the camera even where the HUD covers the edge.
                    InputEvent::PointerMoved { .. } if over_hud && at_edge => steer(
                        event,
                        &mut orbit,
                        &mut orbit_controller,
                        &mut camera,
                        &mut controller,
                    ),
                    InputEvent::ButtonDown { .. } | InputEvent::Wheel { .. } if over_hud => {}
                    InputEvent::PointerMoved { .. } if over_hud => {
                        steer(
                            InputEvent::PointerLeft,
                            &mut orbit,
                            &mut orbit_controller,
                            &mut camera,
                            &mut controller,
                        );
                    }
                    InputEvent::ButtonUp { .. } if over_hud => {
                        steer(
                            event,
                            &mut orbit,
                            &mut orbit_controller,
                            &mut camera,
                            &mut controller,
                        );
                        steer(
                            InputEvent::PointerLeft,
                            &mut orbit,
                            &mut orbit_controller,
                            &mut camera,
                            &mut controller,
                        );
                    }
                    _ => steer(
                        event,
                        &mut orbit,
                        &mut orbit_controller,
                        &mut camera,
                        &mut controller,
                    ),
                }
            }
        }
        controller.set_viewport(layout.0, layout.1);
        orbit_controller.set_viewport(layout.0, layout.1);
        if let Some(zoom) = zoom.as_mut() {
            zoom.set_viewport(layout.0 as f32, layout.1 as f32);
        }
        if let (Some(id), Some(zoom)) = (follow, zoom.as_mut()) {
            let whereabouts = Whereabouts {
                entities: &blended,
                space: &space_snapshot,
                globe: globe.as_deref(),
            };
            match place_of(id, zoom, &whereabouts) {
                Some(place) => zoom.follow(place),
                None => follow = None,
            }
        }
        if !picker.is_panning() {
            match (orbit.as_mut(), zoom.as_mut()) {
                (Some(orbit), Some(zoom)) => {
                    // A camera reset by the planet controller moves the log-distance with it.
                    zoom.adopt_orbit(orbit);
                    // The journey keeps to real time on a slow frame (task 253).
                    zoom.catch_up_journey(real_seconds - seconds);
                    zoom.advance(seconds);
                    zoom.glide_wheel(seconds, orbit);
                    zoom.sync_orbit(orbit);
                    if zoom.pans_planet() {
                        orbit_controller.advance(orbit, seconds);
                    }
                }
                (Some(orbit), None) => orbit_controller.advance(orbit, seconds),
                (None, _) => controller.advance(&mut camera, seconds),
            }
        }

        if let Some(orbit) = orbit.as_mut() {
            // The camera director's zoom: one eased move per request, in one direction, a
            // fraction of the way each frame whatever the frame rate, through the zoom camera
            // when there is one (it owns the distance then). Nothing is corrected afterwards.
            // In the planet range the orbit distance is the truth (the zoom camera adopts it at
            // the start of the next frame), so the move is made on the orbit camera.
            let current = |orbit: &OrbitCamera, _: &Option<ZoomCamera>| orbit.distance;
            if let Some(target) = lock(&shared.zoom_target).take() {
                zoom_goal = Some((target.max(1.0), 0.0, 0, 0.0));
            }
            if let Some((target, dir, stalls, elapsed)) = zoom_goal.as_mut() {
                *elapsed += seconds;
                let now = current(orbit, &zoom);
                let ratio = (*target / now).ln();
                if *dir == 0.0 {
                    if ratio.abs() < 0.10 {
                        *stalls = u32::MAX;
                    } else {
                        *dir = ratio.signum();
                    }
                } else if ratio * *dir < 0.0 {
                    shared.zoom_reversals.fetch_add(1, Ordering::Relaxed);
                }
                if *stalls != u32::MAX {
                    let blend = 1.0 - (-seconds * 2.5).exp();
                    let step = ratio * blend;
                    // One direction only: a step never goes past the target.
                    let next = (now.ln()
                        + if step.abs() > ratio.abs() {
                            ratio
                        } else {
                            step
                        })
                    .exp();
                    orbit.zoom_log(next.ln() - now.ln());
                    let after = current(orbit, &zoom);
                    if (after.ln() - now.ln()).abs() < 2.0e-3 * blend.max(0.02) {
                        *stalls += 1;
                    } else {
                        *stalls = 0;
                    }
                    if ratio.abs() < 0.03 || *stalls > 10 || *elapsed > 6.0 {
                        *stalls = u32::MAX;
                    }
                }
                if *stalls == u32::MAX {
                    zoom_goal = None;
                    shared.zoom_busy.store(false, Ordering::Release);
                }
            }
            let rate = f32::from_bits(shared.turn_rate.load(Ordering::Relaxed));
            if rate != 0.0 {
                orbit.rotate(rate * seconds);
            }
            // The director's cut and steady moves (task 240).
            if let Some((distance, heading)) = lock(&shared.cut).take() {
                orbit.zoom_log((distance.max(1.0) / orbit.distance).ln());
                if let Some(heading) = heading {
                    orbit.rotate(heading - orbit.heading);
                }
                zoom_goal = None;
                shared.zoom_busy.store(false, Ordering::Release);
            }
            let dolly = f32::from_bits(shared.dolly_rate.load(Ordering::Relaxed));
            if dolly != 0.0 && zoom_goal.is_none() {
                orbit.zoom_log(dolly * seconds);
            }
            let (right, forward) = (
                f32::from_bits(shared.pan_right.load(Ordering::Relaxed)),
                f32::from_bits(shared.pan_forward.load(Ordering::Relaxed)),
            );
            if right != 0.0 || forward != 0.0 {
                orbit.pan(right * seconds, forward * seconds);
            }
            if std::env::var_os("ROM_ZOOM_DEBUG").is_some() && zoom_goal.is_some() {
                eprintln!("zoom: distance {}", current(orbit, &zoom));
            }
            shared
                .orbit_distance
                .store(current(orbit, &zoom).to_bits(), Ordering::Relaxed);
        } else {
            shared.orbit_distance.store(0, Ordering::Relaxed);
        }
        // The camera of direct control (task 200): at the unit, over the planet camera, which
        // stays as it was for the person's return. Its sample for the simulation thread is
        // taken from the picture as it will be drawn.
        let posed = match (orbit.as_ref(), globe.as_deref()) {
            (Some(orbit), Some(globe)) if drive.active() => {
                drive.pose(orbit, seconds, &blended, globe, &canvas)
            }
            _ => None,
        };
        if let (Some(posed), Some(globe)) = (posed.as_ref(), globe.as_deref()) {
            let surface = scene.surface();
            let ground = |x: f32, y: f32| surface.map_or(0.0, |s| s.height(x, y));
            let ctx = PickContext {
                layout: canvas,
                view: current_view(&camera, Some(posed), &canvas, hud_visible),
                entities: &blended,
                ground: &ground,
                globe: Some(globe),
                hud: &hud_snapshot,
                hud_visible,
                map_size,
                now_ms: 0,
            };
            if let Some(pick) = drive.sample(frame_start, &ctx, &canvas, hud_visible) {
                picks_sent += 1;
                lock(&shared.response).pick_sent(picks_sent);
                let _ = lock(&shared.pick_tx).send(pick);
            }
        }
        last_posed = posed;
        // A spaceship under direct control (task 201): a copy of the zoom camera chases it in its
        // system; the zoom camera stays as it was for the person's return.
        let chased = match zoom.as_ref() {
            Some(zoom) if drive.in_space() => drive.pose_space(
                zoom,
                &space_snapshot,
                seconds,
                pair.render_tick(frame_start),
                &canvas,
            ),
            _ => None,
        };
        // The ship under control is drawn between its two newest places, as the planet's units are.
        let space_snapshot = match drive.drawn_ship().filter(|_| chased.is_some()) {
            Some(ship) => {
                let mut smoothed = (*space_snapshot).clone();
                if let Ok(i) = smoothed.ships.binary_search_by_key(&ship.id, |s| s.id) {
                    smoothed.ships[i] = *ship;
                }
                Arc::new(smoothed)
            }
            None => space_snapshot,
        };
        if let (Some(chased), Some(orbit)) = (chased.as_ref(), orbit.as_ref()) {
            let size = (canvas.width, canvas.height);
            let centre_y = centre_of(&canvas, hud_visible);
            let ships = ship_points(
                chased,
                orbit,
                &space_snapshot,
                &ship_scales,
                size,
                centre_y,
                render_per_canvas(layout, shared.render_scale.load(Ordering::Relaxed)),
            );
            let view = chased.space_view_at(orbit, size, centre_y);
            let slack = crate::PICK_SLACK * canvas.scale.max(0.25);
            if let Some(pick) = drive.sample_space(
                frame_start,
                chased,
                (&view, &ships, slack),
                &canvas,
                hud_visible,
            ) {
                picks_sent += 1;
                lock(&shared.response).pick_sent(picks_sent);
                let _ = lock(&shared.pick_tx).send(pick);
            }
        }
        last_chased.clone_from(&chased);
        // What the render extension's frame context says beyond the picture (task 207).
        if let Some(world) = lock(&shared.world_info).take() {
            scene.edition.world = world;
        }
        let loaded_body = zoom.as_ref().and_then(|z| {
            z.surface_body()
                .and_then(|i| z.scene().bodies.get(i))
                .map(|b| (b.id, b.kind, b.air))
        });
        (scene.edition.body, scene.edition.air) = match loaded_body {
            Some((id, kind, air)) => ((id, kind), air),
            None => ((0, crate::universe::BodyViewKind::Habitable), true),
        };
        scene.edition.day_ticks = planet_scene.as_ref().map_or(0, |p| p.sun.day_ticks);
        let drawn_unit = match (drive.drawn_space(), globe.as_deref(), &hud_snapshot.direct) {
            (Some(drawn), _, _) => Some(drawn),
            (None, Some(globe), Some(direct)) => blended
                .binary_search_by_key(&direct.entity, |e| e.id)
                .ok()
                .map(|i| {
                    let (centre, axes, _) = crate::entities::pick_frame(&blended[i], globe);
                    (centre, axes[0])
                }),
            _ => None,
        };
        // An aircraft's height above the ground below it, as drawn (task 230).
        let drawn_height = match (globe.as_deref(), &hud_snapshot.direct) {
            (Some(globe), Some(direct)) if direct.flight.is_some() => blended
                .binary_search_by_key(&direct.entity, |e| e.id)
                .ok()
                .map(|i| {
                    let v = &blended[i];
                    let built = v.model.map_or(0.0, |m| m.floor);
                    v.altitude + built
                        - crate::entities::Footing::height_at(globe, v.face, v.x, v.y)
                }),
            _ => None,
        };
        scene.edition.controlled = control_tracker.update(
            hud_snapshot.direct.as_ref(),
            drawn_unit,
            drawn_height,
            render_tick,
            (posed.is_some() || chased.is_some(), drive.pilot()),
        );
        // The camera the picture is drawn with: the chase of a spaceship, else the zoom camera.
        let view_zoom = chased.as_ref().or(zoom.as_ref());
        let shown = posed.or(orbit);
        if let Some(zoom) = view_zoom {
            *lock(&shared.view_state) = ViewState {
                level: zoom.level(),
                system: zoom.system_id(),
                surface: zoom
                    .surface_body()
                    .and_then(|i| zoom.scene().bodies.get(i))
                    .map(|b| b.id),
            };
            match zoom.want_surface() {
                Some(body) if surface_requested != Some(body) => {
                    surface_requested = Some(body);
                    *lock(&shared.surface_request) = Some(body);
                }
                None => surface_requested = None,
                _ => {}
            }
        }

        // The listener for sound (task 125): the planet camera while the planet is in view,
        // looked at again every EAR_INTERVAL (sound follows the view at a tenth of a second).
        let on_planet = view_zoom.is_none_or(|z| z.level() <= Level::Globe);
        if ear_at.is_none_or(|at: Instant| at.elapsed() >= EAR_INTERVAL) {
            ear_at = Some(Instant::now());
            let ear = match (shown.as_ref(), globe.as_deref()) {
                (Some(orbit), Some(globe)) if on_planet => {
                    let tick = pair.latest_tick().unwrap_or(0);
                    Some(crate::ear::Ear::of(
                        orbit,
                        globe,
                        sun_clock.as_ref().map(|clock| clock.toward(tick)),
                    ))
                }
                _ => None,
            };
            *lock(&shared.ear) = ear;
        }

        if layout.0 == 0 || layout.1 == 0 {
            thread::sleep(IDLE_WAIT);
            continue;
        }
        let wanted = scaled_size(layout, shared.render_scale.load(Ordering::Relaxed));
        if target.as_ref().is_none_or(|(_, size)| *size != wanted) {
            // Drop the old target first so two full-size targets never coexist.
            target = None;
            match rl.load_render_texture(&thread, wanted.0, wanted.1) {
                Ok(texture) => target = Some((texture, wanted)),
                Err(error) => {
                    eprintln!(
                        "rom-render: create {}x{} render target: {error}",
                        wanted.0, wanted.1
                    );
                    thread::sleep(IDLE_WAIT);
                    continue;
                }
            }
        }
        let Some((texture, size)) = target.as_mut() else {
            continue;
        };
        // A snapshot asked for before this frame is drawn is answered by this frame or a later one.
        let snapshot_due = shared.snapshot_wanted.swap(false, Ordering::AcqRel);
        // Ships above the planet never look smaller than their floor (task 96).
        if let Some(globe) = globe.as_deref() {
            let eye = match (zoom.as_ref(), orbit.as_ref()) {
                _ if posed.is_some() => posed.map(|p| p.position()),
                (Some(zoom), Some(orbit)) => zoom.one_view(orbit).planet.map(|v| v.eye),
                (None, Some(orbit)) => Some(orbit.position()),
                _ => None,
            };
            if let Some(eye) = eye {
                floor_ships(&mut blended, &ship_scales, globe, eye, size.1 as f32);
            }
        }
        let elapsed = crate::scene::still_clock()
            .unwrap_or_else(|| frame_start.duration_since(started).as_secs_f32());
        let boxes = shared.box_count.load(Ordering::Relaxed) as usize;
        // Once the camera leaves the planet, the ships above it move to their places in the
        // system: the system draws them, the globe no longer does.
        scene.set_ship_scales(&ship_scales);
        scene.set_orbital_ships(
            globe
                .as_deref()
                .map(|g| aloft_hulls(&blended, g))
                .unwrap_or_default()
                .into_iter()
                .map(|(id, hull)| OrbitalShip { id, hull }),
        );
        let leaving = zoom.as_ref().is_some_and(|z| z.fades().space > 0.0);
        let on_globe: Vec<EntityView>;
        // In first person and in the pilot's view (task 211) the unit under control is where the
        // eye is: it is not drawn.
        let unseen = drive.unseen();
        let drawn: &[EntityView] = if leaving || unseen.is_some() {
            on_globe = blended
                .iter()
                .filter(|v| !(leaving && is_aloft_ship(v)) && Some(v.id) != unseen)
                .copied()
                .collect();
            &on_globe
        } else {
            &blended
        };
        // What the pointer rests on in space: highlighted, named and explained, with a hand
        // cursor over what a double click enters.
        let pointing = match (zoom.as_ref(), orbit.as_ref()) {
            (Some(zoom), Some(orbit)) if !over_hud && posed.is_none() && chased.is_none() => {
                space_hover(
                    zoom,
                    orbit,
                    &space_snapshot,
                    &ship_scales,
                    &canvas,
                    hud_visible,
                    render_per_canvas(layout, shared.render_scale.load(Ordering::Relaxed)),
                )
            }
            _ => None,
        };
        // The entity under the pointer, picked once a frame (task 151): the ship under it in
        // space, else what is drawn under it on the planet or in its orbit. Only what is drawn
        // can be pointed at, so the fog hides what it hides.
        let in_space = zoom
            .as_ref()
            .is_some_and(|z| z.level() >= Level::System && !z.pans_planet());
        let pointed = match pointing {
            // Under direct control what the reticle rests on (task 200).
            _ if drive.active() => drive.aimed(),
            Some((SpaceHover::Ship(id), _)) => Some(id),
            _ if in_space => None,
            _ => {
                let surface = scene.surface();
                let ground = |x: f32, y: f32| surface.map_or(0.0, |s| s.height(x, y));
                picker.pointed(&PickContext {
                    layout: canvas,
                    view: current_view(&camera, orbit.as_ref(), &canvas, hud_visible),
                    entities: drawn,
                    ground: &ground,
                    globe: globe.as_deref(),
                    hud: &hud_snapshot,
                    hud_visible,
                    map_size,
                    now_ms: 0,
                })
            }
        };
        if pointed != pointed_sent {
            pointed_sent = pointed;
            picks_sent += 1;
            lock(&shared.response).pick_sent(picks_sent);
            let _ = lock(&shared.pick_tx).send(PickEvent::Pointed { entity: pointed });
        }
        let agreed = hud_snapshot
            .pointer
            .as_ref()
            .filter(|p| Some(p.entity) == pointed);
        shared.pointer_attack.store(
            agreed.and_then(|p| p.badge) == Some(crate::OrderBadge::Attack),
            Ordering::Relaxed,
        );
        scene.set_pointer_marks(
            crate::pointer::hover_ring(pointed, hud_snapshot.pointer.as_ref()),
            &hud_snapshot.flashes,
        );
        scene.prepare_entities(
            drawn,
            shared.start_markers.load(Ordering::Relaxed),
            shown.as_ref(),
        );
        scene.show_projectiles = shared.projectiles.load(Ordering::Relaxed);
        scene.prepare_overlays(
            drawn,
            &hud_snapshot,
            camera.yaw,
            shown.as_ref(),
            (
                pair.render_tick(frame_start),
                pair.latest_tick().unwrap_or(0),
            ),
        );
        // Scale explicit HUD pixels with the offscreen render target, just like automatic scale.
        let mut hud_layout = HudLayout::new(size.0, size.1, None);
        if percent > 0 {
            hud_layout.scale = percent as f32 / 100.0 * size.0 as f32 / layout.0 as f32;
        }
        scene.bar_scale = hud_layout.scale.round().max(1.0);
        scene.emblem_scale = hud_layout.scale;
        scene.projection_centre_y = if hud_visible {
            crate::hud_minimap::ndc_centre_y(hud_layout.world_area(), size.1 as f32)
        } else {
            0.0
        };
        scene.set_space_state(&space_snapshot, &hud_snapshot.selected, &hud_snapshot.sides);
        scene.set_chased_ship(
            drive
                .drawn_ship()
                .filter(|_| chased.is_some())
                .map(|s| s.id),
            drive.unseen_ship(),
        );
        // The world is not drawn where the HUD will cover it with opaque frame pixels.
        scene.hud_cover = match &hud {
            Some(hud) if hud_visible && review.is_none() && !hud.needs_rebake(hud_layout.scale) => {
                hud.opaque_cover(&hud_layout)
            }
            _ => Vec::new(),
        };
        scene.set_space_hover(pointing.map(|(hover, _)| hover));
        shared.pointer_hand.store(
            matches!(pointing, Some((SpaceHover::Target(_), _))),
            Ordering::Relaxed,
        );
        let graticule = shared.graticule.load(Ordering::Relaxed);
        scene.show_graticule = graticule;
        scene.show_grass = shared.grass.load(Ordering::Relaxed);
        scene.set_detail(Detail::from_index(shared.detail.load(Ordering::Relaxed)));
        scene.climate_settings = *lock(&shared.climate);
        // The climate (task 222): finished bakes taken up, the state of the planets in view.
        scene.update_climate(&mut rl, &thread);
        // The extension's textures (task 207); none in the community edition.
        bind_extension_textures();
        match (&orbit, &zoom) {
            // Direct control of a spaceship draws its system from behind it (task 201).
            (Some(orbit), _) if chased.is_some() && scene.has_space() => {
                if let Some(chased) = &chased {
                    scene.draw_zoomed(&mut rl, &thread, texture, chased, orbit);
                }
            }
            // Direct control draws the planet from the unit (task 200).
            _ if posed.is_some() => {
                if let Some(posed) = &posed {
                    scene.draw_globe(&mut rl, &thread, texture, posed);
                }
            }
            (Some(orbit), Some(zoom)) if scene.has_space() => {
                scene.draw_zoomed(&mut rl, &thread, texture, zoom, orbit);
                // A tooltip beside the pointer names what it rests on.
                if let (Some((hover, (x, y))), Some(_)) = (pointing, zoom.pointer()) {
                    let ratio = size.0 as f32 / layout.0.max(1) as f32;
                    let ships = !hud_snapshot.selected.is_empty();
                    let (mut name, action) = match hover {
                        SpaceHover::Target(crate::zoom::Target::Cluster(group)) => {
                            crate::space::cluster_help(zoom.layout(), group)
                        }
                        _ => space_hover_help(
                            zoom.scene(),
                            hover,
                            zoom.surface_body(),
                            ships,
                            &space_snapshot,
                        ),
                    };
                    // A ship is named by the snapshot, in its side's colour (task 151).
                    let mut name_colour = [255, 240, 200, 255];
                    if let SpaceHover::Ship(id) = hover
                        && let Some(pointer) =
                            hud_snapshot.pointer.as_ref().filter(|p| p.entity == id)
                    {
                        name.clone_from(&pointer.text);
                        name_colour = pointer.side.colour();
                    }
                    for (row, (text, colour)) in
                        [(name, name_colour), (action, [255, 240, 200, 255])]
                            .into_iter()
                            .enumerate()
                    {
                        scene.push_space_label(crate::scene::SpaceLabel {
                            icon: None,
                            text,
                            x: (x + 18.0) * ratio,
                            y: (y + 28.0) * ratio + row as f32 * 17.0 * ratio,
                            colour,
                            priority: -5.0 - row as f32,
                        });
                    }
                }
            }
            (Some(orbit), _) => scene.draw_globe(&mut rl, &thread, texture, orbit),
            (None, _) => match review.as_deref().filter(|r| !r.sheet.is_empty()) {
                Some(sheet) => draw_sheet(
                    &mut rl,
                    &thread,
                    &mut scene,
                    (texture, *size),
                    sheet,
                    &mut sheet_target,
                    (elapsed, boxes),
                ),
                None => scene.draw(&mut rl, &thread, texture, &camera, elapsed, boxes),
            },
        }
        // The finished world, before the HUD covers it: the extension's post-process (task 199).
        let world_area = if hud_visible {
            let area = hud_layout.world_area();
            [area.x, area.y, area.w, area.h]
        } else {
            [0.0, 0.0, size.0 as f32, size.1 as f32]
        };
        scene.post_process(&mut rl, &thread, texture, world_area);
        // The beacon over the person's own avatar, or the arrow toward it (task 253): over the
        // world, under the HUD.
        let marked = match (hud_snapshot.beacon.as_ref(), globe.as_deref(), &orbit) {
            (Some(beacon), Some(globe), Some(orbit))
                if beacon.body == planet_body && posed.is_none() && chased.is_none() =>
            {
                let area = if hud_visible {
                    hud_layout.world_area()
                } else {
                    Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32)
                };
                beacon_mark(
                    beacon,
                    globe,
                    (zoom.as_ref(), orbit),
                    (*size, scene.projection_centre_y, area),
                    hud_layout.scale,
                )
            }
            _ => None,
        };
        // The shields of avatars in their arrival grace, any player's, under the beacon.
        let shields = match (globe.as_deref(), &orbit) {
            (Some(globe), Some(orbit)) if posed.is_none() && !hud_snapshot.shielded.is_empty() => {
                let area = if hud_visible {
                    hud_layout.world_area()
                } else {
                    Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32)
                };
                let here: Vec<crate::HudBeacon> = hud_snapshot
                    .shielded
                    .iter()
                    .filter(|a| a.body == planet_body)
                    .copied()
                    .collect();
                grace_shields(
                    &here,
                    globe,
                    (zoom.as_ref(), orbit),
                    (*size, scene.projection_centre_y, area),
                    (hud_layout.scale, elapsed),
                )
            }
            _ => Vec::new(),
        };
        if marked.is_some() || !shields.is_empty() {
            let mut drawing = rl.begin_texture_mode(&thread, texture);
            for shield in &shields {
                crate::beacon::draw_shimmer(&mut drawing, shield, hud_layout.scale);
            }
            if let Some(marked) = &marked {
                crate::beacon::draw(&mut drawing, marked, hud_layout.scale);
            }
        }
        if let Some(review) = review
            .as_deref()
            .filter(|r| !r.labels.is_empty() || !r.sheet.is_empty())
            && orbit.is_none()
        {
            if hud.is_none() {
                match HudGpu::load(&mut rl, &thread, hud_layout.scale) {
                    Ok(baked) => hud = Some(baked),
                    Err(error) => eprintln!("rom-render: HUD: {error}"),
                }
            }
            if let Some(hud) = &mut hud {
                let tags = review_tags(review, &camera, *size);
                let mut drawing = rl.begin_texture_mode(&thread, texture);
                hud.draw_tags(&mut drawing, &hud_layout, &tags);
            }
        }
        if hud_visible {
            if hud
                .as_ref()
                .is_none_or(|h| h.needs_rebake(hud_layout.scale))
            {
                match HudGpu::load(&mut rl, &thread, hud_layout.scale) {
                    Ok(baked) => hud = Some(baked),
                    Err(error) => eprintln!("rom-render: HUD: {error}"),
                }
            }
            if let Some(hud) = &mut hud {
                hud.bake_model_icons(&mut rl, &thread, &mut scene, &hud_snapshot);
                let ratio = size.0 as f32 / layout.0.max(1) as f32;
                let hud_overlay = {
                    let surface = scene.surface();
                    let ground = |x: f32, y: f32| surface.map_or(0.0, |s| s.height(x, y));
                    let ctx = PickContext {
                        layout: canvas,
                        view: current_view(&camera, shown.as_ref(), &canvas, hud_visible),
                        entities: &blended,
                        ground: &ground,
                        globe: globe.as_deref(),
                        hud: &hud_snapshot,
                        hud_visible,
                        map_size,
                        now_ms: 0,
                    };
                    let world_help = view_zoom.and_then(|zoom| match pointing {
                        Some((SpaceHover::Target(crate::zoom::Target::Cluster(group)), _)) => {
                            Some(crate::space::cluster_help(zoom.layout(), group))
                        }
                        Some((hover, _)) => Some(space_hover_help(
                            zoom.scene(),
                            hover,
                            zoom.surface_body(),
                            !hud_snapshot.selected.is_empty(),
                            &space_snapshot,
                        )),
                        // On a jump inhibitor's field ring its label (task 257); in a system a
                        // jump inhibitor holds, the help says so.
                        None => match orbit
                            .as_ref()
                            .and_then(|orbit| {
                                field_hover(zoom, orbit, &space_snapshot, &canvas, hud_visible)
                            })
                            .map(|label| (label, String::new()))
                            .or_else(|| {
                                space_snapshot
                                    .system
                                    .filter(|_| zoom.level() == Level::System)
                                    .and_then(|id| space_snapshot.hold_of(id))
                                    .map(crate::space::hold_text)
                            }) {
                            Some(help) => Some(help),
                            None => level_help(zoom.level(), zoom.cap(), turn.middle_pans),
                        },
                    });
                    // Under direct control the pointer is the reticle, never on the HUD.
                    let reticle = drive
                        .reticle(&canvas, hud_visible)
                        .map(|(x, y)| (x * ratio, y * ratio));
                    let hover = picker.hover(&ctx).filter(|_| reticle.is_none());
                    // The city under the pointer on the surface's minimap (task 144).
                    let on_surface = view_zoom.is_none_or(|zoom| zoom.level() < Level::System);
                    let minimap_city = hover
                        .filter(|h| h.region == HudRegionKind::Minimap && on_surface)
                        .and_then(|_| picker.pointer())
                        .zip(minimap.as_ref())
                        .and_then(|((x, y), map)| {
                            map.city_at(
                                &hud_layout,
                                &hud_snapshot.city_names,
                                (x * ratio, y * ratio),
                            )
                        })
                        .map(|c| (c.name.clone(), c.about.clone()));
                    HudOverlay {
                        hover,
                        pointed,
                        pointer_at: reticle
                            .or_else(|| picker.pointer().map(|(x, y)| (x * ratio, y * ratio))),
                        minimap_city,
                        drag_box: picker
                            .drag_rect()
                            .or_else(|| space_picker.drag_rect())
                            .map(|r| Rect::new(r.x * ratio, r.y * ratio, r.w * ratio, r.h * ratio)),
                        world_help,
                        hide_rankings: shared.rankings_hidden.load(Ordering::Relaxed),
                        reticle,
                        flight: scene
                            .edition
                            .controlled
                            .and_then(|c| c.flight.map(|phase| (phase, c.speed, c.height))),
                        season: scene.season_label.clone(),
                    }
                };
                let mut drawing = rl.begin_texture_mode(&thread, texture);
                let space_level = view_zoom
                    .map(ZoomCamera::level)
                    .filter(|level| *level >= Level::System);
                match (view_zoom, &orbit, space_level) {
                    (Some(zoom), Some(orbit), Some(_)) => {
                        draw_space_minimap(&mut drawing, &hud_layout, zoom, orbit, &space_snapshot);
                    }
                    _ => {
                        if let Some(map) = &minimap {
                            map.draw(
                                &mut drawing,
                                &hud_layout,
                                &blended,
                                &camera,
                                shown.as_ref(),
                                MinimapOverlays {
                                    cities: &hud_snapshot.city_radii,
                                    graticule,
                                    alerts: &hud_snapshot.alerts,
                                    avatar: hud_snapshot
                                        .beacon
                                        .as_ref()
                                        .filter(|b| b.body == planet_body),
                                },
                            );
                            // Capitals over every other mark, inside the minimap's picture.
                            let emblems = map.capital_emblems(&hud_layout, &hud_snapshot.capitals);
                            hud.draw_minimap_emblems(&mut drawing, &hud_layout, &emblems);
                        }
                    }
                }
                // Health bars lie on the picture, under the HUD and the names; the capital
                // emblems over the bars.
                scene.draw_bars(&mut drawing);
                hud.draw_emblems(&mut drawing, scene.screen_emblems());
                // City names over the world, beside the capitals' emblems (task 144).
                hud.draw_city_names(
                    &mut drawing,
                    &hud_layout,
                    scene.screen_names(),
                    scene.screen_emblems(),
                );
                if zoom.is_some() {
                    // Each label carries the weight of the frame it belongs to.
                    hud.draw_labels(
                        &mut drawing,
                        &hud_layout,
                        scene.space_labels(),
                        1.0,
                        scene.screen_emblems(),
                    );
                }
                hud.draw(&mut drawing, &hud_layout, &hud_snapshot, &hud_overlay);
                if let Some(zoom) = view_zoom {
                    draw_level_pips(&mut drawing, &hud_layout, zoom.level(), zoom.cap());
                    // The level indicator names where the camera is.
                    let view = hud_layout.rect(crate::hud_layout::Region::MinimapView);
                    let label = crate::scene::SpaceLabel {
                        icon: None,
                        text: level_name(zoom),
                        x: view.x + 6.0 * hud_layout.scale,
                        y: view.y + 16.0 * hud_layout.scale,
                        colour: [240, 200, 90, 255],
                        priority: 0.0,
                    };
                    hud.draw_labels_in(&mut drawing, &hud_layout, &[label], 1.0, false);
                }
            }
        }

        if !hud_visible && review.is_none() {
            let mut drawing = rl.begin_texture_mode(&thread, texture);
            scene.draw_bars(&mut drawing);
        }

        let readback_start = Instant::now();
        let snapshot_taken = Cell::new(false);
        let take_snapshot = || {
            snapshot_taken.set(true);
            snapshot_due
        };
        let ready = match readback.as_mut() {
            Some(gpu) => match gpu.frame(texture, *size, readback_start, take_snapshot) {
                Ok(ready) => ready,
                Err(error) => {
                    eprintln!("rom-render: {error}; reading frames back synchronously from now on");
                    readback = None;
                    None
                }
            },
            None => {
                let Some(pixels) = read_back(texture) else {
                    eprintln!("rom-render: could not read back the render target");
                    if snapshot_due {
                        shared.snapshot_wanted.store(true, Ordering::Release);
                    }
                    thread::sleep(IDLE_WAIT);
                    continue;
                };
                Some(ReadyFrame {
                    pixels,
                    snapshot: take_snapshot(),
                    frame: u64::MAX,
                })
            }
        };
        if snapshot_due && !snapshot_taken.get() {
            // No read was issued for this frame; leave the request for the next one.
            shared.snapshot_wanted.store(true, Ordering::Release);
        }
        let finished_at = Instant::now();
        if let Some(ready) = ready {
            publish_frame(shared, &mut sequence, ready);
        }
        stats.record(
            finished_at,
            millis(finished_at - frame_start + room_work),
            millis(finished_at - readback_start + room_work),
            *size,
        );
        let every = shared.census_seconds.load(Ordering::Relaxed);
        if every > 0
            && counted_at
                .is_none_or(|at| finished_at.duration_since(at).as_secs() >= u64::from(every))
        {
            counted_at = Some(finished_at);
            stats.record_census(census.count());
        }
        *lock(&shared.stats) = stats.snapshot();

        deadline += FRAME_INTERVAL;
        let now = Instant::now();
        if deadline > now {
            thread::sleep(deadline - now);
        } else {
            deadline = now;
        }
    }
    // Free GPU objects while the GL context still exists; `rl` closes it when dropped last.
    crate::instancing::release();
    drop(readback);
    drop(hud);
    drop(minimap);
    drop(target);
    drop(scene);
}

/// Hands a read-back frame to the mailbox (and to a waiting snapshot request).
fn publish_frame(shared: &Shared, sequence: &mut u64, ready: ReadyFrame) {
    let ReadyFrame {
        pixels,
        snapshot,
        frame,
    } = ready;
    *sequence += 1;
    let (width, height) = pixels.dimensions();
    let pixels = Arc::new(pixels);
    if snapshot {
        *lock(&shared.snapshot) = Some(Arc::clone(&pixels));
    }
    lock(&shared.response).frame_published(frame, *sequence);
    let frame = Frame {
        pixels,
        width,
        height,
        sequence: *sequence,
    };
    if shared.tap_on.load(Ordering::Acquire) {
        *lock(&shared.tap) = Some(frame.clone());
    }
    shared.mailbox.publish(frame);
}

/// Draws each view of a review sheet into its cell of `target`.
fn draw_sheet(
    rl: &mut raylib::RaylibHandle,
    thread: &raylib::RaylibThread,
    scene: &mut Scene,
    (target, size): (&mut RenderTexture2D, (u32, u32)),
    review: &Review,
    cell_target: &mut Option<(RenderTexture2D, (u32, u32))>,
    (elapsed, boxes): (f32, usize),
) {
    use raylib::prelude::{Color, RaylibDraw, Rectangle, Vector2};
    let count = review.sheet.len();
    {
        let mut drawing = rl.begin_texture_mode(thread, target);
        drawing.clear_background(Color::new(24, 26, 30, 255));
    }
    for (index, view) in review.sheet.iter().enumerate() {
        let ((x, y), cell) = sheet_cell(index, count, size);
        if cell_target.as_ref().is_none_or(|(_, s)| *s != cell) {
            *cell_target = None;
            match rl.load_render_texture(thread, cell.0, cell.1) {
                Ok(texture) => *cell_target = Some((texture, cell)),
                Err(error) => {
                    eprintln!("rom-render: sheet cell: {error}");
                    return;
                }
            }
        }
        let Some((cell_texture, _)) = cell_target.as_mut() else {
            return;
        };
        scene.draw(rl, thread, cell_texture, &view.camera, elapsed, boxes);
        let mut drawing = rl.begin_texture_mode(thread, target);
        drawing.draw_texture_rec(
            cell_texture.texture(),
            Rectangle::new(0.0, 0.0, cell.0 as f32, -(cell.1 as f32)),
            Vector2::new(x as f32, y as f32),
            Color::WHITE,
        );
        // A thin frame between the views.
        drawing.draw_rectangle_lines(
            x as i32,
            y as i32,
            cell.0 as i32,
            cell.1 as i32,
            Color::new(24, 26, 30, 255),
        );
    }
}

/// The labels of a review, projected onto the canvas of `size` pixels: through `camera`, or
/// through each view of its sheet into that view's cell, plus each view's title.
fn review_tags(
    review: &Review,
    camera: &Camera,
    size: (u32, u32),
) -> Vec<crate::scene::SpaceLabel> {
    let mut tags = Vec::new();
    let mut project = |camera: &Camera, (x0, y0): (u32, u32), cell: (u32, u32)| {
        let view = crate::pick::View::new(camera, (cell.0 as f32, cell.1 as f32), 0.0);
        for label in &review.labels {
            if let Some((x, y, _)) = view.project(label.at)
                && (0.0..cell.0 as f32).contains(&x)
                && (0.0..cell.1 as f32).contains(&y)
            {
                tags.push(crate::scene::SpaceLabel {
                    icon: None,
                    text: label.text.clone(),
                    x: x + x0 as f32,
                    y: y + y0 as f32,
                    colour: label.colour,
                    priority: 0.0,
                });
            }
        }
    };
    if review.sheet.is_empty() {
        project(camera, (0, 0), size);
        return tags;
    }
    let count = review.sheet.len();
    for (index, view) in review.sheet.iter().enumerate() {
        let (corner, cell) = sheet_cell(index, count, size);
        project(&view.camera, corner, cell);
    }
    for (index, view) in review.sheet.iter().enumerate() {
        let ((x, y), cell) = sheet_cell(index, count, size);
        tags.push(crate::scene::SpaceLabel {
            icon: None,
            text: view.title.clone(),
            x: (x + cell.0 / 2) as f32,
            y: y as f32 + 26.0,
            colour: [255, 244, 214, 255],
            priority: 1.0,
        });
    }
    tags
}

/// Whether `event` is the graticule key: `G` without Ctrl or Alt while the command palette has
/// no button on that key, or Shift+G even when a palette command uses G.
fn graticule_key(event: InputEvent, hud: &HudSnapshot) -> bool {
    let InputEvent::Hotkey { ch, mods } = event else {
        return false;
    };
    if !ch.eq_ignore_ascii_case(&'g') || mods.ctrl || mods.alt {
        return false;
    }
    let slot = crate::hud_model::slot_of_key(ch);
    mods.shift
        || !hud
            .palette
            .as_ref()
            .is_some_and(|p| p.buttons.iter().any(|b| Some(b.slot) == slot))
}

/// Keeps the two planet-camera representations in step when applying an age's limit.
fn apply_orbit_limits(
    orbit: &mut OrbitCamera,
    zoom: Option<&mut ZoomCamera>,
    range: u32,
    zoom_out: bool,
) {
    let range = if zoom.as_ref().is_some_and(|z| z.cap() > Level::Globe) {
        0
    } else {
        range
    };
    orbit.set_view_range(range);
    if let Some(zoom) = zoom {
        zoom.set_globe_limit((range > 0).then(|| orbit.distance_cap()));
        if zoom_out {
            zoom.set_l(f32::MAX);
            // The frame's adopt_orbit must see the new distance rather than restoring the
            // close startup view, which matters while the cap is still on the planet.
            zoom.sync_orbit(orbit);
        }
    } else if zoom_out {
        orbit.frame_globe();
    }
}

/// The farthest level the zoom may reach now.
fn current_cap(shared: &Shared) -> Level {
    if shared.zoom_all.load(Ordering::Relaxed) {
        return Level::Galaxy;
    }
    Level::ALL
        .get(usize::from(shared.zoom_cap.load(Ordering::Relaxed)))
        .copied()
        .unwrap_or(Level::Globe)
}

/// What `zoom_event` works on: the zoom camera, the planet camera, the space picker, the ships
/// it picks among and where the pick events go.
struct ZoomInput<'a> {
    zoom: &'a mut ZoomCamera,
    orbit: &'a mut OrbitCamera,
    picker: &'a mut SpacePicker,
    space: &'a SpaceSnapshot,
    scales: &'a ShipScales,
    /// The render target's size over the canvas's (task 105).
    render_per_canvas: f32,
    out: &'a mut Vec<PickEvent>,
}

/// What the zoom camera does with an input event; true when it consumed the event. The wheel
/// zooms through every level, `Home` flies to the home globe, and above the planet range the
/// pan keys move across the frame, a double click flies to the body or system under it, and the
/// other clicks pick ships, bodies and systems for the simulation thread.
fn zoom_event(
    input: &mut ZoomInput,
    event: InputEvent,
    over_hud: bool,
    now_ms: u64,
    canvas: &HudLayout,
    hud_visible: bool,
) -> bool {
    let ZoomInput {
        zoom,
        orbit,
        picker,
        space,
        scales,
        render_per_canvas,
        out,
    } = input;
    let in_space = zoom.level() >= Level::System && !zoom.pans_planet();
    let on_world = |x: f32, y: f32| in_space && !(hud_visible && canvas.contains_hud(x, y));
    let size = (canvas.width, canvas.height);
    let centre_y = centre_of(canvas, hud_visible);
    match event {
        InputEvent::Wheel { steps } if !over_hud => {
            // Each step eases the distance over a fifth of a second (`glide_wheel` per frame).
            zoom.wheel_glide(steps, zoom.pointer(), size, centre_y);
            true
        }
        InputEvent::KeyDown(Key::FrameMap) => {
            zoom.fly_home(orbit);
            true
        }
        InputEvent::KeyDown(Key::SkyFromSun) if zoom.level() >= Level::System => {
            zoom.toggle_sky();
            true
        }
        InputEvent::KeyDown(Key::ToggleConstellations) if in_space => {
            zoom.toggle_constellations();
            true
        }
        InputEvent::KeyDown(Key::ResetCamera) if in_space => {
            zoom.fly_home(orbit);
            true
        }
        InputEvent::KeyDown(Key::LevelView) if in_space => {
            zoom.level_view();
            true
        }
        InputEvent::KeyDown(Key::CelestialHome) if zoom.cap() >= Level::Cluster => {
            if let Some(index) = zoom.scene().systems.iter().position(|s| s.celestial) {
                zoom.fly_to_target(crate::zoom::Target::System(index), orbit);
            }
            true
        }
        InputEvent::KeyDown(key) => match space_key_index(key) {
            Some(index) if !zoom.pans_planet() => {
                zoom.hold(index, true);
                true
            }
            _ => false,
        },
        InputEvent::KeyUp(key) => {
            for key in std::iter::once(key).chain(key.released_with()) {
                if let Some(index) = space_key_index(key) {
                    zoom.hold(index, false);
                }
            }
            false
        }
        InputEvent::ReleaseAll => {
            (0..6).for_each(|index| zoom.hold(index, false));
            zoom.drag_end();
            zoom.set_pointer(None);
            picker.cancel();
            false
        }
        InputEvent::PointerLeft => {
            zoom.set_pointer(None);
            zoom.drag_end();
            false
        }
        InputEvent::PointerMoved { x, y } => {
            zoom.set_pointer(Some((x, y)));
            if zoom.dragging() {
                let view = zoom.space_view_at(orbit, size, centre_y);
                zoom.drag_to(x, y, &view);
                picker.track(x, y);
                return true;
            }
            if in_space {
                let ships = ship_points(
                    zoom,
                    orbit,
                    space,
                    scales,
                    size,
                    centre_y,
                    *render_per_canvas,
                );
                let ctx = space_context(zoom, orbit, canvas, hud_visible, &ships);
                out.extend(picker.handle(event, &ctx.context(), now_ms));
            }
            false
        }
        InputEvent::ButtonDown {
            button: PointerButton::Middle,
            x,
            y,
            mods,
        } if on_world(x, y) => {
            // The middle button turns the view, Shift + middle pans (swapped by the setting
            // before this point), as on the planet.
            zoom.drag_start(x, y, !mods.shift);
            true
        }
        InputEvent::ButtonUp {
            button: PointerButton::Middle,
            ..
        } if zoom.dragging() => {
            zoom.drag_end();
            true
        }
        InputEvent::ButtonDown {
            button: PointerButton::Left,
            x,
            y,
            ..
        } if on_world(x, y) => {
            let view = zoom.space_view_at(orbit, size, centre_y);
            if zoom.press(now_ms, (x, y), &view, orbit) {
                picker.cancel();
            } else {
                let ships = ship_points(
                    zoom,
                    orbit,
                    space,
                    scales,
                    size,
                    centre_y,
                    *render_per_canvas,
                );
                let ctx = space_context(zoom, orbit, canvas, hud_visible, &ships);
                out.extend(picker.handle(event, &ctx.context(), now_ms));
            }
            true
        }
        InputEvent::ButtonDown {
            button: PointerButton::Right,
            x,
            y,
            ..
        } if on_world(x, y) => {
            let ships = ship_points(
                zoom,
                orbit,
                space,
                scales,
                size,
                centre_y,
                *render_per_canvas,
            );
            let ctx = space_context(zoom, orbit, canvas, hud_visible, &ships);
            out.extend(picker.handle(event, &ctx.context(), now_ms));
            true
        }
        InputEvent::ButtonUp {
            button: PointerButton::Left,
            x,
            y,
            ..
        } => {
            if !on_world(x, y) {
                return false;
            }
            let ships = ship_points(
                zoom,
                orbit,
                space,
                scales,
                size,
                centre_y,
                *render_per_canvas,
            );
            let ctx = space_context(zoom, orbit, canvas, hud_visible, &ships);
            out.extend(picker.handle(event, &ctx.context(), now_ms));
            true
        }
        _ => false,
    }
}

/// The index of a held key in space ([`ZoomCamera::hold`]): the arrows, then Shift + up and
/// Shift + down, which fly up and down the screen on the star map.
fn space_key_index(key: Key) -> Option<usize> {
    match key {
        Key::FlyUp => Some(4),
        Key::FlyDown => Some(5),
        key => pan_index(key),
    }
}

/// Where the person's avatar shows on the picture (task 253): its beacon, or an arrow at the edge
/// of the world area `area` when it is off the picture (none while a journey flies there). The
/// camera is the zoom camera's planet frame, or the planet camera; nothing beyond the system
/// view.
fn beacon_mark(
    beacon: &crate::HudBeacon,
    globe: &Globe,
    (zoom, orbit): (Option<&ZoomCamera>, &OrbitCamera),
    (size, centre_y, area): ((u32, u32), f32, Rect),
    scale: f32,
) -> Option<crate::beacon::Marked> {
    let view = planet_view((zoom, orbit), size, centre_y)?;
    let (ground, rgb) = beacon_ground(beacon, globe);
    let marked = crate::beacon::mark(
        &view,
        &ground,
        orbit.radius,
        area,
        (scale, crate::space::alert_pulse()),
        rgb,
    );
    let flying = zoom.is_some_and(ZoomCamera::journey_active);
    (!(flying && matches!(marked, crate::beacon::Marked::Arrow(..)))).then_some(marked)
}

/// The grace shields (task 253) of the avatars `shielded` on the shown planet.
fn grace_shields(
    shielded: &[crate::HudBeacon],
    globe: &Globe,
    (zoom, orbit): (Option<&ZoomCamera>, &OrbitCamera),
    (size, centre_y, area): ((u32, u32), f32, Rect),
    (scale, seconds): (f32, f32),
) -> Vec<crate::beacon::Shimmer> {
    let Some(view) = planet_view((zoom, orbit), size, centre_y) else {
        return Vec::new();
    };
    shielded
        .iter()
        .filter_map(|avatar| {
            let (ground, rgb) = beacon_ground(avatar, globe);
            crate::beacon::shimmer(&view, &ground, orbit.radius, area, (scale, seconds), rgb)
        })
        .collect()
}

/// The view of the shown planet in its own frame, up to the system view.
fn planet_view(
    (zoom, orbit): (Option<&ZoomCamera>, &OrbitCamera),
    size: (u32, u32),
    centre_y: f32,
) -> Option<crate::pick::View> {
    let size = (size.0 as f32, size.1 as f32);
    let (eye, target, up) = match zoom {
        Some(zoom) if zoom.level() > Level::System => return None,
        Some(zoom) => {
            let planet = zoom.one_view(orbit).planet?;
            (planet.eye, planet.target, planet.up)
        }
        None => (orbit.position(), orbit.target(), orbit.view_up()),
    };
    Some(crate::pick::View::looking(eye, target, up, size, centre_y))
}

/// The ground frame under an avatar and its owner's colour.
fn beacon_ground(
    avatar: &crate::HudBeacon,
    globe: &Globe,
) -> (crate::entities::GroundFrame, [u8; 3]) {
    use crate::entities::Footing;
    let ground = globe.frame(
        avatar.face,
        avatar.x as f32 / 1000.0,
        avatar.y as f32 / 1000.0,
    );
    let rgb = crate::entities::owner_color(avatar.owner).map(|c| (c * 255.0).round() as u8);
    (ground, rgb)
}

/// Whether an input event skips a journey under way (task 253): a key, a click or the wheel.
fn skips_journey(event: &InputEvent) -> bool {
    matches!(
        event,
        InputEvent::KeyDown(_)
            | InputEvent::Hotkey { .. }
            | InputEvent::Escape
            | InputEvent::ButtonDown { .. }
            | InputEvent::Wheel { .. }
            | InputEvent::TurnWheel { .. }
    )
}

/// A request to move the camera to something: the selection (Space, the minimap's centre
/// button), following it (Shift + Space, Shift + the centre button), what the newest event
/// is about (a click on the event line), or what the newest alert is about (Backspace).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CameraAsk {
    Selection,
    Follow,
    Event,
    Alert,
}

/// The camera request an input event makes, if any.
fn camera_request(
    event: InputEvent,
    canvas: &HudLayout,
    hud_visible: bool,
    hud: &HudSnapshot,
) -> Option<CameraAsk> {
    match event {
        InputEvent::KeyDown(Key::FocusSelection) => Some(CameraAsk::Selection),
        InputEvent::KeyDown(Key::FollowSelection) => Some(CameraAsk::Follow),
        InputEvent::KeyDown(Key::LatestAlert) if hud.alert_about.is_some() => {
            Some(CameraAsk::Alert)
        }
        InputEvent::ButtonDown {
            button: PointerButton::Left,
            x,
            y,
            mods,
        } if hud_visible => {
            if canvas.minimap_button(2).contains(x, y) {
                Some(if mods.shift {
                    CameraAsk::Follow
                } else {
                    CameraAsk::Selection
                })
            } else if hud.event_about.is_some() && canvas.event_line().contains(x, y) {
                Some(CameraAsk::Event)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// What the render thread knows about where entities are.
struct Whereabouts<'a> {
    /// Entities of the loaded planet (or the flat map), ascending by id.
    entities: &'a [EntityView],
    space: &'a SpaceSnapshot,
    globe: Option<&'a Globe>,
}

/// Where entity `id` is seen: on the loaded planet (a unit, or a ship in its orbit), in a system's
/// plane, or on its lane between systems.
fn place_of(id: u32, zoom: &ZoomCamera, whereabouts: &Whereabouts) -> Option<FocusPlace> {
    if let (Some(globe), Ok(i)) = (
        whereabouts.globe,
        whereabouts.entities.binary_search_by_key(&id, |e| e.id),
    ) {
        let e = &whereabouts.entities[i];
        return Some(FocusPlace::Globe(globe.dir_of(SurfacePos {
            face: e.face,
            x: (e.x * 1000.0).round() as i64,
            y: (e.y * 1000.0).round() as i64,
        })));
    }
    let scene = zoom.scene();
    if let Some(ship) = whereabouts.space.ships.iter().find(|s| s.id == id) {
        // A ship at a planet whose globe is not loaded is seen down on that planet.
        if let Some(index) = ship
            .body
            .and_then(|b| scene.body_index(b))
            .filter(|i| scene.bodies[*i].kind.has_globe())
        {
            return Some(FocusPlace::Planet(index));
        }
        let placed = scene.place_system(ship.system);
        let outermost = scene.system_outermost(ship.system);
        return Some(FocusPlace::System {
            system: ship.system,
            at: ship_frame_pos(scene, &placed, outermost, ship),
        });
    }
    let transit = whereabouts.space.transits.iter().find(|t| t.id == id)?;
    let positions = zoom.map_positions();
    let (a, b) = (
        scene.system_index(transit.from)?,
        scene.system_index(transit.to)?,
    );
    Some(FocusPlace::Map(crate::space::transit_point(
        positions[a],
        positions[b],
        transit.progress,
    )))
}

/// Carries out a camera request; returns the entity to follow from now on.
fn steer_to(
    ask: CameraAsk,
    follow: Option<u32>,
    whereabouts: &Whereabouts,
    hud: &HudSnapshot,
    (zoom, orbit, camera): (
        Option<&mut ZoomCamera>,
        Option<&mut OrbitCamera>,
        &mut Camera,
    ),
) -> Option<u32> {
    if ask == CameraAsk::Follow && follow.is_some() {
        return None;
    }
    let wanted: Vec<u32> = match ask {
        CameraAsk::Event => hud.event_about.into_iter().collect(),
        CameraAsk::Alert => hud.alert_about.into_iter().collect(),
        CameraAsk::Selection | CameraAsk::Follow => hud.selected.clone(),
    };
    match (zoom, orbit) {
        (Some(zoom), Some(orbit)) => {
            let Some((id, place)) = wanted
                .iter()
                .find_map(|id| Some((*id, place_of(*id, zoom, whereabouts)?)))
            else {
                return follow;
            };
            if zoom.focus(place, orbit).is_err() {
                return follow;
            }
            (ask == CameraAsk::Follow).then_some(id)
        }
        (None, orbit) => {
            let entity = wanted.iter().find_map(|id| {
                whereabouts
                    .entities
                    .binary_search_by_key(id, |e| e.id)
                    .ok()
                    .map(|i| &whereabouts.entities[i])
            });
            if let Some(e) = entity {
                match (orbit, whereabouts.globe) {
                    (Some(orbit), Some(globe)) => orbit.look_at(globe.dir_of(SurfacePos {
                        face: e.face,
                        x: (e.x * 1000.0).round() as i64,
                        y: (e.y * 1000.0).round() as i64,
                    })),
                    _ => {
                        camera.target = [e.x, 0.0, e.y];
                        camera.pan(0.0, 0.0);
                    }
                }
            }
            None
        }
        (Some(_), None) => follow,
    }
}

/// What the pointer rests on in space, and where the pointer is: the nearest ship, else the body
/// or system under it.
fn space_hover(
    zoom: &ZoomCamera,
    orbit: &OrbitCamera,
    space: &SpaceSnapshot,
    scales: &ShipScales,
    layout: &HudLayout,
    hud_visible: bool,
    render_per_canvas: f32,
) -> Option<(SpaceHover, (f32, f32))> {
    let cursor = zoom.pointer()?;
    if zoom.level() < Level::System || zoom.pans_planet() || zoom.dragging() {
        return None;
    }
    let canvas = (layout.width, layout.height);
    let centre_y = centre_of(layout, hud_visible);
    let view = zoom.space_view_at(orbit, canvas, centre_y);
    let ships = ship_points(
        zoom,
        orbit,
        space,
        scales,
        canvas,
        centre_y,
        render_per_canvas,
    );
    let slack = crate::PICK_SLACK * layout.scale.max(0.25);
    let hover = crate::space::nearest_ship(&view, &ships, cursor, slack)
        .map(SpaceHover::Ship)
        .or_else(|| {
            zoom.target_at(&view, cursor.0, cursor.1)
                .map(SpaceHover::Target)
        })?;
    Some((hover, cursor))
}

/// The label of the jump inhibitor field whose ring the pointer rests on in the system view
/// (task 257), if any.
fn field_hover(
    zoom: &ZoomCamera,
    orbit: &OrbitCamera,
    space: &SpaceSnapshot,
    layout: &HudLayout,
    hud_visible: bool,
) -> Option<String> {
    let cursor = zoom.pointer()?;
    if zoom.level() != Level::System || zoom.pans_planet() || zoom.dragging() {
        return None;
    }
    let system = space.system?;
    let view = zoom.space_view_at(
        orbit,
        (layout.width, layout.height),
        centre_of(layout, hud_visible),
    );
    let point = crate::space::plane_point(&view, cursor.0, cursor.1)?;
    let scene = zoom.scene();
    let placed = scene.place_system(system);
    // About a pixel and a half at the pointer's distance from the eye.
    let eye = view.eye();
    let slack = (0..3)
        .map(|i| (eye[i] - point[i]).powi(2))
        .sum::<f32>()
        .sqrt()
        * 0.012;
    crate::space::field_at(scene, &placed, &space.fields, system, point, slack)
        .map(|f| f.label.clone())
}

/// The name of where the camera is: the planet, the system or the star map.
fn level_name(zoom: &ZoomCamera) -> String {
    let scene = zoom.scene();
    let system = scene
        .systems
        .get(zoom.system())
        .map_or("", |s| s.name.as_str());
    match zoom.level() {
        Level::Surface | Level::Globe => {
            let planet = zoom
                .surface_body()
                .and_then(|b| scene.bodies.get(b))
                .map_or("", |b| b.name.as_str());
            format!("Planet {planet}")
        }
        Level::System => format!("System {system}"),
        Level::Cluster => {
            let anchored = zoom.anchored_group();
            let name = zoom
                .layout()
                .groups
                .get(anchored)
                .map_or("", |g| g.name.as_str());
            format!("Cluster view: {name}")
        }
        Level::Quadrant => {
            let quadrant = zoom
                .layout()
                .groups
                .get(zoom.anchored_group())
                .map_or(0, |g| g.quadrant);
            format!(
                "Quadrant view: {}",
                ["Quadrant I", "Quadrant II", "Quadrant III", "Quadrant IV"]
                    [usize::from(quadrant.min(3))]
            )
        }
        Level::Galaxy => "Galaxy view".to_owned(),
    }
}

fn centre_of(canvas: &HudLayout, hud_visible: bool) -> f32 {
    if hud_visible {
        ndc_centre_y(canvas.world_area(), canvas.height)
    } else {
        0.0
    }
}

/// The ships a click can pick, with their places and pick boxes: in the anchored system's
/// frame at the system level, each as large as it is drawn there (task 96), at their marks on
/// the star map; seen on a canvas of `size` pixels whose picture centre is `centre_y`. The floor
/// is reckoned in render-target pixels, as drawn, then taken to canvas pixels (task 105):
/// `render_per_canvas` is the target's size over the canvas's.
fn ship_points(
    zoom: &ZoomCamera,
    orbit: &OrbitCamera,
    space: &SpaceSnapshot,
    scales: &ShipScales,
    size: (f32, f32),
    centre_y: f32,
    render_per_canvas: f32,
) -> Vec<ShipPoint> {
    let scene = zoom.scene();
    if zoom.level() >= Level::Cluster {
        let view = zoom.map_view(orbit);
        let distance = zoom.scale().map_distance(zoom.l());
        let (_, beside) = crate::space::map_mark_scale(&view, distance);
        let shown = zoom.map_shown();
        return crate::space::map_ship_marks(scene, &zoom.map_positions(), &shown, space, beside)
            .into_iter()
            .flat_map(|mark| {
                let at = mark.at;
                mark.ids.into_iter().map(move |id| ShipPoint::mark(id, at))
            })
            .collect();
    }
    let Some(system) = zoom.system_id() else {
        return Vec::new();
    };
    let view = zoom.space_view_at(orbit, size, centre_y);
    let per_tile = zoom.scale().system_per_tile();
    let outermost = scene.system_outermost(system);
    space
        .ships
        .iter()
        .filter(|ship| ship.system == system)
        .map(|ship| {
            let at = ship_frame_pos(scene, zoom.placed(), outermost, ship);
            let theta = ship.facing_deg.to_radians();
            let eye = view.eye();
            let to_eye = [eye[0] - at[0], eye[1] - at[1], eye[2] - at[2]];
            let d = to_eye.iter().map(|c| c * c).sum::<f32>().sqrt().max(1e-6);
            let share = apparent_share(
                ship.model,
                [theta.cos(), 0.0, theta.sin()],
                to_eye.map(|c| c / d),
            );
            let length = ship_true_length(ship.model, scales.of(ship.kind), per_tile) * share;
            // `view` counts canvas pixels; the target has fewer, each covering more.
            let per_pixel = view.per_pixel(at) / render_per_canvas.max(1e-3);
            let drawn = ship_on_screen(length, per_pixel, scales.class(ship.kind))
                .in_canvas(render_per_canvas);
            ShipPoint {
                id: ship.id,
                at,
                reach: drawn.reach,
                half: (drawn.pixels * (1.0 - drawn.marker)).max(drawn.marker_pixels * drawn.marker)
                    * 0.5,
            }
        })
        .collect()
}

/// The pieces of a [`SpaceContext`] that own their data.
struct OwnedSpaceContext<'a> {
    view: crate::pick::View,
    star_map: bool,
    ships: &'a [ShipPoint],
    markers: Vec<(crate::zoom::Target, (f32, f32, f32))>,
    scene: &'a crate::universe::UniverseScene,
    outermost: f32,
    slack: f32,
    zoom: &'a ZoomCamera,
}

impl OwnedSpaceContext<'_> {
    fn context(&self) -> SpaceContext<'_> {
        SpaceContext {
            view: self.view,
            star_map: self.star_map,
            ships: self.ships,
            markers: &self.markers,
            scene: self.scene,
            outermost: self.outermost,
            slack: self.slack,
            zoom: Some(self.zoom),
        }
    }
}

fn space_context<'a>(
    zoom: &'a ZoomCamera,
    orbit: &OrbitCamera,
    canvas: &HudLayout,
    hud_visible: bool,
    ships: &'a [ShipPoint],
) -> OwnedSpaceContext<'a> {
    let size = (canvas.width, canvas.height);
    let centre_y = centre_of(canvas, hud_visible);
    let star_map = zoom.level() >= Level::Cluster;
    let view = zoom.space_view_at(orbit, size, centre_y);
    OwnedSpaceContext {
        markers: zoom.markers(&view),
        view,
        star_map,
        ships,
        scene: zoom.scene(),
        outermost: zoom
            .system_id()
            .map_or(1.0, |s| zoom.scene().system_outermost(s)),
        slack: crate::PICK_SLACK * canvas.scale.max(0.25),
        zoom,
    }
}

/// The canvas view of whichever camera is active.
fn current_view(
    camera: &Camera,
    orbit: Option<&OrbitCamera>,
    layout: &HudLayout,
    hud_visible: bool,
) -> crate::pick::View {
    match orbit {
        Some(orbit) => canvas_view_orbit(orbit, layout, hud_visible),
        None => canvas_view(camera, layout, hud_visible),
    }
}

/// Sends an input event to the camera controller that is active.
fn steer(
    event: InputEvent,
    orbit: &mut Option<OrbitCamera>,
    orbit_controller: &mut OrbitController,
    camera: &mut Camera,
    controller: &mut CameraController,
) {
    match orbit {
        Some(orbit) => orbit_controller.apply(orbit, event),
        None => controller.apply(camera, event),
    }
}

/// Reads the render target back synchronously and converts it to top-down BGRA (fallback path).
fn read_back(target: &RenderTexture2D) -> Option<FramePixels> {
    let image = target.texture().load_image().ok()?;
    if image.format() != PixelFormat::PIXELFORMAT_UNCOMPRESSED_R8G8B8A8 {
        return None;
    }
    let width = u32::try_from(image.width()).ok()?;
    let height = u32::try_from(image.height()).ok()?;
    let bytes = usize::try_from(width.checked_mul(height)?.checked_mul(4)?).ok()?;
    // SAFETY: LoadImageFromTexture returned a tightly packed RGBA8 buffer of `bytes` bytes owned by `image`, which outlives this slice.
    let rgba = unsafe { slice::from_raw_parts(image.data().cast::<u8>(), bytes) };
    let bgra = rgba_to_bgra_flipped(rgba, width as usize, height as usize)?;
    FramePixels::from_raw(width, height, bgra)
}

fn millis(duration: Duration) -> f32 {
    duration.as_secs_f32() * 1_000.0
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universe_zoom_out_survives_the_frames_orbit_adoption() {
        use crate::universe::sample_scene;
        let radius = 122.0;
        let scale = ZoomScale::new(radius, 3.0 * radius);
        let scene = Arc::new(sample_scene());
        let home = Home {
            system: 1,
            body: 2,
            dir: [0.0, 0.0, 1.0],
        };
        let mut previous = 0.0;
        for (range, cap) in [
            (30_000, Level::Globe),
            (110_000, Level::Globe),
            (0, Level::Globe),
            (0, Level::System),
            (0, Level::Cluster),
        ] {
            let mut orbit = OrbitCamera::at(0.0, 0.0, HOME_DISTANCE, 0.0, radius, 3.0 * radius);
            let mut zoom = ZoomCamera::new(Arc::clone(&scene), scale, Some(home), cap);
            apply_orbit_limits(&mut orbit, Some(&mut zoom), range, true);
            let limit = zoom.l_cap();
            assert!(limit > previous);
            previous = limit;
            for _ in 0..4 {
                zoom.adopt_orbit(&orbit);
                zoom.advance(0.05);
                zoom.sync_orbit(&mut orbit);
                assert!((zoom.l() - limit).abs() < 1e-5);
            }
            assert_eq!(zoom.level(), cap);
        }
    }

    #[test]
    fn a_space_tier_can_wheel_past_a_positive_planet_view_range() {
        use crate::universe::sample_scene;
        let radius = 122.0;
        let mut orbit = OrbitCamera::at(0.0, 0.0, HOME_DISTANCE, 0.0, radius, 3.0 * radius);
        let mut zoom = ZoomCamera::new(
            Arc::new(sample_scene()),
            ZoomScale::new(radius, 3.0 * radius),
            Some(Home {
                system: 1,
                body: 2,
                dir: orbit.dir,
            }),
            Level::System,
        );
        zoom.adopt_orbit(&orbit);
        for _ in 0..100 {
            apply_orbit_limits(&mut orbit, Some(&mut zoom), 30_000, false);
            zoom.wheel(-1.0);
            zoom.sync_orbit(&mut orbit);
            zoom.adopt_orbit(&orbit);
            zoom.advance(0.05);
        }
        assert_eq!(zoom.level(), Level::System);
        assert_eq!(zoom.l(), zoom.l_cap());
    }

    #[test]
    fn graticule_toggle_preserves_palette_commands() {
        use crate::camera::Modifiers;
        use crate::hud_model::{HudButton, HudPalette};
        let key = |mods| InputEvent::Hotkey { ch: 'g', mods };
        let mut hud = HudSnapshot::default();
        assert!(graticule_key(key(Modifiers::default()), &hud));
        hud.palette = Some(HudPalette {
            buttons: vec![HudButton {
                slot: 9,
                icon: String::new(),
                model: None,
                mark: crate::hud_model::IconMark::None,
                name: String::new(),
                price: String::new(),
                state: crate::hud_model::ButtonState::Ready,
                armed: false,
                effects: Vec::new(),
            }],
            ..HudPalette::default()
        });
        assert!(!graticule_key(key(Modifiers::default()), &hud));
        assert!(graticule_key(
            key(Modifiers {
                shift: true,
                ..Modifiers::default()
            }),
            &hud
        ));
        assert!(!graticule_key(
            key(Modifiers {
                ctrl: true,
                ..Modifiers::default()
            }),
            &hud
        ));
        assert!(!graticule_key(
            key(Modifiers {
                alt: true,
                ..Modifiers::default()
            }),
            &hud
        ));
        let bridge = RenderBridge::detached();
        assert!(bridge.graticule());
        bridge.publish_graticule(false);
        assert!(!bridge.graticule());
    }

    #[test]
    fn pick_boxes_cover_the_drawn_hull_at_reduced_render_scale() {
        use crate::layers::SHIP_PICK_PIXELS;
        use crate::space::ShipView;
        use crate::universe::sample_scene;
        let radius = 122.0;
        let mut orbit = OrbitCamera::at(0.0, 0.0, HOME_DISTANCE, 0.0, radius, 3.0 * radius);
        let mut zoom = ZoomCamera::new(
            Arc::new(sample_scene()),
            ZoomScale::new(radius, 3.0 * radius),
            Some(Home {
                system: 1,
                body: 2,
                dir: orbit.dir,
            }),
            Level::System,
        );
        zoom.set_l(zoom.l_cap());
        for _ in 0..40 {
            zoom.adopt_orbit(&orbit);
            zoom.advance(0.05);
            zoom.sync_orbit(&mut orbit);
        }
        let system = zoom.system_id().expect("a system level has a system");
        let space = SpaceSnapshot {
            ships: vec![ShipView {
                id: 7,
                kind: 1,
                owner: 1,
                system,
                body: None,
                x: 1500.0,
                y: -400.0,
                facing_deg: 0.0,
                hp_frac: 1.0,
                model: None,
            }],
            ..SpaceSnapshot::default()
        };
        let scales = ShipScales::default();
        let canvas = (1280.0, 800.0);
        let reach_at = |percent: u32| {
            let ratio = render_per_canvas((1280, 800), percent);
            let points = ship_points(&zoom, &orbit, &space, &scales, canvas, 0.0, ratio);
            assert_eq!(points.len(), 1);
            points[0]
        };
        let (full, three_quarters, half) = (reach_at(100), reach_at(75), reach_at(50));
        // The ship sits at its floor, which the target draws at that many target pixels: on
        // the canvas it is larger the fewer pixels the target has, and so is its pick box.
        for (point, scale) in [(full, 1.0), (three_quarters, 0.75), (half, 0.5)] {
            assert!(point.reach >= SHIP_PICK_PIXELS);
            assert!(point.reach + 1e-3 >= point.half, "{scale}");
            assert!(
                point.half + 0.6 >= crate::layers::SHIP_FLOOR_PIXELS * 0.5 / scale,
                "{scale}: {point:?}"
            );
        }
        assert!(half.half > three_quarters.half && three_quarters.half > full.half);
    }

    #[test]
    fn the_focus_key_finds_a_ship_in_a_system_or_in_transit_and_flies_there() {
        use crate::space::{ShipView, TransitView};
        use crate::universe::sample_scene;
        let radius = 122.0;
        let mut orbit = OrbitCamera::at(0.0, 0.0, HOME_DISTANCE, 0.0, radius, 3.0 * radius);
        let mut zoom = ZoomCamera::new(
            Arc::new(sample_scene()),
            ZoomScale::new(radius, 3.0 * radius),
            Some(Home {
                system: 1,
                body: 2,
                dir: orbit.dir,
            }),
            Level::Cluster,
        );
        let ship = ShipView {
            id: 40,
            kind: 1,
            owner: 1,
            system: 2,
            body: None,
            x: 2000.0,
            y: -500.0,
            facing_deg: 0.0,
            hp_frac: 1.0,
            model: None,
        };
        let space = SpaceSnapshot {
            ships: vec![ship],
            transits: vec![TransitView {
                id: 41,
                kind: 1,
                owner: 1,
                from: 1,
                to: 2,
                progress: 0.5,
                charting: false,
            }],
            ..SpaceSnapshot::default()
        };
        let whereabouts = Whereabouts {
            entities: &[],
            space: &space,
            globe: None,
        };
        let scene = sample_scene();
        let placed = scene.place_system(2);
        let at = ship_frame_pos(&scene, &placed, scene.system_outermost(2), &ship);
        assert_eq!(
            place_of(40, &zoom, &whereabouts),
            Some(FocusPlace::System { system: 2, at })
        );
        let positions = scene.place_systems();
        let middle = crate::space::transit_point(positions[0], positions[1], 0.5);
        assert_eq!(
            place_of(41, &zoom, &whereabouts),
            Some(FocusPlace::Map(middle))
        );
        assert_eq!(place_of(42, &zoom, &whereabouts), None);
        // Space flies to the selected ship; Shift + Space follows it, and again lets go.
        let mut hud = HudSnapshot {
            selected: vec![41],
            ..HudSnapshot::default()
        };
        let mut camera = Camera::default();
        let follow = steer_to(
            CameraAsk::Follow,
            None,
            &whereabouts,
            &hud,
            (Some(&mut zoom), Some(&mut orbit), &mut camera),
        );
        assert_eq!(follow, Some(41));
        for _ in 0..400 {
            zoom.advance(0.05);
            zoom.sync_orbit(&mut orbit);
        }
        assert_eq!(zoom.level(), Level::Cluster);
        let target = zoom.map_target(&orbit);
        assert!((target[0] - middle[0]).hypot(target[2] - middle[2]) < 1.0);
        let follow = steer_to(
            CameraAsk::Follow,
            follow,
            &whereabouts,
            &hud,
            (Some(&mut zoom), Some(&mut orbit), &mut camera),
        );
        assert_eq!(follow, None);
        // A click on the event line flies to what the event is about.
        hud.event_about = Some(40);
        steer_to(
            CameraAsk::Event,
            None,
            &whereabouts,
            &hud,
            (Some(&mut zoom), Some(&mut orbit), &mut camera),
        );
        for _ in 0..600 {
            zoom.advance(0.05);
            zoom.sync_orbit(&mut orbit);
        }
        assert_eq!(zoom.level(), Level::System);
        assert_eq!(zoom.system_id(), Some(2));
        let target = zoom.system_target(&orbit);
        assert!((target[0] - at[0]).hypot(target[2] - at[2]) < 1.0);
        // The keys and the HUD make the requests.
        let layout = HudLayout::new(1280, 720, None);
        let key = |k| InputEvent::KeyDown(k);
        assert_eq!(
            camera_request(key(Key::FocusSelection), &layout, true, &hud),
            Some(CameraAsk::Selection)
        );
        assert_eq!(
            camera_request(key(Key::FollowSelection), &layout, true, &hud),
            Some(CameraAsk::Follow)
        );
        let line = layout.event_line();
        let click = InputEvent::ButtonDown {
            button: PointerButton::Left,
            x: line.x + 10.0,
            y: line.y + 5.0,
            mods: crate::camera::Modifiers::default(),
        };
        assert_eq!(
            camera_request(click, &layout, true, &hud),
            Some(CameraAsk::Event)
        );
        hud.event_about = None;
        assert_eq!(camera_request(click, &layout, true, &hud), None);
        // Backspace flies to what the newest alert is about, while there is one (task 118).
        assert_eq!(Key::from_name("backspace"), Some(Key::LatestAlert));
        assert_eq!(
            camera_request(key(Key::LatestAlert), &layout, true, &hud),
            None
        );
        hud.alert_about = Some(40);
        assert_eq!(
            camera_request(key(Key::LatestAlert), &layout, true, &hud),
            Some(CameraAsk::Alert)
        );
    }

    #[test]
    fn scaled_size_rounds_and_clamps() {
        assert_eq!(scaled_size((1920, 1080), 100), (1920, 1080));
        assert_eq!(scaled_size((1920, 1080), 50), (960, 540));
        assert_eq!(scaled_size((1281, 801), 50), (641, 401));
        assert_eq!(scaled_size((1920, 1080), 10), (960, 540));
        assert_eq!(scaled_size((1, 1), 50), (1, 1));
    }
}
