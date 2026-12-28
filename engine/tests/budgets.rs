//! Phase J, step 6 (`WORLD_PLAN.md`): budgets are laws. Sessions of heavy play, kept as action logs
//! (`tests/corpus/`) and made here, are played again, and what an action costs is held to budgets
//! counted, not timed (the same on every machine, in a debug build as in a release one):
//!
//! - every carved element is drawn within `MAX_CARVED_TRIANGLES`, and all of them within a whole;
//! - settling asks no more than its budget allows an action (`SETTLE_BUDGET`, and one step past it);
//! - a long dig in one place asks no more of its edits, near the surface or far from it, late than
//!   early (`Bake`).

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::carved::MAX_CARVED_TRIANGLES;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave, edits_asked};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SETTLE_BUDGET, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::{Limits, Material, Region, Scene, points_near};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn garden(mode: WorldMode) -> World {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.mode = mode;
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
}

/// The triangles of a scene's solid meshes, as drawn.
fn solid_triangles(scene: &Scene) -> usize {
    scene.instances.iter().filter(|i| i.solid).filter_map(|i| scene.meshes.get(i.mesh as usize)).map(|m| m.indices.len() / 3).sum()
}

/// Played by hand 2026-11-28 (`tests/corpus/carved-bridge-cut.jsonl`, 655 actions): a person dug
/// round a timber bridge with a pickaxe and a shovel, then cut it and its pieces a dozen times. Its
/// carved pieces were drawn with 4.5 million triangles, until the graphics card ran out of memory,
/// and a cut took up to three seconds. Played again as the window plays it (each action, then a
/// settle each frame while any is left), every budget holds at every action.
#[test]
fn the_carved_bridge_session_keeps_every_budget() {
    let log = ActionLog::read(&repo_root().join("engine/tests/corpus/carved-bridge-cut.jsonl")).unwrap();
    let mut world = garden(WorldMode::World);
    let mut body = Body::of_size(1.7);
    let (mut most_drawn, mut most_total, mut most_settle, mut settles) = (0usize, 0usize, 0usize, 0usize);
    for line in &log {
        body.feet = line.player.feet;
        body.size = line.player.size;
        body.yaw = line.player.yaw;
        world.apply(Actor { id: &line.player.id, body: &mut body }, line.action.clone());
        most_settle = most_settle.max(world.settle_work());
        let mut frames = 0;
        while world.unsettled() {
            world.apply(Actor { id: &line.player.id, body: &mut body }, Action::Settle);
            most_settle = most_settle.max(world.settle_work());
            frames += 1;
            settles += 1;
            assert!(frames < 200, "action {}: settling ends", line.seq);
        }
        if matches!(line.action, Action::Cut { .. } | Action::Sculpt { .. }) {
            let drawn: Vec<usize> = world.placed.iter().filter_map(|p| world.runtime.drawn_scene_of(p.id)).map(solid_triangles).collect();
            let (most, total) = (drawn.iter().copied().max().unwrap_or(0), drawn.iter().sum::<usize>());
            assert!(most <= MAX_CARVED_TRIANGLES, "action {}: an element drawn with {most} triangles", line.seq);
            assert!(total <= 600_000, "action {}: all elements drawn with {total} triangles", line.seq);
            most_drawn = most_drawn.max(most);
            most_total = most_total.max(total);
        }
    }
    println!("most triangles of one element {most_drawn}, of all {most_total}; most settling an action {most_settle} points; {settles} settles");
    // Settling stops at its budget between steps of a fall: one step (a body's points) past it at most.
    assert!(most_settle <= SETTLE_BUDGET + 4 * 512, "settling asked {most_settle} points in one action");
}

/// The `k`th stroke of a long dig in four metres square: carves, and a third of them mounds.
fn stroke(k: u32) -> Edit {
    let h = k.wrapping_mul(2_654_435_761);
    let dx = ((h & 1023) as f32 / 1023.0 - 0.5) * 4.0;
    let dz = (((h >> 10) & 1023) as f32 / 1023.0 - 0.5) * 4.0;
    let dy = (((h >> 20) & 255) as f32 / 255.0 - 0.7) * 1.0;
    let at = [38.0 + dx, dy, 50.0 + dz];
    if k % 3 == 2 { Edit::add(Shape::Sphere { radius: 0.3 }, at, 0.05, Material::Soil, 1.7) } else { Edit::carve(Shape::Sphere { radius: 0.35 }, at, 0.05, None, 1.7) }
}

/// Asking the ground near the surface of a much-dug place costs no more after 2,000 strokes than
/// after 500: what was dug long ago is baked. (Before, the edits asked grew with every stroke.)
/// Nor does asking points far from it, deep under or high over it (`Bake::gap`).
#[test]
fn a_long_dig_asks_no_more_of_its_edits_late_than_early() {
    let mut world = garden(WorldMode::Workshop);
    let mut body = Body::of_size(1.7);
    body.feet = [30.0, 0.0, 58.0];
    let (mut asked_at, mut far_asked_at) = (Vec::new(), Vec::new());
    for k in 0..2000u32 {
        let e = stroke(k);
        let outcome = world.apply(Actor { id: "local", body: &mut body }, Action::Sculpt { edit: e, hit: e.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
        assert!(matches!(outcome, Outcome::Done(_)), "{outcome:?}");
        if k + 1 == 500 || k + 1 == 2000 {
            // The points of the dug place within half a metre of its surface.
            let pts = points_near([38.0, 0.0, 50.0], 2.0, 6000, 5);
            let mut out = Vec::new();
            world.combined().sample(&pts, 1.7, &mut out).unwrap();
            let near: Vec<[f32; 3]> = pts.iter().zip(&out).filter(|(_, a)| a.distance.abs() < 0.5).map(|(p, _)| *p).collect();
            let before = edits_asked();
            world.combined().sample(&near, 1.7, &mut out).unwrap();
            let per_point = (edits_asked() - before) as f64 / near.len() as f64;
            println!("after {} strokes: {:.1} edits asked a point near the surface ({} points)", k + 1, per_point, near.len());
            asked_at.push(per_point);
            // And points far from it, deep under the dug place and high over it, outside every
            // brick: they asked every edit within their distance (3.2 → 9.4 ms for 2,000 of them
            // over the same range), and now a bound for what was baked.
            let mut far: Vec<[f32; 3]> = points_near([38.0, -3.0, 50.0], 2.0, 3000, 6);
            far.extend(points_near([38.0, 3.5, 50.0], 2.0, 3000, 7));
            world.combined().sample(&far, 1.7, &mut out).unwrap();
            let bake = world.edits.bake().expect("a long dig is baked");
            let far: Vec<[f32; 3]> = far.iter().zip(&out).filter(|(p, a)| a.distance.abs() > 1.0 && bake.brick_at(**p).is_none()).map(|(p, _)| *p).collect();
            let before = edits_asked();
            world.combined().sample(&far, 1.7, &mut out).unwrap();
            let per_point = (edits_asked() - before) as f64 / far.len() as f64;
            println!("after {} strokes: {:.1} edits asked a point far from the surface ({} points)", k + 1, per_point, far.len());
            far_asked_at.push(per_point);
        }
    }
    assert!(asked_at[1] <= 1.5 * asked_at[0], "asked {:.1} a point after 2,000 strokes, {:.1} after 500", asked_at[1], asked_at[0]);
    assert!(far_asked_at[1] <= 1.5 * far_asked_at[0] + 1.0, "asked {:.1} a far point after 2,000 strokes, {:.1} after 500", far_asked_at[1], far_asked_at[0]);
}

/// Phase J (`WORLD_PLAN.md`): 200 placed SDF elements cost a batch of points what 20 did, where none
/// is near. Each element used to cost a pass over the whole batch (the farthest any point said the
/// surface was, found again for every element); now only those that may change the batch do.
#[test]
fn many_elements_far_off_cost_a_sample_what_a_few_do() {
    use plateau_engine::compose::{Composed, element_work};
    // Points over the lawn about (38, 0, 50), in a 4 m square.
    let points: Vec<[f32; 3]> = (0..4096).map(|k| [36.0 + (k % 64) as f32 / 16.0, 0.05 * ((k / 64) % 8) as f32, 48.0 + (k / 512) as f32 * 0.5]).collect();
    let mut per_point = Vec::new();
    for count in [20usize, 200] {
        let mut world = garden(WorldMode::Workshop);
        let mut body = Body::of_size(1.7);
        body.feet = [32.0, 0.0, 32.0];
        // Small hills in rows outside the walls' north-west corner, far from the lawn.
        let mut placed = 0;
        for k in 0..count {
            let pos = [2.0 + (k % 20) as f32 * 0.4, 0.0, 2.0 + (k / 20) as f32 * 0.4];
            let outcome = world.apply(
                Actor { id: "local", body: &mut body },
                Action::Place { module: "elements/modules/hill.wasm".into(), pos, yaw: 0.0, rot: None, scale: 0.05, fitted: false, opening: None, seed: Some(k as u64), params: Vec::new() },
            );
            placed += matches!(outcome, Outcome::Done(_)) as usize;
        }
        let log = world.composed();
        assert_eq!(log.sdf_elements.len(), placed, "the hills are SDF elements");
        assert!(placed * 10 >= count * 9, "only {placed} of {count} hills placed");
        let mut composed = Composed::new(world.atlas.instantiate().unwrap(), log);
        let before = element_work();
        let mut out = Vec::new();
        composed.sample(&points, 1.7, &mut out).unwrap();
        per_point.push((element_work() - before) as f64 / points.len() as f64);
    }
    println!("element work per point: 20 elements {:.3}, 200 elements {:.3}", per_point[0], per_point[1]);
    assert!(per_point[1] <= per_point[0] + 0.1, "200 elements far off cost {} a point, 20 cost {}", per_point[1], per_point[0]);
}

/// Phase J, step 3: a tiny's strokes are baked in cells of their own size, not only of the tiny's:
/// at a twentieth of the tiny, each of the 128 strokes baked at once needed 470 bricks, and the
/// world stopped for 15 s at the 192nd stroke (played by hand, 2026-11-29). Counted, not timed.
#[test]
fn a_tiny_dig_is_baked_in_few_bricks() {
    use plateau_engine::edit::EditLog;
    let mut world = garden(WorldMode::Workshop);
    let edits: Vec<Edit> = (0..192u32)
        .map(|k| {
            let h = k.wrapping_mul(2_654_435_761);
            let (dx, dz) = (((h & 1023) as f32 / 1023.0 - 0.5) * 0.3, (((h >> 10) & 1023) as f32 / 1023.0 - 0.5) * 0.3);
            let dy = -(((h >> 20) & 255) as f32 / 255.0) * 0.1;
            Edit::carve(Shape::Sphere { radius: 0.0125 }, [38.0 + dx, -0.03 + dy, 50.0 + dz], 0.0, None, 0.017)
        })
        .collect();
    let log = EditLog::from_edits(edits).unwrap();
    let area = &mut world.region.region;
    let (baked, _) = log.rebaked(&mut |pts, size, out| area.sample(pts, size, out)).unwrap().expect("192 edits are baked");
    let bake = baked.bake().unwrap();
    let bricks = bake.bricks().count();
    println!("{} strokes baked in {bricks} bricks", bake.upto);
    assert!(bricks <= bake.upto * 16, "{} strokes baked in {bricks} bricks", bake.upto);
}

/// Played by hand 2026-11-29 (`tests/corpus/tiny-pickaxe-in-rock.jsonl`, 104 actions): a tiny dug
/// into the mossy rock by the heron's pond with the tools in hand; seven of the strokes reached a
/// material their tool may not take, and each was made a masked carve. Its field asked, for each of
/// its 36,000 grid points, every cell within its reach for the nearest crossing: 5 to 9 s a stroke,
/// the window not responding; the nearest crossings are now found in a tree (`MaskField::bake`), the
/// same field to the bit, and the session replays in a second. Played again, every outcome is as it
/// is kept: `PLATEAU_KEEP=1` keeps those that come out now, when what a stroke takes is changed on purpose.
#[test]
fn the_tiny_pickaxe_session_replays_with_its_masked_carves() {
    use plateau_engine::live::replay;
    let path = repo_root().join("engine/tests/corpus/tiny-pickaxe-in-rock.jsonl");
    let mut log = ActionLog::read(&path).unwrap();
    let mut save = WorldSave::new("The heron's pond", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "made/pond-sketched/area.wasm".into(), seed: 7 }];
    let mut world = World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, 0.017).unwrap().0;
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        for line in &mut log {
            world.clock = line.clock;
            line.outcome = world.apply_as(&line.player, line.action.clone());
        }
        let head = std::fs::read_to_string(&path).unwrap().lines().next().unwrap().to_string() + "\n";
        std::fs::write(&path, head + &log.iter().map(|l| serde_json::to_string(l).unwrap() + "\n").collect::<String>()).unwrap();
        return;
    }
    replay(&mut world, &log).unwrap();
    let masked = world.edits.edits().iter().filter(|e| e.only.is_some()).count();
    assert!(masked >= 7, "{masked} masked carves");
}
