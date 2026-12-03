//! Volumetric cumulus cloud SDF element (`elements/cloud/element.rs`; WORLD_PLAN.md, phase N).
//!
//! Pure SDF non-solid medium (`Material::Cloud`, `sdf_bounds() == Some(...)`): renders as a soft
//! sculpted cumulus puff in the sky while remaining completely passable to bodies and aircraft
//! (`Material::Cloud` has density 1.35 kg/m³ and drag 1.35, never blocking flight).

use plateau_sdk::*;

struct CumulusCloud {
    seed: u64,
}

impl Element for CumulusCloud {
    fn new(seed: u64) -> Self {
        CumulusCloud { seed }
    }

    fn name(&self) -> &str {
        "Cumulus Cloud"
    }

    fn sdf_bounds(&self) -> Option<ElementBounds> {
        Some(ElementBounds::new(point(-7.0, -3.5, -7.0), point(7.0, 3.5, 7.0), 0.4))
    }

    fn sample(&self, at: Point, _view: &View) -> Answer {
        let mut s = Seeds::of(self.seed, 107);
        let jx = s.next(-0.4, 0.4);
        let jz = s.next(-0.4, 0.4);
        // Five smoothly joined cloud puffs forming a fluffy flat-bottomed cumulus cloud.
        let p0 = sphere(at - point(jx, 0.3, jz), 2.4);
        let p1 = sphere(at - point(-2.1 + jx, -0.2, 0.4 + jz), 1.85);
        let p2 = sphere(at - point(2.2 + jx, -0.1, -0.3 + jz), 1.9);
        let p3 = sphere(at - point(0.3 + jx, 0.0, 2.0 + jz), 1.75);
        let p4 = sphere(at - point(-0.5 + jx, 0.1, -2.0 + jz), 1.7);
        let d = smooth_union(smooth_union(smooth_union(p0, p1, 0.8), smooth_union(p2, p3, 0.8), 0.8), p4, 0.8);
        // Gentle billowing surface undulation (scaled <= 0.8 so distances stay never-too-long).
        let billow = 0.25 * noise(point(at.x * 0.45, at.y * 0.45, at.z * 0.45), (self.seed as u32) ^ 0x55aa);
        Answer::new((d + billow) * 0.85, Material::Cloud)
    }
}

element!(CumulusCloud);
