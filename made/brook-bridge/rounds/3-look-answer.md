I looked at the pictures. Every law still holds. Three things were too plain:

- **The bridge deck** was one smooth grey sweep. It now has paving slabs whose joints a tiny person sees. The joints are laid in staggered rows, and on the underside of the arch they follow its curve.
- **The banks** were flat lawn, and nothing led you to the bridge. A worn soil path now runs from the start onto the bridge and away north. It fades back into grass before it reaches the area's edges, so the edges keep the landscape's grass as required. I also set eight mossy boulders, half sunk, along the banks: by the willow, by the fisher's seat, and on the far side. They are mossy stone on top over real rock, rough where you get close, and kept well back from the water, the bridge, the start and the tiny hollow.
- **The willow and the fisher's seat** don't appear in any of the pictures, even from above. The pictures probably show only the carved ground, not the scene objects, so I can't confirm the willow and seat appear in play. I left them as they were.

Nothing else changed.

```rust
//! The brook bridge: an old stone footbridge of one arch over the landscape's brook, a willow
//! leaning from the north bank with its strands trailing over the water, and a fisher's seat on
//! the south bank, a rod propped on a forked stick and a float bobbing below it. A worn path runs
//! from the south over the bridge and away north; mossy boulders lie half sunk along the banks.
//!
//! Each size has its own bridge:
//! - **A person** walks north from the start along the path straight onto the bridge, up its hump
//!   between low parapets to the crown, and looks down at the water under the arch; the fisher's
//!   seat waits on the bank to the west of it, the willow's curtain across the brook.
//! - **The tiny** find, at the foot of the bridge's south abutment on its east face, a mossy patch
//!   round a crack in the masonry, a little over a centimetre wide: it leads into a hollow inside
//!   the abutment. The mortar between the stones is a ravine to them, the deck's paving joints
//!   trenches, the voussoirs of the arch cliffs.

use plateau_sdk::*;

/// The bridge runs north–south along x = XC, its crown over the brook at z = ZC.
const XC: f32 = 32.0;
const ZC: f32 = 47.875;
const HALF_W: f32 = 1.3;
/// How far each way along the bridge its deck reaches before it meets the ground.
const SPAN: f32 = 8.0;
const RISE: f32 = 1.5;
const ARCH_R: f32 = 3.0;
/// The brook's water under the bridge.
const WATER_AT_BRIDGE: f32 = -3.32;
const COURSE: f32 = 0.3;
const BLOCK: f32 = 0.55;
/// The deck's paving slabs, along the bridge.
const SLAB: f32 = 0.45;
/// The crack, in the east face of the south abutment, this far south of the crown.
const CRACK_DZ: f32 = 6.0;

const WILLOW: Point = point(19.5, 0.0, 41.3);
const SEAT: Point = point(25.0, 0.0, 54.0);

/// The boulders along the banks: where, and how large.
const STONES: [(f32, f32, f32); 8] = [
    (11.5, 42.0, 0.9),
    (13.2, 40.9, 0.5),
    (14.0, 53.8, 0.8),
    (21.6, 55.8, 0.6),
    (40.5, 54.8, 0.75),
    (46.5, 42.0, 1.0),
    (48.1, 43.4, 0.45),
    (36.6, 40.8, 0.55),
];

/// The path: from the south, over the bridge, bending away north.
const PATH: [(f32, f32); 5] = [(32.0, 62.5), (32.0, 39.0), (30.5, 30.0), (28.0, 18.0), (27.0, 8.5)];

struct Brook {
    seed: u32,
    west: f32,
    north: f32,
    land: Option<Land>,
    /// The brook made by the area itself, when it lies on no landscape.
    own: Vec<Channel>,
    keep: f32,
    base_n: f32,
    base_s: f32,
    top_n: f32,
    top_s: f32,
    yc: f32,
    floor: f32,
    seat_h: f32,
    bob_at: Point,
    /// Each boulder's middle and radius.
    stones: Vec<(Point, f32)>,
}

impl Area for Brook {
    fn new(seed: u64) -> Brook {
        let [gx, gz] = tile();
        let land = land();
        let keep = match &land {
            Some(l) => 1.0 / (1.0 + (l.steepest() + 1.0) * (l.steepest() + 1.0)).sqrt(),
            None => 0.7,
        };
        let own = if land.is_none() {
            let course = vec![
                point(72.0, -2.82, 53.0),
                point(64.0, -2.85, 53.0),
                point(48.0, -3.08, 48.5),
                point(40.0, -3.21, 48.0),
                point(8.0, -3.66, 47.5),
                point(0.0, -3.77, 45.5),
            ];
            vec![Channel::along(4.2, 0.7, 1.5, course)]
        } else {
            Vec::new()
        };
        let mut b = Brook {
            seed: (seed ^ (seed >> 32)) as u32,
            west: WIDTH * gx as f32,
            north: WIDTH * gz as f32,
            land,
            own,
            keep,
            base_n: 0.0,
            base_s: 0.0,
            top_n: 0.0,
            top_s: 0.0,
            yc: WATER_AT_BRIDGE - 0.9,
            floor: 0.0,
            seat_h: 0.0,
            bob_at: point(0.0, 0.0, 0.0),
            stones: Vec::new(),
        };
        b.base_n = b.height(XC, ZC - SPAN);
        b.base_s = b.height(XC, ZC + SPAN);
        b.top_n = b.top(-(SPAN - 1.0));
        b.top_s = b.top(SPAN - 1.0);
        b.floor = b.height(XC + HALF_W, ZC + CRACK_DZ);
        b.seat_h = b.height(SEAT.x, SEAT.z);
        b.bob_at = point(SEAT.x + 0.85, water_at(SEAT.x + 0.85) + 0.005, SEAT.z - 4.6);
        let stones: Vec<(Point, f32)> = STONES.iter().map(|&(x, z, r)| (point(x, b.height(x, z) + 0.15 * r, z), r)).collect();
        b.stones = stones;
        b
    }

    fn describe(&self) -> Description {
        Description {
            name: "The brook bridge".into(),
            places: vec![
                Place::new("the hollow inside the bridge's abutment", Size::Tiny, point(XC + HALF_W - 0.45, self.floor, ZC + CRACK_DZ)),
                Place::new("the crown of the old footbridge", Size::Person, point(XC, self.top(0.0), ZC)),
            ],
            borders: Borders::of_ground(|x, z| self.height(x, z)),
        }
    }

    fn sample(&self, p: Point, view: &View) -> Answer {
        let (wx, wz) = (p.x + self.west, p.z + self.north);
        let fade = between(self.near_bridge(p.x, p.z), 0.6, 2.5);
        let surface = self.height(p.x, p.z) + fade * detail(point(wx, 0.0, wz), view, 1.5, 0.04, self.seed ^ 0x9e37);
        let depth = surface - p.y;
        let (open, rwater, rsand) = self.rivers(p);
        let carved = smooth_cut((p.y - surface) * self.keep, open, land::CHANNEL_BLEND);
        let depth = min(depth, -carved / self.keep);
        let cover = match &self.land {
            Some(l) => l.cover(p.x, p.z),
            None => Material::Grass,
        };
        let material = match cover {
            Material::Stone => Material::Stone,
            Material::Sand => strata(depth, &[(Material::Sand, 0.6), (Material::Soil, 0.7), (Material::Stone, 0.0)]),
            Material::Grass if self.on_path(p.x, p.z) => strata(depth, &[(Material::Soil, 0.7), (Material::Stone, 0.0)]),
            coat => strata(depth, &[(coat, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)]),
        };
        let mut solid = Answer::new(carved, material).or(Answer::new(rsand, Material::Sand));
        solid = solid.or(self.bridge(p, view));
        solid = solid.or(self.boulders(p, view));
        solid = self.cave(solid, p, view);
        let water = Answer::new(rwater, Material::Water).cut(solid.distance);
        let mut out = solid.or(water);
        if let Some(l) = &self.land {
            let sea = max(p.y - l.sea, -solid.distance);
            let lake = l.lakes_at(p, solid.distance);
            out = out.or(Answer::new(min(sea, lake), Material::Water));
        }
        out
    }

    fn scatter(&self) -> Vec<Scatter> {
        vec![
            Scatter::of(blades(self.seed), 300.0, &[Material::Grass], 0.005, 0.12).lean(0.3, 0.35).sway(0.15),
            Scatter::of(daisy(), 1.0, &[Material::Grass], 0.005, 4.0).lean(0.2, 0.25).upright(0.8).sway(0.1),
            Scatter::of(reeds(self.seed), 2.5, &[Material::Sand], 0.005, 40.0).lean(0.15, 0.3).upright(0.5).sway(0.06),
        ]
    }

    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        let (trunk, leaves) = willow(self.seed);
        let trunk = s.add_mesh(trunk);
        let leaves = s.add_mesh(leaves);
        let bench = s.add_mesh(bench());
        let basket = s.add_mesh(basket());
        let rel = self.bob_at - point(SEAT.x, self.seat_h, SEAT.z);
        let rod = s.add_mesh(rod(rel));
        let bob = s.add_mesh(bobber());
        let one = point(1.0, 1.0, 1.0);
        let wh = self.height(WILLOW.x, WILLOW.z);
        let wpos = point(WILLOW.x, wh, WILLOW.z);
        s.place(trunk, wpos, Quat::IDENTITY, one, true);
        s.place(leaves, wpos, Quat::IDENTITY, one, false);
        let spos = point(SEAT.x, self.seat_h, SEAT.z);
        s.place(bench, spos, Quat::IDENTITY, one, true);
        s.place(basket, spos + point(-0.95, 0.0, 0.25), Quat::from_y(0.4), one, true);
        s.place(rod, spos, Quat::IDENTITY, one, false);
        s.spawn(1, bob, self.bob_at, Quat::IDENTITY, one, false);
        s.build()
    }

    fn tick(&mut self, _dt: f32, player: &PlayerState) -> Vec<Command> {
        let t = player.time;
        let bob = 0.012 * sin(t * 2.1) + 0.006 * sin(t * 5.3 + 1.0);
        vec![Command::SetTransform(instance(1, 5, self.bob_at + point(0.0, bob, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false))]
    }

    fn interact(&mut self, player: &PlayerState) -> Vec<Command> {
        let f = player.feet;
        if (f - point(SEAT.x, f.y, SEAT.z)).flat_length() < 2.5 {
            vec![Command::Say("The float dips. Something silver turns in the shade of the arch.".into())]
        } else if (f - point(WILLOW.x, f.y, WILLOW.z)).flat_length() < 4.0 {
            vec![Command::Say("The willow's strands comb the water, slow as breathing.".into())]
        } else if (f - point(XC, f.y, ZC)).flat_length() < 9.0 {
            vec![Command::Say("Old stones, worn hollow by a hundred years of feet.".into())]
        } else {
            Vec::new()
        }
    }
}

area!(Brook);

/// The brook's water level at x, along its stretch through the bridge.
fn water_at(x: f32) -> f32 {
    mix(-3.21, -3.66, (40.0 - x) / 32.0)
}

/// How far (x, z) is from the segment a–b across the ground.
fn seg_dist(x: f32, z: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, abz) = (b.0 - a.0, b.1 - a.1);
    let (apx, apz) = (x - a.0, z - a.1);
    let t = clamp((apx * abx + apz * abz) / (abx * abx + abz * abz), 0.0, 1.0);
    let (dx, dz) = (apx - abx * t, apz - abz * t);
    (dx * dx + dz * dz).sqrt()
}

impl Brook {
    fn height(&self, x: f32, z: f32) -> f32 {
        let w = point(x + self.west, 0.0, z + self.north);
        match &self.land {
            Some(land) => land.height(x, z) + land.lake_calm(x, z) * (0.3 * noise(w / 17.0, self.seed ^ 0x51) + 0.1 * noise(w / 6.0, self.seed ^ 0xa3)),
            None => -2.65 + 0.9 * x / WIDTH + 0.3 * noise(w / 17.0, self.seed ^ 0x51) + 0.1 * noise(w / 6.0, self.seed ^ 0xa3),
        }
    }

    /// Whether (x, z) is on the worn path: bare soil, its edges ragged, fading out at its ends.
    fn on_path(&self, x: f32, z: f32) -> bool {
        let mut d = f32::MAX;
        for k in 0..PATH.len() - 1 {
            d = min(d, seg_dist(x, z, PATH[k], PATH[k + 1]));
        }
        if d > 1.3 {
            return false;
        }
        let ends = min(between(PATH[0].1 - z, -0.5, 2.0), between(z - PATH[PATH.len() - 1].1, -0.5, 3.0));
        let width = (0.55 + 0.25 * noise(point(x / 1.3, 0.0, z / 1.3), self.seed ^ 0x2f)) * ends;
        d < width
    }

    /// The rivers at p: what they open, their water, their sand.
    fn rivers(&self, p: Point) -> (f32, f32, f32) {
        match &self.land {
            Some(l) => {
                let r = l.rivers_at(p);
                (r.open, r.water, r.sand)
            }
            None => {
                let (mut o, mut w, mut s) = (1e4, 1e4, 1e4);
                for ch in &self.own {
                    let (a, b, c) = ch.at(p);
                    o = min(o, a);
                    w = min(w, b);
                    s = min(s, c);
                }
                (o, w, s)
            }
        }
    }

    fn near_bridge(&self, x: f32, z: f32) -> f32 {
        let dx = max(abs(x - XC) - HALF_W, 0.0);
        let dz = max(abs(z - ZC) - (SPAN + 0.5), 0.0);
        (dx * dx + dz * dz).sqrt()
    }

    fn base(&self, u: f32) -> f32 {
        mix(self.base_n, self.base_s, (u + SPAN) / (2.0 * SPAN))
    }

    /// The deck's top, `u` metres south of the crown.
    fn top(&self, u: f32) -> f32 {
        let t = u / SPAN;
        self.base(u) + RISE * (1.0 - t * t)
    }

    /// Boulders half sunk along the banks: rough stone, moss on their tops.
    fn boulders(&self, p: Point, view: &View) -> Answer {
        let mut best = 1e4;
        let mut top = 0.0;
        for &(c, r) in &self.stones {
            let q = p - c;
            let d = (point(q.x, q.y * 1.5, q.z).length() - r) / 1.5;
            if d < best {
                best = d;
                top = q.y / r;
            }
        }
        if best > 0.4 {
            return Answer::new(best - 0.1, Material::Stone);
        }
        let d = (best + detail(p, view, 0.5, 0.04, self.seed ^ 0x3b1)) * 0.8;
        let patch = top + 0.4 * noise(p / 0.35, self.seed ^ 0x5a);
        let mat = if patch > 0.15 { strata(-d, &[(Material::Moss, 0.03), (Material::Stone, 0.0)]) } else { Material::Stone };
        Answer::new(d, mat)
    }

    /// The bridge: a humped deck of masonry on one arch, parapets with posts at their ends,
    /// mortar between its stones and joints between its paving slabs for those who see them,
    /// moss low down and about the crack.
    fn bridge(&self, p: Point, view: &View) -> Answer {
        let u = p.z - ZC;
        let bound = cuboid(p - point(XC, -3.0, ZC), point(1.7, 3.8, SPAN + 1.0));
        if bound > 0.5 {
            return Answer::new(bound, Material::Stone);
        }
        let ax = abs(p.x - XC);
        let top = self.top(u);
        let body = max(max(ax - HALF_W, (p.y - top) * 0.88), max(abs(u) - (SPAN + 0.5), -(p.y + 6.5)));
        let r = point(0.0, p.y - self.yc, u).length();
        let body = cut(body, r - ARCH_R);
        let par = max(max(abs(ax - 1.15) - 0.15, (p.y - top - 0.62) * 0.88), max(abs(u) - (SPAN - 1.0), (top - 0.3 - p.y) * 0.88));
        let mut d = min(body, par);
        for (uc, t) in [(-(SPAN - 1.0), self.top_n), (SPAN - 1.0, self.top_s)] {
            let q = point(ax - 1.15, p.y - (t + 0.3), u - uc);
            let post = cylinder(q, 0.24, 0.65);
            let knob = sphere(q - point(0.0, 0.68, 0.0), 0.2);
            d = min(d, min(post, knob));
        }
        let mut d = (d + detail(p, view, 0.3, 0.02, self.seed ^ 0x7f4a)) * 0.85;
        let seen = view.sees(0.03);
        // Mortar on the side faces: courses and staggered joints, and about the arch its voussoirs.
        let face = between(ax, 1.12, 1.24);
        let depth = 0.022 * seen * face;
        if depth > 0.0 {
            let ring_out = ARCH_R + 0.42;
            let ring_joint = abs(r - ring_out) - 0.012;
            let mortar = if r < ring_out {
                let dth = 0.34 / ARCH_R;
                let t = atan2(u, p.y - self.yc) / dth;
                min(abs(t - (t + 0.5).floor()) * dth * r - 0.012, ring_joint)
            } else {
                let row = (p.y / COURSE).floor();
                let bed = abs(p.y - (p.y / COURSE + 0.5).floor() * COURSE) - 0.012;
                let shift = if (row as i32) & 1 == 1 { BLOCK * 0.5 } else { 0.0 };
                let t = (u + shift) / BLOCK;
                let joint = abs(t - (t + 0.5).floor()) * BLOCK - 0.012;
                min(min(bed, joint), ring_joint)
            };
            let cap = top - 0.03 + 0.62 * between(SPAN - 1.0 - abs(u), -0.3, 0.0);
            d = max(d, min(min(-mortar, d + depth), cap - p.y));
        }
        // The deck's paving: slabs across the bridge in rows, each row split once, staggered.
        let paving = 0.016 * seen * between(0.95 - ax, 0.0, 0.1);
        if paving > 0.0 {
            let t = u / SLAB;
            let row = (t + 0.5).floor();
            let joint = abs(t - row) * SLAB - 0.01;
            let shift = if (row as i32) & 1 == 1 { 0.3 } else { -0.25 };
            let split = abs(p.x - XC - shift) - 0.01;
            let gap = min(joint, split);
            d = max(d, min(-gap, d + paving));
        }
        // Moss low on the stones by the water and ground, and always about the crack's mouth.
        let mark_c = point(XC + HALF_W, self.floor + 0.05, ZC + CRACK_DZ);
        let mark = between(-(p - mark_c).length(), -0.45, -0.18);
        let patch = noise(p / 0.9, self.seed ^ 0x6d) + 1.6 * mark;
        let low = between(self.base(u) + 0.4 - p.y, 0.0, 0.3);
        let moss = between(patch, 0.15, 0.35) * max(low, mark);
        let mat = if moss > 0.5 { strata(-d, &[(Material::Moss, 0.03), (Material::Stone, 0.0)]) } else { Material::Stone };
        Answer::new(d, mat)
    }

    /// The crack in the abutment's east face and the hollow behind it, for those small enough.
    /// The crack runs well into the hollow, so its flat floor meets the hollow's where that is flat.
    fn cave(&self, solid: Answer, p: Point, view: &View) -> Answer {
        let seen = view.sees(0.06);
        let cz = ZC + CRACK_DZ;
        let f = self.floor;
        let near = cuboid(p - point(XC + 1.05, f + 0.12, cz), point(0.55, 0.3, 0.5));
        if seen == 0.0 || near > 0.05 {
            return solid;
        }
        let rough = detail(p, view, 0.05, 0.05, self.seed ^ 0x4c);
        let room = (rounded_cuboid(p - point(XC + HALF_W - 0.45, f + 0.12, cz), point(0.2, 0.12, 0.3), 0.09) + rough) * 0.6;
        let wiggle = 0.012 * noise(point(p.x / 0.04, p.y / 0.04, 0.0), self.seed ^ 0x19);
        let up = clamp((p.y - f) / 0.2, 0.0, 1.0);
        let slot = (abs(p.z - cz - wiggle) - 0.007 * (1.0 - 0.6 * up)) / 1.5;
        let crack = intersect(intersect(slot, abs(p.y - (f + 0.1)) - 0.1), abs(p.x - (XC + 1.1)) - 0.28);
        let hollow = union(room, crack);
        let mut cut_out = solid.cut(hollow);
        if hollow < 0.02 && p.x < XC + HALF_W + 0.02 {
            cut_out.material = if p.y > f + 0.01 { Material::Stone } else { Material::Soil };
        }
        Answer::new(mix(solid.distance, cut_out.distance, seen), cut_out.material)
    }
}

/// The willow: a trunk leaning south over the brook, roots gripping the bank, boughs arching up
/// and out, and long strands of leaves hanging from them to the water.
fn willow(seed: u32) -> (MeshData, MeshData) {
    let mut s = Seeds::of(seed as u64, 0x77);
    let mut t = MeshBuilder::new();
    t.tint(120, 105, 90);
    let trunk = [
        (point(0.0, -0.5, 0.0), 0.42),
        (point(0.0, 0.3, 0.1), 0.36),
        (point(0.05, 1.3, 0.55), 0.31),
        (point(0.1, 2.3, 1.3), 0.27),
        (point(0.15, 3.1, 2.2), 0.22),
        (point(0.2, 3.7, 3.1), 0.17),
        (point(0.25, 4.1, 3.9), 0.12),
    ];
    t.sweep_tube(&trunk, 9, true, Material::Wood);
    for i in 0..5 {
        let a = i as f32 * TAU / 5.0 + s.next(-0.3, 0.3);
        let (c, sn) = (cos(a), sin(a));
        t.sweep_tube(&[(point(c * 0.15, 0.25, sn * 0.15), 0.16), (point(c * 0.6, 0.0, sn * 0.6), 0.11), (point(c * 1.1, -0.35, sn * 1.1), 0.05)], 6, true, Material::Wood);
    }
    let mut l = MeshBuilder::new();
    for i in 0..10 {
        let ki = 3 + (i % 4);
        let start = trunk[ki].0;
        let a = i as f32 * TAU / 10.0 + s.next(-0.35, 0.35);
        let (c, sn) = (cos(a), sin(a));
        let reach = s.next(2.0, 3.0);
        let b1 = start + point(c * reach * 0.3, s.next(0.6, 1.0), sn * reach * 0.3);
        let b2 = start + point(c * reach * 0.65, s.next(1.1, 1.5), sn * reach * 0.65);
        let b3 = start + point(c * reach, s.next(0.9, 1.3), sn * reach);
        t.tint(115, 100, 85);
        t.sweep_tube(&[(start, 0.12), (b1, 0.09), (b2, 0.06), (b3, 0.03)], 5, false, Material::Wood);
        let out = point(c, 0.0, sn);
        for _ in 0..8 {
            let f = s.next(0.0, 1.0);
            let from = if f < 0.5 { b1 + (b2 - b1) * (f * 2.0) } else { b2 + (b3 - b2) * ((f - 0.5) * 2.0) };
            let floor = if from.z > 2.8 { -0.7 } else { 0.3 };
            let len = min(s.next(2.0, 3.8), from.y - floor);
            if len < 0.5 {
                continue;
            }
            let g = s.next(0.0, 1.0);
            l.tint((150.0 + 40.0 * g) as u8, (200.0 + 30.0 * g) as u8, (110.0 + 30.0 * g) as u8);
            l.ribbon(
                &[
                    (from, 0.07, out),
                    (from + out * 0.25 + point(0.0, -len * 0.3, 0.0), 0.09, out),
                    (from + out * 0.38 + point(0.0, -len * 0.65, 0.0), 0.07, out),
                    (from + out * 0.44 + point(0.0, -len, 0.0), 0.02, out),
                ],
                Material::Leaf,
            );
        }
    }
    (t.build(), l.build())
}

/// The fisher's seat: a weathered plank on two slab legs.
fn bench() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(165, 140, 115);
    m.cuboid(point(0.0, 0.45, 0.0), point(0.6, 0.04, 0.18), Material::Wood);
    m.tint(140, 118, 95);
    m.cuboid(point(-0.45, 0.17, 0.0), point(0.05, 0.27, 0.15), Material::Wood);
    m.cuboid(point(0.45, 0.17, 0.0), point(0.05, 0.27, 0.15), Material::Wood);
    m.build()
}

/// A wicker creel beside the seat.
fn basket() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(190, 160, 110);
    m.lathe(point(0.0, -0.05, 0.0), &[(0.0, 0.0), (0.16, 0.01), (0.19, 0.12), (0.2, 0.26), (0.18, 0.28)], 10, Material::Wood);
    m.tint(150, 120, 80);
    m.cuboid(point(0.0, 0.29, 0.0), point(0.19, 0.015, 0.15), Material::Wood);
    m.build()
}

/// The rod on its forked stick, and its line down to the float at `bob` (relative to the seat).
fn rod(bob: Point) -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(120, 95, 70);
    m.sweep_tube(&[(point(0.6, -0.15, -0.4), 0.025), (point(0.6, 0.75, -0.45), 0.02)], 5, true, Material::Wood);
    m.sweep_tube(&[(point(0.6, 0.6, -0.45), 0.015), (point(0.68, 0.82, -0.47), 0.01)], 4, true, Material::Wood);
    m.tint(150, 115, 75);
    let tip = point(0.7, 2.3, -3.6);
    m.sweep_tube(&[(point(0.55, 0.03, 0.4), 0.018), (point(0.6, 0.78, -0.45), 0.013), (tip, 0.004)], 5, true, Material::Wood);
    m.tint(235, 235, 225);
    let sag = (tip + bob) * 0.5 + point(0.0, -0.25, 0.0);
    m.sweep_tube(&[(tip, 0.002), (sag, 0.002), (bob, 0.002)], 3, false, Material::Leaf);
    m.build()
}

fn bobber() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(230, 60, 40);
    m.ellipsoid(point(0.0, 0.015, 0.0), point(0.022, 0.028, 0.022), 8, 5, Material::Wood);
    m.tint(250, 250, 240);
    m.ellipsoid(point(0.0, -0.01, 0.0), point(0.02, 0.018, 0.02), 8, 4, Material::Wood);
    m.build()
}

/// A clump of reeds at the water's edge, a metre or more tall, some with brown heads.
fn reeds(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x5e);
    let mut m = MeshBuilder::new();
    for i in 0..7 {
        let a = s.next(0.0, TAU);
        let rr = s.next(0.0, 0.12);
        let (bx, bz) = (cos(a) * rr, sin(a) * rr);
        let h = s.next(0.9, 1.7);
        let la = s.next(0.0, TAU);
        let bend = s.next(0.05, 0.25);
        let (lx, lz) = (cos(la) * bend, sin(la) * bend);
        let g = s.next(0.0, 1.0);
        m.tint((140.0 + 40.0 * g) as u8, (180.0 + 30.0 * g) as u8, (100.0 + 20.0 * g) as u8);
        m.sweep_tube(&[(point(bx, -0.05, bz), 0.008), (point(bx + lx * 0.3, h * 0.5, bz + lz * 0.3), 0.006), (point(bx + lx, h, bz + lz), 0.002)], 4, false, Material::Leaf);
        if i % 3 == 0 {
            m.tint(110, 80, 50);
            m.capsule(point(bx + lx * 0.85, h * 0.8, bz + lz * 0.85), point(bx + lx * 0.95, h * 0.93, bz + lz * 0.95), 0.016, 5, Material::Wood);
        }
    }
    m.build()
}

/// A tuft of three blades of grass, two to four centimetres: a forest to the tiny.
fn blades(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x8b);
    let mut m = MeshBuilder::new();
    for i in 0..3 {
        let a = i as f32 * TAU / 3.0 + s.next(-0.5, 0.5);
        let (c, sn) = (cos(a), sin(a));
        let h = s.next(0.02, 0.04);
        let bend = s.next(0.003, 0.012);
        let (bx, bz) = (c * 0.004, sn * 0.004);
        let n = point(-sn, 0.25, c);
        let shade = s.next(0.0, 1.0);
        m.tint((190.0 + 40.0 * shade) as u8, 245, (180.0 + 30.0 * shade) as u8);
        m.ribbon(
            &[
                (point(bx, -0.004, bz), 0.002, n),
                (point(bx + c * bend * 0.4, h * 0.55, bz + sn * bend * 0.4), 0.0016, n),
                (point(bx + c * bend, h, bz + sn * bend), 0.0003, n),
            ],
            Material::Grass,
        );
    }
    m.build()
}

/// A daisy, seven centimetres: a stem, a golden heart, eight white petals.
fn daisy() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(210, 240, 190);
    m.sweep_tube(&[(point(0.0, -0.01, 0.0), 0.0025), (point(0.004, 0.035, 0.002), 0.002), (point(0.008, 0.068, 0.004), 0.0015)], 4, false, Material::Grass);
    let head = point(0.008, 0.07, 0.004);
    m.tint(250, 205, 70);
    m.ellipsoid(head, point(0.0045, 0.003, 0.0045), 6, 3, Material::Sand);
    m.tint(255, 255, 250);
    for i in 0..8 {
        let a = i as f32 * TAU / 8.0;
        let (c, sn) = (cos(a), sin(a));
        let n = point(-c * 0.15, 1.0, -sn * 0.15);
        m.ribbon(&[(head + point(c * 0.003, 0.0, sn * 0.003), 0.0018, n), (head + point(c * 0.011, 0.001, sn * 0.011), 0.0022, n), (head + point(c * 0.016, -0.001, sn * 0.016), 0.0006, n)], Material::Sand);
    }
    m.build()
}
```