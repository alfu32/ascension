// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The community edition of Ascension: the game as [`rom_app::run`] plays it, every hook at its
//! default.

// Release builds on Windows open no console window beside the game.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    rom_app::run(rom_app::Edition::community())
}
