//! The walled garden (POC_PLAN.md, step 1), the first area, written by hand: a lawn inside a stone
//! wall 2.4 m high, a gate to the south, a pond with lily pads, and a tall timber bench. Outside
//! the wall the ground rises into low hills to the area's edges.
//!
//! Each size has its own garden:
//! - **The tiny** find a crack at the foot of the east wall, by a patch of moss, a little over a
//!   centimetre wide: it leads into a cave inside the wall. Lily pads are rafts (scene instances,
//!   flat on the water at every distance); pebbles are
//!   boulders; the mortar between the stones is a ravine, the grain of the bench's wood ridges.
//! - **A person** walks in at the gate, around the pond, and under the tall bench, whose seat is
//!   4.5 m up. The crack is too small to see; the moss shows where it is.

use plateau_sdk::*;

struct Garden {
    seed: u32,
    /// The ground's height at the crack, where the cave's floor is.
    floor: f32,
    /// The lily pads afloat on the pond (`pads`).
    pads: Vec<Pad>,
}

/// A lily pad: where it floats, how wide (its radius) and which way its notch points.
struct Pad {
    x: f32,
    z: f32,
    r: f32,
    turn: f32,
}

/// The wall runs round a square about the middle, its middle line `RING` from it each way.
const MIDDLE: Point = point(32.0, 0.0, 32.0);
const RING: f32 = 22.0;
const THICK: f32 = 0.3;
const BOTTOM: f32 = -0.6;
const TOP: f32 = 2.4;
const COURSE: f32 = 0.3;
const BLOCK: f32 = 0.6;

/// The crack, in the east wall's inner face (x = 53.7), and the cave behind it.
const CRACK_Z: f32 = 30.0;
const CAVE: Point = point(54.0, 0.0, 30.15);

const POND: Point = point(22.0, 0.0, 36.0);
const LEVEL: f32 = -0.3;
/// The water's edge reaches no further than this from the pond's middle: the shore is nearer,
/// where the ground rises above the level.
const POND_REACH: f32 = 7.7;
/// How thick a lily pad is: a raft to the tiny, a leaf to a person.
const PAD_THICK: f32 = 0.008;

const BENCH: Point = point(40.0, 0.0, 18.0);
const SEAT: f32 = 4.5;

impl Area for Garden {
    fn new(seed: u64) -> Garden {
        let seed = (seed ^ (seed >> 32)) as u32;
        let mut garden = Garden { seed, floor: 0.0, pads: pads(seed) };
        garden.floor = garden.height(53.9, CRACK_Z);
        garden
    }

    fn describe(&self) -> Description {
        Description {
            name: "The walled garden".into(),
            places: vec![Place::new("the cave behind the crack", Size::Tiny, point(CAVE.x, self.floor, CAVE.z))],
            borders: Borders::of_ground(|x, z| self.height(x, z)),
        }
    }

    fn sample(&self, p: Point, view: &View) -> Answer {
        let solid = self.ground(p, view).or(self.wall(p, view));
        let solid = self.cave(solid, p, view);
        solid.or(self.bench(p, view)).with_water(self.water(p))
    }

    /// The lily pads, flat on the water: solid, so the tiny cross them as rafts, and drawn whole at
    /// every distance. In `sample` they were drawn smaller the coarser they were drawn, and a pad no
    /// thicker than a leaf cannot be drawn whole in voxels of a quarter of a metre: they were gone
    /// from about 12 m off (`WORLD_PLAN.md`, left of Y). Leaves give way to a raft or a boat moving
    /// through them; a body stands on them.
    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        let pad = s.add_mesh(lily_pad(PAD_THICK));
        let veins = s.add_mesh(lily_veins(PAD_THICK));
        for k in &self.pads {
            let (at, turn, size) = (point(k.x, LEVEL, k.z), Quat::from_y(k.turn), point(k.r, 1.0, k.r));
            s.place(pad, at, turn, size, true);
            s.place(veins, at, turn, size, false);
        }
        s.build()
    }

    /// What the lawn scatters (WORLD_PLAN.md, phase Q): to the tiny, tufts of blades a forest about
    /// them wherever they look; to the tiny and a person, daisies.
    fn scatter(&self) -> Vec<Scatter> {
        vec![
            Scatter::of(blades(self.seed), 300.0, &[Material::Grass], 0.005, 0.12).lean(0.3, 0.35).sway(0.15),
            Scatter::of(daisy(), 1.5, &[Material::Grass], 0.005, 4.0).lean(0.2, 0.25).upright(0.8).sway(0.1),
        ]
    }
}

area!(Garden);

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

/// The lily pads on the pond, one in about every other cell of 1.6 m, each 30 to 60 cm across, all
/// well inside the shore.
fn pads(seed: u32) -> Vec<Pad> {
    let seed = seed ^ 0x11;
    let mut pads = Vec::new();
    for j in -4..4 {
        for i in -4..4 {
            let mut s = Seeds::of(seed as u64, hash(i, 0, j, seed) as usize);
            let (x, z) = ((i as f32 + s.next(0.2, 0.8)) * 1.6, (j as f32 + s.next(0.2, 0.8)) * 1.6);
            let r = s.next(0.15, 0.3);
            let kept = s.next(0.0, 1.0) <= 0.55;
            let turn = s.next(0.0, TAU);
            if kept && (x * x + z * z).sqrt() + r <= 5.5 {
                pads.push(Pad { x: POND.x + x, z: POND.z + z, r, turn });
            }
        }
    }
    pads
}

/// A lily pad a metre in radius (each scaled to its own across the water), `thick` thick from the
/// water up: a disc with a notch from near its middle to its rim, along +x.
pub fn lily_pad(thick: f32) -> MeshData {
    let mut m = MeshBuilder::new();
    m.tint(205, 225, 200);
    m.extrude(&pad_outline(), 0.0, thick, Material::Leaf);
    m.build()
}

/// A lily pad's outline, counter-clockwise from +x toward +z: the notch's point, then the rim.
fn pad_outline() -> Vec<(f32, f32)> {
    const RIM: usize = 30;
    const NOTCH: f32 = 0.2;
    let mut outline = vec![(0.12, 0.0)];
    for k in 0..=RIM {
        let a = NOTCH + (TAU - 2.0 * NOTCH) * k as f32 / RIM as f32;
        outline.push((cos(a), sin(a)));
    }
    outline
}

/// The veins of a lily pad of `lily_pad(thick)`, a little above it: lighter strips from near its
/// middle out toward its rim, for the tiny. Not solid: what they lie on is.
pub fn lily_veins(thick: f32) -> MeshData {
    let mut m = MeshBuilder::new();
    let y = thick + 0.0003;
    let up = point(0.0, 1.0, 0.0);
    for k in 0..11 {
        let a = 0.2 + (TAU - 0.4) * (k as f32 + 0.5) / 11.0;
        let (c, s) = (cos(a), sin(a));
        let (from, to) = (point(c * 0.1, y, s * 0.1), point(c * 0.9, y, s * 0.9));
        let across = point(-s, 0.0, c);
        let (w0, w1) = (0.012, 0.003);
        // Wound to face up (+y).
        let v = [from + across * w0, from - across * w0, to - across * w1, to + across * w1].map(|p| m.vertex(p, up, Material::Leaf));
        m.tri(v[0], v[2], v[1]).tri(v[0], v[3], v[2]);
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

impl Garden {
    /// The ground's height, without its roughness: a lawn nearly flat inside the wall, the pond's
    /// bowl sunk into it, and hills rising outside.
    fn height(&self, x: f32, z: f32) -> f32 {
        let lawn = 0.1 * noise(point(x / 9.0, 0.0, z / 9.0), self.seed);
        let outside = max(abs(x - MIDDLE.x), abs(z - MIDDLE.z)) - (RING + THICK);
        let hills = 0.9 * between(outside, 0.0, 8.0) * (0.6 + noise(point(x / 12.0, 0.0, z / 12.0), self.seed ^ 0x51));
        let r = point(x - POND.x, 0.0, z - POND.z).flat_length();
        let bowl = 1.4 * ease(1.0 - r / 10.0);
        lawn + hills - bowl
    }

    /// The ground: grass, mud about the pond, and for the tiny, pebbles.
    fn ground(&self, p: Point, view: &View) -> Answer {
        // Lumps and clods, smoothed away along the wall's foot, so the ground meets it level.
        let along_wall = between(abs(square(p.x - MIDDLE.x, p.z - MIDDLE.z, RING, RING)), 0.4, 1.2);
        let surface = self.height(p.x, p.z) + along_wall * detail(point(p.x, 0.0, p.z), view, 1.5, 0.05, self.seed ^ 0x9e37);
        let r = (p - POND).flat_length();
        let shore = 8.0 + 0.6 * noise(p / 1.5, self.seed ^ 0x3c);
        let depth = surface - p.y;
        let material = if r < shore {
            strata(depth, &[(Material::Mud, 0.45), (Material::Soil, 0.8), (Material::Stone, 0.0)])
        } else {
            strata(depth, &[(Material::Grass, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)])
        };
        // The lumps' octaves add up to slopes of nearly one where they line up: the distance made
        // shorter to stay never too long (the law found it 1.1 times too long at 0.85).
        let ground = Answer::new((p.y - surface) * 0.7, material);
        // Pebbles, a centimetre or so across, half sunk: boulders to the tiny, unseen by anyone else.
        let seen = view.sees(0.015);
        if seen == 0.0 || abs(p.y - surface) > 0.03 {
            return ground;
        }
        let pebbles = scatter(p, 0.06, self.seed ^ 0x77, |q, s| {
            let r = s.next(0.004, 0.012) * seen;
            sphere(point(q.x, p.y - surface + r * 0.4, q.z), r)
        });
        // Each is placed by its height above the sloping ground, which shears it: its distance
        // made shorter as the ground's is.
        ground.or(Answer::new(pebbles * 0.7, Material::Stone))
    }

    /// The wall, of stone blocks in courses, a coping on top, the gate cut through to the south;
    /// moss at its foot.
    fn wall(&self, p: Point, view: &View) -> Answer {
        let q = p - MIDDLE;
        // At coarse far voxels (2 m+), widen the 0.6 m stone wall to stay solid on grid corners
        // while keeping finer levels (voxel <= 1.0 m, whose grid planes already hit the wall
        // centerlines at 10 m and 54 m) at exact architectural dimensions.
        let thick = if view.voxel() >= 2.0 { view.drawn_at_least(THICK) } else { THICK };
        let ring = abs(square(q.x, q.z, RING, RING)) - thick;
        let body = extrude(ring, p.y, (BOTTOM + TOP) * 0.5, (TOP - BOTTOM) * 0.5);
        let coping = extrude(abs(square(q.x, q.z, RING, RING)) - max(0.4, thick + 0.1), p.y, TOP + 0.075, 0.075) - 0.02;
        let gate = cuboid(p - point(MIDDLE.x, 1.2, MIDDLE.z + RING), point(0.75, 1.6, max(0.6, thick + 0.3)));
        let coarse = cut(min(body, coping), gate);
        // Rough stone and the mortar between blocks, only near the wall's face.
        if coarse > 0.1 {
            return Answer::new(coarse - 0.05, Material::Stone);
        }
        // The roughness is steeper than a distance grows: the distance made shorter to stay never
        // too long.
        let mut d = (coarse + detail(p, view, 0.3, 0.025, self.seed ^ 0x7f4a)) * 0.85;
        let depth = 0.025 * view.sees(0.03);
        if depth > 0.0 {
            // The courses are horizontal; the joints between blocks run across each wall, half a
            // block along on every other course.
            let along = if abs(q.z) > abs(q.x) { p.x } else { p.z };
            let course = (p.y / COURSE).floor();
            let bed = abs(p.y - (p.y / COURSE + 0.5).floor() * COURSE) - 0.012;
            let shift = if (course as i32) & 1 == 1 { BLOCK * 0.5 } else { 0.0 };
            let t = (along + shift) / BLOCK;
            let joint = abs(t - (t + 0.5).floor()) * BLOCK - 0.012;
            let mortar = min(bed, joint);
            // Cut out where it is mortar, as deep as `depth` into the face, up to the coping: a
            // groove closed at the top, so the distance runs on into the coping's without a jump.
            d = max(d, min(min(-mortar, d + depth), TOP - p.y));
        }
        let mut wall = Answer::new(d, Material::Stone);
        // Moss at the wall's foot in patches, and always about the crack's mouth.
        let foot = self.height(p.x, p.z);
        let patch = noise(p / 0.7, self.seed ^ 0x6d) + 1.5 * between(-(p - point(53.7, self.floor, CRACK_Z)).length(), -0.4, -0.15);
        let moss = between(patch, 0.25, 0.45) * between(foot + 0.35 - p.y, 0.0, 0.1);
        if moss > 0.0 {
            // Moss is a thin skin over the stone wall: 3 cm deep it gives way to the stone core.
            let mat = strata(-wall.distance, &[(Material::Moss, 0.03), (Material::Stone, 0.0)]);
            // A cushion 2 mm thick over the stone for everyone, and a forest of tufts to the tiny:
            // rough from 4 cm across down to the finest the viewer sees, each octave a tenth as tall
            // as it is wide, so each ring of chunks further off leaves out only its smallest one.
            // As one octave of tufts 4 mm tall, faded in by `sees(0.006)`, the ring 19 cm from the
            // tiny drew them and the next none: the moss's edges along the mortar were ragged on the
            // one side and ruled straight on the other (played 2026-12-13).
            // They rise and fall as steeply as a distance grows: the distance halved where they are.
            let tufts = moss * (0.002 + detail(p, view, 0.04, 0.1, self.seed ^ 0x2b));
            wall = Answer::new((wall.distance - tufts) * (1.0 - 0.5 * moss * view.sees(0.04)), mat);
        }
        wall
    }

    /// The crack in the east wall's inner face and the cave it leads to, cut out of the wall and
    /// the ground, for those small enough to see them: faded in from a person's half size down.
    fn cave(&self, solid: Answer, p: Point, view: &View) -> Answer {
        let seen = view.sees(0.06);
        let near = cuboid(p - point(53.95, self.floor + 0.1, 30.15), point(0.45, 0.3, 0.6));
        if seen == 0.0 || near > 0.05 {
            return solid;
        }
        let f = self.floor;
        let rough = detail(p, view, 0.05, 0.08, self.seed ^ 0x4c);
        let room = (rounded_cuboid(p - point(CAVE.x, f + 0.12, CAVE.z), point(0.17, 0.12, 0.3), 0.09) + rough) * 0.6;
        // The crack: a jagged slot 1.4 cm wide, narrowing upwards, from the face to the room.
        let wiggle = 0.012 * noise(point(p.x / 0.04, p.y / 0.04, 0.0), self.seed ^ 0x19);
        let up = clamp((p.y - f) / 0.2, 0.0, 1.0);
        let slot = (abs(p.z - CRACK_Z - wiggle) - 0.007 * (1.0 - 0.6 * up)) / 1.5;
        let crack = intersect(intersect(slot, abs(p.y - (f + 0.1)) - 0.1), abs(p.x - 53.845) - 0.175);
        let hollow = union(room, crack);
        let mut cut_out = solid.cut(hollow);
        // Inside, a floor of bare earth under walls of stone.
        if hollow < 0.02 && p.x > 53.72 {
            cut_out.material = if p.y > f + 0.01 { Material::Stone } else { Material::Soil };
        }
        Answer::new(mix(solid.distance, cut_out.distance, seen), cut_out.material)
    }

    /// The pond's water: still, up to its level, wherever the ground is below it.
    fn water(&self, p: Point) -> f32 {
        max(p.y - LEVEL, (p - POND).flat_length() - POND_REACH)
    }

    /// The tall bench: a seat of four planks 4.5 m up on four legs, a backrest behind; the grain
    /// of its wood for the tiny.
    fn bench(&self, p: Point, view: &View) -> Answer {
        let q = p - BENCH;
        // As much wider as its legs and back are drawn thicker far off.
        let wider = max(0.0, view.drawn_at_least(0.4) - 0.8);
        let bound = cuboid(q - point(0.0, 4.0, -0.4), point(6.2 + wider, 4.4, 2.6 + wider));
        if bound > 0.5 {
            return Answer::new(bound, Material::Wood);
        }
        // Far off, in voxels of 2 m and more, its legs and seat would fall between the corners and
        // what was left float: a block as it is seen from there, its seat and its back.
        if view.voxel() >= 2.0 {
            let seat = cuboid(q - point(0.0, 0.5 * (SEAT - 0.4), -0.1), point(5.4, 0.5 * (SEAT + 0.4), 1.9));
            let back = cuboid(q - point(0.0, 3.8, -1.6), point(5.6, 4.2, view.drawn_at_least(0.4)));
            return Answer::new(union(seat, back), Material::Wood);
        }
        // Four planks along x, 4 cm apart, 90 cm thick: sturdy even at coarse distance levels.
        // The gaps between them, and their rounded edges, are detail: closed for whoever is too
        // large to see them, or a coarse view would fall in the gaps and miss the seat. Closed, they
        // overlap: planks that only touched would be a surface inside the seat, where the distance
        // is nought, and a coarse view that asks there finds none.
        let seen = view.sees(0.04);
        let seat_half = view.drawn_at_least(0.45);
        let leg_half = view.drawn_at_least(0.4);
        let plank = |k: f32| rounded_cuboid(q - point(0.0, SEAT - seat_half, -1.5 + k), point(6.0, seat_half, 0.48 + 0.04 * (1.0 - seen)), 0.05 * seen);
        let seat = union(union(plank(0.0), plank(1.0)), union(plank(2.0), plank(3.0)));
        let leg = |x: f32, z: f32, top: f32| cuboid(q - point(x, (top - 0.4) * 0.5, z), point(leg_half, (top + 0.4) * 0.5, leg_half));
        let front = union(leg(-5.0, 1.4, SEAT - 0.5), leg(5.0, 1.4, SEAT - 0.5));
        let back = union(leg(-5.0, -1.6, 8.0), leg(5.0, -1.6, 8.0));
        let rest = rounded_cuboid(q - point(0.0, 6.8, -1.6), point(5.6, 1.0, leg_half), 0.05);
        let coarse = union(union(seat, rest), union(front, back));
        // The grain runs along the planks: noise drawn out ten times along x.
        // Near the wood, and faded out further off into the most it could add (a centimetre), so the
        // distance never jumps.
        let near = between(coarse, 0.03, 0.02);
        let grain = if near > 0.0 { detail(point(q.x * 0.1, q.y, q.z), view, 0.08, 0.06, self.seed ^ 0x3d) } else { 0.0 };
        Answer::new((coarse + mix(-0.01, grain, near)) * 0.75, Material::Wood)
    }
}

/// The distance to a square `hx` by `hz` about the origin, across the ground.
fn square(x: f32, z: f32, hx: f32, hz: f32) -> f32 {
    let (qx, qz) = (abs(x) - hx, abs(z) - hz);
    (max(qx, 0.0) * max(qx, 0.0) + max(qz, 0.0) * max(qz, 0.0)).sqrt() + min(max(qx, qz), 0.0)
}

/// A shape `d` across the ground stood up from `middle - half` to `middle + half`.
fn extrude(d: f32, y: f32, middle: f32, half: f32) -> f32 {
    let h = abs(y - middle) - half;
    (max(d, 0.0) * max(d, 0.0) + max(h, 0.0) * max(h, 0.0)).sqrt() + min(max(d, h), 0.0)
}
