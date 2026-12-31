//! Physics from parts (`WORLD_PLAN.md`, phase N): the arithmetic of a body made of parts, apart from
//! the world that steps it (`live::vehicles`). No rule is written about cars or boats: an element is
//! made of parts the engine knows (`PartSpec`), each pushing only in the medium it is in, and what
//! it can and cannot do follows.
//!
//! - **Fixed laws.** No force but gravity, contact, what the body is in (buoyancy and drag), and what
//!   its parts make. Each part works only in its medium: a wheel or a leg pushes only where it
//!   touches solid ground, as far as that ground's grip allows (`wheel_push`); a paddle or a
//!   propeller pushes as hard as what it is in lets its blade (`thrust`: as the cube root of the
//!   medium's density, so a propeller made for water pushes next to nothing in air); a jet only
//!   where it breathes (air, cloud); a wing lifts only moving through something (`wing_push`), a sail
//!   only in wind (`sail_push`); a hull floats as much as it displaces (`Cell`). A motor gives its
//!   power to the parts it drives; a part no motor drives is driven by whoever works the element.
//! - **Media** (`Medium`): air everywhere, water, cloud and mist (`Material::Cloud`, `Mist`: as
//!   light as air, slowing what passes more). Solids block (`live::vehicles` keeps every body out of them).
//! - **Strengths, not laws**: gravity, the wind, grip and lift come from the rule book
//!   (`rules::Strengths`).
//!
//! Only IEEE arithmetic and `math`: the same step on every machine.

use crate::compose::{quat_conj, quat_mul, quat_normalize, quat_rotate};
use crate::physics::{WATER_DENSITY, material_props};
use crate::rules::Strengths;
use crate::{Answer, Material, PartInput, PartKind, PartSpec, Parts, math};
use crate::math::Exact;

/// How many times a body is stepped each tick of the world's clock (`live::TICK_HZ`).
pub const STEPS_PER_TICK: u32 = 2;
/// The density of air, kg/m³.
pub const AIR_DENSITY: f32 = 1.2;
/// A person's sustained power for each kg they weigh, in watts, before their strength.
pub const MUSCLE_W_PER_KG: f32 = 2.0;
/// How far a body rests into what it stands on, as a share of its size (the spring of its contacts).
pub const REST_DEPTH: f32 = 0.004;
/// How far a wheel rests into what it stands on, as a share of its radius.
pub const WHEEL_REST: f32 = 0.06;
/// The most cells a body is made of for what it displaces, and points it touches by.
pub const MOST_POINTS: usize = 512;

/// How far about a leg what is below its hip is taken for the leg, as a share of its reach.
const LEG_WIDE: f32 = 0.25;
/// How many points the rim of a blade's disc is asked at.
const BLADE_RIM: usize = 24;
/// How many points there are of each disc (`blades`).
pub const DISC_POINTS: usize = BLADE_RIM + BLADE_RIM / 2;

/// What a point is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Air,
    Water,
    Cloud,
    Mist,
    Solid,
}

impl Medium {
    /// What `a` (an answer of the world at a point) says the point is in.
    pub fn of(a: Answer) -> Medium {
        if a.distance >= 0.0 {
            return Medium::Air;
        }
        match a.material {
            Material::Water => Medium::Water,
            Material::Cloud => Medium::Cloud,
            Material::Mist => Medium::Mist,
            _ => Medium::Solid,
        }
    }

    /// Its density, kg/m³ (nought in a solid: nothing pushes there).
    pub fn density(self) -> f32 {
        match self {
            Medium::Air => AIR_DENSITY,
            Medium::Water => WATER_DENSITY,
            Medium::Cloud => material_props(Material::Cloud).density_kg_m3,
            Medium::Mist => material_props(Material::Mist).density_kg_m3,
            Medium::Solid => 0.0,
        }
    }

    /// How much more it slows what moves through it than its density alone.
    pub fn drag(self) -> f32 {
        match self {
            Medium::Air => 1.0,
            Medium::Water => material_props(Material::Water).drag,
            Medium::Cloud => material_props(Material::Cloud).drag,
            Medium::Mist => material_props(Material::Mist).drag,
            Medium::Solid => 0.0,
        }
    }

    /// Whether a jet breathes in it.
    pub fn breathes(self) -> bool {
        matches!(self, Medium::Air | Medium::Cloud | Medium::Mist)
    }

    pub fn name(self) -> &'static str {
        match self {
            Medium::Air => "air",
            Medium::Water => "water",
            Medium::Cloud => "cloud",
            Medium::Mist => "mist",
            Medium::Solid => "solid",
        }
    }
}

/// A small box of a body that displaces what it is in, in the element's frame (unscaled): its
/// middle, its half extents, its volume in the world (m³), and how much it is slowed moving along
/// each of the element's axes (a hull glides ahead, not sideways).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub at: [f32; 3],
    pub half: [f32; 3],
    pub volume: f32,
    pub drag: [f32; 3],
}

/// How much of a cell is under water, from the world's answers at its top and its middle: all of it
/// if its top is in water; else as far below the water's surface its middle is (an answer in water
/// says how far its surface is), within its height.
pub fn wet_share(top: Answer, middle: Answer, half_height: f32) -> f32 {
    if top.material == Material::Water && top.distance < 0.0 {
        return 1.0;
    }
    if middle.material != Material::Water {
        return 0.0;
    }
    (0.5 - middle.distance / (2.0 * half_height.most(1e-4))).clamp(0.0, 1.0)
}

/// A point of a solid's surface, and which way it faces there, if known.
pub type SkinPoint = ([f32; 3], Option<[f32; 3]>);

/// A body made of parts, as the world steps it (`build`): its mass and where its middle is, how it
/// turns, the points it touches by, and the cells that displace what it is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    /// Its mass, kg (its meshes and its parts, at its scale), without who rides it.
    pub mass: f32,
    /// Its centre of mass, in its own frame (unscaled).
    pub com: [f32; 3],
    /// Its moments of inertia about its own axes through `com`, kg·m², in the world.
    pub inertia: [f32; 3],
    /// The points it touches by, in its own frame (unscaled): its solid surface, but what is inside
    /// a wheel or a leg (those touch by their own contacts), and the top half of each wheel's rim.
    pub points: Vec<[f32; 3]>,
    /// Which way its surface faces at each of `points`, in its own frame, where that is known (not:
    /// carved, or not worked out: `build`).
    pub faces: Vec<Option<[f32; 3]>>,
    /// How many of `points`, the last, are who rides it (`carrying`).
    pub riders: usize,
    /// How many of `points` are its blades' (`blades`), before its riders'.
    pub blades: usize,
    /// Points all over its solid surface, closer by, in its own frame, and which way it faces there:
    /// what another body is not to close over (`live::vehicles`). None: not worked out (`build`), or
    /// carved.
    pub skin: std::sync::Arc<Vec<SkinPoint>>,
    /// What displaces water: its hulls' cells, or, if it has none, its solid's.
    pub cells: Vec<Cell>,
    /// Whether `cells` are hulls'.
    pub hulled: bool,
    /// Its size (longest side, m) and the area it shows to what it moves through (m², twice its
    /// solid's volume to the two thirds).
    pub span: f32,
    pub frontal: f32,
    /// Its scale.
    pub scale: f32,
}

impl Build {
    /// It with `load` aboard (each kg at a point of its own frame, unscaled: who sits in a seat,
    /// who stands on it): heavier, its middle moved toward them, turning as they weigh where they
    /// are (each a point, about its axes through the new middle; parallel axes for the rest).
    pub fn loaded(&self, load: &[(f32, [f32; 3])]) -> Build {
        let load: Vec<(f32, [f32; 3])> = load.iter().copied().filter(|(m, p)| *m > 0.0 && m.is_finite() && p.iter().all(|c| c.is_finite())).collect();
        if load.is_empty() {
            return self.clone();
        }
        let total = self.mass + load.iter().map(|(m, _)| m).sum::<f32>();
        let moment = load.iter().fold(self.com.map(|c| c * self.mass), |acc, (m, p)| [0, 1, 2].map(|a| acc[a] + p[a] * m));
        let com = moment.map(|m| m / total);
        let s = self.scale;
        let about = |inertia: &mut [f32; 3], at: [f32; 3], m: f32| {
            let r = [0, 1, 2].map(|a| (at[a] - com[a]) * s);
            inertia[0] += m * (r[1] * r[1] + r[2] * r[2]);
            inertia[1] += m * (r[0] * r[0] + r[2] * r[2]);
            inertia[2] += m * (r[0] * r[0] + r[1] * r[1]);
        };
        let mut inertia = self.inertia;
        about(&mut inertia, self.com, self.mass);
        for (m, p) in &load {
            about(&mut inertia, *p, *m);
        }
        Build { mass: total, com, inertia, ..self.clone() }
    }

    /// Which of its blades' discs the point `i`, one of them, is of.
    pub fn disc_of(&self, i: usize) -> usize {
        (i - self.blade_points().start) / DISC_POINTS
    }

    /// Which of `points` are its blades'.
    pub fn blade_points(&self) -> std::ops::Range<usize> {
        let end = self.points.len() - self.riders;
        end - self.blades..end
    }

    /// It with `riders` among the points it touches by (each in its own frame, unscaled, and which way
    /// they face there): who rides it goes where it goes, and is stopped where it is stopped.
    pub fn carrying(mut self, riders: &[([f32; 3], [f32; 3])]) -> Build {
        self.faces.resize(self.points.len(), None);
        self.points.extend(riders.iter().map(|r| r.0));
        self.faces.extend(riders.iter().map(|r| Some(r.1)));
        self.riders += riders.len();
        self
    }
}

/// Points of the discs the blades of `parts` sweep, a rotor's and a propeller's, in their element's own
/// frame, and which way each faces, out from its hub: what they are solid as to what is about them,
/// however fast they turn.
pub fn blades(parts: &Parts) -> Vec<SkinPoint> {
    let mut out = Vec::new();
    for p in parts.parts.iter().filter(|p| matches!(p.kind, PartKind::Rotor | PartKind::Propeller)) {
        let (u, v) = across(unit(p.axis));
        for (n, share) in [(BLADE_RIM, 1.0), (BLADE_RIM / 2, 0.55)] {
            for k in 0..n {
                let a = std::f32::consts::TAU * k as f32 / n as f32;
                let way = [0, 1, 2].map(|i| math::cos(a) * u[i] + math::sin(a) * v[i]);
                out.push(([0, 1, 2].map(|i| p.at[i] + share * p.size[0] * way[i]), Some(way)));
            }
        }
    }
    out
}

/// Where the mass of `scene`'s solid meshes (all of them, if none is solid) is, in its own frame:
/// each closed mesh as the tetrahedra its triangles make with the origin, each face taken as its
/// vertices' normals say it faces, each as heavy as its material. None if they enclose nothing.
pub fn mass_centre(scene: &crate::Scene) -> Option<[f32; 3]> {
    let any_solid = scene.instances.iter().any(|i| i.solid);
    let (mut mass, mut moment) = (0.0f64, [0.0f64; 3]);
    for inst in scene.instances.iter().filter(|i| i.solid || !any_solid) {
        let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
        let place = |p: [f32; 3]| crate::scene::instance_local_to_world(p, inst);
        for t in mesh.indices.as_chunks::<3>().0 {
            let (Some(a), Some(b), Some(c)) = (mesh.vertices.get(t[0] as usize), mesh.vertices.get(t[1] as usize), mesh.vertices.get(t[2] as usize)) else { continue };
            let (pa, pb, pc) = (place(a.pos), place(b.pos), place(c.pos));
            // Faces are taken as their normals say they face (a mesh's indices may wind either way).
            let n = add(add(a.normal, b.normal), c.normal);
            let facing = dot(cross(sub(b.pos, a.pos), sub(c.pos, a.pos)), n);
            let wound = dot(pa, cross(pb, pc)) as f64 / 6.0;
            let v = if facing >= 0.0 { wound } else { -wound };
            let m = v * material_props(a.material).density_kg_m3 as f64;
            mass += m;
            for i in 0..3 {
                moment[i] += m * (pa[i] + pb[i] + pc[i]) as f64 / 4.0;
            }
        }
    }
    (mass.abs() > 1e-9).then(|| moment.map(|m| (m / mass) as f32))
}

/// The body of an element made of `parts` at `scale`: its solid points `solid` (its own frame,
/// unscaled), where its meshes' mass is (`centre`), its solid's bounds `lo`..`hi`, volume `volume`
/// (m³ at scale 1) and mass `mass` (kg in the world), and `inside` saying whether a point of its
/// frame is within its solid.
#[allow(clippy::too_many_arguments)]
pub fn build(parts: &Parts, scale: f32, solid: &[[f32; 3]], centre: [f32; 3], lo: [f32; 3], hi: [f32; 3], volume: f32, mass: f32, inside: &dyn Fn([f32; 3]) -> bool) -> Build {
    let s = scale.most(1e-4);
    let s3 = s * s * s;
    // Mass: the meshes about where theirs is, each part's own where it is.
    let mid = centre;
    let mesh_mass = mass.most(1e-3 * s3);
    let mut total = mesh_mass;
    let mut moment = mid.map(|c| c * total);
    for p in &parts.parts {
        let m = p.mass * s3;
        total += m;
        moment = [0, 1, 2].map(|a| moment[a] + p.at[a] * m);
    }
    let com = moment.map(|m| m / total);
    // Inertia: the meshes as a box, the parts as points, about `com`, in the world.
    let ext = [0, 1, 2].map(|a| ((hi[a] - lo[a]) * s).most(0.02 * s));
    let mut inertia = [
        mesh_mass / 12.0 * (ext[1] * ext[1] + ext[2] * ext[2]),
        mesh_mass / 12.0 * (ext[0] * ext[0] + ext[2] * ext[2]),
        mesh_mass / 12.0 * (ext[0] * ext[0] + ext[1] * ext[1]),
    ];
    let mut add_point = |at: [f32; 3], m: f32| {
        let r = [0, 1, 2].map(|a| (at[a] - com[a]) * s);
        inertia[0] += m * (r[1] * r[1] + r[2] * r[2]);
        inertia[1] += m * (r[0] * r[0] + r[2] * r[2]);
        inertia[2] += m * (r[0] * r[0] + r[1] * r[1]);
    };
    add_point(mid, mesh_mass);
    for p in &parts.parts {
        add_point(p.at, p.mass * s3);
    }
    let least = total * (0.05 * ext[0].most(ext[1]).most(ext[2])).powi(2);
    let inertia = inertia.map(|i| i.most(least));
    // What it touches by: its surface, but inside its wheels and about its legs below their hips, and its wheels'
    // rims' upper halves. (With a ring about its hip as well, a strider on its back stood on its legs' reach.)
    let ground: Vec<&PartSpec> = parts.parts.iter().filter(|p| p.kind.touches_ground()).collect();
    let mut points: Vec<[f32; 3]> = solid
        .iter()
        .copied()
        .filter(|q| {
            ground.iter().all(|w| match w.kind {
                PartKind::Leg => q[1] > w.at[1] || dist([q[0], w.at[1], q[2]], w.at) > LEG_WIDE * w.size[0],
                _ => dist(*q, w.at) > 1.08 * w.size[0],
            })
        })
        .collect();
    if points.len() > MOST_POINTS {
        let step = points.len().div_ceil(MOST_POINTS);
        points = points.into_iter().step_by(step).collect();
    }
    for w in ground.iter().filter(|w| w.kind != PartKind::Leg) {
        let axle = unit(w.axis);
        let (u, v) = across(axle);
        for k in 0..8 {
            let a = std::f32::consts::TAU * k as f32 / 8.0;
            let d = [0, 1, 2].map(|i| math::cos(a) * u[i] + math::sin(a) * v[i]);
            // Below its hub (in its own frame) a wheel touches by its contact, not these.
            if d[1] < -0.3 {
                continue;
            }
            points.push([0, 1, 2].map(|i| w.at[i] + d[i] * w.size[0]));
        }
    }
    // What displaces water: each hull as 3 × 2 × 3 cells, gliding ahead; else the solid as up to
    // 3 × 3 × 3 cells where it is, its volume shared among them.
    let mut cells = Vec::new();
    let hulls: Vec<&PartSpec> = parts.parts.iter().filter(|p| p.kind == PartKind::Hull).collect();
    for h in &hulls {
        let n = [3usize, 2, 3];
        let half = [0, 1, 2].map(|a| h.size[a] / n[a] as f32);
        let vol = 8.0 * h.size[0] * h.size[1] * h.size[2] * s3 / (n[0] * n[1] * n[2]) as f32;
        for i in 0..n[0] {
            for j in 0..n[1] {
                for k in 0..n[2] {
                    let idx = [i, j, k];
                    let at = [0, 1, 2].map(|a| h.at[a] - h.size[a] + (2 * idx[a] + 1) as f32 * half[a]);
                    cells.push(Cell { at, half, volume: vol, drag: [1.0, 1.0, 0.06] });
                }
            }
        }
    }
    let hulled = !cells.is_empty();
    if !hulled {
        let n = 3usize;
        let half = [0, 1, 2].map(|a| ((hi[a] - lo[a]) / (2 * n) as f32).most(1e-3));
        let mut at_all = Vec::new();
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    let idx = [i, j, k];
                    at_all.push([0, 1, 2].map(|a| lo[a] + (2 * idx[a] + 1) as f32 * half[a]));
                }
            }
        }
        let within: Vec<[f32; 3]> = at_all.iter().copied().filter(|&p| inside(p)).collect();
        let total = volume.most(0.0) * s3;
        if !within.is_empty() {
            // A solid: its volume where it is.
            let vol = total / within.len() as f32;
            cells = within.into_iter().map(|at| Cell { at, half, volume: vol, drag: [0.6, 0.6, 0.6] }).collect();
        } else {
            // A shell of planks, no cell's middle in it: its volume where its surface is (a floor of
            // planks floats low, its sides stand above it).
            let cell_of = |q: [f32; 3]| -> usize {
                let k = |a: usize| (((q[a] - lo[a]) / (2.0 * half[a])).floor().most(0.0) as usize).min(n - 1);
                (k(0) * n + k(1)) * n + k(2)
            };
            let mut count = vec![0usize; n * n * n];
            for q in solid {
                count[cell_of(*q)] += 1;
            }
            let all: usize = count.iter().sum::<usize>().max(1);
            cells = at_all
                .into_iter()
                .zip(count)
                .filter(|(_, c)| *c > 0)
                .map(|(at, c)| Cell { at, half, volume: total * c as f32 / all as f32, drag: [0.6, 0.6, 0.6] })
                .collect();
        }
    }
    let span = ext[0].most(ext[1]).most(ext[2]);
    // What it shows to what it moves through, as its solid's volume does (a thin wing shows its
    // edge, not its face, and lifts and drags by itself: `wing_push`).
    let frontal = 2.0 * math::pow((volume.most(0.0) * s3).most(1e-9 * s3), 2.0 / 3.0);
    Build { mass: total, com, inertia, points, faces: Vec::new(), riders: 0, blades: 0, skin: Default::default(), cells, hulled, span, frontal, scale: s }
}

/// Where a body is and how it moves: its centre of mass and turn in the world, its velocity and its
/// spin (radians a second about each world axis).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub com: [f32; 3],
    pub rot: [f32; 4],
    pub v: [f32; 3],
    pub w: [f32; 3],
}

impl State {
    /// The velocity of the point at `p` (world).
    pub fn velocity_at(&self, p: [f32; 3]) -> [f32; 3] {
        let r = sub(p, self.com);
        add(self.v, cross(self.w, r))
    }

    /// A direction of its own frame in the world.
    pub fn dir(&self, d: [f32; 3]) -> [f32; 3] {
        quat_rotate(self.rot, d)
    }
}

/// What pushes a body over a step: the force through its middle and the turn about it, and the
/// power each kind of push gives it (watts: what its parts give, and what the medium does, buoyancy
/// and drag and wind), for the law that nothing moves itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pushes {
    pub force: [f32; 3],
    pub torque: [f32; 3],
    pub parts: f32,
    pub medium: f32,
}

/// Who gives a push.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Part,
    Medium,
    Contact,
    Gravity,
}

impl Pushes {
    /// `force` at the world point `at`, by `by`, the body as `state` is.
    pub fn push(&mut self, state: &State, at: [f32; 3], force: [f32; 3], by: By) {
        if !force.iter().all(|f| f.is_finite()) {
            return;
        }
        self.force = add(self.force, force);
        self.torque = add(self.torque, cross(sub(at, state.com), force));
        let power = dot(force, state.velocity_at(at));
        match by {
            By::Part => self.parts += power,
            By::Medium => self.medium += power,
            By::Contact | By::Gravity => {}
        }
    }
}

/// How hard a blade (a paddle, a propeller, a rotor) pushes along its axis, signed: driven with
/// `power` watts at `throttle` (-1 to 1), `area` square metres swept, in a medium `density` heavy,
/// going `along` metres a second the way it pushes. As hard as momentum lets it standing
/// (`∛(2ρA P²)`), no harder than its power at its speed (`P / v`).
pub fn thrust(power: f32, throttle: f32, area: f32, density: f32, along: f32) -> f32 {
    if power <= 0.0 || throttle == 0.0 || area <= 0.0 || density <= 0.0 {
        return 0.0;
    }
    let p = power * throttle.abs();
    let standing = math::pow(2.0 * density * area * p * p, 1.0 / 3.0);
    let moving = along * throttle.signum();
    let t = if moving > 0.5 { standing.least(p / moving) } else { standing };
    throttle.signum() * t
}

/// How fast a blade worked by hand goes through the water at the most (m/s): what it can push
/// against is as the square of it.
pub const STROKE: f32 = 3.0;

/// How hard a paddle pushes along its axis, signed, worked with `power` watts at `throttle`: a hand
/// pushes as hard as its power at half a metre a second (it is strong slowly), no harder than its
/// power at the speed it goes `along`, and no harder than what it is in (`density`) holds a blade of
/// `area` pulled through it as fast as a stroke goes (`STROKE`): much in water, next to nothing in
/// air.
pub fn paddle_thrust(power: f32, throttle: f32, area: f32, density: f32, along: f32) -> f32 {
    if power <= 0.0 || throttle == 0.0 || area <= 0.0 || density <= 0.0 {
        return 0.0;
    }
    let p = power * throttle.abs();
    let held = 0.5 * density * 1.2 * area * STROKE * STROKE;
    let moving = (along * throttle.signum()).most(0.5);
    throttle.signum() * (p / moving).least(held)
}

/// A jet's push along its axis, driven with `power` watts at `throttle`: what it breathes leaves at
/// about 40 m/s, so `P / 40` newtons; nothing where it does not breathe.
pub fn jet_thrust(power: f32, throttle: f32, breathes: bool) -> f32 {
    if !breathes || power <= 0.0 {
        return 0.0;
    }
    throttle * power / 40.0
}

/// A wing's push (lift across the flow, and drag along it): `up` its normal and `chord` its forward
/// (the world's, unit), `area` m², in a medium `density` heavy, moving at `airspeed` (its velocity
/// less the wind), its flap turned `flap` radians, lift times `lift` (the rule book's). Lifts as a
/// thin wing does until it stalls (about 15°, at a lift of 1.4), then less, as a flat plate.
pub fn wing_push(up: [f32; 3], chord: [f32; 3], area: f32, density: f32, airspeed: [f32; 3], flap: f32, lift: f32) -> [f32; 3] {
    if density <= 0.0 || area <= 0.0 {
        return [0.0; 3];
    }
    // The flow in the wing's own plane (along its chord and its normal); along its span it does
    // nothing.
    let along = dot(airspeed, chord);
    let normal = dot(airspeed, up);
    let q2 = along * along + normal * normal;
    if q2 < 1e-8 {
        return [0.0; 3];
    }
    let speed = q2.sqrt();
    // Angle of attack: the flow meets it from below when it sinks (normal < 0) as it goes ahead.
    let alpha = math::atan2(-normal, along.abs().most(1e-6)) + flap;
    let stall = 0.26;
    let a = alpha.abs();
    let cl_mag = if a <= stall {
        5.5 * a
    } else if a <= 0.6 {
        5.5 * stall * (1.0 - 0.5 * (a - stall) / (0.6 - stall))
    } else {
        // A flat plate.
        let s2 = math::sin(2.0 * a.least(std::f32::consts::FRAC_PI_2));
        0.6 * s2.most(0.0) + 0.2
    };
    // Going backwards, it lifts poorly.
    let cl = alpha.signum() * cl_mag * if along >= 0.0 { 1.0 } else { 0.3 };
    let sa = math::sin(a.least(std::f32::consts::FRAC_PI_2));
    let cd = 0.03 + 0.07 * cl * cl + 1.2 * sa * sa;
    let qa = 0.5 * density * q2 * area;
    // Lift is across the flow, in the wing's plane, toward its up when the flow meets it from below.
    let flow = [0, 1, 2].map(|i| (chord[i] * along + up[i] * normal) / speed);
    let lift_dir = [0, 1, 2].map(|i| (up[i] * along - chord[i] * normal) / speed);
    let l = qa * cl * lift.most(0.0);
    let d = qa * cd;
    [0, 1, 2].map(|i| lift_dir[i] * l - flow[i] * d)
}

/// A sail's push: `normal` its (world, unit), `area` m², in a medium `density` heavy, the wind
/// meeting it at `relative` (the wind less the sail's velocity): along its normal, as the wind
/// presses on it.
pub fn sail_push(normal: [f32; 3], area: f32, density: f32, relative: [f32; 3]) -> [f32; 3] {
    let wn = dot(relative, normal);
    let f = 0.5 * density * area * 1.2 * wn * wn.abs();
    normal.map(|n| n * f)
}

/// What a medium does to a cell moving through it at `v`: slows it, more across the element than
/// along it as the cell's drag says (`axes` the element's axes in the world), as much as `share` of
/// it is in it.
pub fn cell_drag(cell: &Cell, axes: [[f32; 3]; 3], v: [f32; 3], medium: Medium, share: f32) -> [f32; 3] {
    let rho = medium.density() * medium.drag();
    if rho <= 0.0 || share <= 0.0 {
        return [0.0; 3];
    }
    let area = math::pow(cell.volume.most(1e-18), 2.0 / 3.0);
    let mut f = [0.0f32; 3];
    for (axis, drag) in axes.iter().zip(cell.drag) {
        let va = dot(v, *axis);
        // A little each way however slow (bobbing settles), and as the square of the speed.
        let k = drag * share * rho * (1.5 * cell.volume + 0.5 * area * va.abs());
        f = sub(f, scale(*axis, k * va));
    }
    f
}

/// A ground part's contact: how far into the ground it is (m), the ground's normal there (unit, out
/// of it), the point it touches, and how well that ground holds (its grip, times the rule book's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub depth: f32,
    pub normal: [f32; 3],
    pub point: [f32; 3],
    pub grip: f32,
}

/// What a wheel or a leg touching the ground does: pressed into it as a spring (`stiff`, damped
/// `damp`), it holds the body up; along it, it pushes (`drive`, newtons, signed along `forward`),
/// brakes (`brake`, 0 to 1), rolls a little against itself, and holds against sliding sideways (a
/// share of the body stopped in a step `h`, `share(way)` kg along each way, and held against its share of gravity
/// `gravity` along the ground), all within its grip times how hard it is pressed. A leg does not
/// roll: it holds along as across.
#[allow(clippy::too_many_arguments)]
pub fn wheel_push(c: &Contact, axle: [f32; 3], forward: [f32; 3], v: [f32; 3], stiff: f32, damp: f32, share: impl Fn([f32; 3]) -> f32, h: f32, drive: f32, brake: f32, rolls: bool, gravity: [f32; 3]) -> [f32; 3] {
    let vn = dot(v, c.normal);
    let press = (stiff * c.depth - damp * vn).most(0.0);
    if press <= 0.0 {
        return [0.0; 3];
    }
    let most = c.grip * press;
    // The way it rolls: across its axle, along the ground, the way the body faces.
    let mut roll = cross(axle, c.normal);
    let rl = len(roll);
    if rl < 1e-3 {
        // On its side: it slides (half its share's speed, matching `pull` so `TURN_HELD` holds).
        let vt = sub(v, scale(c.normal, vn));
        let t = len(vt);
        let f = if t > 1e-12 { most.least(0.5 * t * share(scale(vt, 1.0 / t)) / h) / t } else { 0.0 };
        return add(scale(c.normal, press), scale(vt, -f));
    }
    roll = scale(roll, 1.0 / rl);
    if dot(roll, forward) < 0.0 {
        roll = scale(roll, -1.0);
    }
    let side = cross(c.normal, roll);
    // What would stop it along a way: half its speed this step (all of it at once, each contact on
    // its own, overshoots and rocks the body), and gravity pulling on it along the ground as much as
    // this contact bears its weight (as hard as it is pressed: a wheel brushing the bed of a pond
    // under a floating car holds next to nothing).
    let bears = press / dot(gravity, c.normal).abs().most(1e-3 * len(gravity).least(1.0));
    let pull = |way: [f32; 3]| 0.5 * dot(v, way) * share(way) / h + bears * dot(gravity, way);
    let held = |way: [f32; 3], most: f32| {
        let p = pull(way);
        -p.signum() * p.abs().least(most)
    };
    let mut fl = if rolls {
        // Rolling, it is pushed as driven, whichever way it goes: against that, it is slowed, stopped and
        // sent back. (Held back only as hard as would stop it, a car creeping down a slope backwards crept
        // on for good at full throttle.) Not driven, it rolls against itself a little, and is braked.
        if drive != 0.0 { drive } else { held(roll, (0.015 + brake) * most) }
    } else {
        // A leg walks as it is driven, and holds where it is not.
        if drive != 0.0 { drive + held(roll, 0.2 * press) } else { held(roll, most) }
    };
    let mut fs = held(side, most);
    // Within its grip, along and across together.
    let total = (fl * fl + fs * fs).sqrt();
    if total > most && total > 0.0 {
        fl *= most / total;
        fs *= most / total;
    }
    add(add(scale(c.normal, press), scale(roll, fl)), scale(side, fs))
}

/// The power that reaches each part (watts), driven as `inputs` ask: each motor's power shared among
/// the parts it drives that are asked to work; a part no motor drives, by `muscle` (whoever works
/// the element, watts in the world; nought if no one does), shared among such parts asked to work.
/// In the element's own frame (`in_proportion`): a motor's power as it was made, whoever works it
/// as strong as they are for its size (`scale⁵` less in its frame than in the world).
pub fn power_to(parts: &Parts, inputs: &[PartInput], muscle: f32, scale: f32) -> Vec<f32> {
    let asked = |k: usize| inputs.iter().any(|i| i.part as usize == k && i.throttle != 0.0);
    let n = parts.parts.len();
    let mut out = vec![0.0f32; n];
    for m in parts.parts.iter().filter(|m| m.kind == PartKind::Motor) {
        let driven: Vec<usize> = (0..n.min(32)).filter(|&k| m.drives >> k & 1 == 1 && asked(k)).collect();
        for &k in &driven {
            out[k] += m.power / driven.len() as f32;
        }
    }
    let by_hand: Vec<usize> = (0..n).filter(|&k| parts.parts[k].kind.is_driven() && parts.motors_of(k).next().is_none() && asked(k)).collect();
    let own = muscle / (scale * scale * scale * scale * scale);
    for &k in &by_hand {
        out[k] += own / by_hand.len() as f32;
    }
    out
}

/// The rule book's strengths as a body `scale` times its size meets them: everything in proportion,
/// as a player's body is (`body`): gravity and the wind `scale` times as strong, so a body moves
/// through its own world as one its size made at a person's moves through ours. Its springs
/// (`WHEEL_REST`, `REST_DEPTH`) then ring as fast at every size, and its steps (`STEPS_PER_TICK`)
/// hold them at every size as at a person's; under the world's whole gravity, a body a hundredth
/// the size rang ten times as fast, its steps overshot, and it threw itself over (played by hand,
/// 2026-12-12: a tiny car placed on the sand came to rest upside down, a tiny rowboat in a tiny
/// lake on its side, neither ever still). What its parts push is reckoned in its own frame (`live::vehicles`), then
/// brought to the world's (`scale⁴`).
pub fn in_proportion(strengths: Strengths, scale: f32) -> Strengths {
    Strengths { gravity: strengths.gravity * scale, wind: strengths.wind.map(|w| w * scale), ..strengths }
}

/// One step `h` of a body of `mass` kg and `inertia` (about its own axes) under `pushes` (gravity in
/// them): its velocity and spin first, then where it is (semi-implicit Euler), its turn kept a unit.
pub fn integrate(state: State, pushes: &Pushes, mass: f32, inertia: [f32; 3], h: f32) -> State {
    let v = add(state.v, scale(pushes.force, h / mass.most(1e-18)));
    // Turned into its own axes, divided by its inertia there, turned back.
    let local_t = quat_rotate(quat_conj(state.rot), pushes.torque);
    let dw_local = [0, 1, 2].map(|a| local_t[a] / inertia[a].most(1e-24) * h);
    let mut w = add(state.w, quat_rotate(state.rot, dw_local));
    // A little spin is lost to what it turns in (bearings, the air close about it).
    w = scale(w, 1.0 / (1.0 + 0.3 * h));
    going(State { v, w, ..state }, h)
}

/// A body in `state` after `h` seconds, as it goes and turns.
pub fn going(state: State, h: f32) -> State {
    let State { com, rot, v, w } = state;
    let dq = quat_mul([w[0], w[1], w[2], 0.0], rot);
    State { com: add(com, scale(v, h)), rot: quat_normalize([0, 1, 2, 3].map(|i| rot[i] + 0.5 * h * dq[i])), v, w }
}

/// Its energy: moving, turning, and its height (joules), under gravity `g`.
pub fn energy(state: &State, mass: f32, inertia: [f32; 3], g: f32) -> f32 {
    let wl = quat_rotate(quat_conj(state.rot), state.w);
    0.5 * mass * dot(state.v, state.v) + 0.5 * (inertia[0] * wl[0] * wl[0] + inertia[1] * wl[1] * wl[1] + inertia[2] * wl[2] * wl[2]) + mass * g * state.com[1]
}

/// Whether the rule book lets a part do anything: wings and rotors lift only where lift is not
/// nought ("no flying here").
pub fn may_work(kind: PartKind, strengths: &Strengths) -> bool {
    !matches!(kind, PartKind::Wing | PartKind::Rotor) || strengths.lift > 0.0
}

pub(crate) fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

pub(crate) fn unit(a: [f32; 3]) -> [f32; 3] {
    let l = len(a);
    if l > 1e-9 { scale(a, 1.0 / l) } else { [0.0, 1.0, 0.0] }
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    len(sub(a, b))
}

/// Two directions across `axis` (unit), each across the other.
pub(crate) fn across(axis: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let other = if axis[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = unit(cross(axis, other));
    let v = cross(axis, u);
    // `u` up-ish first, so the upper half of a rim is where `u` is positive.
    (scale(v, -1.0), u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_propeller_made_for_water_pushes_next_to_nothing_in_air() {
        let water = thrust(2000.0, 1.0, 0.07, WATER_DENSITY, 0.0);
        let air = thrust(2000.0, 1.0, 0.07, AIR_DENSITY, 0.0);
        assert!(water > 9.0 * air, "{water} in water, {air} in air");
        assert_eq!(thrust(2000.0, 0.0, 0.07, WATER_DENSITY, 0.0), 0.0);
        assert_eq!(thrust(2000.0, 1.0, 0.07, 0.0, 0.0), 0.0, "nothing in a solid");
    }

    #[test]
    fn a_wing_lifts_only_moving() {
        let up = [0.0, 1.0, 0.0];
        let chord = [0.0, 0.0, -1.0];
        assert_eq!(wing_push(up, chord, 10.0, AIR_DENSITY, [0.0; 3], 0.0, 1.0), [0.0; 3]);
        let f = wing_push(up, chord, 10.0, AIR_DENSITY, [0.0, -1.0, -20.0], 0.0, 1.0);
        assert!(f[1] > 100.0 && f[2] > 0.0, "{f:?}: lifts, and is held back");
        // Where the rule book gives no lift, only drag is left (sinking, a little of it upward).
        let none = wing_push(up, chord, 10.0, AIR_DENSITY, [0.0, -1.0, -20.0], 0.0, 0.0);
        assert!(none[1] < 0.05 * f[1], "{none:?}: no lift where the rule book gives none");
    }

    /// Driven against the way it creeps, a wheel does not only hold it: it turns it back.
    #[test]
    fn a_wheel_driven_against_the_way_it_rolls_sends_it_back() {
        let c = Contact { depth: 0.01, normal: [0.0, 1.0, 0.0], point: [0.0; 3], grip: 0.5 };
        for back in [1e-4, 5e-3, 3.0] {
            let f = wheel_push(&c, [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, back], 1e5, 0.0, |_| 100.0, 0.01, 300.0, 0.0, true, [0.0, -9.81, 0.0]);
            assert!((f[2] + 300.0).abs() < 1e-2, "rolling back at {back} m/s: {f:?}");
        }
    }

    #[test]
    fn a_wheel_pushes_no_more_than_its_grip() {
        let c = Contact { depth: 0.01, normal: [0.0, 1.0, 0.0], point: [0.0; 3], grip: 0.5 };
        let f = wheel_push(&c, [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0; 3], 1e5, 0.0, |_| 100.0, 0.01, 1e6, 0.0, true, [0.0, -9.81, 0.0]);
        let along = (f[0] * f[0] + f[2] * f[2]).sqrt();
        assert!((f[1] - 1000.0).abs() < 1e-2 && along <= 0.5 * f[1] + 1e-2, "{f:?}");
        let off = Contact { depth: -0.01, ..c };
        assert_eq!(wheel_push(&off, [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0; 3], 1e5, 0.0, |_| 100.0, 0.01, 1e6, 0.0, true, [0.0, -9.81, 0.0]), [0.0; 3]);
    }

    #[test]
    fn a_wheel_on_its_side_stops_half_its_share_not_all_of_it() {
        // Axle parallel to the ground normal: the wheel slides on its side. Passing `share = 2 * 0.75 * m_eff`
        // (as `live::vehicles` does to match `0.5 *` in `pull`), the sideways drag must not exceed `0.75 * m_eff * v / h`.
        let c = Contact { depth: 0.05, normal: [0.0, 1.0, 0.0], point: [0.0; 3], grip: 10.0 };
        let m_eff = 20.0f32;
        let h = 0.01f32;
        let v = [1.0, 0.0, 0.0];
        let f = wheel_push(&c, [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], v, 1e6, 0.0, |_| 2.0 * 0.75 * m_eff, h, 0.0, 0.0, true, [0.0, -9.81, 0.0]);
        let expected = -0.75 * m_eff * v[0] / h;
        assert!((f[0] - expected).abs() < 1e-2, "sideways drag {} != expected {expected}", f[0]);
    }

    #[test]
    fn build_and_integrate_stay_in_proportion_at_tiny_scale() {
        // A light boat (~80 kg, ~0.12 m³ at person scale) built at s = 1.0 vs s = 0.01 must scale
        // mass as s³, inertia as s⁵, frontal as s², and integrate identical relative trajectories.
        let parts = Parts {
            parts: vec![PartSpec {
                kind: PartKind::Hull,
                at: [0.0, 0.3, 0.0],
                axis: [0.0, 0.0, -1.0],
                size: [0.6, 0.3, 1.5],
                mass: 0.0,
                power: 0.0,
                drives: 0,
                steers: 0.0,
                brakes: false,
            }],
        };
        let solid = vec![[-0.5, 0.0, -1.0], [0.5, 0.0, -1.0], [-0.5, 0.5, 1.0], [0.5, 0.5, 1.0]];
        let (lo, hi) = ([-0.5, 0.0, -1.0], [0.5, 0.5, 1.0]);
        let s = 0.01f32;
        let full = build(&parts, 1.0, &solid, [0.0, 0.25, 0.0], lo, hi, 0.12, 80.0, &|_| false);
        let tiny = build(&parts, s, &solid, [0.0, 0.25, 0.0], lo, hi, 0.12, 80.0 * s * s * s, &|_| false);
        let s2 = s * s;
        let s3 = s2 * s;
        let s4 = s2 * s2;
        let s5 = s4 * s;
        assert!((tiny.mass / (full.mass * s3) - 1.0).abs() < 1e-4, "mass {} vs {}", tiny.mass, full.mass * s3);
        for a in 0..3 {
            assert!((tiny.inertia[a] / (full.inertia[a] * s5) - 1.0).abs() < 1e-4, "inertia[{a}] {} vs {}", tiny.inertia[a], full.inertia[a] * s5);
        }
        assert!((tiny.frontal / (full.frontal * s2) - 1.0).abs() < 1e-4, "frontal {} vs {}", tiny.frontal, full.frontal * s2);
        // Step both with scaled force (s⁴) and torque (s⁵): position scales as s, spin is invariant.
        let s_full = State { com: [0.0, 1.0, 0.0], rot: [0.0, 0.0, 0.0, 1.0], v: [2.0, 0.0, 0.0], w: [0.0, 0.5, 0.0] };
        let s_tiny = State { com: [0.0, s, 0.0], rot: [0.0, 0.0, 0.0, 1.0], v: [2.0 * s, 0.0, 0.0], w: [0.0, 0.5, 0.0] };
        let p_full = Pushes { force: [100.0, -full.mass * 9.81, 0.0], torque: [0.0, 10.0, 5.0], parts: 0.0, medium: 0.0 };
        let p_tiny = Pushes { force: p_full.force.map(|c| c * s4), torque: p_full.torque.map(|c| c * s5), parts: 0.0, medium: 0.0 };
        let n_full = integrate(s_full, &p_full, full.mass, full.inertia, 1.0 / 240.0);
        let n_tiny = integrate(s_tiny, &p_tiny, tiny.mass, tiny.inertia, 1.0 / 240.0);
        for a in 0..3 {
            assert!((n_tiny.com[a] - n_full.com[a] * s).abs() < 1e-6, "com[{a}]");
            assert!((n_tiny.v[a] - n_full.v[a] * s).abs() < 1e-6, "v[{a}]");
            assert!((n_tiny.w[a] - n_full.w[a]).abs() < 1e-4, "w[{a}]: {} vs {}", n_tiny.w[a], n_full.w[a]);
        }
    }
}
