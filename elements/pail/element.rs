//! A wooden pail with a bow to carry it by. Dipped in water it is full; thrown at what burns, that is
//! out and stays wet a while (`Deed::Douse`), and the pail is empty again.

use plateau_sdk::*;

struct Pail;

const STAVES: u16 = 1;

impl Element for Pail {
    fn new(_seed: u64) -> Self {
        Pail
    }

    fn name(&self) -> &str {
        "Pail"
    }

    fn scene(&self) -> Scene {
        let mut b = MeshBuilder::new();
        b.tint(188, 150, 104);
        // Its bottom, flat and a little wider than the staves' foot, so it stands on that and not on
        // their ends; and twelve staves leaning out a little.
        b.lathe(point(0.0, 0.0, 0.0), &[(0.0, 0.0), (0.13, 0.0), (0.13, 0.026), (0.0, 0.026)], 12, Material::Wood);
        for k in 0..12 {
            let a = TAU * k as f32 / 12.0;
            let (x, z) = (cos(a), sin(a));
            b.sweep_tube(&[(point(0.098 * x, 0.012, 0.098 * z), 0.028), (point(0.125 * x, 0.24, 0.125 * z), 0.034)], 6, true, Material::Wood);
        }
        // The bow, from rim to rim.
        b.tint(112, 84, 58);
        let bow: Vec<(Point, f32)> = (0..=8).map(|k| {
            let a = PI * k as f32 / 8.0;
            (point(0.125 * cos(a), 0.22 + 0.16 * sin(a), 0.0), 0.009)
        }).collect();
        b.sweep_tube(&bow, 8, true, Material::Wood);
        let mut s = SceneBuilder::new();
        let m = s.add_mesh(b.build());
        s.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn gear(&self) -> Gear {
        Gear {
            grips: vec![Grip::new(1, "bow", point(0.0, 0.38, 0.0), point(1.0, 0.0, 0.0), point(0.0, 0.0, -1.0), 0.02)],
            wears: vec![Wear::new(STAVES, "staves", 100_000)],
            edges: vec![ToolEdge::new(1, "rim", Deed::Douse, point(0.0, 0.2, -0.125), 30, STAVES)],
            ..Gear::default()
        }
    }
}

element!(Pail);
