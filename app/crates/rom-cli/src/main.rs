// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
mod ai_match_cmd;
mod battle_cmd;
mod bench_net_cmd;
mod duel_cmd;
mod fight_matrix_cmd;
mod first_attack_cmd;
mod mapgen_cmd;
mod model_cmd;
mod net_cmd;
mod orbit_matrix;
mod playthrough_cmd;
mod replay_cmd;
mod report_cmd;
mod sea_matrix;
mod siege_cmd;
mod territory_cmd;
mod universe_cmd;
mod wealth_cmd;

use std::{env, path::PathBuf, process::ExitCode, sync::Arc};

use rom_rules::{Rules, build_rules_db, write_rules_db};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let command = args.next().ok_or(
        "usage: rom <build-rules|check-rules|run|battle|siege|mapgen|territory|universe|playthrough|report|ai-match|replay-hash|duel|first-attack|fight-matrix|wealth|model|serve|keys|client|bench-net> [options]",
    )?;
    if command == "--version" {
        // The rules fingerprint: two builds play together only when it is the same.
        println!(
            "rom {} rules {}",
            env!("CARGO_PKG_VERSION"),
            rom_match::rules_fingerprint_hex()
        );
        return Ok(());
    }
    if command == "serve" {
        return net_cmd::serve(args);
    }
    if command == "keys" {
        return net_cmd::keys(args);
    }
    if command == "client" {
        return net_cmd::client(args);
    }
    if command == "bench-net" {
        return bench_net_cmd::run(args);
    }
    if command == "report" {
        return report_cmd::run(args);
    }
    if command == "replay-hash" {
        return replay_cmd::run(args);
    }
    if command == "ai-match" {
        return ai_match_cmd::run(args);
    }
    if command == "duel" {
        return duel_cmd::run_command(args);
    }
    if command == "fight-matrix" {
        return fight_matrix_cmd::run_command(args);
    }
    if command == "first-attack" {
        return first_attack_cmd::run_command(args);
    }
    if command == "wealth" {
        return wealth_cmd::run(args);
    }
    if command == "model" {
        return model_cmd::run(args);
    }
    if command == "playthrough" {
        return playthrough_cmd::run(args);
    }
    if command == "siege" {
        return siege_cmd::run(args);
    }
    if command == "battle" {
        return battle_cmd::run(args);
    }
    if command == "mapgen" {
        return mapgen_cmd::run(args);
    }
    if command == "universe" {
        return universe_cmd::run(args);
    }
    if command == "territory" {
        return territory_cmd::run(args);
    }
    if command == "run" {
        return run_simulation(args);
    }
    if command == "check-rules" {
        if args.next().as_deref() != Some("--db") {
            return Err("usage: rom check-rules --db <path>".into());
        }
        let path = args.next().ok_or("missing --db path")?;
        if args.next().is_some() {
            return Err("usage: rom check-rules --db <path>".into());
        }
        let conn = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let rules = Rules::load(&conn)?;
        let problems = rules.validate();
        for problem in &problems {
            println!("{problem}");
        }
        if !problems.is_empty() {
            return Err(format!("{} rules problems", problems.len()).into());
        }
        println!(
            "rules ok: {} definitions, {} modifiers",
            rules.definition_count(),
            rules.modifiers.values().map(Vec::len).sum::<usize>()
        );
        return Ok(());
    }
    if command != "build-rules" {
        return Err(
            "usage: rom <build-rules|check-rules|run|battle|siege|mapgen|territory|universe|playthrough|report|ai-match|replay-hash|duel|first-attack|fight-matrix|wealth|model|serve|keys|client> [options]"
                .into(),
        );
    }

    let mut schema = None;
    let mut seed = None;
    let mut models = None;
    let mut out = None;
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--schema" => schema = Some(PathBuf::from(value)),
            "--seed" => seed = Some(PathBuf::from(value)),
            "--models" => models = Some(PathBuf::from(value)),
            "--out" => out = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown argument: {flag}").into()),
        }
    }

    let schema = std::fs::read_to_string(schema.ok_or("missing --schema")?)?;
    let seed_path = seed.ok_or("missing --seed")?;
    let seed = std::fs::read_to_string(&seed_path)?;
    // The model files sit beside the seed (`db/models`) unless named.
    let models = models.unwrap_or_else(|| seed_path.with_file_name("models"));
    let files = rom_models::ModelFiles::read_sql(&models)?;
    let out = out.ok_or("missing --out")?;
    let conn = build_rules_db(&schema, &files.seed_with_models(&seed))?;
    write_rules_db(&conn, &out)?;
    let definitions: i64 = conn.query_row("SELECT COUNT(*) FROM def", [], |row| row.get(0))?;
    let tables: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
        [],
        |row| row.get(0),
    )?;
    println!(
        "rules.db: {definitions} definitions, {tables} tables, {} model files from {}",
        files.sql.len(),
        models.display()
    );
    Ok(())
}

fn run_simulation(
    mut args: impl Iterator<Item = String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut db = None;
    let mut seed = None;
    let mut ticks = None;
    let mut units = None;
    let mut obstacles = 0;
    let mut sphere = None;
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--db" => db = Some(PathBuf::from(value)),
            "--seed" => seed = Some(value.parse::<u64>()?),
            "--ticks" => ticks = Some(value.parse::<u64>()?),
            "--units" => units = Some(value.parse::<u32>()?),
            "--obstacles" => obstacles = value.parse::<u32>()?,
            "--sphere" => sphere = Some(value.parse::<u32>()?),
            _ => return Err(format!("unknown argument: {flag}").into()),
        }
    }
    let db = db.ok_or("missing --db")?;
    let seed = seed.ok_or("missing --seed")?;
    let ticks = ticks.ok_or("missing --ticks")?;
    let units = units.ok_or("missing --units")?;
    let conn =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let rules = Arc::new(Rules::load(&conn)?);
    let mut world = match sphere {
        Some(n) => {
            if obstacles != 0 {
                return Err("--obstacles applies to the flat map only".into());
            }
            let planet = mapgen_cmd::first_style_planet(&rules, seed, n, 1)?;
            rom_sim::World::sphere_movement_scenario(
                rules,
                planet.surface,
                planet.terrain,
                seed,
                units,
            )?
        }
        None => rom_sim::World::obstacle_scenario(rules, seed, units, obstacles)?,
    };
    for _ in 0..ticks {
        world.step();
    }
    println!(
        "tick={} entities={} orders_done={} hash={:016x}",
        world.tick(),
        world.entities().count(),
        world.stats().orders_done,
        world.hash()
    );
    Ok(())
}
