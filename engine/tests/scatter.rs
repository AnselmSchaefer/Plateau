//! Phase Q (`WORLD_PLAN.md`): detail at the viewer's size. What is thin and repeated is scattered
//! (`Area::scatter`), placed by the engine chunk by chunk about the viewer at the viewer's own size:
//! the tiny on the pond's meadow sees blades standing out to where the chunks end, fewer further
//! off, none rising out of the ground as they walk; carving the meadow takes its blades; a person
//! sees the same meadow as tussocks and flowers, never stumps; and `sample` keeps no thin detail
//! (the law `rings_agree`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::chunk::{self, Key};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, Actor, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::scatter::{self, Placed};
use plateau_engine::{Limits, Material, Region, Wasm, laws, rings};

const TINY: f32 = 0.017;
const PERSON: f32 = 1.7;
/// The pond's kinds, in the order it gives them.
const BLADES: u16 = 0;
const TUSSOCKS: u16 = 1;

/// What a level placed about a spot: the level, and each placed thing with where it is.
type Seen = (i32, Vec<([f32; 3], Placed)>);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn pond() -> World {
    let mut save = WorldSave::new("The pond, sketched", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "made/pond-sketched/area.wasm".into(), seed: 7 }];
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

/// The ground under `(x, z)`, as a viewer `size` tall stands on it.
fn ground(world: &mut World, x: f32, z: f32, size: f32) -> f32 {
    Body::standing(&mut world.combined(), [x as f64, 20.0, z as f64], size).unwrap().feet[1] as f32
}

/// A spot of the meadow: turf all about it, a few metres each way.
fn meadow(world: &mut World) -> [f32; 3] {
    let grass = |world: &mut World, x: f32, z: f32| {
        let y = ground(world, x, z, TINY);
        let mut out = Vec::new();
        world.region.sample(&[[x, y - 0.002, z]], TINY, &mut out).unwrap();
        out[0].material == Material::Grass
    };
    for (x, z) in [(6.0, 8.0), (8.0, 54.0), (56.0, 56.0), (10.0, 10.0), (50.0, 8.0), (4.0, 30.0)] {
        if (0..16).all(|k| {
            let a = k as f32 * std::f32::consts::TAU / 16.0;
            let r = 0.5 + 2.5 * (k % 4) as f32 / 3.0;
            grass(world, x + r * a.cos(), z + r * a.sin())
        }) {
            return [x, ground(world, x, z, TINY), z];
        }
    }
    panic!("no meadow found");
}

/// What is scattered on the chunks of `level` within `half` of `at` (across; and the chunks just
/// above and below), for the viewer whose finest level is `viewer`, in the world's frame.
fn scattered_over(world: &mut World, level: i32, at: [f32; 3], half: f32, viewer: i32) -> Vec<([f32; 3], Placed)> {
    let side = 32.0 * 2f64.powi(level);
    let lo = [at[0] as f64 - half as f64, at[2] as f64 - half as f64].map(|v| (v / side).floor() as i32);
    let hi = [at[0] as f64 + half as f64, at[2] as f64 + half as f64].map(|v| (v / side).floor() as i32);
    let cy = (at[1] as f64 / side).floor() as i32;
    let mut out = Vec::new();
    for cx in lo[0]..=hi[0] {
        for cz in lo[1]..=hi[1] {
            for dy in -1..=1 {
                let key = Key::new(level, [cx, cy + dy, cz]);
                let log = world.composed();
                let made = chunk::make_scattered(&mut world.region, key, viewer, &world.scatters, Some(&log), None).unwrap();
                let o = key.origin();
                for p in made.scattered {
                    let w = [0, 1, 2].map(|a| (o[a] + p.pos[a] as f64) as f32);
                    if (w[0] - at[0]).abs() <= half && (w[2] - at[2]).abs() <= half {
                        out.push((w, p));
                    }
                }
            }
        }
    }
    out
}

/// The coarsest ring whose middle lies within one 64 m tile from the meadow (half-metre voxels,
/// the coarsest before phase Y): the rings past it are out over neighbouring tiles.
const WITHIN_A_TILE: i32 = -1;

/// Westward from the meadow's spot, `d` along (at most twenty metres), on the ground.
fn out_west(world: &mut World, spot: [f32; 3], d: f32, size: f32) -> [f32; 3] {
    let x = spot[0] - d.min(20.0);
    [x, ground(world, x, spot[2], size), spot[2]]
}

/// The tiny stands in the meadow; out along the turf, every ring of chunks they see, to the
/// coarsest, holds blades standing as tall as at their feet, fewer each ring past the first few.
#[test]
fn the_tiny_sees_blades_standing_to_where_the_chunks_end() {
    let mut world = pond();
    let spot = meadow(&mut world);
    let viewer = rings::finest(TINY);
    let vary = world.scatters.kinds[BLADES as usize].scatter.vary;
    let mut per_m2 = Vec::new();
    // The rings within the pond's one tile: the coarser ones (phase Y) lie past its edge.
    for level in viewer..=WITHIN_A_TILE {
        // The middle of the ring of this level: between the finer level's block (three of this
        // level's chunks wide) and its own (six); at least twenty centimetres square of it.
        let d = (72.0 * 2f64.powi(level)) as f32;
        let at = out_west(&mut world, spot, d, TINY);
        let half = ((16.0 * 2f64.powi(level)) as f32).clamp(0.1, 8.0);
        let blades: Vec<Placed> = scattered_over(&mut world, level, at, half, viewer).into_iter().map(|(_, p)| p).filter(|p| p.kind == BLADES).collect();
        assert!(!blades.is_empty(), "ring of level {level} ({d:.2} m off) has no blades");
        // Full height: as tall as the tuft is made, varied only as the cell says, never shrunk.
        assert!(blades.iter().all(|p| p.scale >= 1.0 - vary - 1e-6 && p.scale <= 1.0 + vary + 1e-6));
        per_m2.push((level, blades.len() as f32 / (4.0 * half * half)));
    }
    eprintln!("blades a square metre, by level: {per_m2:?}");
    let first = per_m2[0].1;
    let last = per_m2[per_m2.len() - 1].1;
    assert!(last < 0.05 * first, "fewer further off: {per_m2:?}");
    assert!(per_m2.iter().all(|&(_, n)| n <= 1.3 * first), "never more further off than about them: {per_m2:?}");
    assert!(per_m2.windows(2).skip(6).all(|w| w[1].1 < w[0].1), "fewer each ring once thinning begins: {per_m2:?}");
}

/// As the tiny walks toward a spot of the meadow, the chunk holding it is made at finer levels;
/// the blades each coarser level had stay where they were (the same place, turn and size, their
/// foot within the coarser voxel), and more fade in about them: none rises out of the ground.
#[test]
fn none_rises_out_of_the_ground_as_the_tiny_walks() {
    let mut world = pond();
    let spot = meadow(&mut world);
    let viewer = rings::finest(TINY);
    let target = [spot[0] + 0.3, 0.0, spot[2] + 0.3];
    let target = [target[0], ground(&mut world, target[0], target[2], TINY), target[2]];
    let near = |p: &[f32; 3]| ((p[0] - target[0]).powi(2) + (p[2] - target[2]).powi(2)).sqrt() < 0.06;
    let mut seen: Vec<Seen> = Vec::new();
    let mut rings_ = rings::Rings::with_tiles(vec![[0, 0]]);
    for step in 0..=12 {
        // Walking from 6 m off toward the spot, the eye a tiny's height up.
        let f = 1.0 - step as f32 / 12.0;
        let eye = [target[0] as f64 + 6.0 * f as f64, target[1] as f64 + 0.016, target[2] as f64];
        let wanted = rings_.wanted(eye, TINY);
        let key = wanted.iter().filter(|k| {
            let (o, side) = (k.origin(), k.side());
            (0..3).all(|a| target[a] as f64 >= o[a] && (target[a] as f64) < o[a] + side) || (0..3).filter(|&a| a != 1).all(|a| target[a] as f64 >= o[a] && (target[a] as f64) < o[a] + side)
        });
        let Some(level) = key.map(|k| k.level).min() else { continue };
        if seen.last().is_some_and(|(l, _)| *l == level) {
            continue;
        }
        let here: Vec<_> = scattered_over(&mut world, level, target, 0.06, viewer).into_iter().filter(|(w, p)| p.kind == BLADES && near(w)).collect();
        seen.push((level, here));
    }
    let levels: Vec<i32> = seen.iter().map(|(l, _)| *l).collect();
    eprintln!("the spot's chunk as the tiny came: levels {levels:?}, blades {:?}", seen.iter().map(|(_, b)| b.len()).collect::<Vec<_>>());
    assert!(levels.len() >= 4 && levels.windows(2).all(|w| w[1] < w[0]), "the spot came nearer ring by ring: {levels:?}");
    for w in seen.windows(2) {
        let ((coarse, far), (_, close)) = (&w[0], &w[1]);
        let voxel = 2f32.powi(*coarse);
        for (p, placed) in far {
            let kept = close.iter().find(|(q, c)| q[0] == p[0] && q[2] == p[2] && c.rot == placed.rot && c.scale == placed.scale);
            let Some((q, _)) = kept else { panic!("a blade at {p:?}, seen at level {coarse}, is gone a level nearer") };
            assert!((q[1] - p[1]).abs() <= 2.0 * voxel, "a blade's foot moved {} m between levels (voxel {voxel})", q[1] - p[1]);
        }
        assert!(close.len() >= far.len());
    }
    assert!(seen.last().unwrap().1.len() > seen[0].1.len(), "more stand about the spot as the tiny comes");
}

/// A pit dug in the meadow takes its blades: none stands inside it, and its soil grows none.
#[test]
fn carving_the_meadow_takes_its_blades() {
    let mut world = pond();
    let spot = meadow(&mut world);
    let viewer = rings::finest(TINY);
    let level = viewer + 3;
    let inside = |p: &[f32; 3], c: [f32; 3], r: f32| ((p[0] - c[0]).powi(2) + (p[2] - c[2]).powi(2)).sqrt() < r;
    let before = scattered_over(&mut world, level, spot, 0.1, viewer).into_iter().filter(|(w, p)| p.kind == BLADES && inside(w, spot, 0.07)).count();
    assert!(before > 0, "blades stand at the spot before it is dug");
    let mut body = Body::standing(&mut world.combined(), [spot[0] as f64 + 0.3, 20.0, spot[2] as f64], TINY).unwrap();
    let pit = Edit::carve(Shape::Sphere { radius: 0.1 }, [spot[0], spot[1] + 0.02, spot[2]], 0.0, None, TINY);
    assert!(world.apply(Actor { id: "local", body: &mut body }, Action::Sculpt { edit: pit, hit: spot, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
    let after: Vec<_> = scattered_over(&mut world, level, spot, 0.1, viewer).into_iter().filter(|(w, p)| p.kind == BLADES && inside(w, spot, 0.07)).collect();
    assert!(after.is_empty(), "blades still stand in the pit: {after:?}");
}

/// A person on the same meadow sees tussocks and flowers in every ring about them, at their own
/// height in each, and no blades (they are the tiny's); `sample` gives them no stumps (the law).
#[test]
fn a_person_sees_the_meadow_as_grass_not_stumps() {
    let mut world = pond();
    let spot = meadow(&mut world);
    let viewer = rings::finest(PERSON);
    let mut kinds: BTreeMap<u16, usize> = BTreeMap::new();
    for level in viewer..=WITHIN_A_TILE {
        let d = (72.0 * 2f64.powi(level)) as f32;
        let at = out_west(&mut world, spot, d, PERSON);
        let half = ((16.0 * 2f64.powi(level)) as f32).clamp(1.0, 4.0);
        for (_, p) in scattered_over(&mut world, level, at, half, viewer) {
            *kinds.entry(p.kind).or_default() += 1;
        }
    }
    eprintln!("a person's meadow: {kinds:?}");
    assert!(kinds.get(&TUSSOCKS).is_some_and(|&n| n > 10), "tussocks about a person: {kinds:?}");
    assert!(!kinds.contains_key(&BLADES), "the tiny's blades are not a person's: {kinds:?}");
    let mut area = Wasm::new(&std::fs::read(repo_root().join("made/pond-sketched/area.wasm")).unwrap(), 7, Limits::default()).unwrap();
    let d = area.describe().unwrap();
    assert_eq!(laws::rings_agree(&mut area, &d, 1, 300).unwrap(), Ok(()));
}

#[test]
fn what_a_person_sees_from_afar_is_still_there_up_close() {
    // Played by hand, 2026-12-12: a tussock by the edge of the pond's muddy margin, seen walking
    // up to it, was gone once its chunk came a level nearer. A chunk's corners lie half a metre
    // apart a few rings off, and the nearest of them said grass there; up close, mud. Each asks
    // the area at its own place now, so every level agrees on what it stands on.
    let mut world = pond();
    let viewer = rings::finest(PERSON);
    // Two of the places it happened: a tussock and a flower at the margin's edge.
    for at in [[10.32, 0.0, 24.0], [13.45, 0.0, 17.2]] {
        let at = [at[0], ground(&mut world, at[0], at[2], PERSON), at[2]];
        let mut seen: Vec<Seen> = Vec::new();
        for level in viewer..=viewer + 3 {
            seen.push((level, scattered_over(&mut world, level, at, 3.0, viewer)));
        }
        for pair in seen.windows(2) {
            let (near, far) = (&pair[0], &pair[1]);
            for (w, p) in &far.1 {
                let kept = near.1.iter().any(|(v, q)| q.kind == p.kind && (v[0] - w[0]).abs() < 1e-3 && (v[2] - w[2]).abs() < 1e-3);
                assert!(kept, "kind {} at {w:?}, on level {} and gone on level {}", p.kind, far.0, near.0);
            }
        }
    }
}

/// What is scattered about a tiny in the meadow stays within a budget: every chunk they see, made
/// for them, holds no more than `MOST_A_CHUNK`, and all of them together no more than 60 000.
#[test]
fn what_the_tiny_sees_scattered_is_within_its_budget() {
    let mut world = pond();
    let spot = meadow(&mut world);
    let viewer = rings::finest(TINY);
    let eye = [spot[0] as f64, spot[1] as f64 + 0.016, spot[2] as f64];
    let wanted = rings::wanted(eye, TINY);
    let scatters = world.scatters.clone();
    // Only chunks the ground passes through hold anything: those about its height.
    let keys: Vec<Key> = wanted
        .into_iter()
        .filter(|k| {
            let (o, side) = (k.origin(), k.side());
            o[1] <= spot[1] as f64 + 2.0 && o[1] + side >= spot[1] as f64 - 2.0
        })
        .collect();
    let started = std::time::Instant::now();
    let (mut total, mut most) = (0usize, 0usize);
    let mut by_level: BTreeMap<(i32, u16), usize> = BTreeMap::new();
    for key in &keys {
        let made = chunk::make_scattered(&mut world.region, *key, viewer, &scatters, None, None).unwrap();
        total += made.scattered.len();
        most = most.max(made.scattered.len());
        for p in &made.scattered {
            *by_level.entry((key.level, p.kind)).or_default() += 1;
        }
    }
    eprintln!("by level and kind: {by_level:?}");
    eprintln!("{} chunks, {total} scattered, at most {most} in one ({:.1} s)", keys.len(), started.elapsed().as_secs_f32());
    assert!(most <= scatter::MOST_A_CHUNK);
    assert!(total <= 60_000, "{total} scattered about the tiny");
    assert!(total > 500, "a meadow about the tiny: {total}");
}

/// The law: the pond made before phase Q, blades in `sample`, does not keep it; the pond and the
/// garden as they are do.
#[test]
fn rings_agree_on_the_kept_areas() {
    for path in ["made/pond-sketched/area.wasm", "areas/modules/garden.wasm"] {
        let mut area = Wasm::new(&std::fs::read(repo_root().join(path)).unwrap(), 7, Limits::default()).unwrap();
        let d = area.describe().unwrap();
        assert_eq!(laws::rings_agree(&mut area, &d, 1, 300).unwrap(), Ok(()), "{path}");
    }
}

/// A meadow answered in `sample`, its blades faded in by how fine the viewer sees, as the pond's
/// were before phase Q: the law finds them standing about the tiny and stumps a ring out.
struct BladesInSample;

impl Region for BladesInSample {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<plateau_engine::Answer>) -> plateau_engine::Result<()> {
        out.clear();
        let finest = size * 0.1;
        let seen = (0.005 / finest - 1.0).clamp(0.0, 1.0);
        for p in points {
            let mut d = p[1] * 0.9;
            if seen > 0.0 && p[1] < 0.06 {
                // A blade every 5 cm, 4 cm tall as fully seen.
                let (cx, cz) = ((p[0] / 0.05).floor() * 0.05 + 0.025, (p[2] / 0.05).floor() * 0.05 + 0.025);
                let across = ((p[0] - cx).powi(2) + (p[2] - cz).powi(2)).sqrt() - 0.0026;
                let up = (p[1] - 0.04 * seen).max(0.0);
                d = d.min((across.max(0.0).powi(2) + up * up).sqrt().max(across) * 0.5);
            }
            out.push(plateau_engine::Answer::new(d, Material::Grass));
        }
        Ok(())
    }

    fn describe(&mut self) -> plateau_engine::Result<plateau_engine::Description> {
        let edge = plateau_engine::Edge { ground: vec![0.0; 65], water: None };
        Ok(plateau_engine::Description {
            name: "blades in sample".into(),
            places: Vec::new(),
            borders: plateau_engine::Borders { north: edge.clone(), east: edge.clone(), south: edge.clone(), west: edge },
        })
    }
}

#[test]
fn blades_answered_in_sample_break_rings_agree() {
    let mut area = BladesInSample;
    let d = area.describe().unwrap();
    let verdict = laws::rings_agree(&mut area, &d, 1, 300).unwrap();
    assert!(matches!(&verdict, Err(why) if why.contains("a tiny") && why.contains("scatter")), "{verdict:?}");
}

/// A hill placed on the garden's lawn scatters its own moss sprigs over its mossy shoulders, within
/// its bounds only, and takes the lawn's blades on its grassy crown.
#[test]
fn a_placed_landform_scatters_its_own() {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    let mut world = World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    let at = [38.0f32, 0.0, 50.0];
    let mut body = Body::standing(&mut world.combined(), [33.0, 20.0, 50.0], PERSON).unwrap();
    let placed = world.apply(Actor { id: "local", body: &mut body }, Action::Place { module: "elements/modules/hill.wasm".into(), pos: at, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() });
    assert!(placed.is_done(), "{placed:?}");
    let own = world.scatters.kinds.len() as u16;
    let viewer = rings::finest(TINY);
    let mut found: BTreeMap<u16, usize> = BTreeMap::new();
    let mut outside = 0;
    // Round the hill's mossy shoulders, a little over two metres out, on its surface there.
    for k in 0..8 {
        let a = k as f32 * std::f32::consts::TAU / 8.0;
        let (x, z) = (at[0] + 2.3 * a.cos(), at[2] + 2.3 * a.sin());
        let p = [x, ground(&mut world, x, z, TINY), z];
        for (w, placed) in scattered_over(&mut world, viewer + 5, p, 0.3, viewer) {
            *found.entry(placed.kind).or_default() += 1;
            if placed.kind >= own && ((w[0] - at[0]).abs() > 4.1 || (w[2] - at[2]).abs() > 4.1) {
                outside += 1;
            }
        }
    }
    eprintln!("about the hill: {found:?}");
    assert!(found.range(own..).map(|(_, n)| n).sum::<usize>() > 20, "the hill's own sprigs: {found:?}");
    assert_eq!(outside, 0);
}
