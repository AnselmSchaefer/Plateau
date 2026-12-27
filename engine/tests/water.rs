//! Water: who it holds up and beside what, how high it stands where one digs, and what a hull keeps
//! out of it. Each does what a tester did (docs/HAND_FINDINGS.md).
use std::path::Path;

use plateau_engine::body::{Body, Intent};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::gallery::Kind;
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::trial::stands;
use plateau_engine::{Answer, Limits, Material, Region, SIZES};

const TICK: f32 = 1.0 / 60.0;
const PERSON: f32 = SIZES[1].1;
const TINY: f32 = SIZES[0].1;
/// How high the garden's pond stands.
const POND: f32 = -0.3;

fn garden() -> World {
    let mut save = WorldSave::new("Garden", 7, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn stand(world: &mut World, x: f64, z: f64, size: f32) -> Body {
    Body::standing(&mut world.combined(), [x, 20.0, z], size).unwrap()
}

fn done(world: &mut World, body: &mut Body, action: Action) -> Vec<u32> {
    match world.apply_settled(Actor { id: "ann", body }, action) {
        Outcome::Done(s) => s.added,
        other => panic!("{other:?}"),
    }
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32, scale: f32) -> u32 {
    let action = Action::Place { module: format!("elements/modules/{module}.wasm"), pos, yaw, rot: None, scale, fitted: false, opening: None, seed: Some(1), params: vec![] };
    done(world, body, action)[0]
}

/// What the world is at `points`, seen by one `size` tall.
fn at(world: &mut World, points: &[[f32; 3]], size: f32) -> Vec<Answer> {
    let mut out = Vec::new();
    for some in points.chunks(32768) {
        let mut part = Vec::new();
        world.combined().sample(some, size, &mut part).unwrap();
        out.extend(part);
    }
    out
}

/// G5: the water holds a tiny up as far as the wood that floats in it; a person wading there still
/// stands on the wood.
#[test]
fn a_tiny_walks_over_the_water_to_a_floating_log() {
    let mut world = garden();
    let mut body = stand(&mut world, 36.0, 46.0, PERSON);
    let log = place(&mut world, &mut body, "log", [22.0, 0.2, 36.0], 0.0, 1.0);
    let on = world.find(log).unwrap().pos;
    let mut lowest = f64::MAX;
    for (from, yaw) in [(0.3, 0.0f32), (-0.3, std::f32::consts::PI)] {
        for across in [-0.4, 0.1, 0.5] {
            let mut tiny = Body::standing(&mut world.combined(), [(on[0] + across) as f64, on[1] as f64 + 0.6, (on[2] + from) as f64], TINY).unwrap();
            assert_eq!(tiny.on, Some(Material::Water), "it begins on open water");
            tiny.yaw = yaw;
            for _ in 0..(20.0 / TICK) as usize {
                tiny.step(&mut world.combined(), Intent { forward: 1.0, ..Default::default() }, TICK).unwrap();
                lowest = lowest.min(tiny.feet[1]);
            }
            let gap = (tiny.feet[2] as f32 - on[2]).abs();
            assert!(gap < 0.2, "it came as far as the log: {gap} m from its middle");
        }
    }
    assert!(lowest > POND as f64 - 0.004, "the water let it down to {lowest}");
    let above = stand(&mut world, on[0] as f64, on[2] as f64, PERSON);
    assert_eq!(above.on, Some(Material::Wood), "a person stands on the log");
}

/// Where water stands with air beside it, at its own height, `step` apart about `mid`: a block of it.
fn upright(world: &mut World, mid: [f32; 3], wide: f32, step: f32) -> Vec<[f32; 3]> {
    let n = (2.0 * wide / step) as usize + 1;
    let (lo, high) = ([mid[0] - wide, mid[1] - 0.6 * wide, mid[2] - wide], (1.2 * wide / step) as usize + 1);
    let points: Vec<[f32; 3]> = (0..high * n * n).map(|i| [lo[0] + (i % n) as f32 * step, lo[1] + (i / (n * n)) as f32 * step, lo[2] + (i / n % n) as f32 * step]).collect();
    // The land and its water alone, not what stands in it.
    let mut is = Vec::new();
    for some in points.chunks(32768) {
        let mut part = Vec::new();
        world.region.sample(some, PERSON, &mut part).unwrap();
        is.extend(part);
    }
    let water = |i: usize| is[i].material == Material::Water && is[i].distance < 0.0;
    let air = |i: usize| is[i].distance > 0.25 * step;
    let beside = |i: usize| {
        let (x, z) = (i % n, i / n % n);
        [(x > 0, i.wrapping_sub(1)), (x + 1 < n, i + 1), (z > 0, i.wrapping_sub(n)), (z + 1 < n, i + n)]
    };
    (0..points.len()).filter(|&i| water(i) && beside(i).into_iter().any(|(there, k)| there && air(k))).map(|i| points[i]).collect()
}

fn dig(world: &mut World, body: &mut Body, center: [f32; 3], radius: f32) {
    let edit = Edit::carve(Shape::Sphere { radius }, center, 0.35 * radius, None, body.size);
    done(world, body, Action::Sculpt { edit, hit: center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
}

/// G26: a hole dug beside a puddle on a slope fills up to its lower edge, and no water stands over the
/// lawn like a block; nor does the trial's puddle itself (S3).
#[test]
fn a_hole_dug_beside_a_puddle_on_a_slope_holds_water_to_its_lower_edge() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let (save, _) = stands(root, "areas/modules/ground.wasm", "elements/modules/growing-oak.wasm", Kind::Element, None, "ann").unwrap();
    let mut world = World::open(save, None, root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    let mut body = stand(&mut world, 32.0, 60.0, PERSON);
    let puddles = world.water.bodies().to_vec();
    for puddle in &puddles {
        assert_eq!(upright(&mut world, puddle.seed_point, 1.2, 0.02), Vec::<[f32; 3]>::new(), "the puddle at {:?}", puddle.seed_point);
    }
    let [x, _, z] = puddles[0].seed_point;
    let level = puddles[0].level;
    // Round about it, one hole after the other; the last two run into each other, downhill.
    let holes = [(0.75f32, 0.0f32), (-0.75, 0.0), (0.0, 0.75), (0.0, 1.15), (0.0, 1.5)];
    for (i, (dx, dz)) in holes.into_iter().enumerate() {
        let lawn = world.ground_height(x + dx, z + dz).unwrap();
        dig(&mut world, &mut body, [x + dx, lawn, z + dz], 0.34);
        // The lawn just outside every hole and the puddle is dry.
        let apart = |p: [f32; 2], c: (f32, f32)| ((p[0] - c.0).powi(2) + (p[1] - c.1).powi(2)).sqrt();
        for k in 0..64 {
            let a = k as f32 * std::f32::consts::TAU / 64.0;
            let p = [dx + 0.48 * a.cos(), dz + 0.48 * a.sin()];
            if apart(p, (0.0, 0.0)) < 0.62 || holes[..=i].iter().any(|&c| apart(p, c) < 0.47) {
                continue;
            }
            let over = [x + p[0], world.ground_height(x + p[0], z + p[1]).unwrap() + 0.01, z + p[1]];
            let is = at(&mut world, &[over], PERSON)[0];
            assert!(is.material != Material::Water || is.distance > 0.0, "dug at {dx}, {dz}: water stands over the lawn at {over:?}");
        }
    }
    assert!(world.water.bodies().iter().any(|b| b.level < level - 0.02 && !b.basins.is_empty()), "some hole is filled to less than the puddle");
}

/// How much of the ground within `half` of `(x, z)` hangs over air, from `lo` to `hi`: the columns
/// that do, each with the gap under it.
fn roofs(world: &mut World, x: f32, z: f32, half: f32, lo: f32, hi: f32) -> Vec<(usize, f32)> {
    const N: usize = 61;
    const UP: usize = 240;
    let step = (hi - lo) / UP as f32;
    let points: Vec<[f32; 3]> = (0..N * N).flat_map(|k| (0..UP).map(move |j| [x + half * (2.0 * (k % N) as f32 / (N - 1) as f32 - 1.0), hi - j as f32 * step, z + half * (2.0 * (k / N) as f32 / (N - 1) as f32 - 1.0)])).collect();
    let mut is = Vec::new();
    for some in points.chunks(48000) {
        let mut part = Vec::new();
        world.region.sample(some, TINY, &mut part).unwrap();
        is.extend(part.into_iter().map(|a| a.distance <= 0.0));
    }
    is.chunks(UP).enumerate().filter_map(|(k, column)| {
        let top = column.iter().position(|&s| s)?;
        let gap = column[top..].iter().filter(|&&s| !s).count();
        (gap > 1).then_some((k, gap as f32 * step))
    }).collect()
}

/// G34: a lake's banks are cut back up to the grass at every size and turn, so no turf hangs over
/// them; where the ground is too steep for that, it is not laid.
#[test]
fn a_lake_laid_on_a_slope_is_open_to_the_sky() {
    let lake = "elements/modules/lake.wasm";
    for (x, z, yaw, scale) in [(34.461, 46.199, 0.0, 0.01f32), (34.461, 46.199, 1.1, 0.01), (42.0, 44.0, 0.0, 0.01), (30.0, 46.4, 2.0, 0.01), (45.0, 30.0, 0.0, 0.01), (42.0, 44.0, 0.6, 0.25), (42.0, 44.0, 0.0, 1.0)] {
        let mut world = garden();
        let mut body = stand(&mut world, 32.0, 60.0, PERSON);
        let laid = world.lay_open(lake, x, z, yaw, scale, vec![]).unwrap_or_else(|why| panic!("{scale} at {x}, {z}: {why}"));
        let Action::Place { pos, .. } = &laid else { unreachable!() };
        let level = pos[1];
        let before = roofs(&mut world, x, z, 16.0 * scale, level - 2.0 * scale, level + 10.0 * scale);
        done(&mut world, &mut body, laid);
        let new: Vec<_> = roofs(&mut world, x, z, 16.0 * scale, level - 2.0 * scale, level + 10.0 * scale).into_iter().filter(|(k, _)| before.iter().all(|(b, _)| b != k)).collect();
        assert!(new.is_empty(), "a lake {scale} times its size at {x}, {z}, turned by {yaw}: ground hangs over {:?} m of air", new.iter().map(|n| n.1).fold(0.0, f32::max));
    }
    // Under the garden's hill, a tiny's lake would need banks higher than any are cut.
    let mut world = garden();
    let mut body = stand(&mut world, 42.0, 44.0, PERSON);
    let edit = Edit::add(Shape::Box { half: [1.0, 2.0, 1.0], round: 0.0 }, [40.0, 1.0, 44.0], 0.0, Material::Stone, PERSON);
    body.feet = [32.0, 0.0, 60.0];
    done(&mut world, &mut body, Action::Sculpt { edit, hit: [40.0, 1.0, 44.0], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    let said = world.lay_open(lake, 41.1, 44.0, 0.0, 0.01, vec![]).unwrap_err();
    assert!(said.contains("steeply"), "{said}");
}

/// G35: no air between water and shore at the water's height, about a lake at every size and along a
/// river.
#[test]
fn the_water_of_a_lake_and_a_river_reaches_its_sand() {
    for (what, scale) in [("lake", 1.0f32), ("lake", 0.25), ("lake", 0.01), ("river", 1.0)] {
        let mut world = garden();
        let mut body = stand(&mut world, 32.0, 60.0, PERSON);
        let (x, z) = (40.554, 48.551);
        let laid = match what {
            "river" => world.river_along("elements/modules/river.wasm", &[[36.0, 44.0], [40.0, 46.0], [44.0, 46.0], [48.0, 48.0]], 2.0, 0.6).unwrap(),
            _ => world.lay_open("elements/modules/lake.wasm", x, z, 0.0, scale, vec![]).unwrap(),
        };
        let Action::Place { pos, .. } = &laid else { unreachable!() };
        let pos = *pos;
        done(&mut world, &mut body, laid);
        // Along lines across the water, just under its surface: from water into ground, never into air.
        let step = 0.004 * scale;
        for size in [TINY, PERSON] {
            for k in 0..24 {
                let a = k as f32 * std::f32::consts::TAU / 24.0;
                // A river falls along its course: straight across it.
                if what == "river" && a.cos().abs() > 0.1 {
                    continue;
                }
                let from = if what == "river" { [42.0, 46.0] } else { [pos[0], pos[2]] };
                let line = |world: &mut World, y: f32| -> Vec<Answer> {
                    let points: Vec<[f32; 3]> = (0..3500).map(|i| [from[0] + a.cos() * step * i as f32, y, from[1] + a.sin() * step * i as f32]).collect();
                    let mut out = Vec::new();
                    world.region.sample(&points, size, &mut out).unwrap();
                    out
                };
                // Its surface there.
                let top = if what == "river" { (0..400).map(|i| pos[1] - 0.001 * i as f32).find(|&y| line(&mut world, y)[0].distance < 0.0).unwrap() } else { pos[1] };
                for deep in [0.005, 0.02, 0.05] {
                    let is = line(&mut world, top - deep * scale);
                    let end = is.iter().position(|a| a.material != Material::Water || a.distance > 0.0).unwrap();
                    assert!(is[end].distance <= 0.0, "{what} at {scale}: {} m of air beside the water, {deep} below its surface", is[end..].iter().take_while(|a| a.distance > 0.0).count() as f32 * step);
                }
            }
        }
    }
}

/// G15: what floats is dry inside, however it tips: no water stands in its hull, for whoever sits in it
/// or looks into it. Every element that has a hull keeps one dry.
#[test]
fn no_water_stands_in_a_hull() {
    let mut world = garden();
    let mut body = stand(&mut world, 36.0, 46.0, PERSON);
    for (what, floor, inside) in [("amphibian", 0.47f32, [0.5f32, 0.45, 1.2]), ("boat", 0.24, [0.35, 0.5, 0.9]), ("sailboat", 0.2, [0.3, 0.4, 0.8])] {
        let id = place(&mut world, &mut body, what, [22.0, 0.2, 36.0], 0.3, 1.0);
        let tf = world.find(id).unwrap().transform();
        let level = tf.world_to_local_point([22.0, POND, 36.0])[1];
        let mut wet = 0;
        for i in -8..=8 {
            for k in -8..=8 {
                let across = [inside[0] * i as f32 / 8.0, inside[2] * k as f32 / 8.0];
                for y in [floor, 0.5 * (floor + level.max(floor)), inside[1]] {
                    let p = tf.local_to_world_point([across[0], y, across[1]]);
                    let is = at(&mut world, &[p], PERSON)[0];
                    assert!(is.material != Material::Water || is.distance > 0.0, "water in the {what} at {across:?}, {y} m up, its water line at {level}");
                }
                // It stands about it as before.
                let out = tf.local_to_world_point([across[0] * 4.0 + 1.5f32.copysign(across[0]), level - 0.1, across[1]]);
                wet += (at(&mut world, &[out], PERSON)[0].material == Material::Water) as u32;
            }
        }
        assert!(wet > 250, "{wet} of 289 points beside the {what} are in the pond");
        done(&mut world, &mut body, Action::Remove { id });
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for file in std::fs::read_dir(root.join("elements/modules")).unwrap().map(|f| f.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "wasm")) {
        let name = file.file_stem().unwrap().to_str().unwrap();
        let el = plateau_engine::compose::CompiledElement::load(name, &std::fs::read(&file).unwrap(), Limits::default()).unwrap();
        let mut made = el.compiled.instantiate_with(1, &[]).unwrap();
        let hulls = made.parts().unwrap().parts.iter().filter(|p| p.kind == plateau_engine::PartKind::Hull).count();
        if hulls > 0 {
            let id = place(&mut world, &mut body, name, [22.0, 0.2, 36.0], 0.0, 1.0);
            assert_eq!(world.scene.hulls().filter(|h| h.0 == id).count(), hulls, "{name} keeps its hulls dry");
            done(&mut world, &mut body, Action::Remove { id });
        }
    }
}
