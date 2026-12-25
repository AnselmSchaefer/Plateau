//! An undershot water wheel (ISLAND_PLAN.md, I5): 1.8 m across, on posts driven into the bed of a stream,
//! its axle across the water (x) and its stream along z. The world measures how the water falls past
//! it: in a river it turns, on a pond it stands. Its axle reaches out to one side, where a belt takes its
//! work to any machine with a shaft within 2.5 m.

use plateau_sdk::*;

struct Wheel {
    turned: f32,
}

const R: f32 = 0.9;
const AXLE: f32 = 1.0;

impl Element for Wheel {
    fn new(_seed: u64) -> Self {
        Wheel { turned: 0.0 }
    }

    fn name(&self) -> &str {
        "Water wheel"
    }

    fn scene(&self) -> Scene {
        let mut frame = MeshBuilder::new();
        frame.tint(126, 96, 68);
        for x in [-0.55f32, 0.55] {
            frame.cuboid(point(x, 0.30, 0.0), point(0.06, 0.74, 0.06), Material::Wood);
        }
        frame.tint(90, 92, 98);
        frame.capsule(point(-0.6, AXLE, 0.0), point(1.5, AXLE, 0.0), 0.035, 8, Material::Wood);
        let mut wheel = MeshBuilder::new();
        wheel.tint(156, 116, 78);
        for x in [-0.36f32, 0.36] {
            let rim: Vec<(Point, f32)> = (0..=20).map(|k| TAU * k as f32 / 20.0).map(|a| (point(x, (R - 0.12) * sin(a), (R - 0.12) * cos(a)), 0.03)).collect();
            wheel.sweep_tube(&rim, 6, false, Material::Wood);
        }
        for k in 0..12 {
            let a = TAU * k as f32 / 12.0;
            let (s, c) = (sin(a), cos(a));
            let at = |r: f32, x: f32| point(x, r * s, r * c);
            wheel.quad4(at(0.62, -0.38), at(0.62, 0.38), at(R, 0.38), at(R, -0.38));
        }
        let mut s = SceneBuilder::new();
        let (a, b) = (s.add_mesh(frame.build()), s.add_mesh(wheel.build()));
        s.place(a, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.spawn(1, b, point(0.0, AXLE, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        s.build()
    }

    fn tick(&mut self, dt: f32, _now: &Now) -> Vec<Command> {
        self.turned += 0.9 * dt;
        vec![Command::SetTransform(instance(1, 1, point(0.0, AXLE, 0.0), Quat::from_axis_angle(point(1.0, 0.0, 0.0), self.turned), point(1.0, 1.0, 1.0), false))]
    }

    fn workings(&self) -> Workings {
        Workings {
            water_wheel: Some(WaterWheel::new(point(0.0, AXLE, 0.0), point(1.0, 0.0, 0.0), R, 0.76)),
            shaft: Some(Shaft::new(1, point(1.5, AXLE, 0.0), 2.5)),
            ..Workings::default()
        }
    }
}

trait Quad4 {
    fn quad4(&mut self, a: Point, b: Point, c: Point, d: Point);
}

/// A board seen from both sides.
impl Quad4 for MeshBuilder {
    fn quad4(&mut self, a: Point, b: Point, c: Point, d: Point) {
        self.flat_tri(a, b, c, Material::Wood).flat_tri(a, c, d, Material::Wood).flat_tri(c, b, a, Material::Wood).flat_tri(d, c, a, Material::Wood);
    }
}

element!(Wheel);
