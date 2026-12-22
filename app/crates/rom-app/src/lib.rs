// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Rise of Man desktop shell: a GPUI window that shows the offscreen world view, the launcher
//! and every other screen. The program is [`run`] with an [`Edition`]: the community edition's
//! `main` passes [`Edition::community`]; another program built on these crates passes its own
//! (task 199, `docs/hd-seams.md`).

mod ages;
mod alert_view;
mod args;
mod ascend_view;
mod ascension_view;
#[cfg(feature = "assist")]
mod assist_view;
mod autopilot;
mod bench;
mod camera_director;
mod capital_view;
mod chat;
mod city_view;
mod computer;
mod curfew_view;
mod demo;
mod diplomacy_view;
mod direct;
mod edition;
mod effects;
mod event_log;
mod gallery;
mod hud;
mod hud_driver;
mod inhibitor_view;
mod journey_view;
mod launcher;
mod looks;
mod match_setup;
mod narration;
mod net;
mod palette_icons;
mod placement;
mod power_stage;
mod ranking_view;
mod recorder;
mod report_view;
mod saves;
mod screenshot;
mod script;
mod selection;
mod shell;
mod sim_thread;
mod sound;
mod space_view;
mod space_watch;
mod stellarator_view;
mod style;
mod terrain;
mod universe_view;
mod world_info;
mod world_view;

use std::process::ExitCode;

pub use edition::Edition;
/// The renderer and the sound engine, for an edition's render extension and sounds.
pub use {rom_audio, rom_render};

/// Opens every window through X11 when the desktop offers both X11 and Wayland, as the game is
/// validated on X11 and a Wayland desktop that draws no title bars (GNOME) left the launcher
/// and the game without chrome (owner, 2026-11-29). `ROM_WAYLAND=1` keeps Wayland.
fn prefer_x11() {
    let has = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    if wants_x11(has("DISPLAY"), has("WAYLAND_DISPLAY"), has("ROM_WAYLAND")) {
        // SAFETY: first statement of `run`, called first in `main`, before any thread exists to
        // read the environment.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
    }
}

/// Whether to hide the Wayland display: only when an X11 display is there to use instead.
fn wants_x11(x11: bool, wayland: bool, keep_wayland: bool) -> bool {
    x11 && wayland && !keep_wayland
}

/// Runs the game as `edition`: everything the program does, from its command line. Call it
/// first thing in `main`, before any thread starts; the edition holds for the whole process.
pub fn run(edition: Edition) -> ExitCode {
    prefer_x11();
    edition::install(edition);
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // Starts the audio engine alone and says how it went (packaging checks, task 125).
    if arguments == ["--sound-check"] {
        return sound::check();
    }
    if launcher::requested(&arguments) {
        return launcher::run(&arguments);
    }
    let parsed = args::parse(arguments.clone()).and_then(|options| match options.load.clone() {
        // A save decides the map; its launch arguments come last so they win.
        Some(path) => {
            let arguments = saves::load_arguments(&arguments, &path)?;
            args::parse(arguments.clone()).map(|options| (options, arguments))
        }
        None => Ok((options, arguments)),
    });
    let (options, arguments) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            crate::edition::report!("{error}\n{}", args::usage());
            return ExitCode::from(2);
        }
    };
    if options.version {
        println!("{} {}", edition::program(), args::VERSION);
        return ExitCode::SUCCESS;
    }
    if options.help {
        println!(
            "{} {}\n{}",
            edition::program(),
            args::VERSION,
            args::usage()
        );
        println!(
            "\nNo arguments or --launcher opens the launcher. --run starts a default game. --version prints the version."
        );
        println!(
            "--load <file> continues a saved game, paused; --autosave <minutes> sets the autosave interval (default {}, 0 is off).",
            args::DEFAULT_AUTOSAVE_MINUTES
        );
        println!(
            "--sound-check alone starts the sound engine without a window and prints whether it plays or why it is silent."
        );
        return ExitCode::SUCCESS;
    }
    // Run a server: a status window and no game (task 88).
    if options.serve {
        return net::server_window::run(&options);
    }
    if let Some(path) = &options.gallery_manifest {
        return match gallery::write_manifest(path) {
            Ok(count) => {
                println!("gallery-manifest {} models={count}", path.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                crate::edition::report!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    shell::run(&options, &arguments)
}

#[cfg(test)]
mod tests {
    use super::wants_x11;

    #[test]
    fn x11_is_chosen_when_the_desktop_offers_both() {
        assert!(wants_x11(true, true, false));
        assert!(
            !wants_x11(false, true, false),
            "a Wayland-only desktop keeps Wayland"
        );
        assert!(!wants_x11(true, false, false), "nothing to hide on X11");
        assert!(!wants_x11(true, true, true), "ROM_WAYLAND=1 keeps Wayland");
    }
}
