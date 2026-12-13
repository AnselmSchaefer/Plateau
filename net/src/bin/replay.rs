//! `plateau-replay`: a session's log (a server's `--log`) applied again onto the save it began from,
//! timed: how what a change costs is measured on the same play every time, where bots playing live
//! differ from run to run and share the machine with the server.
//!
//! ```text
//! plateau-replay <save> <log> [--root <folder>]
//! ```
//!
//! The save is the world as the log began: a server writes over its save as it stops, so keep a copy
//! of it before. Each line is applied as a server applies it; one that comes out other than logged
//! is counted, and the first told. With `PLATEAU_SPANS` set, where the time went, by the engine's
//! spans (`plateau_net::spans`).

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use plateau_engine::{Limits, SIZES};
use plateau_engine::edit::WorldSave;
use plateau_engine::live::{ActionLog, World};
use plateau_engine::modules::ModuleCheck;

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(why) => {
            eprintln!("plateau-replay: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<bool, String> {
    let (mut paths, mut root) = (Vec::new(), PathBuf::from("."));
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = args.next().ok_or("--root takes a folder")?.into(),
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    let [save, log] = <[PathBuf; 2]>::try_from(paths).map_err(|_| "plateau-replay <save> <log> [--root <folder>]")?;
    plateau_net::spans::start();
    let save = WorldSave::load(&save).map_err(|e| format!("{}: {e:#}", save.display()))?;
    let lines = ActionLog::read(&log).map_err(|e| format!("{}: {e:#}", log.display()))?;
    let (mut world, _) = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, SIZES[1].1).map_err(|e| format!("{e:#}"))?;
    world.runtime.leave_undrawn(true);
    let started = Instant::now();
    let mut differ = 0usize;
    for line in &lines {
        world.clock = line.clock;
        let outcome = world.apply_as(&line.player, line.action.clone());
        if outcome != line.outcome {
            if differ == 0 {
                eprintln!("line {} ({}) came out {outcome:?}, logged {:?}", line.seq, line.action.name(), line.outcome);
            }
            differ += 1;
        }
    }
    println!("{} lines in {} ms; {differ} came out other than logged", lines.len(), started.elapsed().as_millis());
    // What it ended with: what a step asks among.
    let composed = world.composed();
    let mut by_module = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    for pl in &world.placed {
        by_module.entry(pl.module.as_str()).or_default().0 += 1;
    }
    for e in &composed.sdf_elements {
        by_module.entry(e.placed.module.as_str()).or_default().1 += 1;
    }
    let all: Vec<String> = by_module.iter().map(|(m, (n, sdf))| format!("{} {n}{}", m.rsplit('/').next().unwrap_or(m).trim_end_matches(".wasm"), if *sdf > 0 { format!(" ({sdf} in the SDF layer)") } else { String::new() })).collect();
    println!("{} placed: {}", world.placed.len(), all.join(", "));
    if let Some(report) = plateau_net::spans::report() {
        println!("{report}");
    }
    Ok(differ == 0)
}
