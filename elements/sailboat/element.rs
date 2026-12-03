//! Wind-driven wooden sailboat (`elements/sailboat/element.rs`; WORLD_PLAN.md, phase N).
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted). Declares a buoyant hull, a
//! trimmed canvas sail (`Part::Sail`), and a stern rudder paddle — NO motor! In calm air (`wind =
//! 0`), it sits still; in a breeze (`RuleBook::physics.wind`), the sail catches the wind and moves
//! it across the water.

use plateau_sdk::*;

struct Sailboat {
    seed: u64,
}

const SEAT_Y: f32 = 0.48;
const MAST_Z: f32 = -0.25;

impl Element for Sailboat {
    fn new(seed: u64) -> Self {
        Sailboat { seed }
    }

    fn name(&self) -> &str {
        "Sailboat"
    }

    fn scene(&self) -> Scene {
        let _ = self.seed;
        let mut hull = MeshBuilder::new();
        // Compact wooden boat hull (y >= 0.0 so unrooted).
        hull.tint(182, 146, 108);
        hull.cuboid(point(0.0, 0.18, 0.0), point(0.58, 0.18, 1.45), Material::Wood);
        hull.tint(210, 178, 138);
        hull.cuboid(point(-0.56, 0.46, 0.0), point(0.06, 0.16, 1.40), Material::Wood);
        hull.cuboid(point(0.56, 0.46, 0.0), point(0.06, 0.16, 1.40), Material::Wood);
        hull.cuboid(point(0.0, SEAT_Y - 0.03, 0.65), point(0.52, 0.035, 0.22), Material::Wood);

        // Mesh 1: Non-solid mast (kept out of the solid hull height so draft is the hull's alone).
        let mut mast = MeshBuilder::new();
        mast.tint(138, 102, 70);
        mast.capsule(point(0.0, 0.30, MAST_Z), point(0.0, 3.25, MAST_Z), 0.04, 6, Material::Wood);

        // Mesh 2: Animated trimmed sail (id 1, non-solid).
        let mut sail = MeshBuilder::new();
        sail.tint(244, 240, 224);
        sail.cuboid(point(0.0, 1.70, 0.72), point(0.03, 1.25, 0.72), Material::Leaf);

        let mut sc = SceneBuilder::new();
        let m_hull = sc.add_mesh(hull.build());
        let m_mast = sc.add_mesh(mast.build());
        let m_sail = sc.add_mesh(sail.build());
        sc.place(m_hull, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_mast, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.spawn(1, m_sail, point(0.0, 0.0, MAST_Z), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("helm seat", point(0.0, SEAT_Y, 0.65), 0.0, 1.0, 2.4, 160.0)],
            controls: vec![Control::from_seat("sheet & tiller", 0, point(0.0, 0.62, 0.95), 1.0, 2.4, &["trim", "tiller"], &[])],
        }
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            // 0: Buoyant hull.
            Part::hull(point(0.0, 0.22, 0.0), 1.45, 0.85),
            // 1: Mainsail catching world wind (neutral normal along -z so tailwind pushes ahead).
            Part::sail(point(0.0, 1.80, MAST_Z + 0.5), point(0.0, 0.0, -1.0), 4.2),
            // 2: Stern rudder / sculling oar (minor water steering).
            Part::paddle(point(0.0, 0.16, 1.48), point(1.0, 0.0, 0.0), 0.12),
        ]
    }

    fn control(&mut self, inputs: &Inputs, _player: &PlayerState) -> Vec<Command> {
        let trim = inputs.axis(0);
        let tiller = inputs.axis(1);
        vec![
            Command::Drive(PartInput::effort(1, trim)),
            Command::Drive(PartInput::effort(2, tiller * 0.5)),
            Command::SetTransform(instance(1, 2, point(0.0, 0.0, MAST_Z), Quat::from_y(trim * 1.1), point(1.0, 1.0, 1.0), false)),
        ]
    }
}

element!(Sailboat);
