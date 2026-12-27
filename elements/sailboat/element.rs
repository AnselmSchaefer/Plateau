//! A small sailboat (`elements/sailboat/element.rs`), WORLD_PLAN.md phase N: a hull, a sail and a
//! rudder, and no motor. The rule book's wind fills its sail; in calm air it lies still. Its rudder
//! is a fin under its stern: a wing in the water, turned by the tiller, which pushes its stern aside
//! as it moves (as a wing lifts in air), so it steers only under way.
//!
//! What it offers a character (phase M): a helm seat, for a person (1 to 2.4 m), and its sheet and
//! tiller, worked from it: `trim` (-1 to 1) turns the sail about its mast, `tiller` (left is
//! positive) turns the rudder.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted): its hull and seat are solid;
//! its mast is shown, and its sail (id 1), turned as it is trimmed.

use plateau_sdk::*;

struct Sailboat {
    seed: u64,
}

const SEAT_Y: f32 = 0.48;
const MAST_Z: f32 = -0.25;
/// How far the sail turns trimmed, and the rudder with the tiller.
const TRIM: f32 = 1.1;
const RUDDER: f32 = 0.5;

impl Element for Sailboat {
    fn new(seed: u64) -> Self {
        Sailboat { seed }
    }

    fn name(&self) -> &str {
        "Sailboat"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 47);
        let shade = (182.0 + s.next(-12.0, 12.0)) as u8;
        // The hull: a bottom and two sides of planks, a seat at the stern.
        let mut hull = MeshBuilder::new();
        hull.tint(shade, (shade as f32 * 0.8) as u8, (shade as f32 * 0.6) as u8);
        hull.cuboid(point(0.0, 0.03, 0.0), point(0.58, 0.03, 1.45), Material::Wood);
        hull.tint(210, 178, 138);
        for side in [-1.0f32, 1.0] {
            hull.cuboid(point(side * 0.56, 0.3, 0.0), point(0.03, 0.3, 1.40), Material::Wood);
        }
        hull.cuboid(point(0.0, 0.3, -1.42), point(0.56, 0.3, 0.03), Material::Wood);
        hull.cuboid(point(0.0, 0.3, 1.42), point(0.56, 0.3, 0.03), Material::Wood);
        hull.cuboid(point(0.0, SEAT_Y - 0.03, 0.85), point(0.52, 0.03, 0.22), Material::Wood);
        // The mast, and the rudder's blade under the stern (shown).
        let mut rig = MeshBuilder::new();
        rig.tint(138, 102, 70);
        rig.stiff(point(0.0, 0.03, MAST_Z));
        rig.capsule(point(0.0, 0.06, MAST_Z), point(0.0, 3.25, MAST_Z), 0.04, 6, Material::Wood);
        rig.stiff(point(0.0, 0.05, 1.42));
        rig.cuboid(point(0.0, -0.12, 1.5), point(0.015, 0.18, 0.12), Material::Wood);
        // The sail, about its mast.
        let mut sail = MeshBuilder::new();
        sail.moving(point(0.0, 0.03, 0.0));
        sail.tint(244, 240, 224);
        sail.cuboid(point(0.0, 1.75, 0.0), point(0.9, 1.25, 0.012), Material::Leaf);
        let mut sc = SceneBuilder::new();
        let m_hull = sc.add_mesh(hull.build());
        let m_rig = sc.add_mesh(rig.build());
        let m_sail = sc.add_mesh(sail.build());
        sc.place(m_hull, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_rig, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.spawn(1, m_sail, point(0.0, 0.0, MAST_Z), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            // 0: its hull, closed; 1: its sail, square across it until trimmed (a wind from astern
            // fills it); 2: its rudder, a fin in the water under the stern (its up across).
            Part::hull(point(0.0, 0.3, 0.0), point(0.58, 0.3, 1.45)),
            Part::sail(point(0.0, 1.75, MAST_Z), 4.4).axis(point(0.0, 0.0, -1.0)).steers(TRIM),
            Part::wing(point(0.0, -0.12, 1.5), point(1.0, 0.0, 0.0), 0.36, 0.24).steers(RUDDER),
        ]
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("helm seat", point(0.0, SEAT_Y, 0.85), 0.0, 1.0, 2.4, 160.0)],
            controls: vec![Control::from_seat("sheet and tiller", 0, point(0.0, 0.62, 1.1), 1.0, 2.4, &["trim", "tiller"], &[])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, _worker: &PlayerState, _time: f32) -> Vec<Command> {
        let (trim, tiller) = (inputs.axis(0), inputs.axis(1));
        vec![
            drive(1, 0.0, trim, 0.0),
            drive(2, 0.0, tiller, 0.0),
            Command::SetTransform(instance(1, 2, point(0.0, 0.0, MAST_Z), Quat::from_y(trim * TRIM), point(1.0, 1.0, 1.0), false)),
        ]
    }
}

element!(Sailboat);
