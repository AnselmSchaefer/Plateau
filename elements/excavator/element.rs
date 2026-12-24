//! A small excavator (ISLAND_PLAN.md, I5), a player's machine and no more than that: four wheels and a
//! 15 kW motor under a seat, a boom before it, and a tank that runs on wood. Whoever sits in it and
//! works its levers drives it, and digs with stroke 1: a ball of earth a metre across, twenty-five
//! times what the shovel takes and more, once in a second and a half, for 60 kJ of its tank. What it digs is
//! asked of the world as a shovel's stroke is: it takes earth and no stone, no one else's ground, and
//! nothing a neighbour stands on.

use plateau_sdk::*;

struct Excavator;

const WHEEL: f32 = 0.30;

fn hub(k: u32) -> Point {
    point(if k % 2 == 0 { -0.62 } else { 0.62 }, WHEEL, if k < 2 { -0.75 } else { 0.75 })
}

impl Element for Excavator {
    fn new(_seed: u64) -> Self {
        Excavator
    }

    fn name(&self) -> &str {
        "Excavator"
    }

    fn scene(&self) -> Scene {
        let mut body = MeshBuilder::new();
        body.tint(226, 168, 44);
        body.cuboid(point(0.0, 0.42, 0.0), point(0.48, 0.05, 1.0), Material::Wood);
        body.cuboid(point(0.0, 0.62, 0.66), point(0.44, 0.15, 0.30), Material::Wood);
        body.tint(92, 74, 58);
        body.cuboid(point(0.0, 0.60, 0.12), point(0.22, 0.05, 0.22), Material::Wood);
        body.cuboid(point(0.0, 0.82, 0.32), point(0.22, 0.20, 0.03), Material::Wood);
        // The boom: up from the front, over, and down to the bucket held clear of the ground.
        body.tint(206, 148, 36);
        body.sweep_tube(&[(point(0.0, 0.50, -0.80), 0.06), (point(0.0, 1.35, -1.30), 0.05), (point(0.0, 1.30, -1.85), 0.045)], 8, true, Material::Wood);
        body.tint(120, 122, 128);
        body.cuboid(point(0.0, 1.18, -1.92), point(0.24, 0.10, 0.10), Material::Stone);
        let mut tyre = MeshBuilder::new();
        tyre.tint(48, 46, 44);
        tyre.capsule(point(-0.06, 0.0, 0.0), point(0.06, 0.0, 0.0), WHEEL - 0.02, 14, Material::Wood);
        let mut s = SceneBuilder::new();
        let (a, b) = (s.add_mesh(body.build()), s.add_mesh(tyre.build()));
        s.place(a, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        for k in 0..4 {
            s.spawn(k + 1, b, hub(k), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        s.build()
    }

    fn parts(&self) -> Vec<Part> {
        let mut parts: Vec<Part> = (0..4).map(|k| Part::wheel(hub(k), WHEEL).mass(25.0).brakes()).map(|p| if p.at.z < 0.0 { p.steers(0.5) } else { p }).collect();
        parts.push(Part::motor(point(0.0, 0.5, 0.7), 15_000.0, 220.0, &[2, 3]));
        parts
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("seat", point(0.0, 0.65, 0.10), 0.0, 1.0, 2.2, 160.0)],
            controls: vec![Control::from_seat("levers", 0, point(0.0, 0.95, -0.3), 1.0, 2.2, &["drive", "steer"], &["brake"])],
            climbs: vec![],
        }
    }

    fn workings(&self) -> Workings {
        Workings {
            strokes: vec![Stroke::new(1, "dig", Deed::Dig, point(0.0, 0.98, -2.05), 0.5, 2.6, 90).worked(0, 60_000.0)],
            tank: Some(Tank::full(40.0e6, &[Material::Wood])),
            ..Workings::default()
        }
    }

    fn control(&mut self, inputs: &Inputs, _worker: &PlayerState, _time: f32) -> Vec<Command> {
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let go = if brake > 0.0 { 0.0 } else { inputs.axis(0) };
        let steer = inputs.axis(1);
        vec![drive(2, go, 0.0, brake), drive(3, go, 0.0, brake), drive(0, 0.0, steer, brake), drive(1, 0.0, steer, brake)]
    }
}

element!(Excavator);
