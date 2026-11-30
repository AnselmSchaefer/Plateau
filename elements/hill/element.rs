//! Standalone carvable rocky mossy hill landform (`elements/hill/element.rs`).
//!
//! SDF Layer (`sdf_bounds() == Some(...)`): blends smoothly into any existing terrain at any scale
//! and can be freely sculpted or hollowed (e.g., digging a tiny 2 cm cave inside it with `B`).
//! Its mossy shoulders scatter sprigs of moss for the tiny and little ferns for a person
//! (`scatter`, WORLD_PLAN.md phase Q); its grassy crown takes the grass of whatever area it is in.

use plateau_sdk::*;

struct MossyHill {
    seed: u64,
}

impl Element for MossyHill {
    fn new(seed: u64) -> Self {
        MossyHill { seed }
    }

    fn name(&self) -> &str {
        "Mossy Hill"
    }

    fn sdf_bounds(&self) -> Option<ElementBounds> {
        // Every lobe + roughness stays strictly inside [-3.6..3.6, -2.5..2.5, -3.6..3.6].
        Some(ElementBounds::new(point(-3.6, -2.5, -3.6), point(3.6, 2.5, 3.6), 0.45))
    }

    fn sample(&self, p: Point, view: &View) -> Answer {
        let s32 = (self.seed as u32).wrapping_mul(2654435761) ^ 0x51a7_3c11;
        // Three overlapping lobes forming an organic rocky mound with flat-ish grassy crown.
        let main = sphere(p - point(0.0, -0.10, 0.0), 2.05);
        let east = sphere(p - point(1.15, -0.25, 0.55), 1.32);
        let west = sphere(p - point(-1.05, -0.30, -0.50), 1.24);
        let base = smooth_union(smooth_union(main, east, 0.55), west, 0.55);

        // Multi-scale rock roughness faded smoothly by viewer size; scaled by 0.72 for strict Lipschitz safety.
        let rough = detail(p, view, 1.1, 0.055, s32);
        let d = (base + rough) * 0.72;

        // Material stratification: grassy crown over soil & stone, mossy shoulders over stone, rocky flanks.
        let n = noise(p * 0.9, s32.wrapping_add(7));
        let depth = -d;
        let mat = if p.y > 0.85 + n * 0.22 {
            strata(depth, &[(Material::Grass, 0.08), (Material::Soil, 0.35), (Material::Stone, 0.0)])
        } else if p.y > 0.15 + n * 0.28 {
            strata(depth, &[(Material::Moss, 0.04), (Material::Stone, 0.0)])
        } else {
            Material::Stone
        };
        Answer::new(d, mat)
    }

    fn scatter(&self) -> Vec<Scatter> {
        vec![
            Scatter::of(moss_sprig(), 900.0, &[Material::Moss], 0.005, 0.12).lean(0.4, 0.4).upright(0.3),
            Scatter::of(fern(), 2.0, &[Material::Moss], 0.1, 6.0).lean(0.25, 0.3).upright(0.4),
        ]
    }
}

/// A sprig of moss, a centimetre tall: a stalk and four tiny leaves (a shrub to the tiny).
fn moss_sprig() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(170, 230, 120);
    m.ribbon(&[(point(0.0, -0.002, 0.0), 0.0007, point(1.0, 0.2, 0.0)), (point(0.001, 0.008, 0.0), 0.0005, point(1.0, 0.2, 0.0)), (point(0.002, 0.012, 0.0), 0.0002, point(1.0, 0.2, 0.0))], Material::Moss);
    for i in 0..4 {
        let a = i as f32 * TAU / 4.0 + 0.4;
        let (c, s) = (cos(a), sin(a));
        let at = point(0.001, 0.004 + 0.002 * i as f32, 0.0);
        m.ribbon(&[(at, 0.0006, point(-s, 1.0, c)), (at + point(c * 0.003, 0.0015, s * 0.003), 0.0009, point(-s, 1.0, c)), (at + point(c * 0.005, 0.001, s * 0.005), 0.0002, point(-s, 1.0, c))], Material::Moss);
    }
    m.build()
}

/// A little fern, twenty centimetres: five arching fronds.
fn fern() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(150, 215, 110);
    for i in 0..5 {
        let a = i as f32 * TAU / 5.0 + 0.3 * (i % 2) as f32;
        let (c, s) = (cos(a), sin(a));
        let n = point(-c * 0.3, 1.0, -s * 0.3);
        m.ribbon(
            &[(point(0.0, 0.0, 0.0), 0.006, n), (point(c * 0.07, 0.16, s * 0.07), 0.028, n), (point(c * 0.17, 0.2, s * 0.17), 0.02, n), (point(c * 0.24, 0.15, s * 0.24), 0.003, n)],
            Material::Leaf,
        );
    }
    m.build()
}

element!(MossyHill);
