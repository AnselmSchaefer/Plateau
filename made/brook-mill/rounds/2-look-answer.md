The meadow works and keeps every law, but from the start a person sees nothing but flat green. The pictures don't show the hut, wheel or willows, only the stone footing, so the land around the mill needs features of its own. This version keeps everything that works (the brook, stepping stones, footing, larder and path) and adds:

- **A low knoll** in the north meadow, about a metre high, with a big mossy boulder on its top. A person can see it from the start and walk to it. Two more large rocks lie further out in the meadow.
- **An old dry-stone field wall** along the north, in two runs with a gap between them like a gateway. It's 0.6 to 0.8 m high, rough enough that the tiny see its stones and gaps, and it hems the meadow in for a person.
- **Flatter, more varied pebbles** for the tiny, instead of the even white domes they saw at the start.

All of the new features stay at least 6 m from the edges and well clear of the river and the path.

```rust
//! The mill meadow: a low meadow on the landscape's river, where a small undershot waterwheel
//! turns in the current beside a miller's hut of timber on a stone footing. A worn path runs from
//! where players come in, down to a line of rounded stepping stones across the brook, and up the
//! far bank to the hut's door. North of the mill the meadow rises to a low knoll crowned by an
//! old mossy boulder, and a tumbled dry-stone wall runs along the field's head. Willows stand
//! about the meadow, reeds crowd the sandy edges.
//!
//! Each size has its own mill:
//! - **A person** follows the path, hops the stepping stones, climbs the stone step into the
//!   hut (millstones, flour sacks, a lantern by the door), watches the wheel turn, and walks up
//!   to the boulder on the knoll to look over the brook.
//! - **The tiny** walk the brook itself (water holds them up) and climb the domed stones; on the
//!   east face of the hut's footing, behind a patch of moss, a crack a little over a centimetre
//!   wide leads into a hollow under the mill: the mouse's larder.

use plateau_sdk::*;

/// The hut's stone footing: its middle, half its size, how far it stands above the ground and
/// how far it goes into it.
const HUT: Point = point(34.0, 0.0, 41.0);
const HALF_X: f32 = 2.6;
const HALF_Z: f32 = 1.8;
const PLINTH: f32 = 0.45;
const BASE: f32 = 0.6;
const COURSE: f32 = 0.3;
const BLOCK: f32 = 0.55;
/// The crack in the footing's east face.
const CRACK_Z: f32 = 40.7;
/// The brook's level by the stepping stones.
const LEVEL: f32 = -2.8;
/// The waterwheel, turning in the brook south of the hut, its axle along z.
const WHEEL: Point = point(33.0, 0.0, 46.6);
const WHEEL_R: f32 = 2.1;
/// The middle of the stepping stones, on the river's line, and the way across it.
const STONES_AT: Point = point(20.0, 0.0, 49.625);

const SOUTH_PATH: [(f32, f32); 3] = [(32.0, 60.5), (26.5, 57.0), (21.6, 53.0)];
const NORTH_PATH: [(f32, f32); 4] = [(19.2, 46.3), (22.5, 43.2), (27.0, 41.4), (30.6, 41.0)];

/// The knoll in the north meadow: its middle, its height, its reach.
const KNOLL: Point = point(30.0, 0.0, 19.0);
const KNOLL_H: f32 = 1.1;
const KNOLL_R: f32 = 12.0;

/// The field wall at the meadow's head, two runs with a gap between them.
const WALLS: [((f32, f32), (f32, f32)); 2] = [((7.0, 13.0), (25.0, 9.5)), ((35.0, 9.0), (56.0, 12.5))];

/// The boulders: where each lies across the ground, and its radii.
const BOULDERS: [(f32, f32, f32, f32, f32); 3] = [(29.0, 18.0, 1.6, 1.15, 1.25), (12.0, 27.0, 1.1, 0.8, 0.95), (49.0, 27.0, 1.3, 0.9, 1.0)];

struct Mill {
    seed: u32,
    west: f32,
    north: f32,
    land: Option<Land>,
    /// The brook, made by the area itself when it lies in no landscape.
    own: Vec<Channel>,
    keep: f32,
    /// The ground's height about the hut, levelled, and the wheel's hub.
    floor: f32,
    hub: f32,
    /// Each stepping stone's middle and radii.
    stones: Vec<(Point, Point)>,
    ends: (Point, Point),
    /// Each boulder's middle and radii.
    boulders: Vec<(Point, Point)>,
    lit: bool,
}

impl Area for Mill {
    fn new(seed: u64) -> Mill {
        let [gx, gz] = tile();
        let land = land();
        let keep = match &land {
            Some(l) => 1.0 / (1.0 + (l.steepest() + 1.0) * (l.steepest() + 1.0)).sqrt(),
            None => 0.7,
        };
        let own = if land.is_none() {
            vec![Channel::along(
                4.2,
                0.7,
                1.5,
                vec![
                    point(56.0, -2.74, 40.0),
                    point(40.0, -2.78, 47.5),
                    point(24.0, -2.79, 48.5),
                    point(8.0, -2.82, 53.0),
                    point(0.0, -2.85, 53.0),
                    point(-16.0, -3.08, 48.5),
                ],
            )]
        } else {
            Vec::new()
        };
        let floor = match &land {
            Some(l) => l.height(HUT.x, HUT.z),
            None => -1.8,
        } + 0.05;
        // Six stones across the brook, square to its flow, domed so that the tiny walk up them
        // out of the water.
        let across = point(0.271, 0.0, 0.963);
        let along = point(-0.963, 0.0, 0.271);
        let mut rng = Seeds::of(seed, 0x5701);
        let mut stones = Vec::new();
        for i in 0..6 {
            let t = (i as f32 - 2.5) * 0.85;
            let rx = rng.next(0.48, 0.58);
            let rz = rng.next(0.44, 0.54);
            let ry = 0.6;
            let top = LEVEL + rng.next(0.1, 0.15);
            let at = STONES_AT + across * t + along * rng.next(-0.1, 0.1);
            stones.push((point(at.x, top - ry, at.z), point(rx, ry, rz)));
        }
        let ends = (stones[0].0, stones[5].0);
        let mut mill = Mill {
            seed: (seed ^ (seed >> 32)) as u32,
            west: WIDTH * gx as f32,
            north: WIDTH * gz as f32,
            land,
            own,
            keep,
            floor,
            hub: floor + PLINTH + 0.35,
            stones,
            ends,
            boulders: Vec::new(),
            lit: true,
        };
        let boulders = BOULDERS
            .iter()
            .map(|&(x, z, rx, ry, rz)| (point(x, mill.height(x, z) + ry * 0.45, z), point(rx, ry, rz)))
            .collect();
        mill.boulders = boulders;
        mill
    }

    fn describe(&self) -> Description {
        Description {
            name: "The mill meadow".into(),
            places: vec![Place::new("the mouse's larder under the mill", Size::Tiny, point(HUT.x + HALF_X - 0.3, self.floor, CRACK_Z))],
            borders: Borders::of_ground(|x, z| self.height(x, z)),
        }
    }

    fn sample(&self, p: Point, view: &View) -> Answer {
        let (wx, wz) = (p.x + self.west, p.z + self.north);
        let r = square(p.x - HUT.x, p.z - HUT.z, HALF_X, HALF_Z);
        // Roughness smoothed away at the footing's foot, so the ground meets the crack level.
        let near = between(r, 0.4, 1.2);
        let surface = self.height(p.x, p.z) + near * detail(point(wx, 0.0, wz), view, 1.5, 0.04, self.seed ^ 0x9e37);
        let (open, water, sand) = self.river(p);
        let carved = smooth_cut((p.y - surface) * self.keep, open, land::CHANNEL_BLEND);
        let depth = min(surface - p.y, -carved / self.keep);
        let cover = match &self.land {
            Some(l) => l.cover(p.x, p.z),
            None => Material::Grass,
        };
        let worn = path_dist(p.x, p.z) + 0.25 * noise(point(wx / 1.3, 0.0, wz / 1.3), self.seed ^ 0x2c) < 0.65;
        let material = match cover {
            Material::Stone => Material::Stone,
            Material::Sand => strata(depth, &[(Material::Sand, 0.6), (Material::Soil, 0.7), (Material::Stone, 0.0)]),
            _ if worn => strata(depth, &[(Material::Soil, 0.7), (Material::Stone, 0.0)]),
            coat => strata(depth, &[(coat, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)]),
        };
        let mut ground = Answer::new(carved, material);
        // Pebbles, boulders to the tiny, away from the footing and the brook's banks: flattened,
        // each its own size.
        let seen = view.sees(0.015) * between(r, 0.6, 1.2) * between(open, 0.8, 1.2);
        if seen > 0.0 && abs(p.y - surface) < 0.03 {
            let pebbles = scatter(p, 0.06, self.seed ^ 0x77, |q, s| {
                let pr = s.next(0.004, 0.012) * seen;
                let flat = s.next(1.2, 1.8);
                sphere(point(q.x, (p.y - surface + pr * 0.3) * flat, q.z), pr) / flat
            });
            ground = ground.or(Answer::new(pebbles * 0.7, Material::Stone));
        }
        let solid = ground.or(self.footing(p, view)).or(self.boulders(p, view)).or(self.wall(p, view));
        let solid = self.cave(solid, p, view);
        let stones = self.stones(p, view);
        let solid = solid.or(stones);
        let water = Answer::new(water, Material::Water).cut(stones.distance);
        let mut out = solid.or(Answer::new(sand, Material::Sand)).or(water);
        if let Some(l) = &self.land {
            let sea = max(p.y - l.sea, -out.distance);
            let lake = l.lakes_at(p, out.distance);
            out = out.or(Answer::new(min(sea, lake), Material::Water));
        }
        out
    }

    fn scene(&self) -> Scene {
        let one = point(1.0, 1.0, 1.0);
        let mut s = SceneBuilder::new();
        let wheel = s.add_mesh(wheel_mesh());
        s.spawn(1, wheel, point(WHEEL.x, self.hub, WHEEL.z), Quat::IDENTITY, one, false);
        let hut = s.add_mesh(hut_mesh());
        s.place(hut, point(HUT.x, self.floor + PLINTH, HUT.z), Quat::IDENTITY, one, true);
        let shaft = s.add_mesh(self.shaft_mesh());
        s.place(shaft, point(0.0, 0.0, 0.0), Quat::IDENTITY, one, true);
        let tree = s.add_mesh(willow(self.seed));
        for &(x, z, a, k) in &[(12.0, 40.0, 0.3, 1.0), (47.0, 55.5, 2.1, 0.85), (6.0, 24.0, 4.0, 1.1), (52.0, 20.0, 1.2, 0.9), (38.0, 24.0, 5.1, 0.8)] {
            s.place(tree, point(x, self.height(x, z), z), Quat::from_y(a), point(k, k, k), true);
        }
        let lamp = s.add_mesh(lantern());
        let foot = self.lamp_foot();
        s.place(lamp, foot, Quat::IDENTITY, one, true);
        s.light(1, foot + point(0.45, 1.82, 0.0), [1.0, 0.78, 0.45], 700.0, 9.0);
        s.light(2, point(HUT.x, self.floor + PLINTH + 2.0, HUT.z), [1.0, 0.72, 0.42], 250.0, 5.0);
        s.build()
    }

    fn tick(&mut self, _dt: f32, player: &PlayerState) -> Vec<Command> {
        // The current pushes the paddles westward at the bottom: the wheel turns clockwise seen
        // from the south.
        let rot = Quat::from_axis_angle(point(0.0, 0.0, 1.0), -0.5 * player.time);
        vec![Command::SetTransform(instance(1, 0, point(WHEEL.x, self.hub, WHEEL.z), rot, point(1.0, 1.0, 1.0), false))]
    }

    fn interact(&mut self, player: &PlayerState) -> Vec<Command> {
        let foot = self.lamp_foot();
        let at = foot + point(0.45, 1.82, 0.0);
        if (player.feet - foot).flat_length() < 4.0 {
            self.lit = !self.lit;
            let glow = if self.lit { 700.0 } else { 0.0 };
            let words = if self.lit { "The miller's lantern glows again." } else { "You turn the lantern down." };
            return vec![Command::SetLight(light(1, at, [1.0, 0.78, 0.45], glow, 9.0)), Command::Say(words.into())];
        }
        if (player.feet - WHEEL).flat_length() < 6.0 {
            return vec![Command::Say("The wheel creaks round, dripping, and somewhere inside the stones grind.".into())];
        }
        if (player.feet - KNOLL).flat_length() < 5.0 {
            return vec![Command::Say("From the knoll the brook glints below, and the wheel turns slow beside the hut.".into())];
        }
        Vec::new()
    }

    fn scatter(&self) -> Vec<Scatter> {
        vec![
            Scatter::of(blades(self.seed), 300.0, &[Material::Grass], 0.005, 0.12).lean(0.3, 0.35).sway(0.15),
            Scatter::of(daisy(), 1.0, &[Material::Grass], 0.005, 4.0).lean(0.2, 0.25).upright(0.8).sway(0.1),
            Scatter::of(buttercup(), 1.4, &[Material::Grass], 0.005, 4.0).lean(0.25, 0.3).upright(0.8).sway(0.12),
            Scatter::of(reeds(self.seed), 2.5, &[Material::Sand], 0.005, 40.0).lean(0.15, 0.3).upright(0.6).sway(0.08),
            Scatter::of(sprigs(), 600.0, &[Material::Moss], 0.005, 0.1).upright(0.0).lean(0.3, 0.3).sway(0.05),
        ]
    }
}

area!(Mill);

impl Mill {
    /// The ground's height without its roughness: the landscape's, a gentle swell and the knoll
    /// on it, levelled about the hut.
    fn height(&self, x: f32, z: f32) -> f32 {
        let w = point(x + self.west, 0.0, z + self.north);
        let kd = point(x - KNOLL.x, 0.0, (z - KNOLL.z) * 1.3).flat_length();
        let knoll = KNOLL_H * ease(1.0 - kd / KNOLL_R);
        let swell = 0.35 * noise(w / 17.0, self.seed ^ 0x51) + 0.1 * noise(w / 6.0, self.seed ^ 0xa3) + knoll;
        let raw = match &self.land {
            Some(l) => l.height(x, z) + l.lake_calm(x, z) * swell,
            None => -1.8 + swell,
        };
        let r = square(x - HUT.x, z - HUT.z, HALF_X, HALF_Z);
        mix(raw, self.floor, 1.0 - between(r, 1.0, 4.5))
    }

    /// The brook: what it opens, its water, its sand.
    fn river(&self, p: Point) -> (f32, f32, f32) {
        match &self.land {
            Some(l) => {
                let r = l.rivers_at(p);
                (r.open, r.water, r.sand)
            }
            None => {
                let mut o = (1e4, 1e4, 1e4);
                for c in &self.own {
                    let (a, b, s) = c.at(p);
                    o = (min(o.0, a), min(o.1, b), min(o.2, s));
                }
                o
            }
        }
    }

    /// The hut's footing of coursed stone, a step to its door on the west; moss at its foot, and
    /// always about the crack's mouth.
    fn footing(&self, p: Point, view: &View) -> Answer {
        let q = p - point(HUT.x, self.floor, HUT.z);
        let body = rounded_cuboid(q - point(0.0, (PLINTH - BASE) * 0.5, 0.0), point(HALF_X, (PLINTH + BASE) * 0.5, HALF_Z), 0.04);
        let step = rounded_cuboid(q - point(-HALF_X - 0.3, 0.0, 0.0), point(0.35, 0.22, 0.6), 0.03);
        let coarse = min(body, step);
        if coarse > 0.15 {
            return Answer::new(coarse - 0.05, Material::Stone);
        }
        let mut d = (coarse + detail(p, view, 0.3, 0.025, self.seed ^ 0x7f4a)) * 0.85;
        let depth = 0.02 * view.sees(0.03);
        if depth > 0.0 {
            let along = if abs(q.z) * HALF_X > abs(q.x) * HALF_Z { p.x } else { p.z };
            let yy = q.y - 0.15;
            let course = (yy / COURSE).floor();
            let bed = abs(yy - (yy / COURSE + 0.5).floor() * COURSE) - 0.01;
            let shift = if (course as i32) & 1 == 1 { BLOCK * 0.5 } else { 0.0 };
            let t = (along + shift) / BLOCK;
            let joint = abs(t - (t + 0.5).floor()) * BLOCK - 0.01;
            let mortar = min(bed, joint);
            d = max(d, min(min(-mortar, d + depth), PLINTH - q.y));
        }
        let mut mat = Material::Stone;
        let mouth = point(HUT.x + HALF_X, self.floor, CRACK_Z);
        let patch = noise(p / 0.7, self.seed ^ 0x6d) + 1.5 * between(-(p - mouth).length(), -0.45, -0.15);
        let moss = between(patch, 0.25, 0.45) * between(self.floor + 0.35 - p.y, 0.0, 0.1);
        if moss > 0.0 {
            mat = strata(-d, &[(Material::Moss, 0.03), (Material::Stone, 0.0)]);
            let seen = view.sees(0.006) * moss;
            let tufts = seen * 0.004 * (0.6 + 0.4 * noise(p / 0.005, self.seed ^ 0x2b));
            d = (d - tufts) * (1.0 - 0.5 * seen);
        }
        Answer::new(d, mat)
    }

    /// Old boulders, half sunk in the meadow, moss on their crowns.
    fn boulders(&self, p: Point, view: &View) -> Answer {
        let mut d: f32 = 1e4;
        let mut top = 0.0;
        for &(c, r) in &self.boulders {
            let q = p - c;
            let e = (point(q.x / r.x, q.y / r.y, q.z / r.z).length() - 1.0) * min(r.x, min(r.y, r.z));
            if e < d {
                d = e;
                top = (p.y - c.y) / r.y;
            }
        }
        if d > 0.6 {
            return Answer::new(d - 0.1, Material::Stone);
        }
        let d = (d + detail(p, view, 0.6, 0.05, self.seed ^ 0xb01d)) * 0.8;
        let patch = noise(p / 0.5, self.seed ^ 0x3e) + top;
        let mat = if patch > 0.45 { strata(-d, &[(Material::Moss, 0.03), (Material::Stone, 0.0)]) } else { Material::Stone };
        Answer::new(d, mat)
    }

    /// The tumbled dry-stone wall at the meadow's head.
    fn wall(&self, p: Point, view: &View) -> Answer {
        let mut flat: f32 = 1e4;
        for &(a, b) in &WALLS {
            flat = min(flat, seg(p.x, p.z, a, b));
        }
        if flat > 1.2 {
            return Answer::new(flat - 0.8, Material::Stone);
        }
        let h = self.height(p.x, p.z);
        let top = 0.7 + 0.12 * noise(point(p.x / 2.5, 0.0, p.z / 2.5), self.seed ^ 0x3a11);
        // Battered: wider at the foot than the top.
        let half = 0.32 - 0.08 * clamp((p.y - h) / top, 0.0, 1.0);
        let coarse = max(flat - half, p.y - (h + top)) * 0.6;
        let d = (coarse + detail(p, view, 0.35, 0.06, self.seed ^ 0x3a12)) * 0.75;
        let patch = noise(p / 0.8, self.seed ^ 0x3a13);
        let mat = if patch > 0.3 && p.y > h + top - 0.2 { strata(-d, &[(Material::Moss, 0.03), (Material::Stone, 0.0)]) } else { Material::Stone };
        Answer::new(d, mat)
    }

    /// The crack in the footing's east face and the hollow behind it, for those small enough.
    fn cave(&self, solid: Answer, p: Point, view: &View) -> Answer {
        let seen = view.sees(0.06);
        let fx = HUT.x + HALF_X;
        let f = self.floor;
        let near = cuboid(p - point(fx - 0.15, f + 0.1, CRACK_Z), point(0.45, 0.3, 0.6));
        if seen == 0.0 || near > 0.05 {
            return solid;
        }
        let rough = detail(p, view, 0.05, 0.08, self.seed ^ 0x4c);
        let room = (rounded_cuboid(p - point(fx - 0.3, f + 0.12, CRACK_Z), point(0.17, 0.12, 0.3), 0.09) + rough) * 0.6;
        let wiggle = 0.012 * noise(point(p.x / 0.04, p.y / 0.04, 0.0), self.seed ^ 0x19);
        let up = clamp((p.y - f) / 0.2, 0.0, 1.0);
        let slot = (abs(p.z - CRACK_Z - wiggle) - 0.007 * (1.0 - 0.6 * up)) / 1.5;
        let crack = intersect(intersect(slot, abs(p.y - (f + 0.1)) - 0.1), abs(p.x - (fx - 0.13)) - 0.2);
        let hollow = union(room, crack);
        let mut cut_out = solid.cut(hollow);
        if hollow < 0.02 && p.x < fx - 0.02 {
            cut_out.material = if p.y > f + 0.01 { Material::Stone } else { Material::Soil };
        }
        Answer::new(mix(solid.distance, cut_out.distance, seen), cut_out.material)
    }

    /// The stepping stones: domed boulders bedded in the brook, mossy on top.
    fn stones(&self, p: Point, view: &View) -> Answer {
        let bound = capsule(p, self.ends.0, self.ends.1, 1.0);
        if bound > 0.3 {
            return Answer::new(bound, Material::Stone);
        }
        let mut d: f32 = 1e4;
        for &(c, r) in &self.stones {
            let q = p - c;
            let e = (point(q.x / r.x, q.y / r.y, q.z / r.z).length() - 1.0) * min(r.x, min(r.y, r.z));
            d = min(d, e);
        }
        let d = (d + detail(p, view, 0.25, 0.05, self.seed ^ 0x5a)) * 0.8;
        let patch = noise(p / 0.35, self.seed ^ 0x33);
        let mat = if patch > 0.25 && p.y > LEVEL + 0.04 { strata(-d, &[(Material::Moss, 0.03), (Material::Stone, 0.0)]) } else { Material::Stone };
        Answer::new(d, mat)
    }

    fn lamp_foot(&self) -> Point {
        point(HUT.x - HALF_X - 0.6, self.floor, HUT.z + 1.1)
    }

    /// The wheel's shaft into the hut, and the trestle bearing it on the bank.
    fn shaft_mesh(&self) -> MeshData {
        let mut m = MeshBuilder::new();
        m.tint(95, 75, 55);
        m.sweep_tube(&[(point(WHEEL.x, self.hub, WHEEL.z + 0.4), 0.09), (point(WHEEL.x, self.hub, HUT.z + HALF_Z - 0.1), 0.09)], 8, true, Material::Wood);
        let pz = 44.4;
        let bottom = -2.9;
        let top = self.hub - 0.08;
        m.tint(110, 85, 60);
        for &dx in &[-0.35, 0.35] {
            m.cuboid(point(WHEEL.x + dx, (bottom + top) * 0.5, pz), point(0.08, (top - bottom) * 0.5, 0.08), Material::Wood);
        }
        m.cuboid(point(WHEEL.x, self.hub - 0.13, pz), point(0.5, 0.05, 0.1), Material::Wood);
        m.tint(80, 70, 60);
        m.cuboid(point(WHEEL.x, self.hub, pz), point(0.16, 0.1, 0.12), Material::Wood);
        m.build()
    }
}

/// How far the worn path is.
fn path_dist(x: f32, z: f32) -> f32 {
    let mut d = 1e4;
    for w in SOUTH_PATH.windows(2) {
        d = min(d, seg(x, z, w[0], w[1]));
    }
    for w in NORTH_PATH.windows(2) {
        d = min(d, seg(x, z, w[0], w[1]));
    }
    d
}

fn seg(x: f32, z: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, abz) = (b.0 - a.0, b.1 - a.1);
    let (apx, apz) = (x - a.0, z - a.1);
    let t = clamp((apx * abx + apz * abz) / (abx * abx + abz * abz), 0.0, 1.0);
    let (dx, dz) = (apx - abx * t, apz - abz * t);
    (dx * dx + dz * dz).sqrt()
}

/// The distance to a rectangle `hx` by `hz` about the origin, across the ground.
fn square(x: f32, z: f32, hx: f32, hz: f32) -> f32 {
    let (qx, qz) = (abs(x) - hx, abs(z) - hz);
    (max(qx, 0.0) * max(qx, 0.0) + max(qz, 0.0) * max(qz, 0.0)).sqrt() + min(max(qx, qz), 0.0)
}

// Meshes.

/// A flat face fanned from its first corner, turned to face away from `centre`.
fn face(m: &mut MeshBuilder, q: &[Point], centre: Point, mat: Material) {
    let mut fc = point(0.0, 0.0, 0.0);
    for &v in q {
        fc = fc + v;
    }
    fc = fc / q.len() as f32;
    let n = (q[1] - q[0]).cross(q[2] - q[0]);
    let flip = n.dot(fc - centre) < 0.0;
    for i in 1..q.len() - 1 {
        if flip {
            m.flat_tri(q[0], q[i + 1], q[i], mat);
        } else {
            m.flat_tri(q[0], q[i], q[i + 1], mat);
        }
    }
}

/// A six-sided block from its eight corners (bit 0, 1, 2 of the index each one of its directions).
fn hexa(m: &mut MeshBuilder, c: [Point; 8], mat: Material) {
    let mut centre = point(0.0, 0.0, 0.0);
    for v in c {
        centre = centre + v;
    }
    centre = centre / 8.0;
    for k in 0..3usize {
        for v in 0..2usize {
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            let idx = |i: usize, j: usize| (v << k) | (i << a) | (j << b);
            let q = [c[idx(0, 0)], c[idx(1, 0)], c[idx(1, 1)], c[idx(0, 1)]];
            face(m, &q, centre, mat);
        }
    }
}

/// A triangle stood out along `o`.
fn prism(m: &mut MeshBuilder, t: [Point; 3], o: Point, mat: Material) {
    let centre = (t[0] + t[1] + t[2]) / 3.0 + o * 0.5;
    face(m, &t, centre, mat);
    face(m, &[t[0] + o, t[1] + o, t[2] + o], centre, mat);
    for i in 0..3 {
        let j = (i + 1) % 3;
        face(m, &[t[i], t[j], t[j] + o, t[i] + o], centre, mat);
    }
}

/// The waterwheel: two rims, spokes, a hub, sixteen paddles. Its axle along z.
fn wheel_mesh() -> MeshData {
    let mut m = MeshBuilder::new();
    let r = WHEEL_R;
    for &z in &[-0.24, 0.24] {
        m.tint(125, 92, 60);
        let rim: Vec<(Point, f32)> = (0..=32).map(|i| {
            let a = i as f32 * TAU / 32.0;
            (point(cos(a) * r, sin(a) * r, z), 0.06)
        }).collect();
        m.sweep_tube(&rim, 6, false, Material::Wood);
        let inner: Vec<(Point, f32)> = (0..=32).map(|i| {
            let a = i as f32 * TAU / 32.0;
            (point(cos(a) * (r - 0.5), sin(a) * (r - 0.5), z), 0.04)
        }).collect();
        m.sweep_tube(&inner, 5, false, Material::Wood);
        m.tint(115, 85, 58);
        for k in 0..8 {
            let a = k as f32 * TAU / 8.0;
            m.sweep_tube(&[(point(0.0, 0.0, z), 0.07), (point(cos(a) * r, sin(a) * r, z), 0.045)], 5, false, Material::Wood);
        }
    }
    m.tint(90, 70, 50);
    m.sweep_tube(&[(point(0.0, 0.0, -0.45), 0.22), (point(0.0, 0.0, 0.45), 0.22)], 10, true, Material::Wood);
    m.tint(140, 105, 70);
    for k in 0..16 {
        let a = k as f32 * TAU / 16.0 + 0.1;
        let u = point(cos(a), sin(a), 0.0);
        let t = point(-sin(a), cos(a), 0.0);
        let mut c = [point(0.0, 0.0, 0.0); 8];
        for (i, corner) in c.iter_mut().enumerate() {
            let rr = if i & 1 == 0 { r - 0.55 } else { r + 0.1 };
            let tt = if i & 2 == 0 { -0.03 } else { 0.03 };
            let zz = if i & 4 == 0 { -0.3 } else { 0.3 };
            *corner = u * rr + t * tt + point(0.0, 0.0, zz);
        }
        hexa(&mut m, c, Material::Wood);
    }
    m.build()
}

/// The miller's hut: plank walls on the footing (its floor at the origin), a door to the west, a
/// window to the wheel, a shingled gable roof; inside, millstones, a hopper, sacks and a bench.
fn hut_mesh() -> MeshData {
    let mut m = MeshBuilder::new();
    let wood = Material::Wood;
    m.tint(150, 112, 74);
    let walls = [
        (point(0.0, 1.15, -1.6), point(2.45, 1.15, 0.08)),
        (point(-1.025, 1.15, 1.6), point(1.425, 1.15, 0.08)),
        (point(1.875, 1.15, 1.6), point(0.575, 1.15, 0.08)),
        (point(0.85, 0.5, 1.6), point(0.45, 0.5, 0.08)),
        (point(0.85, 2.0, 1.6), point(0.45, 0.3, 0.08)),
        (point(2.45, 1.15, 0.0), point(0.08, 1.15, 1.68)),
        (point(-2.45, 1.15, -1.075), point(0.08, 1.15, 0.605)),
        (point(-2.45, 1.15, 1.075), point(0.08, 1.15, 0.605)),
        (point(-2.45, 2.125, 0.0), point(0.08, 0.175, 0.5)),
    ];
    for (c, h) in walls {
        m.cuboid(c, h, wood);
    }
    // Battens across the closed walls.
    m.tint(130, 96, 64);
    for k in 0..7 {
        let y = 0.2 + k as f32 * 0.33;
        m.cuboid(point(0.0, y, -1.69), point(2.45, 0.02, 0.015), wood);
        m.cuboid(point(2.54, y, 0.0), point(0.015, 0.02, 1.68), wood);
    }
    // Corner posts, the door's frame, the window's sill and shutters.
    m.tint(100, 75, 50);
    for &(x, z) in &[(-2.45, -1.6), (2.45, -1.6), (-2.45, 1.6), (2.45, 1.6)] {
        m.cuboid(point(x, 1.15, z), point(0.11, 1.15, 0.11), wood);
    }
    for &z in &[-0.55, 0.55] {
        m.cuboid(point(-2.47, 0.975, z), point(0.1, 0.975, 0.06), wood);
    }
    m.cuboid(point(-2.47, 1.98, 0.0), point(0.1, 0.05, 0.6), wood);
    m.cuboid(point(0.85, 0.98, 1.7), point(0.52, 0.04, 0.1), wood);
    m.tint(120, 140, 110);
    m.cuboid(point(0.1, 1.35, 1.78), point(0.3, 0.36, 0.025), wood);
    m.cuboid(point(1.6, 1.35, 1.78), point(0.3, 0.36, 0.025), wood);
    // Gables.
    m.tint(140, 105, 70);
    for &sx in &[-1.0, 1.0] {
        let x = sx * 2.45 - 0.08;
        prism(&mut m, [point(x, 2.29, -1.68), point(x, 2.29, 1.68), point(x, 3.45, 0.0)], point(0.16, 0.0, 0.0), wood);
    }
    // The roof, two slabs of shingle from the eaves to the ridge.
    m.tint(105, 78, 56);
    for &sz in &[-1.0, 1.0] {
        let v = point(0.0, 1.45, -sz * 2.05) / 2.511;
        let n = point(0.0, 2.05, sz * 1.45) / 2.511;
        let eave = point(0.0, 2.05, sz * 2.05);
        let ridge = point(0.0, 3.5, 0.0) + v * 0.08;
        let mut c = [point(0.0, 0.0, 0.0); 8];
        for (i, corner) in c.iter_mut().enumerate() {
            let x = if i & 1 == 0 { -2.8 } else { 2.8 };
            let base = if i & 2 == 0 { eave } else { ridge };
            let up = if i & 4 == 0 { 0.0 } else { 0.12 };
            *corner = base + point(x, 0.0, 0.0) + n * up;
        }
        hexa(&mut m, c, wood);
        // Shingle courses.
        for k in 1..6 {
            let t = k as f32 * 0.4;
            let at = eave + v * t + n * 0.13;
            m.cuboid(at, point(2.8, 0.02, 0.02), wood);
        }
    }
    m.tint(85, 62, 45);
    m.cuboid(point(0.0, 3.58, 0.0), point(2.9, 0.08, 0.08), wood);
    // The millstones on their dais, the hopper over them.
    m.tint(120, 92, 62);
    m.cuboid(point(0.6, 0.25, -0.5), point(0.7, 0.25, 0.7), wood);
    m.tint(175, 170, 160);
    let profile = [(0.08, 0.0), (0.6, 0.0), (0.62, 0.04), (0.62, 0.2), (0.6, 0.24), (0.08, 0.24)];
    m.lathe(point(0.6, 0.5, -0.5), &profile, 16, Material::Stone);
    m.lathe(point(0.6, 0.75, -0.5), &profile, 16, Material::Stone);
    m.tint(130, 98, 66);
    m.cone(point(0.6, 1.7, -0.5), -0.55, 0.38, 8, wood);
    for &(dx, dz) in &[(-0.45, -0.45), (0.45, -0.45), (-0.45, 0.45), (0.45, 0.45)] {
        m.cuboid(point(0.6 + dx, 1.3, -0.5 + dz), point(0.04, 0.55, 0.04), wood);
    }
    // Flour sacks.
    m.tint(225, 212, 180);
    m.ellipsoid(point(-1.7, 0.32, -1.15), point(0.28, 0.34, 0.24), 8, 5, Material::Sand);
    m.ellipsoid(point(-1.95, 0.3, -0.7), point(0.26, 0.31, 0.24), 8, 5, Material::Sand);
    m.ellipsoid(point(-1.8, 0.82, -0.95), point(0.25, 0.22, 0.22), 8, 5, Material::Sand);
    // A bench under the window.
    m.tint(140, 104, 70);
    m.cuboid(point(1.0, 0.45, 1.25), point(0.8, 0.04, 0.22), wood);
    for &dx in &[-0.65, 0.65] {
        m.cuboid(point(1.0 + dx, 0.22, 1.25), point(0.04, 0.22, 0.18), wood);
    }
    m.build()
}

/// A lantern on a post, its foot at the origin.
fn lantern() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(95, 72, 52);
    m.cuboid(point(0.0, 1.0, 0.0), point(0.06, 1.1, 0.06), Material::Wood);
    m.cuboid(point(0.25, 2.06, 0.0), point(0.28, 0.04, 0.04), Material::Wood);
    m.tint(60, 52, 45);
    m.sweep_tube(&[(point(0.45, 2.02, 0.0), 0.006), (point(0.45, 2.0, 0.0), 0.006)], 4, false, Material::Stone);
    m.lathe(point(0.45, 1.66, 0.0), &[(0.0, 0.0), (0.09, 0.0), (0.09, 0.03)], 8, Material::Stone);
    m.lathe(point(0.45, 1.66, 0.0), &[(0.12, 0.27), (0.04, 0.34), (0.0, 0.36)], 8, Material::Stone);
    m.tint(255, 225, 150);
    m.lathe(point(0.45, 1.66, 0.0), &[(0.08, 0.03), (0.1, 0.15), (0.08, 0.27)], 8, Material::Sand);
    m.build()
}

/// A willow, its trunk short and stout, its crown in hanging curtains.
fn willow(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x77a);
    let mut m = MeshBuilder::new();
    m.tint(110, 88, 66);
    let top = point(0.35, 3.1, 0.15);
    m.sweep_tube(&[(point(0.0, -0.5, 0.0), 0.42), (point(0.05, 0.8, 0.02), 0.32), (point(0.25, 2.2, 0.1), 0.26), (top, 0.2)], 10, true, Material::Wood);
    for i in 0..7 {
        let a = i as f32 * TAU / 7.0 + s.next(-0.3, 0.3);
        let (c, sn) = (cos(a), sin(a));
        let reach = s.next(1.6, 2.4);
        let tip = top + point(c * reach, s.next(0.9, 1.5), sn * reach);
        m.tint(105, 85, 62);
        m.sweep_tube(&[(top, 0.14), (top + point(c * reach * 0.5, 0.9, sn * reach * 0.5), 0.09), (tip, 0.05)], 6, true, Material::Wood);
        m.tint((95.0 + 40.0 * s.next(0.0, 1.0)) as u8, 150, 70);
        m.ellipsoid(tip - point(0.0, 0.6, 0.0), point(1.1, 1.3, 1.1), 10, 7, Material::Leaf);
    }
    m.tint(120, 160, 80);
    m.ellipsoid(top + point(0.0, 1.2, 0.0), point(1.6, 1.1, 1.6), 12, 7, Material::Leaf);
    m.build()
}

/// A clump of reeds, about a metre: some with brown heads.
fn reeds(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x4ee);
    let mut m = MeshBuilder::new();
    for i in 0..7 {
        let a = i as f32 * TAU / 7.0 + s.next(-0.4, 0.4);
        let (c, sn) = (cos(a), sin(a));
        let base = point(c * 0.05, -0.05, sn * 0.05);
        let h = s.next(0.7, 1.3);
        let lean = s.next(0.03, 0.15);
        let mid = base + point(c * lean * 0.3, h * 0.5, sn * lean * 0.3);
        let tip = base + point(c * lean, h, sn * lean);
        m.tint(150, 170, 95);
        m.sweep_tube(&[(base, 0.007), (mid, 0.005), (tip, 0.0015)], 4, false, Material::Grass);
        if i % 3 == 0 {
            m.tint(110, 75, 45);
            let head = base + point(c * lean * 0.8, h * 0.82, sn * lean * 0.8);
            m.capsule(head - point(0.0, 0.07, 0.0), head + point(0.0, 0.05, 0.0), 0.012, 5, Material::Wood);
        }
        let n = point(-sn, 0.2, c);
        m.tint(130, 165, 85);
        m.ribbon(&[(base, 0.008, n), (base + point(c * 0.12, h * 0.4, sn * 0.12), 0.006, n), (base + point(c * 0.3, h * 0.55, sn * 0.3), 0.001, n)], Material::Grass);
    }
    m.build()
}

/// Moss sprigs a few millimetres tall: a forest floor to the tiny.
fn sprigs() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(120, 165, 70);
    for i in 0..5 {
        let a = i as f32 * TAU / 5.0;
        let (c, sn) = (cos(a), sin(a));
        let base = point(c * 0.0008, -0.0005, sn * 0.0008);
        let tip = base + point(c * 0.0006, 0.003, sn * 0.0006);
        m.sweep_tube(&[(base, 0.0004), (tip, 0.0001)], 3, false, Material::Moss);
    }
    m.build()
}

/// A buttercup, eleven centimetres: a stem and a golden cup.
fn buttercup() -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(170, 215, 120);
    m.sweep_tube(&[(point(0.0, -0.01, 0.0), 0.0018), (point(0.003, 0.05, 0.0), 0.0015), (point(0.006, 0.11, 0.002), 0.0012)], 4, false, Material::Grass);
    m.tint(255, 215, 40);
    m.lathe(point(0.006, 0.108, 0.002), &[(0.001, 0.0), (0.006, 0.002), (0.011, 0.008), (0.012, 0.012)], 8, Material::Sand);
    m.build()
}

/// A tuft of three blades of grass, two to four centimetres: a forest to the tiny (scattered).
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