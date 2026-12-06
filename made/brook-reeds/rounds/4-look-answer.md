I looked at the overview, the plan, the person's view of the flat stones and the tiny's view at the holt. The meadow, the brook, the path and the bank all lie where they should. Two things looked too plain, and I changed only those:

- **The mud along the brook** was a flat brown band with a smooth edge. It is now narrower, and its edge is broken by a second, finer noise, so turf runs into the mud in tongues the way a real bank looks. The reeds, rushes and yellow flags grow on the mud, so they follow the new edge. The mud still stops short of the square's edges, as before.
- **The moss patch that marks the holt's door** showed as a bright round blob. It is now a bit smaller and ragged at the edge. It still marks the door, just less like a painted disc.

The holt, the gate, the path, the ground heights and everything else are unchanged, so the laws it kept should still hold. I have not seen it re-checked yet.

Two things I could not judge from the pictures. The reeds and other scattered plants, the alders and the otter do not show in them. And the tiny's view at the holt shows little more than green and grey, so I couldn't tell how the inside of the holt looks.

```rust
//! Reeds along the brook: the landscape's brook runs east to west through a low grassy meadow,
//! its banks muddy and thick with reeds, rushes and yellow flags. A path of flat stones follows
//! the south bank at a dry distance from the water, with a branch up to where players come in.
//! North of the brook, a grassy bank under an old alder hides an otter's holt. The otter herself
//! swims the brook up and down.
//!
//! Each size has its own brook:
//! - **A person** walks the flat stones beside the water, wades the brook, and finds two mossy
//!   stones at the foot of the bank with a mossy patch between them. That is the holt's door, but
//!   too small to see into.
//! - **The tiny** find a crack between those stones, two and a half centimetres wide. It leads
//!   along a passage of packed earth to the otter's bed of dry leaves, lit faintly. To them the
//!   reeds are a forest of towers, and each flat stone is a cliff seven centimetres high.

use plateau_sdk::*;

/// The holt's door, at the foot of the bank, and its chamber.
const MOUTH: Point = point(44.0, 0.0, 31.5);
const CHAMBER: Point = point(44.0, 0.0, 30.5);
/// The bank the holt is dug into: an earthen swell, half buried.
const MOUND: Point = point(44.0, 0.0, 28.6);
const MOUND_R: Point = point(4.0, 2.2, 3.0);
/// Alders.
const TREES: [(f32, f32, f32, f32); 3] = [(38.8, 27.0, 0.4, 1.0), (12.0, 28.0, 2.1, 0.85), (54.0, 58.0, 4.0, 0.9)];
const OTTER_MESH: u32 = 2;

/// The path of flat stones: along the south bank, and a branch up from where players come in.
const PATH: [(f32, f32, f32, f32); 8] = [
    (8.0, 45.0, 16.0, 42.5),
    (16.0, 42.5, 24.0, 40.5),
    (24.0, 40.5, 32.0, 42.0),
    (32.0, 42.0, 40.0, 45.0),
    (40.0, 45.0, 48.0, 48.0),
    (48.0, 48.0, 56.0, 51.0),
    (32.0, 56.0, 32.6, 49.0),
    (32.6, 49.0, 32.0, 42.0),
];

struct Brook {
    seed: u32,
    west: f32,
    north: f32,
    land: Option<Land>,
    keep: f32,
    /// The brook's course (the landscape's river), each point at its water's level.
    river: Vec<Point>,
    /// The otter's way along it, inside the square.
    swim: Vec<Point>,
    /// The holt's floor: the ground's height at its door.
    floor: f32,
}

struct Slab {
    cx: f32,
    cz: f32,
    r: f32,
    top: f32,
    ang: f32,
    stretch: f32,
}

impl Area for Brook {
    fn new(seed: u64) -> Brook {
        let [gx, gz] = tile();
        let land = land();
        let keep = match &land {
            Some(l) => 1.0 / (1.0 + (l.steepest() + 1.0) * (l.steepest() + 1.0)).sqrt(),
            None => 0.68,
        };
        let river = match &land {
            Some(l) => l.rivers.first().map(|c| c.course.clone()).unwrap_or_default(),
            None => Vec::new(),
        };
        let mut b = Brook { seed: (seed ^ (seed >> 32)) as u32, west: WIDTH * gx as f32, north: WIDTH * gz as f32, land, keep, river, swim: Vec::new(), floor: 0.0 };
        b.floor = b.base_raw(MOUTH.x, MOUTH.z);
        let mut swim = Vec::new();
        for w in b.river.windows(2) {
            let (a, c) = (w[0], w[1]);
            let len = (c - a).flat_length();
            let n = max(1.0, (len / 0.5).floor()) as usize;
            for k in 0..n {
                let t = k as f32 / n as f32;
                let q = a + (c - a) * t;
                if q.x > 6.0 && q.x < 58.0 && q.z > 4.0 && q.z < 60.0 {
                    swim.push(point(q.x, q.y - 0.05, q.z));
                }
            }
        }
        b.swim = swim;
        b
    }

    fn describe(&self) -> Description {
        let s = self.slab(3, 3);
        Description {
            name: "Reeds along the brook".into(),
            places: vec![
                Place::new("the otter's holt in the bank", Size::Tiny, point(CHAMBER.x, self.floor, CHAMBER.z)),
                Place::new("the flat stones beside the water", Size::Person, point(s.cx, s.top, s.cz)),
            ],
            borders: Borders::of_ground(|x, z| self.base(x, z)),
        }
    }

    fn sample(&self, p: Point, view: &View) -> Answer {
        let base = self.base(p.x, p.z);
        let mq = p - point(MOUND.x, self.floor - 1.0, MOUND.z);
        let mound = (point(mq.x / MOUND_R.x, mq.y / MOUND_R.y, mq.z / MOUND_R.z).length() - 1.0) * MOUND_R.y;
        let hi = p.y - base;
        if hi > 1.0 && mound > 0.6 {
            return Answer::new(min((hi - 0.12) * self.keep, mound - 0.1), Material::Grass);
        }
        let (wx, wz) = (p.x + self.west, p.z + self.north);
        let path_d = self.path_dist(p.x, p.z);
        let to_mouth = point(p.x - MOUTH.x, 0.0, p.z - MOUTH.z).flat_length();
        // Roughness, smoothed away at the holt's door and under the path, so both lie level.
        let fade = between(to_mouth, 1.8, 2.8) * between(path_d, 0.7, 1.6);
        let rough = if fade > 0.0 { fade * detail(point(wx, 0.0, wz), view, 1.2, 0.035, self.seed ^ 0x9e37) } else { 0.0 };
        let surface = base + rough;
        let ground = (p.y - surface) * self.keep;
        let mound_d = (mound - 0.6 * rough) * 0.7;
        let solid = smooth_union(ground, mound_d, 0.6);
        // How deep inside the ground and the bank: the blended surface's distance, taken generously
        // (it is shorter than the true one), so the turf is a skin over soil.
        let mut depth = max(surface - p.y, -solid / 0.4);

        let mut dist = solid;
        let mut rivers = None;
        if let Some(land) = &self.land {
            let r = land.rivers_at(p);
            dist = smooth_cut(solid, r.open, land::CHANNEL_BLEND);
            depth = min(depth, -dist / self.keep);
            rivers = Some(r);
        }

        let edge = min(min(p.x, WIDTH - p.x), min(p.z, WIDTH - p.z));
        // Mud along the brook's banks in a ragged margin, turf running into it in tongues; none
        // near the square's edges (there, the landscape's cover).
        let margin = 3.4 + 1.5 * noise(point(wx / 4.0, 0.0, wz / 4.0), self.seed ^ 0x3c) + 0.7 * noise(point(wx / 1.3, 0.0, wz / 1.3), self.seed ^ 0x3d);
        let mud_line = self.river_dist(p.x, p.z) - margin + 12.0 * (1.0 - between(edge, 2.0, 6.0));
        let moss_line = to_mouth - (0.7 + 0.25 * noise(point(wx / 0.35, 0.0, wz / 0.35), self.seed ^ 0x6e));
        let material = if moss_line < 0.0 {
            strata(depth, &[(Material::Moss, 0.03), (Material::Soil, 1.5), (Material::Stone, 0.0)])
        } else if mud_line < 0.0 {
            strata(depth, &[(Material::Mud, 0.4), (Material::Soil, 0.7), (Material::Stone, 0.0)])
        } else {
            let cover = match &self.land {
                Some(l) => l.cover(p.x, p.z),
                None => Material::Grass,
            };
            match cover {
                Material::Stone => Material::Stone,
                Material::Sand => strata(depth, &[(Material::Sand, 0.6), (Material::Soil, 0.7), (Material::Stone, 0.0)]),
                coat => strata(depth, &[(coat, 0.07), (Material::Soil, 0.8), (Material::Stone, 0.0)]),
            }
        };

        let mut a = Answer::new(dist, material);
        a = a.or(self.boulders(p, view));
        a = self.holt(a, p, view);
        a = a.or(self.stones(p, view, path_d));
        if let (Some(land), Some(r)) = (&self.land, rivers) {
            a = a.or(Answer::new(r.sand, Material::Sand)).or(Answer::new(r.water, Material::Water));
            let sea = max(p.y - land.sea, -a.distance);
            let lake = land.lakes_at(p, a.distance);
            a = a.or(Answer::new(min(sea, lake), Material::Water));
        }
        a
    }

    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        let (trunk, crown) = alder(self.seed);
        let t = s.add_mesh(trunk);
        let c = s.add_mesh(crown);
        let o = s.add_mesh(otter());
        for &(x, z, yaw, k) in TREES.iter() {
            let y = self.base(x, z) - 0.05;
            s.place(t, point(x, y, z), Quat::from_y(yaw), point(k, k, k), true);
            s.place(c, point(x, y, z), Quat::from_y(yaw), point(k, k, k), false);
        }
        if let Some(&a) = self.swim.first() {
            s.spawn(1, o, a, Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        s.light(2, point(CHAMBER.x, self.floor + 0.08, CHAMBER.z), [1.0, 0.78, 0.5], 40.0, 0.6);
        s.build()
    }

    fn tick(&mut self, _dt: f32, player: &PlayerState) -> Vec<Command> {
        if self.swim.len() < 2 {
            return Vec::new();
        }
        let t = player.time;
        let n = (self.swim.len() - 1) as f32;
        let u = 0.5 - 0.5 * cos(t * PI / 100.0);
        let back = sin(t * PI / 100.0) < 0.0;
        let s = u * n;
        let i = clamp(s.floor(), 0.0, n - 1.0) as usize;
        let fr = clamp(s - i as f32, 0.0, 1.0);
        let (a, b) = (self.swim[i], self.swim[i + 1]);
        let pos = a + (b - a) * fr;
        let (dx, dz) = if back { (a.x - b.x, a.z - b.z) } else { (b.x - a.x, b.z - a.z) };
        let yaw = atan2(-dz, dx);
        let bob = 0.015 * sin(t * 2.3);
        let dive = between(sin(t * 0.29), 0.8, 0.95) * 0.35;
        let rot = Quat::from_y(yaw).mul(Quat::from_axis_angle(point(1.0, 0.0, 0.0), 0.06 * sin(t * 1.7)));
        vec![Command::SetTransform(instance(1, OTTER_MESH, point(pos.x, pos.y + bob - dive, pos.z), rot, point(1.0, 1.0, 1.0), false))]
    }

    fn interact(&mut self, player: &PlayerState) -> Vec<Command> {
        let f = player.feet;
        let to_holt = point(f.x - MOUTH.x, 0.0, f.z - MOUTH.z).flat_length();
        let tiny = player.size < 0.1;
        let msg = if tiny && f.z < 31.3 && to_holt < 2.0 {
            "Dry leaves and the smell of river fish: the otter's bed, still warm. She is out swimming."
        } else if to_holt < 2.5 {
            if tiny {
                "A crack between the mossy stones, just wide enough for you."
            } else {
                "Two mossy stones at the foot of the bank, and a darkness between them too small to see into. Something lives here."
            }
        } else if self.river_dist(f.x, f.z) < 6.0 {
            "The brook talks to itself among the reeds."
        } else {
            "Wind in the rushes; somewhere downstream, a splash."
        };
        vec![Command::Say(msg.into())]
    }

    fn scatter(&self) -> Vec<Scatter> {
        vec![
            Scatter::of(blades(self.seed), 300.0, &[Material::Grass], 0.005, 0.12).lean(0.3, 0.35).sway(0.15),
            Scatter::of(sedge(self.seed), 160.0, &[Material::Mud], 0.005, 0.12).lean(0.35, 0.4).sway(0.12),
            Scatter::of(reeds(self.seed), 3.0, &[Material::Mud], 0.005, 40.0).upright(0.6).lean(0.12, 0.25).sway(0.08),
            Scatter::of(rushes(self.seed), 2.5, &[Material::Mud], 0.005, 40.0).upright(0.6).lean(0.1, 0.3).sway(0.06),
            Scatter::of(iris(self.seed), 0.15, &[Material::Mud], 0.005, 40.0).upright(0.7).lean(0.1, 0.2).sway(0.05),
            Scatter::of(tussock(self.seed), 0.25, &[Material::Grass], 0.005, 40.0).upright(0.75).lean(0.15, 0.3).sway(0.1),
            Scatter::of(buttercup(), 1.2, &[Material::Grass], 0.005, 4.0).upright(0.8).lean(0.2, 0.25).sway(0.1),
        ]
    }
}

area!(Brook);

impl Brook {
    /// The ground's height: the landscape's, with a gentle swell of its own.
    fn base_raw(&self, x: f32, z: f32) -> f32 {
        let w = point(x + self.west, 0.0, z + self.north);
        let swell = 0.3 * noise(w / 17.0, self.seed ^ 0x51) + 0.08 * noise(w / 6.0, self.seed ^ 0xa3);
        match &self.land {
            Some(l) => l.height(x, z) + l.lake_calm(x, z) * swell,
            None => -3.0 + 0.8 * noise(w / 40.0, self.seed) + swell,
        }
    }

    /// As `base_raw`, laid level about the holt's door, at its floor.
    fn base(&self, x: f32, z: f32) -> f32 {
        let raw = self.base_raw(x, z);
        let d = point(x - MOUTH.x, 0.0, z - MOUTH.z).flat_length();
        mix(self.floor, raw, between(d, 1.8, 3.5))
    }

    fn path_dist(&self, x: f32, z: f32) -> f32 {
        let mut best = f32::MAX;
        for &(ax, az, bx, bz) in PATH.iter() {
            best = min(best, seg_dist(x, z, ax, az, bx, bz));
        }
        best
    }

    fn river_dist(&self, x: f32, z: f32) -> f32 {
        let mut best = 1.0e4;
        for w in self.river.windows(2) {
            best = min(best, seg_dist(x, z, w[0].x, w[0].z, w[1].x, w[1].z));
        }
        best
    }

    /// The `k`th flat stone along the path's `i`th stretch.
    fn slab(&self, i: usize, k: i32) -> Slab {
        let (ax, az, bx, bz) = PATH[i];
        let (dx, dz) = (bx - ax, bz - az);
        let len = (dx * dx + dz * dz).sqrt();
        let (ux, uz) = (dx / len, dz / len);
        let n = max(1.0, (len / 0.95 + 0.5).floor());
        let step = len / n;
        let mut s = Seeds::of(self.seed as u64, i * 1000 + k as usize + 17);
        let r = s.next(0.32, 0.45);
        let off = s.next(-0.15, 0.15);
        let jit = s.next(-0.08, 0.08);
        let ang = s.next(0.0, TAU);
        let stretch = s.next(0.75, 0.95);
        let a = (k as f32 + 0.5) * step + jit;
        let cx = ax + ux * a - uz * off;
        let cz = az + uz * a + ux * off;
        let top = self.base(cx, cz) + 0.07;
        Slab { cx, cz, r, top, ang, stretch }
    }

    /// The path of flat stones, set into the turf, each standing a hand's width proud of it.
    fn stones(&self, p: Point, view: &View, path_d: f32) -> Answer {
        if path_d > 1.3 {
            return Answer::new(path_d - 0.8, Material::Stone);
        }
        // Anything not looked at below is at least half a metre away.
        let mut best = 0.5;
        let mut top = -1.0e4;
        for (i, &(ax, az, bx, bz)) in PATH.iter().enumerate() {
            let (dx, dz) = (bx - ax, bz - az);
            let len = (dx * dx + dz * dz).sqrt();
            let (ux, uz) = (dx / len, dz / len);
            let (px, pz) = (p.x - ax, p.z - az);
            let along = px * ux + pz * uz;
            let across = pz * ux - px * uz;
            if abs(across) > 1.3 || along < -1.3 || along > len + 1.3 {
                continue;
            }
            let n = max(1.0, (len / 0.95 + 0.5).floor());
            let step = len / n;
            let k0 = (along / step).floor() as i32;
            for k in (k0 - 1)..=(k0 + 1) {
                if k < 0 || k as f32 >= n {
                    continue;
                }
                let s = self.slab(i, k);
                let q = point(p.x - s.cx, p.y - (s.top - 0.12), p.z - s.cz).turned(s.ang);
                let q = point(q.x * s.stretch, q.y, q.z);
                let d = cylinder(q, s.r - 0.06, 0.06) - 0.06;
                if d < best {
                    best = d;
                    top = s.top;
                }
            }
        }
        let near = between(best, 0.05, 0.03);
        let g = if near > 0.0 { detail(p, view, 0.12, 0.04, self.seed ^ 0x5a) } else { 0.0 };
        let d = (best + mix(-0.011, g, near)) * 0.85;
        let mossy = noise(p / 0.35, self.seed ^ 0x6d) > 0.45 && p.y > top - 0.04;
        let mat = if mossy { strata(-d, &[(Material::Moss, 0.02), (Material::Stone, 0.0)]) } else { Material::Stone };
        Answer::new(d, mat)
    }

    /// Two mossy stones flanking the holt's door: what a person sees of it. Set back from the
    /// open ground before it, so a person can stand there close to the door.
    fn boulders(&self, p: Point, view: &View) -> Answer {
        let b = point(p.x - MOUTH.x, 0.0, p.z - MOUTH.z).flat_length();
        if b > 1.5 {
            return Answer::new(b - 0.9, Material::Stone);
        }
        let f = self.floor;
        let one = |c: Point, r: f32| {
            let s = p - c;
            (point(s.x, s.y / 0.7, s.z).length() - r) * 0.7
        };
        let d = min(one(point(43.55, f - 0.07, 31.4), 0.3), one(point(44.48, f - 0.1, 31.35), 0.27));
        let near = between(d, 0.06, 0.03);
        let g = if near > 0.0 { detail(p, view, 0.15, 0.04, self.seed ^ 0x21) } else { 0.0 };
        let d = (d + mix(-0.013, g, near)) * 0.85;
        let mat = if p.y > f + 0.02 { strata(-d, &[(Material::Moss, 0.025), (Material::Stone, 0.0)]) } else { Material::Stone };
        Answer::new(d, mat)
    }

    /// The holt: a crack between the stones, a passage of packed earth, and the otter's chamber,
    /// for those small enough to see them.
    fn holt(&self, solid: Answer, p: Point, view: &View) -> Answer {
        let seen = view.sees(0.06);
        if seen == 0.0 {
            return solid;
        }
        let f = self.floor;
        let near = cuboid(p - point(44.0, f + 0.15, 31.15), point(0.45, 0.35, 1.95));
        if near > 0.05 {
            return solid;
        }
        let up = p.y - f;
        let wig = 0.008 * noise(point(0.0, 0.0, p.z / 0.06), self.seed ^ 0x19);
        // The crack's floor is level inside, and outside ramps gently up out of the ground at the
        // bank's foot (which the bank's blended foot lifts a little), so there is no step at its end.
        let ramp = 0.25 * max(p.z - 32.2, 0.0);
        let slot = intersect(intersect((abs(p.x - 44.0 - wig) - 0.012) / 1.25, (abs(up - ramp - 0.0225) - 0.0225) / 1.05), abs(p.z - 32.075) - 0.925);
        let gallery = rounded_cuboid(p - point(44.0, f + 0.035, 30.925), point(0.05, 0.035, 0.325), 0.015);
        let chamber = rounded_cuboid(p - point(CHAMBER.x, f + 0.065, CHAMBER.z), point(0.19, 0.065, 0.22), 0.05);
        let hollow = union(slot, union(gallery, chamber));
        // Its walls and roof rough with roots and clods; its floor smooth, trodden flat.
        let roof = between(up, 0.012, 0.035) * between(hollow, 0.04, 0.02);
        let rough = if roof > 0.0 { roof * detail(p, view, 0.03, 0.08, self.seed ^ 0x4c) } else { 0.0 };
        let hollow_r = (hollow + rough) * 0.6;
        let mut cut_out = solid.cut(hollow_r);
        if hollow < 0.015 && p.z < 31.35 {
            cut_out.material = if up > 0.006 {
                Material::Soil
            } else if chamber < 0.03 {
                strata(-up, &[(Material::Leaf, 0.012), (Material::Soil, 0.0)])
            } else {
                Material::Soil
            };
        }
        Answer::new(mix(solid.distance, cut_out.distance, seen), cut_out.material)
    }
}

fn seg_dist(x: f32, z: f32, ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    let (dx, dz) = (bx - ax, bz - az);
    let (px, pz) = (x - ax, z - az);
    let l2 = dx * dx + dz * dz;
    let t = if l2 > 1e-8 { clamp((px * dx + pz * dz) / l2, 0.0, 1.0) } else { 0.0 };
    let (ex, ez) = (px - dx * t, pz - dz * t);
    (ex * ex + ez * ez).sqrt()
}

/// An alder: a trunk on spreading roots, branches, and a crown of leaf clouds.
fn alder(seed: u32) -> (MeshData, MeshData) {
    let mut s = Seeds::of(seed as u64, 0xa1d);
    let mut w = MeshBuilder::new();
    w.tint(105, 92, 80);
    w.sweep_tube(
        &[
            (point(0.0, -0.4, 0.0), 0.27),
            (point(0.05, 0.5, 0.02), 0.22),
            (point(0.12, 2.2, 0.0), 0.17),
            (point(0.06, 4.0, -0.05), 0.12),
            (point(-0.04, 6.0, 0.0), 0.07),
            (point(0.0, 7.6, 0.05), 0.03),
        ],
        9,
        true,
        Material::Wood,
    );
    for i in 0..6 {
        let a = i as f32 * TAU / 6.0 + s.next(-0.3, 0.3);
        let (c, sn) = (cos(a), sin(a));
        let l = s.next(0.9, 1.6);
        w.sweep_tube(&[(point(c * 0.1, 0.45, sn * 0.1), 0.12), (point(c * l * 0.45, 0.12, sn * l * 0.45), 0.08), (point(c * l, -0.12, sn * l), 0.03)], 6, true, Material::Wood);
    }
    let mut tips = Vec::new();
    for i in 0..8 {
        let a = i as f32 * 2.4 + s.next(-0.3, 0.3);
        let (c, sn) = (cos(a), sin(a));
        let h = 2.4 + i as f32 * 0.55;
        let l = s.next(1.4, 2.4) * (1.0 - i as f32 * 0.06);
        let root = point(0.1 - h * 0.01, h, 0.0);
        let mid = root + point(c * l * 0.5, l * 0.35, sn * l * 0.5);
        let tip = root + point(c * l, l * 0.55, sn * l);
        w.sweep_tube(&[(root, 0.07), (mid, 0.045), (tip, 0.015)], 5, true, Material::Wood);
        tips.push(tip);
    }
    let mut lf = MeshBuilder::new();
    for tip in tips {
        let g = s.next(0.0, 1.0);
        lf.tint((70.0 + 30.0 * g) as u8, (110.0 + 30.0 * g) as u8, (50.0 + 15.0 * g) as u8);
        let r = s.next(0.9, 1.4);
        lf.ellipsoid(tip + point(0.0, 0.2, 0.0), point(r, r * 0.75, r), 9, 6, Material::Leaf);
    }
    lf.tint(80, 125, 55);
    lf.ellipsoid(point(0.0, 6.4, 0.0), point(1.6, 1.4, 1.6), 10, 7, Material::Leaf);
    lf.ellipsoid(point(0.1, 4.8, 0.1), point(2.0, 1.3, 1.9), 10, 7, Material::Leaf);
    (w.build(), lf.build())
}

/// The otter, a metre from nose to tail, her head toward +x.
fn otter() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(96, 66, 42);
    m.loft(
        &[
            (point(-0.62, 0.02, 0.0), 0.012, 0.01),
            (point(-0.45, 0.02, 0.0), 0.035, 0.025),
            (point(-0.28, 0.01, 0.0), 0.07, 0.055),
            (point(-0.12, 0.02, 0.0), 0.1, 0.085),
            (point(0.08, 0.03, 0.0), 0.095, 0.08),
            (point(0.24, 0.05, 0.0), 0.065, 0.06),
            (point(0.34, 0.07, 0.0), 0.06, 0.055),
            (point(0.42, 0.065, 0.0), 0.04, 0.035),
            (point(0.48, 0.06, 0.0), 0.018, 0.016),
        ],
        10,
        true,
        Material::Soil,
    );
    m.tint(120, 90, 62);
    for (x, z) in [(0.12f32, 0.07f32), (0.12, -0.07), (-0.2, 0.08), (-0.2, -0.08)] {
        m.ellipsoid(point(x, -0.05, z), point(0.04, 0.025, 0.03), 6, 3, Material::Soil);
    }
    m.ellipsoid(point(0.33, 0.115, 0.04), point(0.012, 0.01, 0.008), 5, 3, Material::Soil);
    m.ellipsoid(point(0.33, 0.115, -0.04), point(0.012, 0.01, 0.008), 5, 3, Material::Soil);
    m.tint(20, 16, 12);
    m.ellipsoid(point(0.40, 0.09, 0.03), point(0.008, 0.008, 0.008), 5, 3, Material::Stone);
    m.ellipsoid(point(0.40, 0.09, -0.03), point(0.008, 0.008, 0.008), 5, 3, Material::Stone);
    m.ellipsoid(point(0.495, 0.065, 0.0), point(0.01, 0.008, 0.012), 5, 3, Material::Stone);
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

/// Fine sedge on the mud, three to six centimetres: the tiny's thicket at the water.
fn sedge(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x5ed);
    let mut m = MeshBuilder::new();
    for i in 0..5 {
        let a = i as f32 * TAU / 5.0 + s.next(-0.4, 0.4);
        let (c, sn) = (cos(a), sin(a));
        let h = s.next(0.03, 0.065);
        let bend = s.next(0.006, 0.02);
        let (bx, bz) = (c * 0.003, sn * 0.003);
        let n = point(-sn, 0.25, c);
        let shade = s.next(0.0, 1.0);
        m.tint((110.0 + 40.0 * shade) as u8, (160.0 + 30.0 * shade) as u8, (80.0 + 20.0 * shade) as u8);
        m.ribbon(
            &[
                (point(bx, -0.004, bz), 0.0018, n),
                (point(bx + c * bend * 0.4, h * 0.55, bz + sn * bend * 0.4), 0.0014, n),
                (point(bx + c * bend, h, bz + sn * bend), 0.0002, n),
            ],
            Material::Grass,
        );
    }
    m.build()
}

/// A clump of common reeds, man-high, with leaves and dusky plumes.
fn reeds(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x4ee);
    let mut m = MeshBuilder::new();
    for _ in 0..5 {
        let (bx, bz) = (s.next(-0.08, 0.08), s.next(-0.08, 0.08));
        let h = s.next(1.5, 2.3);
        let la = s.next(0.0, TAU);
        let lean = s.next(0.02, 0.12);
        let (lx, lz) = (cos(la) * lean, sin(la) * lean);
        let at = |t: f32| point(bx + lx * t * t * h, h * t, bz + lz * t * t * h);
        m.tint(200, 205, 140);
        m.sweep_tube(&[(at(-0.03), 0.009), (at(0.35), 0.008), (at(0.7), 0.006), (at(1.0), 0.004)], 5, false, Material::Grass);
        m.tint(150, 115, 100);
        let top = at(1.0);
        m.ellipsoid(top + point(lx * 0.4, 0.1, lz * 0.4), point(0.03, 0.14, 0.03), 6, 5, Material::Sand);
        m.tint(150, 180, 95);
        for j in 0..3 {
            let t = 0.2 + j as f32 * 0.17 + s.next(0.0, 0.08);
            let o = at(t);
            let a = s.next(0.0, TAU);
            let (c, sn) = (cos(a), sin(a));
            let l = s.next(0.35, 0.6);
            let n = point(0.0, 1.0, 0.0);
            m.ribbon(
                &[
                    (o, 0.01, n),
                    (o + point(c * l * 0.35, l * 0.3, sn * l * 0.35), 0.013, n),
                    (o + point(c * l * 0.7, l * 0.35, sn * l * 0.7), 0.009, n),
                    (o + point(c * l, l * 0.2, sn * l), 0.001, n),
                ],
                Material::Leaf,
            );
        }
    }
    m.build()
}

/// A clump of soft rushes, knee-high, round dark stems with brown flower tufts.
fn rushes(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x8a5);
    let mut m = MeshBuilder::new();
    for i in 0..16 {
        let a = s.next(0.0, TAU);
        let (c, sn) = (cos(a), sin(a));
        let r = s.next(0.0, 0.05);
        let h = s.next(0.45, 0.9);
        let out = s.next(0.02, 0.12);
        let base = point(c * r, -0.03, sn * r);
        let tip = point(c * (r + out), h, sn * (r + out));
        let mid = point(c * (r + out * 0.3), h * 0.5, sn * (r + out * 0.3));
        let g = s.next(0.0, 1.0);
        m.tint((55.0 + 25.0 * g) as u8, (100.0 + 30.0 * g) as u8, (50.0 + 15.0 * g) as u8);
        m.sweep_tube(&[(base, 0.004), (mid, 0.0035), (tip, 0.001)], 3, false, Material::Grass);
        if i % 4 == 0 {
            m.tint(125, 88, 50);
            let at = mid + (tip - mid) * 0.4 + point(-sn * 0.008, 0.0, c * 0.008);
            m.ellipsoid(at, point(0.012, 0.02, 0.012), 5, 3, Material::Wood);
        }
    }
    m.build()
}

/// A yellow flag: a fan of sword leaves and one golden flower.
fn iris(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x1f1);
    let mut m = MeshBuilder::new();
    m.tint(70, 120, 70);
    for i in 0..6 {
        let a = i as f32 * TAU / 6.0 + s.next(-0.3, 0.3);
        let (c, sn) = (cos(a), sin(a));
        let h = s.next(0.5, 0.75);
        let bend = s.next(0.03, 0.12);
        let n = point(c, 0.0, sn);
        m.ribbon(
            &[
                (point(c * 0.01, -0.02, sn * 0.01), 0.012, n),
                (point(c * (0.01 + bend * 0.3), h * 0.5, sn * (0.01 + bend * 0.3)), 0.016, n),
                (point(c * (0.01 + bend), h, sn * (0.01 + bend)), 0.002, n),
            ],
            Material::Leaf,
        );
    }
    m.tint(110, 150, 80);
    m.sweep_tube(&[(point(0.0, -0.02, 0.0), 0.004), (point(0.01, 0.4, 0.0), 0.0035), (point(0.02, 0.8, 0.0), 0.003)], 4, false, Material::Grass);
    let head = point(0.02, 0.8, 0.0);
    m.tint(250, 205, 40);
    for k in 0..3 {
        let a = k as f32 * TAU / 3.0;
        let (c, sn) = (cos(a), sin(a));
        let n = point(-c * 0.3, 1.0, -sn * 0.3);
        m.ribbon(&[(head, 0.006, n), (head + point(c * 0.03, 0.01, sn * 0.03), 0.014, n), (head + point(c * 0.055, -0.025, sn * 0.055), 0.008, n)], Material::Sand);
        let b = a + PI / 3.0;
        let (c2, s2) = (cos(b), sin(b));
        let n2 = point(c2, 0.2, s2);
        m.ribbon(&[(head, 0.004, n2), (head + point(c2 * 0.012, 0.03, s2 * 0.012), 0.008, n2), (head + point(c2 * 0.008, 0.05, s2 * 0.008), 0.002, n2)], Material::Sand);
    }
    m.build()
}

/// A tussock of meadow grass, knee-high to a person's ankle.
fn tussock(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x7a5);
    let mut m = MeshBuilder::new();
    for i in 0..14 {
        let a = i as f32 * 2.4 + s.next(-0.3, 0.3);
        let (c, sn) = (cos(a), sin(a));
        let h = s.next(0.2, 0.42);
        let out = s.next(0.05, 0.18);
        let n = point(-sn, 0.2, c);
        let g = s.next(0.0, 1.0);
        m.tint((150.0 + 50.0 * g) as u8, (200.0 + 40.0 * g) as u8, (120.0 + 30.0 * g) as u8);
        m.ribbon(
            &[
                (point(c * 0.02, -0.02, sn * 0.02), 0.006, n),
                (point(c * (0.02 + out * 0.35), h * 0.6, sn * (0.02 + out * 0.35)), 0.005, n),
                (point(c * (0.02 + out), h, sn * (0.02 + out)), 0.0005, n),
            ],
            Material::Grass,
        );
    }
    m.build()
}

/// A buttercup, a quarter metre: a stem and five glossy yellow petals.
fn buttercup() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(170, 210, 120);
    m.sweep_tube(&[(point(0.0, -0.01, 0.0), 0.0022), (point(0.006, 0.12, 0.003), 0.0018), (point(0.01, 0.24, 0.004), 0.0014)], 4, false, Material::Grass);
    let head = point(0.01, 0.245, 0.004);
    m.tint(255, 215, 40);
    for i in 0..5 {
        let a = i as f32 * TAU / 5.0;
        let (c, sn) = (cos(a), sin(a));
        let n = point(-c * 0.4, 1.0, -sn * 0.4);
        m.ribbon(
            &[
                (head + point(c * 0.001, 0.0, sn * 0.001), 0.002, n),
                (head + point(c * 0.006, 0.003, sn * 0.006), 0.0045, n),
                (head + point(c * 0.01, 0.006, sn * 0.01), 0.002, n),
            ],
            Material::Sand,
        );
    }
    m.tint(200, 170, 40);
    m.ellipsoid(head + point(0.0, 0.002, 0.0), point(0.002, 0.0015, 0.002), 5, 3, Material::Sand);
    m.build()
}
```