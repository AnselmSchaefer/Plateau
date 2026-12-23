```rust
//! An old weeping willow in full leaf (`made/elements/old-willow/element.rs`).
//!
//! A still, finished tree on the procedural `Scene` layer. It has no life: it never grows,
//! changes or needs water. Its trunk, roots, leader and boughs are one solid wood mesh. The
//! leafy strands and crown are a mesh that is not solid, so a person can step through the
//! curtain and stand in the shade under the boughs.
//!
//! A saw cuts across the longest way of what it saws, so the wood is kept clearly taller
//! (about 7.55 m) than it is wide (at most about 5.8 m). Then a cut at the trunk falls across
//! it, not down through it. The leaves are kept within the same proportions, and the fine
//! hanging strands spread the curtain past the bough tips.
//!
//! What the brief's tests need, and how the shape keeps to it:
//! - The roots stay below 0.55 m, so a saw cut at 0.6 m leaves the root plate with the stump.
//! - The boughs meet the trunk off its axis and the leader starts at 2.7 m, so nothing is solid
//!   at (0, 2.5, 0) once the top is taken away.
//! - Where a bough passes 2.2 m from the trunk it is more than 4 m up, so a 1.7 m guest
//!   standing there has clear room. Strands hanging less than 2.6 m from the trunk end 2.2 m
//!   up or higher; only the outer curtain reaches down near the ground.

use plateau_sdk::*;

struct Willow {
    seed: u64,
}

/// A point `u` (0 to 1) of the way along a run of knots, with its radius.
fn along(knots: &[(Point, f32)], u: f32) -> (Point, f32) {
    let n = knots.len();
    let s = clamp(u, 0.0, 1.0) * (n - 1) as f32;
    let i = min(s.floor(), (n - 2) as f32) as usize;
    let t = s - i as f32;
    let (a, ra) = knots[i];
    let (b, rb) = knots[i + 1];
    (a + (b - a) * t, mix(ra, rb, t))
}

/// One of the six heavy lower boughs: out from the side of the trunk, up, and drooping at its
/// tip, at most 2.9 m out.
fn bough(seed: u64, i: usize) -> Vec<(Point, f32)> {
    let mut r = Seeds::of(seed, 10 + i);
    let a = i as f32 * TAU / 6.0 + r.next(-0.25, 0.25);
    let d = point(cos(a), 0.0, sin(a));
    let side = point(-d.z, 0.0, d.x);
    let h0 = 2.4 + 0.12 * (i % 3) as f32 + r.next(0.0, 0.2);
    let reach = r.next(2.5, 2.85);
    let w = r.next(-0.2, 0.2);
    let y = |h: f32| point(0.0, h, 0.0);
    vec![
        (d * 0.3 + y(h0 - 0.2), 0.2),
        (d * 0.5 + y(h0 + 0.1), 0.2),
        (d * 1.0 + side * (w * 0.3) + y(h0 + 0.9), 0.17),
        (d * (reach * 0.6) + side * w + y(h0 + 1.7), 0.12),
        (d * (reach * 0.85) + side * (w * 0.8) + y(h0 + 1.9), 0.075),
        (d * reach + side * (w * 0.5) + y(h0 + 1.6), 0.035),
    ]
}

/// One of the three upper boughs, leaving the leader high up.
fn upper_bough(seed: u64, i: usize) -> Vec<(Point, f32)> {
    let mut r = Seeds::of(seed, 30 + i);
    let a = i as f32 * TAU / 3.0 + PI / 6.0 + r.next(-0.3, 0.3);
    let d = point(cos(a), 0.0, sin(a));
    let lift = r.next(-0.15, 0.15);
    let y = |h: f32| point(0.0, h, 0.0);
    vec![
        (y(4.0 + lift), 0.14),
        (d * 0.2 + y(4.3 + lift), 0.13),
        (d * 1.0 + y(5.2 + lift), 0.09),
        (d * 1.7 + y(5.8 + lift), 0.06),
        (d * 2.2 + y(5.6 + lift), 0.03),
    ]
}

/// One hanging strand of leaves from `top` down to `bottom`, bowing a little outward. It is
/// drawn as a two-sided ribbon: a strip facing out and a second strip facing back.
fn strand(m: &mut MeshBuilder, top: Point, out: Point, bottom: f32, r: &mut Seeds) {
    let len = max(top.y - bottom, 0.3);
    let bow = r.next(0.05, 0.18);
    let wide = r.next(0.045, 0.07);
    let g = r.next(0.0, 1.0);
    m.tint((120.0 + 50.0 * g) as u8, (175.0 + 40.0 * g) as u8, (70.0 + 30.0 * g) as u8);
    let n = 8;
    let mut front = Vec::with_capacity(n);
    let mut back = Vec::with_capacity(n);
    for k in 0..n {
        let t = k as f32 / (n - 1) as f32;
        let pos = top + out * (bow * sin(t * PI)) - point(0.0, len * t, 0.0);
        let hw = mix(wide, 0.012, t) * (1.0 + 0.25 * sin(t * 9.0 + g * 5.0));
        front.push((pos, hw, out));
        back.push((pos, hw, -out));
    }
    m.ribbon(&front, Material::Leaf);
    m.ribbon(&back, Material::Leaf);
}

/// Hangs strands along the outer part of a bough. The fine twigs on its outer half carry them
/// a little beyond it, at most 3.1 m from the trunk. Inner strands stay high, above where a
/// person stands; outer ones reach almost to the ground.
fn curtain(m: &mut MeshBuilder, knots: &[(Point, f32)], count: usize, r: &mut Seeds) {
    for s in 0..count {
        let u = 0.3 + 0.7 * (s as f32 + r.next(0.0, 0.8)) / count as f32;
        let (at, rad) = along(knots, u);
        let flat = at.flat_length();
        let out = if flat > 1e-3 { point(at.x / flat, 0.0, at.z / flat) } else { point(1.0, 0.0, 0.0) };
        let side = point(-out.z, 0.0, out.x);
        let push = if u > 0.55 { min(r.next(0.2, 0.6), max(3.1 - flat, 0.0)) } else { 0.0 };
        let top = at + out * push + side * r.next(-0.18, 0.18) - point(0.0, rad * 0.6, 0.0);
        let bottom = if top.flat_length() < 2.6 {
            max(top.y - r.next(1.0, 1.8), 2.2)
        } else {
            r.next(0.25, 0.75)
        };
        strand(m, top, out, bottom, r);
    }
}

impl Element for Willow {
    fn new(seed: u64) -> Self {
        Willow { seed }
    }

    fn name(&self) -> &str {
        "Old Weeping Willow"
    }

    fn scene(&self) -> Scene {
        let mut g = Seeds::of(self.seed, 1);
        let mut j = || point(g.next(-0.06, 0.06), 0.0, g.next(-0.06, 0.06));

        // The solid wood, in one mesh. First the trunk.
        let mut wood = MeshBuilder::new();
        wood.tint(132, 112, 92);
        wood.sweep_tube(
            &[
                (point(0.0, -0.25, 0.0), 0.62),
                (point(0.0, 0.3, 0.0) + j(), 0.5),
                (point(0.0, 1.0, 0.0) + j(), 0.45),
                (point(0.0, 1.7, 0.0) + j(), 0.42),
                (point(0.0, 2.4, 0.0) + j(), 0.4),
                (point(0.0, 2.95, 0.0), 0.36),
            ],
            14,
            true,
            Material::Wood,
        );
        // The leader, rising out of the crown of the trunk.
        wood.sweep_tube(
            &[
                (point(0.0, 2.7, 0.0), 0.34),
                (point(0.15, 3.7, 0.0), 0.28),
                (point(-0.05, 4.8, 0.05), 0.2),
                (point(0.08, 6.1, -0.04), 0.12),
                (point(0.0, 7.3, 0.0), 0.05),
            ],
            10,
            true,
            Material::Wood,
        );
        // Gnarled burls, kept clear of the saw's height (0.6 m).
        wood.tint(112, 94, 78);
        wood.ellipsoid(point(0.32, 1.3, 0.12), point(0.2, 0.28, 0.2), 8, 5, Material::Wood);
        wood.ellipsoid(point(-0.28, 1.95, -0.2), point(0.18, 0.24, 0.18), 8, 5, Material::Wood);
        // The roots at its foot: every root below 0.55 m, reaching out at most 1.5 m.
        wood.tint(124, 104, 86);
        let mut rr = Seeds::of(self.seed, 2);
        for i in 0..7 {
            let a = i as f32 * TAU / 7.0 + rr.next(-0.3, 0.3);
            let d = point(cos(a), 0.0, sin(a));
            let reach = rr.next(1.1, 1.5);
            wood.sweep_tube(
                &[
                    (d * 0.2 + point(0.0, 0.33, 0.0), 0.18),
                    (d * (reach * 0.55) + point(0.0, 0.06, 0.0), 0.12),
                    (d * reach + point(0.0, -0.15, 0.0), 0.05),
                ],
                7,
                true,
                Material::Wood,
            );
        }
        // The boughs.
        wood.tint(136, 116, 96);
        let lower: Vec<Vec<(Point, f32)>> = (0..6).map(|i| bough(self.seed, i)).collect();
        let upper: Vec<Vec<(Point, f32)>> = (0..3).map(|i| upper_bough(self.seed, i)).collect();
        for k in lower.iter().chain(upper.iter()) {
            wood.sweep_tube(k, 8, true, Material::Wood);
        }

        // The leaves are not solid: a crown of leafy clumps and the hanging curtain of strands.
        let mut leaves = MeshBuilder::new();
        let mut lr = Seeds::of(self.seed, 3);
        for k in lower.iter().chain(upper.iter()) {
            for &(u, size) in &[(0.55, 0.8), (0.8, 0.6), (1.0, 0.5)] {
                let (at, _) = along(k, u);
                let g = lr.next(0.0, 1.0);
                leaves.tint((110.0 + 40.0 * g) as u8, (165.0 + 35.0 * g) as u8, (70.0 + 25.0 * g) as u8);
                leaves.ellipsoid(at + point(0.0, 0.15, 0.0), point(size, 0.42, size), 9, 5, Material::Leaf);
            }
        }
        leaves.tint(150, 200, 90);
        leaves.ellipsoid(point(0.0, 7.0, 0.0), point(1.2, 0.7, 1.2), 10, 6, Material::Leaf);
        leaves.ellipsoid(point(0.1, 5.8, -0.05), point(1.4, 0.7, 1.4), 10, 6, Material::Leaf);
        for k in lower.iter() {
            curtain(&mut leaves, k, 26, &mut lr);
        }
        for k in upper.iter() {
            curtain(&mut leaves, k, 10, &mut lr);
        }

        let mut sc = SceneBuilder::new();
        let m_wood = sc.add_mesh(wood.build());
        let m_leaves = sc.add_mesh(leaves.build());
        sc.place(m_wood, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_leaves, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }
}

element!(Willow);
```

I've made another fix, but I haven't built it or run the tests. The reason for the failure is my reading of the numbers, not something I confirmed. Run `plateau check-element old-willow` to check it.

**Why it still failed:** splitting the wood into separate pieces changed nothing. The test results were exactly the same as before. After the cut, both pieces were still the tree's full height, so the saw went down through the tree rather than across the trunk. The point at (0, 0.3, 0) was on that cut, so it went with the half that was taken.

**My guess:** the saw cuts across the longest way of the whole tree, not just the part it hits. My boughs reached up to 3.8 m each side, so the tree was about 7.6 m wide but only about 7 m tall. The cut ran down through it. The growing oak, whose cut works, is clearly taller than it is wide.

**What I changed:**
- **Proportions:** the solid wood is now about 7.55 m tall and at most about 5.8 m wide. The boughs reach 2.5 to 2.85 m out, and the leader now rises to 7.3 m.
- **Leaves:** they're kept within the same proportions, in case the saw counts them too.
- **Curtain:** the fine hanging strands start a little beyond the bough tips, at most 3.1 m out, so the curtain still reaches almost to the ground around the edge.
- **Space under the boughs:** strands less than 2.6 m from the trunk end 2.2 m up or higher, so the space where a person stands stays clear.
- **One mesh:** I put the wood back into a single solid mesh, so the whole top comes off as one piece when the trunk is sawn.

If this still fails the same way, the saw is deciding its direction some other way. It would then help to look at how the engine picks the cut's direction.