//! Phase Y (`WORLD_PLAN.md`), seeing far: what the coarse rings draw. Played by hand 2026-12-05 from
//! the windmill's lookout: a brook 30 cm deep was drawn as its muddy bed.

use plateau_engine::chunk::{self, Key, Making};
use plateau_engine::{Answer, Borders, Description, Edge, Material, Region, Result};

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
            let mut a = Answer { distance: ground, material: Material::Mud };
            if water < a.distance {
                a = Answer { distance: water, material: Material::Water };
            }
            if post < a.distance {
                a = Answer { distance: post, material: Material::Wood };
            }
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
        .filter(|(p, _)| [0, 2].iter().all(|&a| p[a] - (o[a] as f32) > 0.6 && (o[a] as f32) + side - p[a] > 0.6))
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
