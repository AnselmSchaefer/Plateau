```rust
//! A billet saw (`made/elements/billet-saw/element.rs`).
//!
//! A sturdy waist-high wooden trestle bed with a circular saw at its middle. A piece of wood laid
//! lengthwise in the bed (up to 2.5 m) is cut into billets 0.4 m long while its shaft is turned
//! by whatever it is coupled to (a water wheel up to 2 m off). It has no engine of its own: the
//! engine's `mill` does the cutting while power reaches it through the `shaft`.
//!
//! The bed runs along x. Its slats' tops are at y = 0.86, its side boards rise to y = 0.98, and
//! the open bed between them (where the wood lies) is the mill's bed. The saw sits under the
//! slats at x = 0, its rim just showing between them; its axle runs out along +x to a pulley at
//! the bed's east end, which is the shaft.

use plateau_sdk::*;

struct BilletSaw {
    seed: u64,
}

/// The slats' top: where laid wood rests.
const BED_FLOOR: f32 = 0.86;
/// The side boards' top.
const RAIL_TOP: f32 = 0.98;
/// Half the bed's length along x, and half its open width between the side boards.
const BED_HALF_LEN: f32 = 1.32;
const BED_HALF_WIDE: f32 = 0.235;
/// The trestles' places along x.
const TRESTLE_X: f32 = 1.05;
/// The saw's hub, its radius, and the axle's end (the pulley: the shaft).
const HUB: Point = Point { x: 0.0, y: 0.70, z: 0.0 };
const BLADE_R: f32 = 0.21;
const PULLEY: Point = Point { x: 1.56, y: 0.70, z: 0.0 };

impl BilletSaw {
    fn wood_tint(&self, k: usize, m: &mut MeshBuilder) {
        let mut s = Seeds::of(self.seed, k);
        let d = s.next(-12.0, 12.0);
        let r = (176.0 + d) as u8;
        let g = (140.0 + d * 0.8) as u8;
        let b = (104.0 + d * 0.6) as u8;
        m.tint(r, g, b);
    }
}

impl Element for BilletSaw {
    fn new(seed: u64) -> Self {
        BilletSaw { seed }
    }

    fn name(&self) -> &str {
        "Billet Saw"
    }

    fn scene(&self) -> Scene {
        // Mesh 0: the frame, solid. Two A-trestles, stretchers, slats and side boards.
        let mut frame = MeshBuilder::new();
        for (i, &x) in [-TRESTLE_X, TRESTLE_X].iter().enumerate() {
            self.wood_tint(10 + i, &mut frame);
            // Splayed legs, feet sunk a little below the ground.
            for &side in &[-1.0f32, 1.0] {
                frame.sweep_tube(
                    &[(point(x, -0.15, 0.44 * side), 0.05), (point(x, 0.76, 0.22 * side), 0.045)],
                    8,
                    true,
                    Material::Wood,
                );
            }
            // Cap beam across the legs' tops, carrying the bed.
            frame.cuboid(point(x, 0.77, 0.0), point(0.06, 0.03, 0.33), Material::Wood);
            // A low tie across the legs.
            frame.cuboid(point(x, 0.22, 0.0), point(0.035, 0.035, 0.38), Material::Wood);
        }
        // Stretchers along the bed between the trestles, clear of the saw's axle.
        self.wood_tint(20, &mut frame);
        for &side in &[-1.0f32, 1.0] {
            frame.cuboid(point(0.0, 0.26, 0.32 * side), point(TRESTLE_X, 0.035, 0.035), Material::Wood);
        }
        // Slats across the bed, a gap left at the middle for the saw's rim.
        self.wood_tint(30, &mut frame);
        let slats = 11;
        for k in 0..slats {
            let x = -BED_HALF_LEN + 0.06 + k as f32 * (2.0 * BED_HALF_LEN - 0.12) / (slats - 1) as f32;
            if abs(x) < 0.08 {
                continue;
            }
            frame.cuboid(point(x, BED_FLOOR - 0.03, 0.0), point(0.05, 0.03, BED_HALF_WIDE + 0.03), Material::Wood);
        }
        // Long bearers under the slats, resting on the cap beams.
        frame.cuboid(point(0.0, 0.80 - 0.0, 0.17), point(BED_HALF_LEN, 0.003, 0.03), Material::Wood);
        frame.cuboid(point(0.0, 0.80 - 0.0, -0.17), point(BED_HALF_LEN, 0.003, 0.03), Material::Wood);
        // Side boards: the bed's walls, keeping the laid wood lengthwise.
        self.wood_tint(40, &mut frame);
        for &side in &[-1.0f32, 1.0] {
            let z = (BED_HALF_WIDE + 0.03) * side;
            frame.cuboid(
                point(0.0, (0.78 + RAIL_TOP) * 0.5, z),
                point(BED_HALF_LEN, (RAIL_TOP - 0.78) * 0.5, 0.03),
                Material::Wood,
            );
        }
        // A bearing post under the axle near the pulley end.
        self.wood_tint(50, &mut frame);
        frame.cuboid(point(1.40, 0.31, 0.0), point(0.05, 0.36, 0.05), Material::Wood);

        // Mesh 1: the saw, its axle and pulley (iron, shown as stone), not solid.
        let mut saw = MeshBuilder::new();
        saw.tint(150, 155, 165);
        // The blade: a thin disc in the y-z plane.
        saw.sweep_tube(
            &[(HUB + point(-0.004, 0.0, 0.0), BLADE_R), (HUB + point(0.004, 0.0, 0.0), BLADE_R)],
            28,
            true,
            Material::Stone,
        );
        // Teeth around the rim.
        saw.tint(120, 124, 132);
        for k in 0..24 {
            let a = k as f32 * TAU / 24.0;
            let dir = point(0.0, sin(a), cos(a));
            let tip = HUB + dir * (BLADE_R + 0.018);
            let back = HUB + point(0.0, sin(a - 0.12), cos(a - 0.12)) * BLADE_R;
            let fore = HUB + point(0.0, sin(a + 0.08), cos(a + 0.08)) * BLADE_R;
            saw.flat_tri(back, fore, tip, Material::Stone);
            saw.flat_tri(fore, back, tip, Material::Stone);
        }
        // Hub, axle out to the pulley, and the pulley.
        saw.tint(95, 98, 105);
        saw.sweep_tube(&[(HUB + point(-0.04, 0.0, 0.0), 0.04), (HUB + point(0.04, 0.0, 0.0), 0.04)], 10, true, Material::Stone);
        saw.sweep_tube(&[(HUB, 0.018), (PULLEY + point(0.05, 0.0, 0.0), 0.018)], 8, true, Material::Stone);
        self.wood_tint(60, &mut saw);
        saw.sweep_tube(&[(PULLEY + point(-0.04, 0.0, 0.0), 0.12), (PULLEY + point(0.04, 0.0, 0.0), 0.12)], 16, true, Material::Wood);
        saw.tint(95, 98, 105);
        saw.sweep_tube(&[(PULLEY + point(-0.045, 0.0, 0.0), 0.03), (PULLEY + point(0.045, 0.0, 0.0), 0.03)], 8, true, Material::Stone);
        // An iron strap holding the axle to the bearing post.
        saw.cuboid(point(1.40, 0.70, 0.0), point(0.055, 0.03, 0.055), Material::Stone);

        let mut sc = SceneBuilder::new();
        let m_frame = sc.add_mesh(frame.build());
        let m_saw = sc.add_mesh(saw.build());
        sc.place(m_frame, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_saw, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn workings(&self) -> Workings {
        // The bed: the open space between the side boards, above the slats, its whole length
        // (2.64 m: a 2.5 m piece fits with room to spare).
        let bed = Mill::new(
            1,
            "billet bed",
            point(0.0, BED_FLOOR + 0.16, 0.0),
            point(BED_HALF_LEN, 0.16, BED_HALF_WIDE),
            &[Material::Wood],
            0.4,
        )
        .cuts(0.004, 40_000.0);
        Workings {
            shaft: Some(Shaft::new(1, PULLEY, 2.0)),
            mill: Some(bed),
            ..Workings::default()
        }
    }
}

element!(BilletSaw);
```