//! I0 island baseline. Run with `cargo run --locked --release -p plateau-engine --example island_costs`.
//! Counts belong to these modules and inputs. Wall time is diagnostic only.
use std::path::Path;
use std::time::Instant;

use plateau_engine::edit::WorldSave;
use plateau_engine::live::{Action, ActionLog, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Limits, PlayerState, Region, Result, Wasm};

fn module(root: &Path, name: &str) -> Result<()> {
    let bytes = std::fs::read(root.join(format!("elements/modules/{name}.wasm")))?;
    let mut guest = Wasm::new(&bytes, 5, Limits::default())?;
    let scene = guest.scene()?;
    let vertices: usize = scene.meshes.iter().map(|m| m.vertices.len()).sum();
    let indices: usize = scene.meshes.iter().map(|m| m.indices.len()).sum();
    let who = PlayerState { size: 1.7, target: 1, grounded: true, ..Default::default() };
    let players = &[who];
    let dt = 1.0 / 60.0;
    let mut fuel = Vec::new();
    let mut press = 0;
    for tick in 1..=600 {
        let now = tick as f32 * dt;
        if tick == 301 {
            assert!(!guest.interact(now, &who, players)?.is_empty());
            press = guest.spent();
        }
        assert!(!guest.tick(dt, now, players)?.is_empty());
        fuel.push(guest.spent());
    }
    fuel.sort_unstable();
    println!("{name}: {} WASM bytes, {} meshes, {vertices} vertices, {indices} indices, {} instances, {} lights",
        bytes.len(), scene.meshes.len(), scene.instances.len(), scene.lights.len());
    println!("  fuel tick min/median/max {}/{}/{}, interact {press}, {} script bytes",
        fuel[0], fuel[299], fuel[599], guest.memory().bytes());
    Ok(())
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let corpus = root.join("engine/tests/corpus/machines");
    let log = ActionLog::read(&corpus.join("island.jsonl"))?;
    let save = WorldSave::load(&corpus.join("island.plateau"))?;
    for name in ["tree", "lantern"] {
        module(root, name)?;
    }
    for count in 0..=2 {
        let mut world = World::open(save.clone(), None, root, Limits::default(), ModuleCheck::Strict, 1.7)?.0;
        world.runtime.leave_undrawn(true);
        // Keep both characters. Add the oak, then a lantern at the recorded bench site.
        replay(&mut world, &log[..if count == 0 { 2 } else { 3 }])?;
        if count == 2 {
            let bench = log.iter().find(|line| line.seq == 19).unwrap();
            let mut action = bench.action.clone();
            let Action::Place { module, .. } = &mut action else { panic!("expected bench placement") };
            *module = "elements/modules/lantern.wasm".into();
            assert!(world.apply_as(&bench.player, action).is_done());
        }
        assert_eq!(world.placed.len(), count);
        let mut timings = Vec::with_capacity(3600);
        let clock = world.clock;
        let timer = log.iter().find(|l| matches!(l.action, Action::Tick { .. })).unwrap();
        for n in 0..3900 {
            let start = Instant::now();
            let result = world.apply_as(&timer.player, Action::Tick { ticks: 1 });
            let elapsed = start.elapsed().as_nanos();
            assert!(!matches!(result, plateau_engine::live::Outcome::Denied(_)));
            if n >= 300 {
                timings.push(elapsed);
            }
        }
        assert_eq!(world.clock, clock + 3900);
        assert!(world.runtime.stopped_scripts().is_empty());
        timings.sort_unstable();
        let checkpoint = world.checkpoint()?;
        let mut save = world.to_save();
        save.seal(root)?;
        println!("{count} elements: tick p50/p95 {} / {} ns, save {} bytes, JSON checkpoint {} bytes ({} script bytes)",
            timings[1799], timings[3419], save.to_text().len(), serde_json::to_vec(&checkpoint)?.len(), checkpoint.script_bytes());
        println!("  {} history entries, {} history JSON bytes", world.history.undo.len(), serde_json::to_vec(&world.history)?.len());
        assert_eq!(world.hash(), checkpoint.open(root, Limits::default())?.hash());
    }
    Ok(())
}
