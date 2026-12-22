// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Render the game world and match interface.
//!
//! Every raylib object lives on the render thread started by [`RenderWorker`].
//! Other threads talk to it only through the cloneable [`RenderBridge`]: they
//! publish the layout, render scale, camera and input, and take the newest
//! [`Frame`] from a one-slot mailbox. The terrain is described by a plain
//! [`TerrainScene`], published once and meshed on the render thread; a sphere planet is described by
//! a [`PlanetScene`], drawn as a globe with an [`OrbitCamera`]. Entities arrive as plain
//! [`EntitySnapshot`]s; the render thread keeps the last two and interpolates between them.

mod aim;
mod bars;
mod beacon;
mod camera;
mod capitals;
pub mod climate;
pub mod cockpit;
mod controlled;
pub mod direct;
mod ear;
mod entities;
pub mod extension;
pub mod features;
pub mod galaxy;
mod globe;
mod gpu_census;
pub mod grass;
pub mod graticule;
pub mod hud;
pub mod hud_atlas;
mod hud_gpu;
pub mod hud_icons;
pub mod hud_layout;
pub mod hud_minimap;
pub mod hud_model;
pub mod hud_preview;
pub mod hud_text;
mod instancing;
pub mod layers;
pub mod looks;
mod mailbox;
mod materials;
mod orbit;
mod overlay;
pub mod pick;
mod pixels;
mod pod_pose;
pub mod pointer;
pub mod projectiles;
mod readback;
mod response;
pub mod review;
mod scene;
pub mod shadow;
mod sites;
pub mod sky;
pub mod space;
mod stains;
mod stats;
pub mod sun;
mod terrain;
pub mod universe;
pub mod vision;
mod worker;
pub mod world_data;
pub mod zoom;

pub use rom_kit::{kit, models, pods, rig};

/// The raylib this crate draws with, for a render extension's own GPU objects (task 199).
pub use raylib;
/// The climate model the renderer draws from (task 222), for a render extension's effects.
pub use rom_climate;

pub use climate::{ClimateFrame, ClimateSettings, WinterLight};

pub use cockpit::{Cockpit, CockpitKind, CockpitPiece, cockpit_pieces, draw_cockpit};
pub use extension::{
    Atmosphere, Community, ExtensionFactory, FrameContext, GroundInView, ModelOverride,
    RenderExtension, SamplerTexture, ShaderSource, Shots, WorldPass,
};
pub use world_data::{
    BiomeCell, BiomeSample, BodyInView, ControlledUnit, Season, TerrainInfo, Wind, WorldInfo,
};

pub use aim::{AimView, Aiming};
pub use beacon::{EdgeArrow, HudBeacon, edge_arrow, edge_point};
pub use camera::{
    Camera, CameraController, InputEvent, Key, Modifiers, PointerButton, TurnSettings, WheelGate,
};
pub use ear::{EAR_GRID, Ear};
pub use entities::{
    CloudView, EntitySnapshot, EntityView, FlatGround, Footing, GroundFrame, Hover, ModelRef,
    OWNER_COLORS, SnapshotPair, Surface, build_instances, build_instances_on, interpolate_on,
    owner_color,
};
pub use globe::{ChunkSpec, Globe, PlanetScene, SurfaceHit, planet_radius, to_render};
pub use gpu_census::GpuCensus;
pub use grass::Detail;
pub use image;
pub use looks::{
    Generator, MATERIAL_FAR, MATERIAL_NEAR, MaterialLook, ObjectLook, Program, SceneLooks,
    SnowLook, TileLook, lod_weight,
};
pub use mailbox::{Frame, FrameMailbox, FramePixels};
pub use models::{
    BakedModel, ModelLook, ModelMesh, ModelSpec, PartInfo, PartSpec, Shape as PartShape, bake_model,
};
pub use orbit::{
    HOME_DISTANCE, MIN_DISTANCE, OrbitCamera, OrbitController, Pose, dir_from_lon_lat, lon_lat_of,
};
pub use overlay::{
    LensTri, Line3, OverlayGeometry, StellaratorInView, Tri3, build_overlays, build_overlays_on,
};
pub use pixels::rgba_to_bgra_flipped;
pub use pointer::{HudFlash, HudPointer, OrderBadge, PICK_SLACK, Side};
pub use projectiles::{
    INTERCEPT_AT, ProjectileGeometry, ProjectileInstance, ProjectileKind, ShotFlight, ShotView,
    flight_span,
};
pub use response::ResponseTimes;
pub use review::{Review, SheetView, WorldLabel};
pub use rig::Activity;
pub use rom_geo::SurfacePos;
pub use sites::SiteLook;
pub use space::{
    AlertView, CapitalView, ChargeView, ClaimState, ClaimView, ColonyView, CountdownView,
    FLASH_TICKS, FieldView, FlashView, HoldView, ResidenceSide, ResidenceView, ResourceBodyView,
    STRIKE_FLASH_TICKS, ShipView, SpaceSnapshot, StrikeView, TransitView,
};
pub use stats::RenderStats;
pub use sun::{SunClock, SunSettings};
pub use terrain::{
    CHUNK_TILES, ChunkMesh, Shape, Star, TerrainScene, TileKind, build_sea_chunks,
    build_terrain_chunks, home_camera, overview_camera, star_field, star_triangles,
};
pub use vision::{EXPLORED, UNEXPLORED, VISIBLE, VisionMap};
pub use worker::{
    JourneyRequest, MAX_RENDER_SCALE, MIN_RENDER_SCALE, OrbitSettings, RenderBridge, RenderWorker,
    ShutdownHandle, UniverseSettings, scaled_size,
};
pub use zoom::Level;

pub use direct::{DriveView, FlightPhase, HudDirect, Steer};

pub use hud::{
    ASCEND_COLUMNS, CHAT_HISTORY_ROWS, HudAgeDialog, HudAscendChoice, HudAscendDialog, HudAssist,
    HudChat, HudChatHistory, HudChatLine, HudCurfew, HudDiplomacy, HudDiplomacyLine,
    HudNoticeDialog, HudPanel, HudRanking, HudResearch, HudResource, HudSelection, HudSnapshot,
    HudToggle, RankStanding,
};
pub use hud_model::{
    AlertMark, ButtonState, HudAlert, HudBlast, HudButton, HudCapital, HudCard, HudCityName,
    HudCityRadius, HudField, HudLineSite, HudMarker, HudPalette, HudPaletteGroup, HudPatrol,
    HudPlacement, HudQueue, HudQueueItem, HudRename, HudShield, HudShieldHit, HudStain,
    HudStellarator, HudTile, HudTradeRoute, HudWealth, HudWreck, IconMark, MarkerKind, PaletteTab,
    ResearchCell, ResearchOverview, ResearchTrack, SLOT_KEYS, slot_of_key,
};
pub use pick::{
    Ground, HudRegionKind, HudTarget, PickContext, PickController, PickEvent, View, flat_surface,
};
