//! Phase Y (`WORLD_PLAN.md`), seeing far: what the coarse rings draw. Played by hand 2026-12-05 from
//! the windmill's lookout: a brook 30 cm deep was drawn as its muddy bed, its top low, and a trunk
//! was lost between the corners of voxels of a metre; R2 (`0.12.0`) mended both.

use std::path::PathBuf;

use plateau_engine::chunk::{self, Key, Making};
use plateau_engine::wasm::{Limits, Wasm};
use plateau_engine::{Answer, Borders, Description, Edge, Material, Region, Result, laws};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Flat ground 4.3 m up, a post 0.6 m across standing on it at (10.5, 10.5), 7 m tall, and a
/// channel along x, 1.2 m wide and 0.28 m deep about z = 20.8 (its bed off every level's grid),
/// full of water to the brim.
struct PostAndBrook;

impl Region for PostAndBrook {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
        out.clear();
        for p in points {
            let channel = ((p[1] - 4.3).abs() - 0.28).max((p[2] - 20.8).abs() - 0.6);
            let ground = (p[1] - 4.3).max(-channel);
            let water = (p[1] - 4.3).max(channel);
            let post = ((p[0] - 10.5).hypot(p[2] - 10.5) - 0.3).max((p[1] - 7.8).abs() - 3.5);
            let mut a = Answer::new(ground, Material::Mud);
            if water < a.distance {
                a = Answer::new(water, Material::Water);
            }
            if post < a.distance {
                a = Answer::new(post, Material::Wood);
            }
            // The water told apart (`0.12.0`): its own shape, below its level, a metre into its
            // banks and on down through its bed.
            a.water = (p[1] - 4.3).max((p[2] - 20.8).abs() - 1.6);
            out.push(a);
        }
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        let edge = Edge { ground: vec![4.3; 65], water: None };
        Ok(Description { name: "a post and a brook".into(), places: Vec::new(), borders: Borders { north: edge.clone(), east: edge.clone(), south: edge.clone(), west: edge } })
    }
}

/// The chunk of `level` holding `at`, its vertices where they are in the world (not its frame),
/// and only those clear of its edges (its skirts hang down there); flat stretches not simplified,
/// so every cell's vertex is there to look at.
fn mesh(level: i32, at: [f32; 3]) -> Vec<([f32; 3], Material)> {
    let side = 32.0 * 2f32.powi(level);
    let key = Key::new(level, at.map(|c| (c / side).floor() as i32));
    let o = key.origin();
    let m = chunk::make_with(&mut PostAndBrook, key, Making { simplify: false, ..Making::default() }).unwrap().mesh.expect("a surface");
    m.positions
        .iter()
        .zip(&m.materials)
        .map(|(p, m)| ([0, 1, 2].map(|a| (o[a] + p[a] as f64) as f32), *m))
        .filter(|(p, _)| {
            // Clear of the last cell's skirt by more than a voxel.
            let clear = 0.6f32.max(1.5 * 2f32.powi(level));
            [0, 2].iter().all(|&a| p[a] - (o[a] as f32) > clear && (o[a] as f32) + side - p[a] > clear)
        })
        .collect()
}

#[test]
fn a_shallow_brook_is_drawn_as_water_in_a_far_ring() {
    for level in [-1, 0, 1] {
        let m = mesh(level, [10.0, 4.3, 20.8]);
        // Drawn up to a quarter of a metre low in coarse voxels: inside the brook the area's
        // distance is to its bed just below, not to the water's top (the union's distances
        // inside are short), and the surface is placed between them.
        let over: Vec<Material> = m.iter().filter(|(p, _)| (p[2] - 20.8).abs() < 0.3 && p[1] > 3.95 && p[1] < 4.35).map(|(_, m)| *m).collect();
        assert!(!over.is_empty(), "level {level}: the brook's surface is drawn");
        let water = over.iter().filter(|m| **m == Material::Water).count();
        assert_eq!(water, over.len(), "level {level}: the brook's surface is water, not its bed: {over:?}");
    }
}

/// R2's mend (`0.12.0`): the water told apart from the bed under it, its top is drawn at its level
/// however coarse the voxels (it was up to a quarter of a metre low).
#[test]
fn a_shallow_brook_is_drawn_at_its_level_in_a_far_ring() {
    for level in [-1, 0, 1] {
        let m = mesh(level, [10.0, 4.3, 20.8]);
        let over: Vec<f32> = m.iter().filter(|(p, _)| (p[2] - 20.8).abs() < 0.3 && p[1] > 3.5 && p[1] < 5.0).map(|(p, _)| p[1]).collect();
        assert!(!over.is_empty(), "level {level}: the brook's surface is drawn");
        for y in over {
            assert!((y - 4.3).abs() < 0.03, "level {level}: the brook's top drawn at {y}, not its level 4.3");
        }
    }
}

/// Flat ground at nought, a trunk 0.6 m across at (30.5, 30.5) up to 6 m, and a crown of 2 m about
/// 7 m up: as thick as a voxel far off when `thick` (`View::drawn_at_least`), or not.
struct Crowned {
    thick: bool,
}

impl Region for Crowned {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        out.clear();
        let r = if self.thick { 0.3f32.max(0.75 * size / 20.0) } else { 0.3 };
        for p in points {
            let trunk = ((p[0] - 30.5).hypot(p[2] - 30.5) - r).max((p[1] - 3.0).abs() - 3.5);
            let crown = (((p[0] - 30.5).powi(2) + (p[1] - 7.0).powi(2) + (p[2] - 30.5).powi(2)).sqrt()) - 2.0;
            let ground = p[1];
            out.push(Answer::new(ground.min(trunk).min(crown), if ground < trunk.min(crown) { Material::Soil } else { Material::Wood }));
        }
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        let edge = Edge { ground: vec![0.0; 65], water: None };
        Ok(Description { name: "a tree".into(), places: Vec::new(), borders: Borders { north: edge.clone(), east: edge.clone(), south: edge.clone(), west: edge } })
    }
}

/// The law (R2, from Y's trunk): a crown on a trunk thinner than a far voxel is drawn floating;
/// the trunk drawn a voxel thick for a far viewer holds it up.
#[test]
fn a_crown_on_a_thin_trunk_floats_far_off() {
    let d = Crowned { thick: false }.describe().unwrap();
    let verdict = laws::nothing_floats_far(&mut Crowned { thick: false }, &d).unwrap();
    let why = verdict.expect_err("a trunk lost between far corners leaves its crown floating");
    assert!(why.contains("floating"), "{why}");
    assert_eq!(laws::nothing_floats_far(&mut Crowned { thick: true }, &d).unwrap(), Ok(()));
}

/// The kept areas keep it: the pond's trees and its heron's nest, the forest's trees, the garden.
#[test]
fn nothing_floats_far_off_in_the_kept_areas() {
    for path in ["made/pond-sketched/area.wasm", "made/forest-beside-pond/area.wasm", "areas/modules/garden.wasm", "areas/modules/brook-off-the-edge.wasm"] {
        let mut area = Wasm::new(&std::fs::read(repo_root().join(path)).unwrap(), 7, Limits::default()).unwrap();
        let d = area.describe().unwrap();
        assert_eq!(laws::nothing_floats_far(&mut area, &d).unwrap(), Ok(()), "{path}");
    }
}

/// Ground height at `(x, z)` found by marching down from `start_y` to `min_y`.
fn ground_at(area: &mut dyn Region, x: f32, z: f32, start_y: f32, min_y: f32) -> f32 {
    let mut out = Vec::new();
    let mut y = start_y;
    while y > min_y {
        area.sample(&[[x, y, z]], 1.7, &mut out).unwrap();
        if out[0].distance < 0.02 {
            break;
        }
        y -= out[0].distance.max(0.01);
    }
    y
}

/// Played by hand, 2026-12-12: the forest's bushes and boulders faded by shrinking, were all but
/// gone in chunks of half-metre voxels (from some 24 m off) and rose out of the ground as a person
/// walked up. They are drawn whole, as the log across its pool is, in chunks of a metre's voxels.
#[test]
fn the_forest_s_bushes_are_whole_from_afar() {
    let mut area = Wasm::new(&std::fs::read(repo_root().join("made/forest-beside-pond/area.wasm")).unwrap(), 7, Limits::default()).unwrap();
    // Three of its bushes and three of its boulders, and how far their ground is above nought.
    let features = [
        (26.5f32, 30.5f32, 0.8f32, Material::Leaf, "bush"),
        (17.5, 38.0, 0.7, Material::Leaf, "bush"),
        (5.5, 14.0, 0.6, Material::Leaf, "bush"),
        (25.5, 52.0, 0.8, Material::Stone, "boulder"),
        (28.0, 15.0, 1.0, Material::Stone, "boulder"),
        (37.8, 30.0, 0.9, Material::Stone, "boulder"),
    ];
    for (x, z, r, mat, what) in features {
        let y = ground_at(&mut area, x + 3.0, z, 6.0, -5.0).min(ground_at(&mut area, x - 3.0, z, 6.0, -5.0));
        for level in [-1, 0] {
            let side = 32.0 * 2f32.powi(level);
            let key = Key::new(level, [x, y, z].map(|c| (c / side).floor() as i32));
            let o = key.origin();
            let m = chunk::make(&mut area, key).unwrap().mesh.expect("a surface");
            let tall = m
                .positions
                .iter()
                .zip(&m.materials)
                .map(|(p, m)| ([0, 1, 2].map(|a| (o[a] + p[a] as f64) as f32), *m))
                .filter(|(p, m)| *m == mat && (p[0] - x).hypot(p[2] - z) < 2.0 * r && p[1] < y + 3.0)
                .map(|(p, _)| p[1] - y)
                .fold(f32::MIN, f32::max);
            let min_tall = if mat == Material::Leaf { 0.3 } else { 0.2 };
            assert!(tall > min_tall, "the {what} at ({x}, {z}) in voxels of {} m: {tall:.2} m tall", 2f32.powi(level));
        }
    }
}

/// The eggs in the pond's heron's nest, four metres up its tree, shrank as they were drawn coarser
/// and were all but gone from 12 m off. They are whole in chunks of a metre's voxels too.
#[test]
fn the_heron_s_eggs_are_whole_from_afar() {
    let mut area = Wasm::new(&std::fs::read(repo_root().join("made/pond-sketched/area.wasm")).unwrap(), 7, Limits::default()).unwrap();
    // The nest stands at (53, 17); its ground, found beside the tree.
    let (x, z) = (53.0f32, 17.0f32);
    let y = ground_at(&mut area, x + 6.0, z, 12.0, -10.0);
    let egg = [x + 1.0, y + 4.34, z + 0.9];
    for level in [-2, -1, 0] {
        let side = 32.0 * 2f32.powi(level);
        let key = Key::new(level, egg.map(|c| (c / side).floor() as i32));
        let o = key.origin();
        let m = chunk::make(&mut area, key).unwrap().mesh.expect("a surface");
        let eggs = m
            .positions
            .iter()
            .zip(&m.materials)
            .map(|(p, m)| ([0, 1, 2].map(|a| (o[a] + p[a] as f64) as f32), *m))
            .filter(|(p, m)| *m == Material::Stone && (p[0] - egg[0]).hypot(p[2] - egg[2]) < 1.5 && p[1] > y + 3.5)
            .count();
        assert!(eggs > 0, "no eggs in the nest in voxels of {} m", 2f32.powi(level));
    }
}

/// A small floating SDF prop (e.g. a bird perched on `Scene`-layer legs) that floats at both coarse
/// and fine levels is accepted by `nothing_floats_far` without blowing up sample counts on `level = 3`.
#[test]
fn floating_prop_at_coarse_level_stays_cheap_and_accepted() {
    struct FloatingProp {
        with_prop: bool,
        sampled: usize,
    }
    impl Region for FloatingProp {
        fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
            self.sampled += points.len();
            out.clear();
            for p in points {
                let ground = p[1];
                if !self.with_prop {
                    out.push(Answer::new(ground, Material::Soil));
                    continue;
                }
                // Centered on a coarse (8 m) grid corner at (32, 16, 32), radius 1.2 m so it hits
                // every far level including level = 3 without touching the ground at FINER_LEVEL.
                let prop = ((p[0] - 32.0).powi(2) + (p[1] - 16.0).powi(2) + (p[2] - 32.0).powi(2)).sqrt() - 1.2;
                out.push(Answer::new(ground.min(prop), if ground < prop { Material::Soil } else { Material::Wood }));
            }
            Ok(())
        }
        fn describe(&mut self) -> Result<Description> {
            let edge = Edge { ground: vec![0.0; 65], water: None };
            Ok(Description { name: "floating prop".into(), places: Vec::new(), borders: Borders { north: edge.clone(), east: edge.clone(), south: edge.clone(), west: edge } })
        }
    }
    let mut base = FloatingProp { with_prop: false, sampled: 0 };
    let d = base.describe().unwrap();
    assert_eq!(laws::nothing_floats_far(&mut base, &d).unwrap(), Ok(()));
    let mut area = FloatingProp { with_prop: true, sampled: 0 };
    assert_eq!(laws::nothing_floats_far(&mut area, &d).unwrap(), Ok(()));
    let extra = area.sampled.saturating_sub(base.sampled);
    // Dense sampling on level = 3 alone added > 680k points; lazy frontier BFS across all 4 levels stays tiny.
    assert!(extra < 20_000, "stands_finer sampled too many extra points: {extra} (total {}, base {})", area.sampled, base.sampled);
}

/// What floats at every level is not this law's, in a shaft narrower than the ground is looked for
/// as over it: the finer look reaches below the piece, not only below the ground found.
#[test]
fn a_prop_floating_in_a_shaft_is_not_taken_to_stand() {
    struct Shaft;
    impl Region for Shaft {
        fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
            out.clear();
            for p in points {
                let (dx, dz) = (p[0] - 32.0, p[2] - 32.0);
                let ground = p[1].max(1.5 - dx.abs().max(dz.abs()));
                let prop = (dx * dx + (p[1] + 1.3).powi(2) + dz * dz).sqrt() - 0.95;
                out.push(Answer::new(ground.min(prop), if ground < prop { Material::Soil } else { Material::Wood }));
            }
            Ok(())
        }
        fn describe(&mut self) -> Result<Description> {
            let edge = Edge { ground: vec![0.0; 65], water: None };
            Ok(Description { name: "shaft".into(), places: Vec::new(), borders: Borders { north: edge.clone(), east: edge.clone(), south: edge.clone(), west: edge } })
        }
    }
    let d = Shaft.describe().unwrap();
    assert_eq!(laws::nothing_floats_far(&mut Shaft, &d).unwrap(), Ok(()));
}
