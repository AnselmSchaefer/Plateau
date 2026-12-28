//! Standalone procedural wooden rowboat (`elements/boat/element.rs`).
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`): an open, hollow timber hull with
//! pointed bow (`-Z`), flat stern transom (`+Z`), solid walkable floor planks, curved gunwales,
//! two bench thwarts, and stowed oars. Because its solid `Material::Wood` shell encloses an open
//! cockpit (`fill_ratio < 0.45`), Archimedes buoyancy floats it high on ponds & expanded channels
//! and supports a person riding & paddling across water — with zero prefab tags!
//!
//! What it offers a character (`affordances`, WORLD_PLAN.md phase M): two seats on its thwarts, the
//! rower's amidships facing the stern and a passenger's in the stern facing the bow, each for a
//! person (1 to 2.4 m); and its oars, worked from the rower's seat: `row` (-1 to 1) drives it ahead
//! or astern, `steer` turns it. Rowed, the oars sweep in their oarlocks and dip at each stroke.
//! Rowed hard while turning hard, it rocks: whoever sits in the stern is jolted sideways (`jolt`),
//! and holds on or is thrown out as their grip lets them.
//!
//! What it is made of (`parts`, WORLD_PLAN.md phase N): its hull, closed, which floats it, and the
//! two blades of its oars, pushed through what they are in by whoever rows (as strong as they are).
//! In water they push it on; on the lawn they push air, and it goes nowhere: it rows, and cannot
//! drive. Steering, one oar pulls harder than the other.

use plateau_sdk::*;

struct WoodenBoat {
    seed: u64,
    /// Through the stroke (radians): turned as it is rowed.
    stroke: f32,
    /// When it was last worked (the player's time), to turn the stroke by how long since.
    worked: f32,
}

/// Where the rower sits (z of the middle thwart), and the top of the thwarts.
const ROWER_Z: f32 = -0.256;
const THWART_TOP: f32 = 0.475;
/// The oarlocks: either side of the rower, on the gunwale.
const OARLOCK: (f32, f32) = (0.6, 0.62);
/// Strokes a second, rowed hard.
const STROKES: f32 = 0.9;
/// Each oar's blade (square metres), and where it dips (out from the oarlock, below the keel).
const BLADE: f32 = 0.06;
const BLADE_OUT: f32 = 1.45;
const BLADE_Y: f32 = -0.02;
/// How hard it rocks whoever sits in the stern, rowed hard while turning hard (metres a second).
const ROCK: f32 = 1.8;

fn half_beam(u: f32) -> f32 {
    // u in [0, 1] from bow (-Z) to stern (+Z): pointed bow, full midship, tapered stern transom.
    let bow = clamp(u / 0.35, 0.0, 1.0);
    let stern = 1.0 - 0.32 * clamp((u - 0.65) / 0.35, 0.0, 1.0);
    0.72 * (bow * (2.0 - bow)) * stern
}

impl Element for WoodenBoat {
    fn new(seed: u64) -> Self {
        WoodenBoat { seed, stroke: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Wooden Rowboat"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 19);

        // Mesh 0: Solid walkable wooden hull bottom, overlapping side walls, bow stem, transom, & benches.
        // Local y >= 0.0 so it is unrooted; raised interior floorboard (y = 0.22 m) stays completely
        // dry above the waterline both empty and with a person aboard!
        let mut hull = MeshBuilder::new();
        let len = 3.2f32;
        let segs = 14usize;
        let floor_h = 0.22f32;
        let wall_h = 0.40f32;

        // Bottom outer hull skin (y = 0.0..0.06) + raised dry interior floorboards (y = 0.17..0.22)
        // with an air-filled bilge between them so the boat stays light and its cockpit stays dry!
        for i in 0..segs {
            let u0 = i as f32 / segs as f32;
            let u1 = (i + 1) as f32 / segs as f32;
            let um = 0.5 * (u0 + u1);
            let z = mix(-len * 0.5, len * 0.5, um);
            let dz = (len / segs as f32) * 0.62;
            let bw = max(half_beam(um) * 0.90, 0.09);
            let shade = (196.0 + s.next(-14.0, 14.0)) as u8;
            hull.tint(158, 130, 102);
            hull.cuboid(point(0.0, 0.015, z), point(bw * 0.92, 0.015, dz), Material::Wood);
            hull.tint(shade, (shade as f32 * 0.88) as u8, (shade as f32 * 0.74) as u8);
            hull.cuboid(point(0.0, floor_h - 0.012, z), point(bw, 0.012, dz), Material::Wood);

            // Side hull walls (port & starboard) spanning from outer keel (y=0) up to gunwale!
            let w0 = half_beam(u0) * 0.92;
            let w1 = half_beam(u1) * 0.92;
            let wall_x = max(0.5 * (w0 + w1), 0.09);
            let wall_hx = max(0.03, abs(w1 - w0) * 0.58 + 0.018);
            let sheer = 0.05 * (1.0 - 4.0 * (um - 0.5) * (um - 0.5));
            let total_wh = floor_h + wall_h - sheer;
            for side in [-1.0f32, 1.0] {
                hull.tint(176, 148, 118);
                hull.cuboid(point(side * wall_x, total_wh * 0.5, z), point(wall_hx, total_wh * 0.5, dz), Material::Wood);
            }
        }

        // Solid stern transom (+Z) and reinforced bow stem (-Z) full height from keel to gunwale.
        let stern_w = half_beam(1.0) * 0.96;
        let end_h = floor_h + wall_h;
        hull.tint(168, 138, 108);
        hull.cuboid(point(0.0, end_h * 0.5, len * 0.5 - 0.05), point(stern_w, end_h * 0.5, 0.06), Material::Wood);
        hull.cuboid(point(0.0, end_h * 0.52, -len * 0.5 + 0.07), point(0.11, end_h * 0.52, 0.10), Material::Wood);

        // Two wooden bench thwarts across the beam (walkable / sittable).
        for &(u, width_scale) in &[(0.42f32, 0.86f32), (0.76f32, 0.84f32)] {
            let z = mix(-len * 0.5, len * 0.5, u);
            let w = half_beam(u) * width_scale;
            hull.tint(218, 190, 154);
            hull.cuboid(point(0.0, floor_h + 0.22, z), point(w, 0.025, 0.14), Material::Wood);
        }

        // Mesh 1: Curved gunwale trim rails along the sides (non-solid visual detail).
        let mut trim = MeshBuilder::new();
        for side in [-1.0f32, 1.0] {
            // The rail on top of each piece of the side, fastened to that piece.
            let rail = |k: usize| {
                let u = k as f32 / 14.0;
                let z = mix(-len * 0.5 + 0.03, len * 0.5 - 0.03, u);
                let x = side * max(half_beam(u) * 0.95, 0.07);
                let sheer = 0.05 * (1.0 - 4.0 * (u - 0.5) * (u - 0.5));
                let y = floor_h + (wall_h - sheer) * 0.96;
                (point(x, y, z), 0.045)
            };
            trim.tint(232, 206, 170);
            for k in 0..14 {
                let (u0, u1) = (k as f32 / 14.0, (k + 1) as f32 / 14.0);
                let wall = max(0.46 * (half_beam(u0) + half_beam(u1)), 0.09);
                trim.stiff(point(side * wall, floor_h + 0.8 * wall_h, mix(-len * 0.5, len * 0.5, 0.5 * (u0 + u1))));
                trim.sweep_tube(&[rail(k), rail(k + 1)], 6, true, Material::Wood);
            }

            // The oarlock on the gunwale beside the rower: a low block on the side, solid, which the oar
            // turns in, and its pin (shown only: so thin a post would let what bumps into it in).
            let lock = point(side * OARLOCK.0, OARLOCK.1 - 0.02, ROWER_Z);
            hull.tint(90, 80, 70);
            hull.capsule(lock - point(0.0, 0.0, 0.06), lock + point(0.0, 0.0, 0.06), 0.03, 6, Material::Stone);
            trim.tint(90, 80, 70);
            trim.stiff(lock);
            trim.capsule(lock, point(side * OARLOCK.0, OARLOCK.1 + 0.05, ROWER_Z), 0.02, 6, Material::Stone);
        }

        // Meshes 2 and 3: the oars, each about its oarlock (its loom inboard, its blade outboard
        // and a little aft), turned as it is rowed (ids 1 and 2: shown only, never solid).
        let oar = |side: f32| {
            let mut m = MeshBuilder::new();
            m.moving(point(0.0, 0.0, 0.0));
            m.tint(224, 198, 162);
            m.sweep_tube(&[(point(-side * 0.42, 0.10, 0.0), 0.022), (point(0.0, 0.0, 0.0), 0.026), (point(side * 1.25, -0.30, 0.0), 0.022)], 6, true, Material::Wood);
            m.tint(236, 212, 176);
            m.cuboid(point(side * 1.42, -0.36, 0.0), point(0.20, 0.012, 0.08), Material::Wood);
            m.build()
        };

        let mut sc = SceneBuilder::new();
        let m_hull = sc.add_mesh(hull.build());
        let m_trim = sc.add_mesh(trim.build());
        let m_port = sc.add_mesh(oar(-1.0));
        let m_starboard = sc.add_mesh(oar(1.0));
        sc.place(m_hull, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_trim, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.spawn(1, m_port, point(-OARLOCK.0, OARLOCK.1, ROWER_Z), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.spawn(2, m_starboard, point(OARLOCK.0, OARLOCK.1, ROWER_Z), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            // 0, 1: the port and starboard oars' blades; 2: its hull.
            Part::paddle(point(-BLADE_OUT, BLADE_Y, ROWER_Z), BLADE),
            Part::paddle(point(BLADE_OUT, BLADE_Y, ROWER_Z), BLADE),
            Part::hull(point(0.0, 0.31, 0.0), point(0.62, 0.31, 1.52)),
        ]
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![
                // The rower faces the stern; the passenger the bow.
                Seat::new("rower's thwart", point(0.0, THWART_TOP, ROWER_Z), PI, 1.0, 2.4, 160.0),
                Seat::new("stern thwart", point(0.0, THWART_TOP, 0.832), 0.0, 1.0, 2.4, 160.0),
            ],
            controls: vec![Control::from_seat("oars", 0, point(0.0, OARLOCK.1, ROWER_Z), 1.0, 2.4, &["row", "steer"], &[])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
        let (row, steer) = (inputs.axis(0), inputs.axis(1));
        let dt = clamp(time - self.worked, 0.0, 0.1);
        self.worked = time;
        let pull = max(abs(row), 0.5 * abs(steer));
        self.stroke += TAU * STROKES * pull * dt;
        // Each oar sweeps fore and aft about its oarlock and dips as it pulls; steering, one pulls
        // harder than the other.
        // Each oar's blade pulls as hard as it is rowed, one harder than the other to turn (left
        // is positive: the starboard oar pulls harder).
        let mut out = vec![drive(0, clamp(row - steer, -1.0, 1.0), 0.0, 0.0), drive(1, clamp(row + steer, -1.0, 1.0), 0.0, 0.0)];
        if abs(row) > 0.9 && abs(steer) > 0.9 {
            // It heels over, and the one in the stern is thrown towards the outside of the turn.
            out.push(Command::Jolt((1, point(-ROCK * steer, 0.35 * ROCK, 0.0))));
        }
        for (id, side) in [(1u32, -1.0f32), (2, 1.0)] {
            let harder = clamp(1.0 + side * steer * 0.6, 0.2, 1.6);
            let sweep = 0.55 * sin(self.stroke) * min(1.0, pull * harder);
            let dip = 0.12 * max(0.0, cos(self.stroke)) * pull;
            let rot = Quat::from_y(-side * sweep).mul(Quat::from_axis_angle(point(0.0, 0.0, 1.0), side * dip));
            out.push(Command::SetTransform(instance(id, id + 1, point(side * OARLOCK.0, OARLOCK.1, ROWER_Z), rot, point(1.0, 1.0, 1.0), false)));
        }
        out
    }
}

element!(WoodenBoat);
