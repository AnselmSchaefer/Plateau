//! A garden bench (`elements/bench/element.rs`): a long plank seat on two pairs of legs, with a
//! slatted back, all of wood.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted: it stands on `y >= 0`): the seat,
//! legs and back are one solid mesh. What it offers a character (`affordances`, WORLD_PLAN.md phase
//! M): two seats on its plank, side by side, facing away from its back, each for a person (1 to
//! 2.2 m tall, up to 200 kg). A tiny is told it is too small for it.

use plateau_sdk::*;

struct Bench {
    seed: u64,
}

/// How long the plank is, how high its top, how deep.
const LONG: f32 = 1.6;
const TOP: f32 = 0.46;
const DEEP: f32 = 0.42;

impl Element for Bench {
    fn new(seed: u64) -> Self {
        Bench { seed }
    }

    fn name(&self) -> &str {
        "Garden Bench"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 23);
        let mut wood = MeshBuilder::new();
        let shade = |s: &mut Seeds| (182.0 + s.next(-12.0, 12.0)) as u8;
        // The seat: three planks along its length, a finger's gap between them.
        for k in 0..3 {
            let z = (k as f32 - 1.0) * (DEEP / 3.0);
            let c = shade(&mut s);
            wood.tint(c, (c as f32 * 0.78) as u8, (c as f32 * 0.56) as u8);
            wood.cuboid(point(0.0, TOP - 0.025, z), point(0.5 * LONG, 0.025, DEEP / 6.0 - 0.006), Material::Wood);
        }
        // Two pairs of legs, a rail between each pair under the seat.
        wood.tint(138, 100, 70);
        for x in [-0.5 * LONG + 0.12, 0.5 * LONG - 0.12] {
            for z in [-0.5 * DEEP + 0.05, 0.5 * DEEP - 0.05] {
                wood.cuboid(point(x, 0.5 * (TOP - 0.05), z), point(0.035, 0.5 * (TOP - 0.05), 0.035), Material::Wood);
            }
            wood.cuboid(point(x, 0.12, 0.0), point(0.025, 0.025, 0.5 * DEEP - 0.04), Material::Wood);
        }
        // The back: two posts rising from the rear legs, two slats across them, leaning back a little.
        for x in [-0.5 * LONG + 0.12, 0.5 * LONG - 0.12] {
            wood.capsule(point(x, TOP, 0.5 * DEEP - 0.05), point(x, TOP + 0.42, 0.5 * DEEP + 0.03), 0.032, 6, Material::Wood);
        }
        for (k, y) in [TOP + 0.18, TOP + 0.36].into_iter().enumerate() {
            let c = shade(&mut s);
            wood.tint(c, (c as f32 * 0.78) as u8, (c as f32 * 0.56) as u8);
            let z = 0.5 * DEEP - 0.04 + 0.04 * (k as f32 + 0.5);
            wood.cuboid(point(0.0, y, z), point(0.5 * LONG, 0.055, 0.018), Material::Wood);
        }
        let mut sc = SceneBuilder::new();
        let m = sc.add_mesh(wood.build());
        sc.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.build()
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![
                Seat::new("left end", point(-0.38, TOP, -0.03), 0.0, 1.0, 2.2, 200.0),
                Seat::new("right end", point(0.38, TOP, -0.03), 0.0, 1.0, 2.2, 200.0),
            ],
            controls: Vec::new(),
            climbs: Vec::new(),
        }
    }
}

element!(Bench);
