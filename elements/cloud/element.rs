//! A low cloud (`elements/cloud/element.rs`), WORLD_PLAN.md phase N: a volume that is not solid. Its
//! material is `cloud` (`plateau:region@0.5.0`): what moves passes through it, slowed as cloud
//! slows (about as dense as air, some eight times the drag), as through water; nothing stands on it
//! or rests on it. A plane flies through it, and not through the rock beside it.
//!
//! SDF layer (`sdf_bounds() == Some(...)`): a few soft lobes about its middle, its underside flatter,
//! six metres across at scale 1, its bottom a metre above where it is placed.

use plateau_sdk::*;

struct Cloud {
    seed: u64,
}

impl Element for Cloud {
    fn new(seed: u64) -> Self {
        Cloud { seed }
    }

    fn name(&self) -> &str {
        "Low Cloud"
    }

    fn sdf_bounds(&self) -> Option<ElementBounds> {
        Some(ElementBounds::new(point(-4.2, 0.6, -3.2), point(4.2, 5.4, 3.2), 0.0))
    }

    fn sample(&self, p: Point, view: &View) -> Answer {
        let s32 = (self.seed as u32).wrapping_mul(2654435761) ^ 0x0c10_0d5e;
        // Three lobes, flattened below as a cloud's base is.
        let squash = |q: Point| point(q.x, if q.y < 0.0 { q.y * 1.6 } else { q.y }, q.z);
        let main = sphere(squash(p - point(0.0, 3.0, 0.0)), 2.2);
        let east = sphere(squash(p - point(1.7, 2.7, 0.4)), 1.6);
        let west = sphere(squash(p - point(-1.6, 2.8, -0.3)), 1.7);
        let blob = smooth_union(smooth_union(main, east, 0.8), west, 0.8);
        // Billows, faded in as a viewer is small enough to see them; scaled for safety.
        let rough = detail(p, view, 1.2, 0.08, s32);
        Answer::new((blob + rough) * 0.6, Material::Cloud)
    }
}

element!(Cloud);
