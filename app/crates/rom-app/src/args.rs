// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Command-line options.

use std::path::PathBuf;

/// Usage text printed for `--help` and after argument errors.
pub const USAGE: &str = "usage: rise-of-man [--bench <seconds>] [--screenshot <file.png>] \
[--size <width>x<height>] [--scale <percent>] [--style <key>] [--seed <n>] [--players <n>] [--factions <key,key,...>] [--ai <profile:difficulty,...|none>] [--watch] [--autopilot <profile:difficulty>] [--autopilot-side <good|evil>] [--autopilot-city-spacing <milli-tiles>] [--autopilot-city-spacing-strict] [--event-log <file>] [--record-video <file.mkv>] [--audio-record <file.wav>] [--audio-silent] \
[--map-size <width>x<height>] [--sphere <n>] [--single-planet] [--orbit <lon_deg>,<lat_deg>,<distance>,<heading_deg>] [--camera <x>,<y>,<distance>,<yaw_deg>,<pitch_deg>] [--boxes <n>] [--demo] \
[--universe] [--start-placement <separate|together>] [--city-area <on|off>] [--gather-rate <percent>] [--research-speed <percent>] [--curfew \"<roster>\"] [--cooperative-building <on|off>] [--elimination <conquest|capital|sudden_death>] [--teams <team,team,...>] [--team-switching <on|off>] [--zoom-all] [--zoom-out] [--age <ordinal>] [--view <surface|globe|system|cluster|quadrant|galaxy>[,home]] [--speed <percent>] [--stress-units <n>] [--after <seconds>] [--start-markers] [--no-chrome] [--no-hud] [--hud-scale <percent>] [--stats] \
[--sun <orbit|fixed|low|midnight>] [--graticule <on|off>] [--grass <on|off>] [--detail <min|medium|max|ultra>] [--projectiles <on|off>] [--clouds <on|off>] [--seasons <on|off|spring|summer|autumn|winter>] [--winter-lights <on|off>] [--look-at <terrain>[+<terrain>][,<distance>]] \
[--mute] [--volume <percent>] [--music-volume <percent>] [--units-volume <percent>] [--buildings-volume <percent>] [--environment-volume <percent>] [--announcements-volume <percent>] [--mute-unfocused <on|off>] \
[--middle-drag <turn|pan>] [--invert-horizontal-turn] [--invert-vertical-turn] \
[--gallery <all|units|kit|age|entity key|model id>] [--gallery-view <game|front|side|top|close>] [--team <n>] \
[--model <model id>] [--parts] [--pose <idle|move|attack|work>] [--anim-time <seconds>] \
[--gallery-manifest <file.json>] [--script <file>] \
[--host <port>] [--remote-players <n>] [--connect <http(s)://url>] [--key <key>] [--token <token>] [--name <name>] [--serve] [--bind <address>] \
[--on-disconnect <pause-then-computer|idle|computer>] [--wait-seconds <n>] [--autosave-minutes <n>] [--drop-in] [--open-world] [--seat-free-after <game minutes>] [--admission <key|open|password>]\n\n--style takes a map style key: map.one_world (Planet), map.solar (Solar), map.many_worlds (Cluster), map.sector (Sector), map.quadrant (Quadrant) or map.galaxy (Galaxy).\n--sphere N builds a universe with home face size N (64..=512).\n--single-planet preserves an isolated sphere (16..=512; default 192).\n\nNetwork: --host <port> plays here and lets --remote-players others join (the server listens on --bind, 0.0.0.0 from the launcher); --connect <url> joins a server with --key, with --token to take the same seat again, or with neither an open server (a password server's password comes from ROM_JOIN_PASSWORD); --admission says how a hosted or served match admits people without a key (a password server's password comes from ROM_JOIN_PASSWORD); --serve runs a server with a status window and no game, on --bind <address> and the --host port (default 7400).";

/// [`USAGE`] with the edition's program name (task 207).
pub fn usage() -> String {
    USAGE.replacen("rise-of-man", crate::edition::program(), 1)
}

/// The workspace version, shown in titles, menus and the HUD.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The title of the game window: the game (the edition's name), its subtitle and the version.
pub fn window_title() -> String {
    format!("{} — Rise of Man {VERSION}", crate::edition::current().name)
}

/// What a network match does when a person's connection drops (`--on-disconnect`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisconnectPolicy {
    /// Pause while waiting, then a computer player holds the seat until the person returns.
    #[default]
    PauseThenComputer,
    /// The match keeps going and the person's units stand idle.
    Idle,
    /// A computer player takes the seat at once.
    Computer,
}

impl DisconnectPolicy {
    /// The command-line spelling.
    pub fn name(self) -> &'static str {
        match self {
            Self::PauseThenComputer => "pause-then-computer",
            Self::Idle => "idle",
            Self::Computer => "computer",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Self::PauseThenComputer, Self::Idle, Self::Computer]
            .into_iter()
            .find(|policy| policy.name() == name)
    }
}

/// Default canvas size in pixels when `--size` is not given.
pub const DEFAULT_SIZE: (u32, u32) = (1280, 800);

/// Game minutes between autosaves unless `--autosave` says otherwise.
pub const DEFAULT_AUTOSAVE_MINUTES: u32 = 5;

/// Parsed command line.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Run the benchmark for this many seconds, print one line and exit.
    pub bench_seconds: Option<f64>,
    /// Canvas size in physical pixels.
    pub size: (u32, u32),
    /// Internal render scale in percent (50–100).
    pub scale: u32,
    /// Write the frame to this PNG file once the terrain is shown, then exit.
    pub screenshot: Option<PathBuf>,
    /// Map style key; `None` picks the first style in id order.
    pub style: Option<String>,
    /// Where players start in a universe; `None` takes the rules' default.
    pub start_placement: Option<rom_mapgen::StartPlacement>,
    /// Whether the city area limits building (`--city-area on|off`, task 158).
    pub city_area: rom_sim::CityArea,
    /// When a player is out (`--elimination conquest|capital|sudden_death`, task 221);
    /// conquest by default.
    pub elimination: rom_sim::Elimination,
    /// The economy's pace (`--gather-rate`, `--research-speed`, tasks 159 and 166).
    pub pace: rom_sim::EconomyPace,
    /// The curfew roster (`--curfew "mon-fri 22:00-07:00"`, task 184); empty for none.
    pub curfew: rom_match::Roster,
    /// Whether builders may build in an ally's territory, for the ally
    /// (`--cooperative-building on|off`, task 192); every edition offers it.
    pub cooperative_building: bool,
    /// The team of each player in player order (`--teams 1,2,-,2`, task 195): 0 for none.
    pub teams: Vec<u32>,
    /// Whether players may switch teams during the match (`--team-switching on|off`, task 196);
    /// on by default.
    pub team_switching: bool,
    /// Map seed.
    pub seed: u64,
    /// Number of players.
    pub players: u32,
    /// Faction keys, one per player; `None` picks the default mix of races.
    pub factions: Option<Vec<String>>,
    /// Computer players for players 2, 3, …: `profile:difficulty` each; missing slots play
    /// balanced:moderate. `--ai none` leaves the other players without one.
    pub ai: Vec<crate::computer::Spec>,
    /// No computer players (`--ai none`).
    pub no_ai: bool,
    /// Player one is a computer player too, so a match can be watched; `--ai` then starts
    /// with player one's choice.
    pub watch: bool,
    /// A computer player plays this machine's own seat (`--autopilot profile:difficulty`,
    /// task 198), through ordinary orders; in a network match the client sends them.
    pub autopilot: Option<crate::computer::Spec>,
    /// The side the autopilot takes on ascending (`--autopilot-side good|evil`, task 240),
    /// through the ordinary `ascend_good` or `ascend_evil` order; `None` leaves the choice to
    /// the computer player.
    pub autopilot_side: Option<rom_sim::Side>,
    /// The autopilot keeps its cities at least this many milli-tiles apart
    /// (`--autopilot-city-spacing`, task 245); `None` keeps the rules' spacing.
    pub autopilot_city_spacing: Option<i64>,
    /// The spacing is strict: no city nearer is founded (`--autopilot-city-spacing-strict`).
    pub autopilot_city_spacing_strict: bool,
    /// The autopilot's movie options (task 248): `--autopilot-garrison-outside`,
    /// `--autopilot-walls`, `--autopilot-air-patrol` and `--autopilot-sea-patrol`.
    pub autopilot_showcase: crate::autopilot::Showcase,
    /// The camera director leaves the camera to the script (`--no-camera-director`, task 248).
    pub no_camera_director: bool,
    /// Write this player's notable moments to this file, a JSON line each (task 198).
    pub event_log: Option<PathBuf>,
    /// Record the game's own frames at 30 frames a second to this file (`--record-video`).
    pub record_video: Option<PathBuf>,
    /// Record the final sound mix to this WAV file (`--audio-record`, task 198).
    pub audio_record: Option<PathBuf>,
    /// Keep the speakers silent while recording (`--audio-silent`).
    pub audio_silent: bool,
    /// Map size in tiles.
    pub map_size: (u32, u32),
    /// Home planet face size in a universe (64..=512), or a single sphere (16..=512).
    pub sphere: Option<u32>,
    /// Keep a single sphere for benchmarks, screenshots and surface tests.
    pub single_planet: bool,
    /// Orbit camera placement on a sphere: longitude, latitude, distance and heading.
    pub orbit: Option<[f32; 4]>,
    /// Camera placement: target x and y in tiles, distance, yaw and pitch in degrees.
    pub camera: Option<[f32; 5]>,
    /// Number of moving stress-test boxes.
    pub boxes: u32,
    /// Run the scripted demo driver on the simulation thread.
    pub demo: bool,
    /// Simulation speed in percent of the normal 20 ticks per second.
    pub speed_pct: u32,
    /// Extra wandering units spawned at the start.
    pub stress_units: u32,
    /// Seconds to wait after the first frame before a screenshot is taken.
    pub after_seconds: f64,
    /// Draw the player-start pillars.
    pub start_markers: bool,
    /// Hide the match HUD.
    pub no_hud: bool,
    /// Override automatic HUD scaling (25 to 200 percent of design pixels).
    pub hud_scale: Option<u32>,
    /// Show diagnostic frame and simulation counters.
    pub stats: bool,
    /// Replay pick events from this file on the simulation thread (hidden option).
    pub script: Option<PathBuf>,
    /// Generate a universe with the map style's default home size (also implied by `sphere`).
    pub universe: bool,
    /// Lift the zoom cap by age (testing).
    pub zoom_all: bool,
    /// Start in this level over the home planet.
    pub view: Option<rom_render::Level>,
    /// Keep the light that represents the sun fixed over the first view instead of letting it
    /// orbit the planet orb.
    pub sun_fixed: bool,
    /// With `sun_fixed`, put the light on the far side, so the first view is at midnight.
    pub sun_midnight: bool,
    /// With `sun_fixed`, stand the light low in the sky (`--sun low`, task 123).
    pub sun_low: bool,
    /// Zoom out to the farthest the player's age allows at the start.
    pub zoom_out: bool,
    /// Start every player in the age with this ordinal (testing).
    pub age: Option<i64>,
    /// Draw the latitude and longitude lines of a sphere planet.
    pub graticule: bool,
    /// Draw grass blades on the ground near the camera.
    pub grass: bool,
    /// Rendering detail: how far the grass reaches (task 108).
    pub detail: rom_render::Detail,
    /// Draw projectiles in flight (task 95).
    pub projectiles: bool,
    /// The climate's graphics settings: clouds, turning or fixed seasons, winter lights (task 222).
    pub climate: rom_render::ClimateSettings,
    /// No sound at all (`--mute`): benchmarks and CI (task 125).
    pub mute: bool,
    /// The Sound settings (task 125).
    pub sound: crate::sound::Settings,
    /// The middle button pans and Shift + middle turns (`--middle-drag pan`); by default the
    /// middle button turns the view at every level.
    pub middle_drag_pans: bool,
    /// Dragging right swings the camera right instead of making the scene follow the pointer.
    pub invert_horizontal_turn: bool,
    /// Dragging up raises the camera instead of making the scene follow the pointer.
    pub invert_vertical_turn: bool,
    /// On a sphere, start the camera over the nearest edge tile of a terrain (optionally one
    /// near a second terrain, which the camera then faces), at this distance.
    pub look_at: Option<LookAt>,
    /// Show the models this filter selects in a gallery instead of a match.
    pub gallery: Option<String>,
    /// Camera of the gallery.
    pub gallery_view: GalleryView,
    /// Owner whose colour the gallery's models wear (1 to 8).
    pub team: u8,
    /// Show one model from four sides instead of a match.
    pub model: Option<String>,
    /// With `--model`, label each part and outline it.
    pub parts: bool,
    /// Write the model manifest to this JSON file and exit (no window).
    pub gallery_manifest: Option<PathBuf>,
    /// What the gallery's units are doing.
    pub pose: rom_render::Activity,
    /// Seconds of motion the gallery shows, the same for every model; `None` lets it run.
    pub anim_time: Option<f32>,
    /// Load this save instead of generating a match (hidden option; the save names the map).
    pub load: Option<PathBuf>,
    /// Autosave every this many game minutes; 0 turns it off (hidden option).
    pub autosave_minutes: u32,
    /// Open the window without the desktop's title bar and borders.
    pub no_chrome: bool,
    /// Play and let others join, listening on this port (`--host`); with `--serve`, the
    /// server's port.
    pub host: Option<u16>,
    /// Other people's seats in a hosted or served match (1 to 8).
    pub remote_players: u32,
    /// Join the server at this `http://` or `https://` address.
    pub connect: Option<String>,
    /// The key that admits this person to the server.
    pub key: Option<String>,
    /// The seat token a server gave, to take the same seat again.
    pub token: Option<String>,
    /// The name shown to the other players.
    pub name: Option<String>,
    /// Run a server without a game window.
    pub serve: bool,
    /// The address a hosted or served match listens on.
    pub bind: String,
    /// What happens when a person drops.
    pub on_disconnect: DisconnectPolicy,
    /// Seconds a paused match waits for a dropped person before the policy acts.
    pub wait_seconds: u32,
    /// A hosted or served drop-in match (task 238): no lobby, people take free seats at any
    /// moment.
    pub drop_in: bool,
    /// A hosted or served open world (task 260), drop-in too: free seats hold nothing until a
    /// person takes one, and the match never ends.
    pub open_world: bool,
    /// Game minutes a drop-in seat's person must be away before the admin may free it.
    pub seat_free_after: u32,
    /// How a hosted or served match admits people without a key (task 263): `key`, `open` or
    /// `password`; `None` for the match's default (open for an open world, keys otherwise).
    pub admission: Option<String>,
    /// Print the version and exit.
    pub version: bool,
    /// Print usage and exit.
    pub help: bool,
}

/// The camera of the model gallery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GalleryView {
    /// The gameplay tilt.
    #[default]
    Game,
    /// Low, from the south.
    Front,
    /// Low, from the east.
    Side,
    /// Straight down.
    Top,
    /// The gameplay tilt, closer.
    Close,
}

impl GalleryView {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "game" => Self::Game,
            "front" => Self::Front,
            "side" => Self::Side,
            "top" => Self::Top,
            "close" => Self::Close,
            _ => return None,
        })
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            bench_seconds: None,
            size: DEFAULT_SIZE,
            scale: 100,
            screenshot: None,
            style: None,
            start_placement: None,
            city_area: rom_sim::CityArea::LimitsBuilding,
            elimination: rom_sim::Elimination::Conquest,
            pace: rom_sim::EconomyPace::default(),
            curfew: rom_match::Roster::default(),
            cooperative_building: false,
            teams: Vec::new(),
            team_switching: true,
            seed: 1,
            players: 4,
            factions: None,
            ai: Vec::new(),
            no_ai: false,
            watch: false,
            autopilot: None,
            autopilot_side: None,
            autopilot_city_spacing: None,
            autopilot_city_spacing_strict: false,
            autopilot_showcase: crate::autopilot::Showcase::default(),
            no_camera_director: false,
            event_log: None,
            record_video: None,
            audio_record: None,
            audio_silent: false,
            map_size: (256, 256),
            sphere: None,
            single_planet: false,
            orbit: None,
            camera: None,
            boxes: 0,
            demo: false,
            speed_pct: 100,
            stress_units: 0,
            after_seconds: 1.0,
            start_markers: false,
            no_hud: false,
            hud_scale: None,
            stats: false,
            script: None,
            universe: false,
            zoom_all: false,
            view: None,
            sun_fixed: false,
            sun_midnight: false,
            sun_low: false,
            zoom_out: false,
            age: None,
            graticule: true,
            grass: true,
            detail: rom_render::Detail::default(),
            projectiles: true,
            climate: rom_render::ClimateSettings::default(),
            mute: false,
            sound: crate::sound::Settings::default(),
            middle_drag_pans: false,
            invert_horizontal_turn: false,
            invert_vertical_turn: false,
            look_at: None,
            gallery: None,
            gallery_view: GalleryView::Game,
            team: 1,
            model: None,
            parts: false,
            gallery_manifest: None,
            pose: rom_render::Activity::Idle,
            anim_time: None,
            load: None,
            autosave_minutes: DEFAULT_AUTOSAVE_MINUTES,
            no_chrome: false,
            host: None,
            remote_players: 1,
            connect: None,
            key: None,
            token: None,
            name: None,
            serve: false,
            bind: "127.0.0.1".into(),
            on_disconnect: DisconnectPolicy::default(),
            wait_seconds: 120,
            drop_in: false,
            open_world: false,
            seat_free_after: 30,
            admission: None,
            version: false,
            help: false,
        }
    }
}

impl Options {
    /// Sphere games include the universe unless a single planet was explicitly requested.
    pub fn uses_universe(&self) -> bool {
        !self.single_planet && (self.universe || self.sphere.is_some())
    }

    /// The content these options ask for, as the match core takes it.
    pub fn content_request(&self) -> rom_match::ContentRequest {
        rom_match::ContentRequest {
            style: self.style.clone(),
            factions: self.factions.clone(),
            players: self.players,
            seed: self.seed,
            map_size: self.map_size,
            home_size: self.sphere,
            start_placement: self.start_placement,
        }
    }

    /// The whole match these options set up (with a script's setup lines), as the match core
    /// builds it: the person plays player one unless `--watch`, every other player is a computer
    /// unless `--ai none`.
    pub fn match_settings(&self, script: rom_match::ScriptSetup) -> rom_match::MatchSettings {
        let map = if self.uses_universe() {
            rom_match::MapKind::Universe
        } else {
            match self.sphere.or(self.single_planet.then_some(192)) {
                Some(n) => rom_match::MapKind::Sphere(n),
                None => rom_match::MapKind::Flat,
            }
        };
        rom_match::MatchSettings {
            content: self.content_request(),
            map,
            age: self.age,
            script,
            ai: (!self.no_ai).then(|| self.ai.clone()),
            humans: if self.watch {
                Vec::new()
            } else {
                vec![crate::selection::PLAYER]
            },
            city_area: self.city_area,
            elimination: self.elimination,
            pace: self.pace,
            curfew: self.curfew.clone(),
            cooperative_building: self.cooperative_building,
            teams: self.teams.clone(),
            fixed_teams: !self.team_switching,
            open_world: false,
        }
    }
}

/// Parses the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    // The Sound options before task 133 (still read: older command lines), and the sliders
    // given by name, which win over what the old ones stand for.
    let mut old = crate::sound::OldVolumes::default();
    let mut sliders = crate::sound::Settings::default();
    let mut given = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            // Lets the launcher start a default game without reopening itself.
            "--run" => {}
            "--bench" => {
                let text = value("--bench")?;
                let seconds = text
                    .parse::<f64>()
                    .ok()
                    .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                    .ok_or_else(|| format!("--bench expects a positive number, got {text:?}"))?;
                options.bench_seconds = Some(seconds);
            }
            "--size" => options.size = parse_size(&value("--size")?)?,
            "--scale" => {
                let text = value("--scale")?;
                options.scale = text
                    .parse::<u32>()
                    .ok()
                    .filter(|scale| (50..=100).contains(scale))
                    .ok_or_else(|| format!("--scale expects 50 to 100, got {text:?}"))?;
            }
            "--screenshot" => options.screenshot = Some(PathBuf::from(value("--screenshot")?)),
            "--style" => options.style = Some(value("--style")?),
            "--start-placement" => {
                let text = value("--start-placement")?;
                options.start_placement =
                    Some(rom_mapgen::StartPlacement::parse(&text).ok_or_else(|| {
                        format!("--start-placement expects separate or together, got {text:?}")
                    })?);
            }
            "--city-area" => {
                let text = value("--city-area")?;
                options.city_area = rom_sim::CityArea::parse(&text)
                    .ok_or_else(|| format!("--city-area expects on or off, got {text:?}"))?;
            }
            "--gather-rate" => {
                let text = value("--gather-rate")?;
                options.pace.gather_rate = rom_sim::EconomyPace::parse_gather_rate(&text)
                    .ok_or_else(|| {
                        format!(
                            "--gather-rate expects {}, got {text:?}",
                            rom_sim::EconomyPace::gather_rate_choices()
                        )
                    })?;
            }
            "--research-speed" => {
                let text = value("--research-speed")?;
                options.pace.research_time = rom_sim::EconomyPace::parse_research_speed(&text)
                    .ok_or_else(|| {
                        format!(
                            "--research-speed expects {}, got {text:?}",
                            rom_sim::EconomyPace::research_speed_choices()
                        )
                    })?;
            }
            "--elimination" => {
                let text = value("--elimination")?;
                options.elimination = rom_sim::Elimination::parse(&text).ok_or_else(|| {
                    format!("--elimination expects conquest, capital or sudden_death, got {text:?}")
                })?;
            }
            "--cooperative-building" => {
                let text = value("--cooperative-building")?;
                options.cooperative_building = match text.trim().to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => {
                        return Err(format!(
                            "--cooperative-building expects on or off, got {text:?}"
                        ));
                    }
                };
            }
            "--team-switching" => {
                let text = value("--team-switching")?;
                options.team_switching = match text.trim().to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => {
                        return Err(format!("--team-switching expects on or off, got {text:?}"));
                    }
                };
            }
            "--teams" => {
                options.teams = rom_match::parse_teams(&value("--teams")?)
                    .map_err(|error| format!("--teams: {error}"))?;
            }
            "--curfew" => {
                options.curfew = rom_match::Roster::parse(&value("--curfew")?)
                    .map_err(|error| format!("--curfew: {error}"))?;
            }
            "--seed" => options.seed = number("--seed", &value("--seed")?)?,
            "--players" => {
                let players: u32 = number("--players", &value("--players")?)?;
                if players == 0 {
                    return Err("--players expects at least 1".into());
                }
                options.players = players;
            }
            "--factions" => {
                let keys: Vec<String> = value("--factions")?
                    .split(',')
                    .map(|key| key.trim().to_owned())
                    .collect();
                if keys.iter().any(String::is_empty) {
                    return Err("--factions expects keys separated by commas".into());
                }
                options.players = keys.len() as u32;
                options.factions = Some(keys);
            }
            "--ai" => {
                let text = value("--ai")?;
                options.no_ai = text == "none";
                options.ai = if options.no_ai {
                    Vec::new()
                } else {
                    text.split(',')
                        .map(|spec| crate::computer::Spec::parse(spec.trim()))
                        .collect::<Result<_, _>>()
                        .map_err(|e| format!("--ai: {e}"))?
                };
            }
            "--map-size" => options.map_size = parse_map_size(&value("--map-size")?)?,
            "--sphere" => {
                let text = value("--sphere")?;
                options.sphere = Some(
                    text.parse::<u32>()
                        .ok()
                        .filter(|n| (16..=512).contains(n))
                        .ok_or_else(|| format!("--sphere expects 16 to 512, got {text:?}"))?,
                );
            }
            "--orbit" => options.orbit = Some(parse_orbit(&value("--orbit")?)?),
            "--camera" => options.camera = Some(parse_camera(&value("--camera")?)?),
            "--boxes" => options.boxes = number("--boxes", &value("--boxes")?)?,
            "--demo" => options.demo = true,
            "--watch" => options.watch = true,
            "--event-log" => options.event_log = Some(PathBuf::from(value("--event-log")?)),
            "--record-video" => {
                options.record_video = Some(PathBuf::from(value("--record-video")?))
            }
            "--audio-record" => {
                options.audio_record = Some(PathBuf::from(value("--audio-record")?))
            }
            "--audio-silent" => options.audio_silent = true,
            "--autopilot" => {
                let text = value("--autopilot")?;
                options.autopilot = Some(
                    crate::computer::Spec::parse(text.trim())
                        .map_err(|e| format!("--autopilot: {e}"))?,
                );
            }
            "--autopilot-side" => {
                let text = value("--autopilot-side")?;
                options.autopilot_side =
                    Some(rom_sim::Side::parse(text.trim()).ok_or_else(|| {
                        format!("--autopilot-side expects good or evil, got {text:?}")
                    })?);
            }
            "--autopilot-city-spacing" => {
                let text = value("--autopilot-city-spacing")?;
                options.autopilot_city_spacing = Some(
                    text.trim()
                        .parse::<i64>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| {
                            format!(
                                "--autopilot-city-spacing expects a positive number of milli-tiles, got {text:?}"
                            )
                        })?,
                );
            }
            "--autopilot-city-spacing-strict" => options.autopilot_city_spacing_strict = true,
            "--autopilot-garrison-outside" => options.autopilot_showcase.garrison_outside = true,
            "--autopilot-walls" => options.autopilot_showcase.city_walls = true,
            "--autopilot-air-patrol" => options.autopilot_showcase.air_patrol = true,
            "--autopilot-sea-patrol" => options.autopilot_showcase.sea_patrol = true,
            "--no-camera-director" => options.no_camera_director = true,
            "--universe" => options.universe = true,
            "--single-planet" => options.single_planet = true,
            "--zoom-all" => options.zoom_all = true,
            "--zoom-out" => options.zoom_out = true,
            "--age" => {
                let text = value("--age")?;
                options.age = Some(
                    text.parse::<i64>()
                        .ok()
                        .filter(|n| *n >= 0)
                        .ok_or_else(|| format!("--age expects an age ordinal, got {text:?}"))?,
                );
            }
            "--view" => {
                let text = value("--view")?;
                let invalid = || format!("--view expects <level>[,home], got {text:?}");
                let (level, target) = text.split_once(',').unwrap_or((&text, "home"));
                if !target.eq_ignore_ascii_case("home") {
                    return Err(invalid());
                }
                options.view = Some(rom_render::Level::from_name(level).ok_or_else(invalid)?);
            }
            "--sun" => {
                let text = value("--sun")?;
                (options.sun_fixed, options.sun_midnight, options.sun_low) =
                    match text.to_ascii_lowercase().as_str() {
                        "orbit" => (false, false, false),
                        "fixed" => (true, false, false),
                        "low" => (true, false, true),
                        "night" | "midnight" => (true, true, false),
                        _ => {
                            return Err(format!(
                                "--sun expects orbit, fixed, low or midnight, got {text:?}"
                            ));
                        }
                    };
            }
            "--graticule" => {
                let text = value("--graticule")?;
                options.graticule = match text.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("--graticule expects on or off, got {text:?}")),
                };
            }
            "--detail" => {
                let text = value("--detail")?;
                options.detail = rom_render::Detail::parse(&text).ok_or_else(|| {
                    format!("--detail expects min, medium, max or ultra, got {text:?}")
                })?;
            }
            "--grass" => {
                let text = value("--grass")?;
                options.grass = match text.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("--grass expects on or off, got {text:?}")),
                };
            }
            "--mute" => options.mute = true,
            "--volume"
            | "--music-volume"
            | "--units-volume"
            | "--buildings-volume"
            | "--environment-volume"
            | "--announcements-volume" => {
                let flag = &arg[2..];
                sliders.set(flag, percent(&arg, value(&arg)?)?);
                given.push(flag.to_owned());
            }
            "--effects-volume" => {
                old.effects = Some(percent("--effects-volume", value("--effects-volume")?)?);
            }
            "--voice-volume" => {
                old.voice = Some(percent("--voice-volume", value("--voice-volume")?)?);
            }
            "--ambient-volume" => {
                old.ambient = Some(percent("--ambient-volume", value("--ambient-volume")?)?);
            }
            "--mute-unfocused" => {
                let text = value("--mute-unfocused")?;
                options.sound.mute_unfocused = match text.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("--mute-unfocused expects on or off, got {text:?}")),
                };
            }
            "--projectiles" => {
                let text = value("--projectiles")?;
                options.projectiles = match text.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("--projectiles expects on or off, got {text:?}")),
                };
            }
            "--clouds" => {
                let text = value("--clouds")?;
                options.climate.clouds = match text.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("--clouds expects on or off, got {text:?}")),
                };
            }
            "--seasons" => {
                let text = value("--seasons")?;
                let fixed = |season| (false, season);
                (options.climate.seasons, options.climate.fixed_season) =
                    match text.to_ascii_lowercase().as_str() {
                        "on" => (true, options.climate.fixed_season),
                        "off" => fixed(rom_render::climate::DEFAULT_FIXED_SEASON),
                        name => fixed(season_named(name).ok_or_else(|| {
                            format!(
                                "--seasons expects on, off, spring, summer, autumn or winter, \
                                 got {text:?}"
                            )
                        })?),
                    };
            }
            "--winter-lights" => {
                let text = value("--winter-lights")?;
                options.climate.winter_lights = match text.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("--winter-lights expects on or off, got {text:?}")),
                };
            }
            "--middle-drag" => {
                let text = value("--middle-drag")?;
                options.middle_drag_pans = match text.to_ascii_lowercase().as_str() {
                    "turn" => false,
                    "pan" => true,
                    _ => return Err(format!("--middle-drag expects turn or pan, got {text:?}")),
                };
            }
            "--invert-horizontal-turn" => options.invert_horizontal_turn = true,
            "--invert-vertical-turn" => options.invert_vertical_turn = true,
            "--look-at" => options.look_at = Some(parse_look_at(&value("--look-at")?)?),
            "--no-hud" => options.no_hud = true,
            "--no-chrome" => options.no_chrome = true,
            "--version" | "-V" => options.version = true,
            "--stats" => options.stats = true,
            "--hud-scale" => {
                let text = value("--hud-scale")?;
                options.hud_scale = Some(
                    text.parse::<u32>()
                        .ok()
                        .filter(|p| (25..=200).contains(p))
                        .ok_or_else(|| format!("--hud-scale expects 25 to 200, got {text:?}"))?,
                );
            }
            "--start-markers" => options.start_markers = true,
            "--script" => options.script = Some(PathBuf::from(value("--script")?)),
            "--speed" => {
                let text = value("--speed")?;
                options.speed_pct = text
                    .parse::<u32>()
                    .ok()
                    .filter(|speed| (1..=10_000).contains(speed))
                    .ok_or_else(|| format!("--speed expects 1 to 10000, got {text:?}"))?;
            }
            "--stress-units" => {
                options.stress_units = number("--stress-units", &value("--stress-units")?)?;
            }
            "--after" => {
                let text = value("--after")?;
                options.after_seconds = text
                    .parse::<f64>()
                    .ok()
                    .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
                    .ok_or_else(|| format!("--after expects seconds, got {text:?}"))?;
            }
            "--gallery" => options.gallery = Some(value("--gallery")?),
            "--gallery-view" => {
                let text = value("--gallery-view")?;
                options.gallery_view = GalleryView::from_name(&text).ok_or_else(|| {
                    format!("--gallery-view expects game, front, side, top or close, got {text:?}")
                })?;
            }
            "--team" => {
                let text = value("--team")?;
                options.team = text
                    .parse::<u8>()
                    .ok()
                    .filter(|t| (1..=8).contains(t))
                    .ok_or_else(|| format!("--team expects 1 to 8, got {text:?}"))?;
            }
            "--model" => options.model = Some(value("--model")?),
            "--parts" => options.parts = true,
            "--gallery-manifest" => {
                options.gallery_manifest = Some(PathBuf::from(value("--gallery-manifest")?));
            }
            "--pose" => {
                let text = value("--pose")?;
                options.pose = rom_render::Activity::from_name(&text).ok_or_else(|| {
                    format!("--pose expects idle, move, attack or work, got {text:?}")
                })?;
            }
            "--anim-time" => {
                let text = value("--anim-time")?;
                options.anim_time = Some(
                    text.parse::<f32>()
                        .ok()
                        .filter(|t| t.is_finite() && *t >= 0.0)
                        .ok_or_else(|| format!("--anim-time expects seconds, got {text:?}"))?,
                );
            }
            "--load" => options.load = Some(PathBuf::from(value("--load")?)),
            "--autosave" | "--autosave-minutes" => {
                options.autosave_minutes = number(&arg, &value(&arg)?)?;
            }
            "--host" => {
                let text = value("--host")?;
                options.host = Some(
                    text.parse::<u16>()
                        .ok()
                        .filter(|port| *port > 0)
                        .ok_or_else(|| {
                            format!("--host expects a port, 1 to 65535, got {text:?}")
                        })?,
                );
            }
            "--remote-players" => {
                let text = value("--remote-players")?;
                options.remote_players = text
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=rom_match::MAX_SEATS).contains(n))
                    .ok_or_else(|| {
                        format!(
                            "--remote-players expects 1 to {}, got {text:?}",
                            rom_match::MAX_SEATS
                        )
                    })?;
            }
            "--connect" => {
                let text = value("--connect")?;
                let rest = text
                    .strip_prefix("http://")
                    .or_else(|| text.strip_prefix("https://"))
                    .filter(|rest| !rest.is_empty() && !rest.starts_with('/'));
                if rest.is_none() || text.contains(char::is_whitespace) {
                    return Err(format!(
                        "--connect expects an http:// or https:// address, got {text:?}"
                    ));
                }
                options.connect = Some(text);
            }
            "--key" => options.key = Some(non_empty("--key", value("--key")?)?),
            "--token" => options.token = Some(non_empty("--token", value("--token")?)?),
            "--name" => options.name = Some(non_empty("--name", value("--name")?)?),
            "--serve" => options.serve = true,
            "--bind" => options.bind = non_empty("--bind", value("--bind")?)?,
            "--on-disconnect" => {
                let text = value("--on-disconnect")?;
                options.on_disconnect = DisconnectPolicy::from_name(&text).ok_or_else(|| {
                    format!(
                        "--on-disconnect expects pause-then-computer, idle or computer, got {text:?}"
                    )
                })?;
            }
            "--wait-seconds" => {
                let text = value("--wait-seconds")?;
                options.wait_seconds = text
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=86_400).contains(n))
                    .ok_or_else(|| format!("--wait-seconds expects 1 to 86400, got {text:?}"))?;
            }
            "--drop-in" => options.drop_in = true,
            "--open-world" => options.open_world = true,
            "--admission" => {
                let text = value("--admission")?;
                if !matches!(text.as_str(), "key" | "open" | "password") {
                    return Err(format!(
                        "--admission expects key, open or password, got {text:?}"
                    ));
                }
                options.admission = Some(text);
            }
            "--seat-free-after" => {
                let text = value("--seat-free-after")?;
                options.seat_free_after = text
                    .parse::<u32>()
                    .ok()
                    .filter(|n| (1..=10_080).contains(n))
                    .ok_or_else(|| {
                        format!("--seat-free-after expects 1 to 10080 game minutes, got {text:?}")
                    })?;
            }
            "-h" | "--help" => options.help = true,
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    old.migrate(&mut options.sound);
    for flag in &given {
        if let Some(percent) = sliders.get(flag) {
            options.sound.set(flag, percent);
        }
    }
    if options.single_planet && options.universe {
        return Err("--single-planet and --universe are mutually exclusive".into());
    }
    if options.uses_universe() && options.sphere.is_some_and(|n| n < 64) {
        return Err("universe home planets require --sphere 64 to 512; use --single-planet for smaller spheres".into());
    }
    if options.connect.is_some() && (options.serve || options.host.is_some()) {
        return Err(
            "--connect joins a server; it cannot be combined with --host or --serve".into(),
        );
    }
    // Neither key nor token joins an open (or password) server (task 263).
    Ok(options)
}

/// The arguments that decide which map and match a save was made from, in the order given:
/// what a save keeps so loading can regenerate the same terrain, planets and looks. Window,
/// camera and automation options are left out.
pub fn match_arguments(arguments: &[String]) -> Vec<String> {
    const WITH_VALUE: [&str; 18] = [
        "--style",
        "--start-placement",
        "--city-area",
        "--elimination",
        "--gather-rate",
        "--research-speed",
        "--curfew",
        "--cooperative-building",
        "--teams",
        "--team-switching",
        "--seed",
        "--players",
        "--factions",
        "--ai",
        "--map-size",
        "--sphere",
        "--age",
        "--sun",
    ];
    const FLAGS: [&str; 3] = ["--single-planet", "--universe", "--watch"];
    let mut kept = Vec::new();
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        if WITH_VALUE.contains(&argument.as_str()) {
            if let Some(value) = rest.next() {
                kept.extend([argument.clone(), value.clone()]);
            }
        } else if FLAGS.contains(&argument.as_str()) {
            kept.push(argument.clone());
        } else if !argument.starts_with("--") {
            continue;
        } else if ![
            "--run",
            "--demo",
            "--stats",
            "--no-hud",
            "--no-chrome",
            "--version",
            "--zoom-out",
            "--zoom-all",
            "--invert-horizontal-turn",
            "--invert-vertical-turn",
            "--start-markers",
            "--parts",
            "--serve",
            "--drop-in",
            "--open-world",
            "--mute",
            "--help",
            "-h",
        ]
        .contains(&argument.as_str())
        {
            // Every other option takes a value: skip it.
            rest.next();
        }
    }
    kept
}

fn non_empty(name: &str, text: String) -> Result<String, String> {
    if text.trim().is_empty() {
        Err(format!("{name} expects a value, not an empty one"))
    } else {
        Ok(text)
    }
}

/// A volume: a whole percent from 0 to 100.
fn percent(name: &str, text: String) -> Result<u32, String> {
    match text.trim().parse::<u32>() {
        Ok(p) if p <= 100 => Ok(p),
        _ => Err(format!(
            "{name} expects a percent from 0 to 100, got {text:?}"
        )),
    }
}

fn number<T: std::str::FromStr>(name: &str, text: &str) -> Result<T, String> {
    text.parse()
        .map_err(|_| format!("{name} expects a whole number, got {text:?}"))
}

fn parse_map_size(text: &str) -> Result<(u32, u32), String> {
    let invalid = || format!("--map-size expects <width>x<height>, got {text:?}");
    let (width, height) = text.split_once(['x', 'X']).ok_or_else(invalid)?;
    let extent = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(invalid)
    };
    Ok((extent(width)?, extent(height)?))
}

fn parse_camera(text: &str) -> Result<[f32; 5], String> {
    let invalid = || format!("--camera expects x,y,distance,yaw_deg,pitch_deg, got {text:?}");
    let parts: Vec<f32> = text
        .split(',')
        .map(|part| part.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()
        .ok_or_else(invalid)?;
    parts.try_into().map_err(|_| invalid())
}

/// The share of the year at the middle of a northern season named in `--seasons`.
pub fn season_named(name: &str) -> Option<f32> {
    match name {
        "spring" => Some(0.125),
        "summer" => Some(0.375),
        "autumn" => Some(0.625),
        "winter" => Some(0.875),
        _ => None,
    }
}

fn parse_orbit(text: &str) -> Result<[f32; 4], String> {
    let invalid = || format!("--orbit expects lon_deg,lat_deg,distance,heading_deg, got {text:?}");
    let parts: Vec<f32> = text
        .split(',')
        .map(|part| part.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()
        .ok_or_else(invalid)?;
    let [lon, lat, distance, heading]: [f32; 4] = parts.try_into().map_err(|_| invalid())?;
    if !(-90.0..=90.0).contains(&lat) || distance <= 0.0 {
        return Err(invalid());
    }
    Ok([lon, lat, distance, heading])
}

/// Where `--look-at` puts the camera.
#[derive(Clone, Debug, PartialEq)]
pub struct LookAt {
    /// Key of the terrain looked at.
    pub terrain: String,
    /// Key of a terrain that must lie near it, in view.
    pub near: Option<String>,
    /// Camera distance in tiles.
    pub distance: f32,
}

fn parse_look_at(text: &str) -> Result<LookAt, String> {
    let invalid = || format!("--look-at expects <terrain>[+<terrain>][,<distance>], got {text:?}");
    let (keys, distance) = match text.split_once(',') {
        Some((keys, distance)) => (
            keys,
            distance
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|d| d.is_finite() && *d > 0.0)
                .ok_or_else(invalid)?,
        ),
        None => (text, rom_render::MIN_DISTANCE),
    };
    let (terrain, near) = match keys.split_once('+') {
        Some((a, b)) => (a.trim(), Some(b.trim().to_owned())),
        None => (keys.trim(), None),
    };
    if terrain.is_empty() || near.as_deref() == Some("") {
        return Err(invalid());
    }
    Ok(LookAt {
        terrain: terrain.to_owned(),
        near,
        distance,
    })
}

fn parse_size(text: &str) -> Result<(u32, u32), String> {
    let invalid = || format!("--size expects <width>x<height>, got {text:?}");
    let (width, height) = text.split_once(['x', 'X']).ok_or_else(invalid)?;
    let extent = |part: &str| {
        part.parse::<u32>()
            .ok()
            .filter(|value| (1..=16_384).contains(value))
            .ok_or_else(invalid)
    };
    Ok((extent(width)?, extent(height)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    #[test]
    fn parses_network_options() {
        let host = parse(args(&[
            "--host",
            "7401",
            "--remote-players",
            "3",
            "--on-disconnect",
            "idle",
            "--wait-seconds",
            "30",
            "--bind",
            "0.0.0.0",
            "--autosave-minutes",
            "9",
        ]))
        .unwrap();
        assert_eq!(host.host, Some(7401));
        assert_eq!(host.remote_players, 3);
        assert_eq!(host.on_disconnect, DisconnectPolicy::Idle);
        assert_eq!((host.wait_seconds, host.autosave_minutes), (30, 9));
        assert_eq!(host.bind, "0.0.0.0");
        let join = parse(args(&[
            "--connect",
            "https://play.example.org/ascension/",
            "--key",
            "k-1",
            "--name",
            "Ana",
        ]))
        .unwrap();
        assert_eq!(
            join.connect.as_deref(),
            Some("https://play.example.org/ascension/")
        );
        assert_eq!(
            (join.key.as_deref(), join.name.as_deref()),
            (Some("k-1"), Some("Ana"))
        );
        let rejoin = parse(args(&[
            "--connect",
            "http://127.0.0.1:7400/",
            "--token",
            "t",
        ]))
        .unwrap();
        assert_eq!(rejoin.token.as_deref(), Some("t"));
        assert!(parse(args(&["--serve", "--host", "7400"])).unwrap().serve);
        // Task 238: a drop-in server and how long before an away person's seat may be freed.
        let drop_in = parse(args(&["--serve", "--drop-in", "--seat-free-after", "45"])).unwrap();
        assert!(drop_in.drop_in && drop_in.seat_free_after == 45);
        // Task 260: an open world.
        assert!(
            parse(args(&["--serve", "--open-world"]))
                .unwrap()
                .open_world
        );
        assert!(!parse(args(&[])).unwrap().open_world);
        // Task 263: keyless joins and the admission of a served match.
        let open = parse(args(&[
            "--connect",
            "http://127.0.0.1:7400/",
            "--name",
            "Bo",
        ]))
        .unwrap();
        assert!(open.key.is_none() && open.token.is_none());
        assert_eq!(
            parse(args(&["--serve", "--admission", "password"]))
                .unwrap()
                .admission
                .as_deref(),
            Some("password")
        );
        assert!(parse(args(&["--admission", "free"])).is_err());
        assert_eq!(parse(args(&[])).unwrap().admission, None);
        assert_eq!(parse(args(&[])).unwrap().seat_free_after, 30);
        assert!(parse(args(&["--seat-free-after", "0"])).is_err());
        let defaults = Options::default();
        assert_eq!(
            (
                defaults.host,
                defaults.remote_players,
                defaults.serve,
                defaults.bind.as_str()
            ),
            (None, 1, false, "127.0.0.1")
        );
        assert_eq!(defaults.on_disconnect, DisconnectPolicy::PauseThenComputer);
        assert_eq!(defaults.wait_seconds, 120);
    }

    #[test]
    fn rejects_bad_network_options() {
        for bad in [
            &["--host", "0"][..],
            &["--host", "70000"],
            &["--remote-players", "0"],
            &["--remote-players", "65"],
            &["--connect", "ws://x/", "--key", "k"],
            &["--connect", "play.example.org", "--key", "k"],
            &["--connect", "http://", "--key", "k"],
            &["--connect", "http://x", "--key", ""],
            &["--connect", "http://x", "--key", "k", "--serve"],
            &["--connect", "http://x", "--key", "k", "--host", "7400"],
            &["--on-disconnect", "ignore"],
            &["--wait-seconds", "0"],
            &["--bind", ""],
        ] {
            assert!(parse(args(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn parses_bench_size_and_scale() {
        let options = parse(args(&[
            "--bench",
            "10",
            "--size",
            "1920x1080",
            "--scale",
            "50",
        ]))
        .expect("valid arguments");
        assert_eq!(options.bench_seconds, Some(10.0));
        assert_eq!(options.size, (1920, 1080));
        assert_eq!(options.scale, 50);
    }

    #[test]
    fn parses_map_and_screenshot_options() {
        let options = parse(args(&[
            "--style",
            "map.many_worlds",
            "--seed",
            "7",
            "--players",
            "2",
            "--map-size",
            "384x192",
            "--screenshot",
            "out.png",
            "--camera",
            "192,96,420,0,70",
            "--boxes",
            "100",
        ]))
        .expect("valid arguments");
        assert_eq!(options.style.as_deref(), Some("map.many_worlds"));
        assert_eq!((options.seed, options.players), (7, 2));
        assert_eq!(options.map_size, (384, 192));
        assert_eq!(options.camera, Some([192.0, 96.0, 420.0, 0.0, 70.0]));
        assert_eq!(options.boxes, 100);
        assert_eq!(options.screenshot, Some(PathBuf::from("out.png")));
        assert!(parse(args(&["--camera", "1,2,3"])).is_err());
        assert!(parse(args(&["--map-size", "0x5"])).is_err());
        assert!(parse(args(&["--players", "0"])).is_err());
    }

    #[test]
    fn parses_sphere_and_orbit_options() {
        let o = parse(args(&["--sphere", "192", "--orbit", "0,10,12,30"])).unwrap();
        assert_eq!(o.sphere, Some(192));
        assert!(o.uses_universe());
        assert_eq!(o.orbit, Some([0.0, 10.0, 12.0, 30.0]));
        assert_eq!(parse(args(&[])).unwrap().sphere, None);
        for bad in [["--sphere", "8"], ["--sphere", "x"], ["--orbit", "1,2,3"]] {
            assert!(parse(args(&bad)).is_err(), "{bad:?}");
        }
        assert!(parse(args(&["--orbit", "0,95,12,0"])).is_err());
    }

    #[test]
    fn single_planet_preserves_the_old_sphere_mode() {
        let o = parse(args(&["--sphere", "24", "--single-planet"])).unwrap();
        assert_eq!(o.sphere, Some(24));
        assert!(!o.uses_universe());
        assert!(!parse(args(&["--single-planet"])).unwrap().uses_universe());
        assert!(parse(args(&["--sphere", "24"])).is_err());
        assert!(parse(args(&["--universe", "--single-planet"])).is_err());
        assert!(parse(args(&["--single-planet", "--universe"])).is_err());
        assert!(
            parse(args(&["--universe", "--sphere", "256"]))
                .unwrap()
                .uses_universe()
        );
    }

    #[test]
    fn parses_universe_options() {
        let o = parse(args(&["--universe", "--zoom-all", "--view", "system,home"])).unwrap();
        assert!(o.universe && o.zoom_all);
        assert_eq!(o.view, Some(rom_render::Level::System));
        let o = parse(args(&["--view", "starmap"])).unwrap();
        assert_eq!(o.view, Some(rom_render::Level::Galaxy));
        for (name, level) in [
            ("cluster", rom_render::Level::Cluster),
            ("quadrant", rom_render::Level::Quadrant),
            ("galaxy", rom_render::Level::Galaxy),
        ] {
            assert_eq!(parse(args(&["--view", name])).unwrap().view, Some(level));
        }
        assert!(parse(args(&["--view", "moon"])).is_err());
        assert!(parse(args(&["--view", "globe,away"])).is_err());
    }

    #[test]
    fn parses_sun_and_graticule_options() {
        let defaults = parse(args(&[])).unwrap();
        assert!(!defaults.sun_fixed && defaults.graticule);
        let o = parse(args(&["--sun", "fixed", "--graticule", "off"])).unwrap();
        assert!(o.sun_fixed && !o.graticule);
        assert!(!o.sun_midnight);
        let o = parse(args(&["--sun", "orbit", "--graticule", "on"])).unwrap();
        assert!(!o.sun_fixed && o.graticule);
        let o = parse(args(&["--sun", "night"])).unwrap();
        assert!(o.sun_fixed && o.sun_midnight);
        assert_eq!(parse(args(&["--sun", "midnight"])).unwrap(), o);
        let low = parse(args(&["--sun", "low"])).unwrap();
        assert!(low.sun_fixed && low.sun_low && !low.sun_midnight);
        let o = parse(args(&[
            "--middle-drag",
            "pan",
            "--invert-horizontal-turn",
            "--invert-vertical-turn",
        ]))
        .unwrap();
        assert!(o.middle_drag_pans && o.invert_horizontal_turn && o.invert_vertical_turn);
        assert!(!defaults.middle_drag_pans && !defaults.invert_horizontal_turn);
        assert!(
            !parse(args(&["--middle-drag", "turn"]))
                .unwrap()
                .middle_drag_pans
        );
        for bad in [
            ["--sun", "still"],
            ["--graticule", "maybe"],
            ["--middle-drag", "spin"],
        ] {
            assert!(parse(args(&bad)).is_err(), "{bad:?}");
        }
        assert!(USAGE.contains("--sun") && USAGE.contains("--graticule"));
        assert!(defaults.grass && !parse(args(&["--grass", "off"])).unwrap().grass);
        assert!(parse(args(&["--grass", "On"])).unwrap().grass);
        assert!(parse(args(&["--grass", "maybe"])).is_err());
        assert_eq!(defaults.detail, rom_render::Detail::Medium);
        for level in rom_render::Detail::ALL {
            assert_eq!(
                parse(args(&["--detail", level.name()])).unwrap().detail,
                level
            );
        }
        assert!(parse(args(&["--detail", "high"])).is_err());
        assert!(USAGE.contains("--detail <min|medium|max|ultra>"));
        assert!(defaults.projectiles);
        assert!(!parse(args(&["--projectiles", "off"])).unwrap().projectiles);
        assert!(parse(args(&["--projectiles", "maybe"])).is_err());
        // The climate's settings (task 222): all on by default.
        assert_eq!(defaults.climate, rom_render::ClimateSettings::default());
        let off = parse(args(&[
            "--clouds",
            "off",
            "--seasons",
            "winter",
            "--winter-lights",
            "off",
        ]))
        .unwrap()
        .climate;
        assert!(!off.clouds && !off.seasons && !off.winter_lights);
        assert_eq!(off.fixed_season, 0.875);
        let still = parse(args(&["--seasons", "off"])).unwrap().climate;
        assert!(!still.seasons);
        assert_eq!(
            still.fixed_season,
            rom_render::climate::DEFAULT_FIXED_SEASON
        );
        for bad in [
            ["--clouds", "maybe"],
            ["--seasons", "monsoon"],
            ["--winter-lights", "x"],
        ] {
            assert!(parse(args(&bad)).is_err(), "{bad:?}");
        }
        assert!(USAGE.contains("--seasons <on|off|spring|summer|autumn|winter>"));
    }

    #[test]
    fn parses_factions() {
        let o = parse(args(&["--factions", "nation.romans,nation.ashscale"])).unwrap();
        assert_eq!(o.players, 2);
        assert_eq!(
            o.factions,
            Some(vec![
                "nation.romans".to_owned(),
                "nation.ashscale".to_owned()
            ])
        );
        assert!(parse(args(&["--factions", "a,,b"])).is_err());
    }

    #[test]
    fn parses_the_autopilot() {
        assert_eq!(parse(args(&[])).unwrap().autopilot, None);
        let o = parse(args(&["--autopilot", "builder:easiest"])).unwrap();
        assert_eq!(o.autopilot.unwrap().to_string(), "builder:easiest");
        let o = parse(args(&["--autopilot", "balanced"])).unwrap();
        assert_eq!(o.autopilot.unwrap().to_string(), "balanced:moderate");
        assert!(parse(args(&["--autopilot", "a:b:c"])).is_err());
        assert!(parse(args(&["--autopilot"])).is_err());
        assert_eq!(parse(args(&[])).unwrap().autopilot_side, None);
        let o = parse(args(&["--autopilot-side", "evil"])).unwrap();
        assert_eq!(o.autopilot_side, Some(rom_sim::Side::Evil));
        assert!(parse(args(&["--autopilot-side", "neutral"])).is_err());
        let o = parse(args(&[])).unwrap();
        assert_eq!(o.autopilot_city_spacing, None);
        assert!(!o.autopilot_city_spacing_strict);
        let o = parse(args(&[
            "--autopilot-city-spacing",
            "80000",
            "--autopilot-city-spacing-strict",
        ]))
        .unwrap();
        assert_eq!(o.autopilot_city_spacing, Some(80_000));
        assert!(o.autopilot_city_spacing_strict);
        assert!(parse(args(&["--autopilot-city-spacing", "0"])).is_err());
        assert!(parse(args(&["--autopilot-city-spacing", "far"])).is_err());
        assert!(parse(args(&["--autopilot-city-spacing"])).is_err());
        // The movie's options (task 248), off unless given.
        let o = parse(args(&[])).unwrap();
        assert_eq!(o.autopilot_showcase, crate::autopilot::Showcase::default());
        assert!(!o.no_camera_director);
        let o = parse(args(&[
            "--autopilot-garrison-outside",
            "--autopilot-walls",
            "--autopilot-air-patrol",
            "--autopilot-sea-patrol",
            "--no-camera-director",
        ]))
        .unwrap();
        assert_eq!(
            o.autopilot_showcase,
            crate::autopilot::Showcase {
                garrison_outside: true,
                city_walls: true,
                air_patrol: true,
                sea_patrol: true,
            }
        );
        assert!(o.no_camera_director);
        let o = parse(args(&["--autopilot-walls"])).unwrap();
        assert!(o.autopilot_showcase.city_walls && !o.autopilot_showcase.garrison_outside);
    }

    #[test]
    fn parses_computer_players() {
        let o = parse(args(&["--ai", "builder:tough, rusher"])).unwrap();
        assert_eq!(
            o.ai.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            ["builder:tough", "rusher:moderate"]
        );
        assert!(!o.no_ai);
        let o = parse(args(&["--ai", "none"])).unwrap();
        assert!(o.no_ai && o.ai.is_empty());
        assert!(parse(args(&["--watch"])).unwrap().watch);
        assert!(parse(args(&["--ai", "a::b"])).is_err());
        assert!(parse(args(&["--ai", "a,,b"])).is_err());
    }

    #[test]
    fn parses_simulation_options() {
        let options = parse(args(&[
            "--demo",
            "--speed",
            "250",
            "--stress-units",
            "5000",
            "--after",
            "20",
        ]))
        .expect("valid arguments");
        assert!(options.demo);
        assert_eq!(options.speed_pct, 250);
        assert_eq!(options.stress_units, 5000);
        assert_eq!(options.after_seconds, 20.0);
        assert!(parse(args(&["--speed", "0"])).is_err());
        assert!(parse(args(&["--after", "-1"])).is_err());
    }

    #[test]
    fn parses_hud_options() {
        let o = parse(args(&["--no-hud", "--hud-scale", "85", "--stats"])).unwrap();
        assert!(o.no_hud && o.stats);
        assert!(!o.no_chrome && !o.version);
        assert!(parse(args(&["--no-chrome"])).unwrap().no_chrome);
        let defaults = parse(args(&[])).unwrap();
        assert!(!defaults.mute);
        assert_eq!(defaults.sound, crate::sound::Settings::default());
        let sound = parse(args(&[
            "--mute",
            "--volume",
            "40",
            "--music-volume",
            "10",
            "--units-volume",
            "0",
            "--buildings-volume",
            "100",
            "--environment-volume",
            "75",
            "--announcements-volume",
            "60",
            "--mute-unfocused",
            "off",
        ]))
        .unwrap();
        assert!(sound.mute);
        assert_eq!(
            sound.sound,
            crate::sound::Settings {
                master: 40,
                music: 10,
                units: 0,
                buildings: 100,
                environment: 75,
                announcements: 60,
                mute_unfocused: false,
            }
        );
        // The options before task 133 still parse, as the categories they stand for; a
        // category given by name wins, wherever it stands.
        let old = parse(args(&[
            "--units-volume",
            "90",
            "--effects-volume",
            "50",
            "--voice-volume",
            "80",
            "--ambient-volume",
            "30",
        ]))
        .unwrap();
        assert_eq!(
            (old.sound.units, old.sound.buildings, old.sound.environment),
            (90, 50, 30)
        );
        assert_eq!((old.sound.music, old.sound.announcements), (100, 100));
        assert!(parse(args(&["--volume", "101"])).is_err());
        assert!(parse(args(&["--voice-volume", "loud"])).is_err());
        assert!(parse(args(&["--music-volume", "-1"])).is_err());
        assert!(parse(args(&["--mute-unfocused", "maybe"])).is_err());
        assert_eq!(
            match_arguments(&args(&["--mute", "--seed", "3", "--volume", "20"])),
            args(&["--seed", "3"])
        );
        assert!(parse(args(&["--version"])).unwrap().version);
        assert_eq!(
            window_title(),
            format!("Ascension — Rise of Man {}", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(o.hud_scale, Some(85));
        for value in ["0", "201", "bad"] {
            assert!(parse(args(&["--hud-scale", value])).is_err());
        }
    }

    #[test]
    fn parses_the_script_option() {
        let o = parse(args(&["--script", "demo.txt"])).unwrap();
        assert_eq!(o.script, Some(PathBuf::from("demo.txt")));
        assert!(parse(args(&["--script"])).is_err());
        // Public since task 112: the launcher offers setup scripts.
        assert!(USAGE.contains("--script <file>"));
    }

    #[test]
    fn parses_the_look_at_option() {
        let o = parse(args(&["--look-at", "ter.forest+ter.mountain,14"])).unwrap();
        assert_eq!(
            o.look_at,
            Some(LookAt {
                terrain: "ter.forest".into(),
                near: Some("ter.mountain".into()),
                distance: 14.0,
            })
        );
        let o = parse(args(&["--look-at", "ter.forest"])).unwrap();
        let look = o.look_at.unwrap();
        assert_eq!((look.near, look.distance), (None, rom_render::MIN_DISTANCE));
        assert!(parse(args(&["--look-at", "ter.forest,-3"])).is_err());
        assert!(parse(args(&["--look-at", "ter.forest+"])).is_err());
    }

    #[test]
    fn parses_the_review_options() {
        let options = parse(args(&[
            "--gallery",
            "ancient",
            "--gallery-view",
            "side",
            "--team",
            "3",
            "--gallery-manifest",
            "m.json",
        ]))
        .unwrap();
        assert_eq!(options.gallery.as_deref(), Some("ancient"));
        assert_eq!(options.gallery_view, GalleryView::Side);
        assert_eq!(options.team, 3);
        assert_eq!(options.gallery_manifest, Some(PathBuf::from("m.json")));
        let options = parse(args(&["--model", "bld.city@ancient", "--parts"])).unwrap();
        assert_eq!(options.model.as_deref(), Some("bld.city@ancient"));
        assert!(options.parts);
        assert_eq!(options.pose, rom_render::Activity::Idle);
        assert_eq!(options.anim_time, None);
        let options = parse(args(&["--pose", "attack", "--anim-time", "0.25"])).unwrap();
        assert_eq!(options.pose, rom_render::Activity::Attack);
        assert_eq!(options.anim_time, Some(0.25));
        assert!(parse(args(&["--pose", "dance"])).is_err());
        assert!(parse(args(&["--anim-time", "-1"])).is_err());
        assert!(parse(args(&["--team", "9"])).is_err());
        assert!(parse(args(&["--gallery-view", "under"])).is_err());
    }

    #[test]
    fn defaults_without_arguments() {
        assert_eq!(parse(args(&[])), Ok(Options::default()));
    }

    #[test]
    fn start_placement_parses_and_is_kept_in_a_save() {
        use rom_mapgen::StartPlacement;
        assert_eq!(parse(args(&[])).unwrap().start_placement, None);
        let o = parse(args(&["--start-placement", "together"])).unwrap();
        assert_eq!(o.start_placement, Some(StartPlacement::Together));
        assert!(parse(args(&["--start-placement", "close"])).is_err());
        let given = args(&["--start-placement", "together", "--stats", "--seed", "3"]);
        assert_eq!(
            match_arguments(&given),
            ["--start-placement", "together", "--seed", "3"]
        );
    }

    /// Task 158: the city area option parses, defaults to on and is kept with the match.
    #[test]
    fn city_area_parses_and_reaches_the_match() {
        use rom_sim::CityArea;
        assert_eq!(
            parse(args(&[])).unwrap().city_area,
            CityArea::LimitsBuilding
        );
        let off = parse(args(&["--city-area", "off"])).unwrap();
        assert_eq!(off.city_area, CityArea::Free);
        assert_eq!(
            off.match_settings(rom_match::ScriptSetup::default())
                .city_area,
            CityArea::Free
        );
        assert_eq!(
            parse(args(&["--city-area", "on"])).unwrap().city_area,
            CityArea::LimitsBuilding
        );
        assert!(parse(args(&["--city-area", "maybe"])).is_err());
        assert_eq!(
            match_arguments(&args(&["--city-area", "off", "--stats"])),
            ["--city-area", "off"]
        );
    }

    /// Task 184: the curfew roster parses, is empty by default, reaches the match and is kept
    /// with a save's arguments; a bad roster is refused with its reason.
    #[test]
    fn the_curfew_roster_parses_and_reaches_the_match() {
        assert!(parse(args(&[])).unwrap().curfew.is_empty());
        let night = parse(args(&[
            "--curfew",
            "Mon-Fri 22:00-07:00; sat,sun 00:00-10:00",
        ]))
        .unwrap();
        assert_eq!(
            night
                .match_settings(rom_match::ScriptSetup::default())
                .curfew
                .text(),
            "mon-fri 22:00-07:00; sat,sun 00:00-10:00"
        );
        let error = parse(args(&["--curfew", "mon 25:00-07:00"])).unwrap_err();
        assert!(error.starts_with("--curfew: curfew roster"), "{error}");
        assert_eq!(
            match_arguments(&args(&["--curfew", "tue 22:00-07:00", "--stats"])),
            ["--curfew", "tue 22:00-07:00"]
        );
    }

    /// Task 192: cooperative building parses, is off by default, reaches the match and is kept
    /// with a save's arguments; a saved match continues with it.
    #[test]
    fn cooperative_building_parses_and_reaches_the_match() {
        assert!(!parse(args(&[])).unwrap().cooperative_building);
        assert!(parse(args(&["--cooperative-building", "maybe"])).is_err());
        // Every edition starts a match with it (docs/editions.md).
        let settings = parse(args(&["--cooperative-building", "on"]))
            .unwrap()
            .match_settings(rom_match::ScriptSetup::default());
        assert!(settings.cooperative_building);
        let saved = parse(args(&[
            "--load",
            "match.db",
            "--cooperative-building",
            "on",
        ]));
        assert!(saved.unwrap().cooperative_building);
        assert_eq!(
            match_arguments(&args(&["--cooperative-building", "on", "--stats"])),
            ["--cooperative-building", "on"]
        );
    }

    /// Task 196: team switching is on by default, `off` fixes the teams for the match, and the
    /// option is kept with a save's arguments.
    #[test]
    fn team_switching_parses_and_reaches_the_match() {
        assert!(parse(args(&[])).unwrap().team_switching);
        assert!(parse(args(&["--team-switching", "maybe"])).is_err());
        let settings = parse(args(&[]))
            .unwrap()
            .match_settings(rom_match::ScriptSetup::default());
        assert!(!settings.fixed_teams);
        let settings = parse(args(&["--team-switching", "off"]))
            .unwrap()
            .match_settings(rom_match::ScriptSetup::default());
        assert!(settings.fixed_teams);
        assert_eq!(
            match_arguments(&args(&["--team-switching", "off", "--stats"])),
            ["--team-switching", "off"]
        );
    }

    /// Task 195: the teams parse, are none by default, reach the match and are kept with a save's
    /// arguments; a team out of range is refused.
    #[test]
    fn teams_parse_and_reach_the_match() {
        assert!(parse(args(&[])).unwrap().teams.is_empty());
        let options = parse(args(&["--teams", "1,2,-,2"])).unwrap();
        assert_eq!(options.teams, [1, 2, 0, 2]);
        let settings = options.match_settings(rom_match::ScriptSetup::default());
        assert_eq!(settings.teams, [1, 2, 0, 2]);
        assert!(parse(args(&["--teams", "1,5"])).is_err());
        assert_eq!(
            match_arguments(&args(&["--teams", "1,1", "--stats"])),
            ["--teams", "1,1"]
        );
    }

    /// Task 159: the economy pace parses, defaults to 100 % and is kept with the match; values
    /// outside the lists are refused.
    #[test]
    fn the_economy_pace_parses_and_reaches_the_match() {
        use rom_sim::EconomyPace;
        assert_eq!(parse(args(&[])).unwrap().pace, EconomyPace::default());
        let slow = parse(args(&["--gather-rate", "10", "--research-speed", "25"])).unwrap();
        let pace = EconomyPace {
            gather_rate: 10,
            research_time: 400,
        };
        assert_eq!(slow.pace, pace);
        assert_eq!(
            slow.match_settings(rom_match::ScriptSetup::default()).pace,
            pace
        );
        assert!(parse(args(&["--gather-rate", "30"])).is_err());
        assert!(parse(args(&["--gather-rate", "0"])).is_err());
        assert!(parse(args(&["--research-speed", "400"])).is_err());
        assert!(parse(args(&["--research-speed", "30"])).is_err());
        assert!(parse(args(&["--research-time", "400"])).is_err());
        assert_eq!(
            parse(args(&["--research-speed", "1000"]))
                .unwrap()
                .pace
                .research_time,
            10
        );
        // Task 183: 1 % gathering and 1 % research speed (a research time of 10 000 %).
        assert_eq!(
            parse(args(&["--gather-rate", "1", "--research-speed", "1"]))
                .unwrap()
                .pace,
            EconomyPace {
                gather_rate: 1,
                research_time: 10_000,
            }
        );
        assert_eq!(
            match_arguments(&args(&[
                "--gather-rate",
                "2",
                "--stats",
                "--research-speed",
                "5"
            ])),
            ["--gather-rate", "2", "--research-speed", "5"]
        );
    }

    #[test]
    fn rejects_bad_values() {
        assert!(parse(args(&["--bench", "0"])).is_err());
        assert!(parse(args(&["--size", "1920"])).is_err());
        assert!(parse(args(&["--scale", "40"])).is_err());
        assert!(parse(args(&["--bench"])).is_err());
        assert!(parse(args(&["--fast"])).is_err());
    }

    #[test]
    fn a_save_keeps_only_the_arguments_that_make_the_map() {
        let given: Vec<String> = [
            "--seed",
            "9",
            "--size",
            "900x600",
            "--stats",
            "--sphere",
            "128",
            "--universe",
            "--ai",
            "builder:tough",
            "--screenshot",
            "a.png",
            "--after",
            "2",
            "--watch",
        ]
        .map(String::from)
        .into();
        assert_eq!(
            match_arguments(&given),
            [
                "--seed",
                "9",
                "--sphere",
                "128",
                "--universe",
                "--ai",
                "builder:tough",
                "--watch"
            ]
        );
        let o = parse(args(&["--load", "x.rom", "--autosave", "0"])).unwrap();
        assert_eq!(o.load, Some(PathBuf::from("x.rom")));
        assert_eq!(o.autosave_minutes, 0);
        assert_eq!(
            parse(args(&[])).unwrap().autosave_minutes,
            DEFAULT_AUTOSAVE_MINUTES
        );
    }
}
