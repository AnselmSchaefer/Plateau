//! Physics from parts (`WORLD_PLAN.md`, phase N): an element declares what physical parts it is
//! made of (`parts()` in `plateau:region@0.5.0`), each working only in its medium, and the engine
//! computes all forces and torques from those parts, gravity, buoyancy, contact, drag, and the
//! area's `PhysicsRules`. No rule is written about cars, boats, or planes; what a vehicle can and
//! cannot do follows from its parts alone.
//!
//! Only IEEE arithmetic and `crate::math` (zero platform libm calls): bit-exact on every machine.

use serde::{Deserialize, Serialize};
use wasmtime::bail;

use crate::body::GRAVITY;
use crate::compose::{PlacementTransform, quat_rotate};
use crate::cut::ObjectPhysics;
use crate::physics::{AIR_DENSITY, WATER_DENSITY, material_props};
use crate::rules::PhysicsRules;
use crate::{Material, Result, math};

/// Maximum number of physical parts one element may declare (matches `MotorPart::drives` u32 mask).
pub const MOST_PARTS: usize = 32;
/// Fixed integration timestep for rigid-body vehicle physics (60 Hz, matching `TICK_HZ`).
pub const VEHICLE_DT: f32 = 1.0 / 60.0;
/// Maximum number of substeps executed in a single `Action::StepBodies` or `Action::Work`.
pub const MAX_VEHICLE_STEPS: u32 = 16;
/// Deterministic query budget for vehicle stepping per action (like `SETTLE_BUDGET`).
pub const VEHICLE_BUDGET: usize = 4096;
/// Maximum linear speed (m/s) and angular speed (rad/s) clamped on rigid bodies to prevent tunneling.
pub const MAX_SPEED: f32 = 55.0;
pub const MAX_ANG_SPEED: f32 = 5.0;

const PI: f32 = std::f32::consts::PI;

/// Fluid medium a propeller works in (`plateau:region@0.5.0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Medium {
    Air,
    Water,
}

/// A wheel: pushes only where its bottom touches solid ground, as far as material grip allows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelPart {
    pub at: [f32; 3],
    pub radius: f32,
    pub driven: bool,
    pub steered: bool,
    pub braked: bool,
    pub max_steer: f32,
}

/// A buoyant hull cavity: what it displaces in water floats the element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HullPart {
    pub at: [f32; 3],
    pub volume: f32,
    pub drag: f32,
}

/// An oar or paddle blade: pushes along `dir` only when submerged in water.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaddlePart {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub area: f32,
}

/// A propeller: pushes along `dir` only in its `medium` (`Water` or `Air`), powered by a motor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropellerPart {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub radius: f32,
    pub medium: Medium,
}

/// A wing or aerodynamic surface: lifts along `normal` only when moving through air (or cloud/mist).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WingPart {
    pub at: [f32; 3],
    pub normal: [f32; 3],
    pub area: f32,
    pub lift: f32,
}

/// A lifting rotor: pushes along `dir` only in air (or cloud/mist), powered by a motor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RotorPart {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub radius: f32,
}

/// A wind sail: catches the world's wind in air; `effort` trims its angle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SailPart {
    pub at: [f32; 3],
    pub normal: [f32; 3],
    pub area: f32,
}

/// A mechanical leg: pushes along solid ground only when touching it, capped by grip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegPart {
    pub at: [f32; 3],
    pub length: f32,
    pub force: f32,
}

/// A jet thruster: pushes along `dir` in air (not submerged in water).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JetPart {
    pub at: [f32; 3],
    pub dir: [f32; 3],
    pub thrust: f32,
}

/// A motor: feeds mechanical power (watts at scale 1) to parts in `drives` (`0` = all driven parts).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotorPart {
    pub power: f32,
    pub drives: u32,
}

/// One physical part declared by an element (`parts()` in `plateau:region@0.5.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Wheel(WheelPart),
    Hull(HullPart),
    Paddle(PaddlePart),
    Propeller(PropellerPart),
    Wing(WingPart),
    Rotor(RotorPart),
    Sail(SailPart),
    Leg(LegPart),
    Jet(JetPart),
    Motor(MotorPart),
}

impl Part {
    /// Local anchor point of this part (or origin for a motor).
    pub fn at(&self) -> [f32; 3] {
        match *self {
            Part::Wheel(w) => w.at,
            Part::Hull(h) => h.at,
            Part::Paddle(p) => p.at,
            Part::Propeller(p) => p.at,
            Part::Wing(w) => w.at,
            Part::Rotor(r) => r.at,
            Part::Sail(s) => s.at,
            Part::Leg(l) => l.at,
            Part::Jet(j) => j.at,
            Part::Motor(_) => [0.0; 3],
        }
    }

    /// Whether this part draws mechanical power from a `Motor`.
    pub fn is_motor_driven(&self) -> bool {
        matches!(self, Part::Wheel(w) if w.driven) || matches!(self, Part::Propeller(_) | Part::Rotor(_))
    }

    /// Whether a motor with bitmask `drives` feeds part index `idx`.
    pub fn motor_feeds(drives: u32, idx: usize, part: &Part) -> bool {
        if !part.is_motor_driven() {
            return false;
        }
        drives == 0 || (idx < 32 && ((drives >> idx) & 1 == 1))
    }
}

/// Bounded control input directed to one declared part (`Command::Drive`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartInput {
    pub part: u32,
    pub effort: f32,
    pub steer: f32,
    pub brake: f32,
}

impl PartInput {
    pub fn clamped(self) -> PartInput {
        PartInput {
            part: self.part,
            effort: if self.effort.is_finite() { self.effort.clamp(-1.0, 1.0) } else { 0.0 },
            steer: if self.steer.is_finite() { self.steer.clamp(-1.0, 1.0) } else { 0.0 },
            brake: if self.brake.is_finite() { self.brake.clamp(0.0, 1.0) } else { 0.0 },
        }
    }
}

/// Validates a module's declared parts on load: bounded count, finite coordinates and sizes,
/// non-zero directions/normals, and sane physical caps.
pub fn check_parts(parts: &[Part]) -> Result<()> {
    if parts.len() > MOST_PARTS {
        bail!("an element declares {} parts, at most {MOST_PARTS}", parts.len());
    }
    let pt = |p: [f32; 3]| p.iter().all(|c| c.is_finite() && c.abs() <= 64.0);
    let dir = |d: [f32; 3]| d.iter().all(|c| c.is_finite()) && len3(d) > 1e-4;
    for (i, part) in parts.iter().enumerate() {
        match *part {
            Part::Wheel(w) => {
                if !pt(w.at) || !(w.radius.is_finite() && w.radius >= 0.01 && w.radius <= 8.0) || !(w.max_steer.is_finite() && (0.0..=0.85).contains(&w.max_steer)) {
                    bail!("part #{i} (wheel) is out of range: at={:?} radius={} max_steer={}", w.at, w.radius, w.max_steer);
                }
            }
            Part::Hull(h) => {
                if !pt(h.at) || !(h.volume.is_finite() && h.volume >= 0.001 && h.volume <= 256.0) || !(h.drag.is_finite() && (0.1..=4.0).contains(&h.drag)) {
                    bail!("part #{i} (hull) is out of range: at={:?} volume={} drag={}", h.at, h.volume, h.drag);
                }
            }
            Part::Paddle(p) => {
                if !pt(p.at) || !dir(p.dir) || !(p.area.is_finite() && p.area >= 0.001 && p.area <= 16.0) {
                    bail!("part #{i} (paddle) is out of range: at={:?} dir={:?} area={}", p.at, p.dir, p.area);
                }
            }
            Part::Propeller(p) => {
                if !pt(p.at) || !dir(p.dir) || !(p.radius.is_finite() && p.radius >= 0.01 && p.radius <= 8.0) {
                    bail!("part #{i} (propeller) is out of range: at={:?} dir={:?} radius={}", p.at, p.dir, p.radius);
                }
            }
            Part::Wing(w) => {
                if !pt(w.at) || !dir(w.normal) || !(w.area.is_finite() && w.area >= 0.001 && w.area <= 64.0) || !(w.lift.is_finite() && (0.1..=2.0).contains(&w.lift)) {
                    bail!("part #{i} (wing) is out of range: at={:?} normal={:?} area={} lift={}", w.at, w.normal, w.area, w.lift);
                }
            }
            Part::Rotor(r) => {
                if !pt(r.at) || !dir(r.dir) || !(r.radius.is_finite() && r.radius >= 0.02 && r.radius <= 12.0) {
                    bail!("part #{i} (rotor) is out of range: at={:?} dir={:?} radius={}", r.at, r.dir, r.radius);
                }
            }
            Part::Sail(s) => {
                if !pt(s.at) || !dir(s.normal) || !(s.area.is_finite() && s.area >= 0.01 && s.area <= 64.0) {
                    bail!("part #{i} (sail) is out of range: at={:?} normal={:?} area={}", s.at, s.normal, s.area);
                }
            }
            Part::Leg(l) => {
                if !pt(l.at) || !(l.length.is_finite() && l.length >= 0.05 && l.length <= 8.0) || !(l.force.is_finite() && (0.0..=200_000.0).contains(&l.force)) {
                    bail!("part #{i} (leg) is out of range: at={:?} length={} force={}", l.at, l.length, l.force);
                }
            }
            Part::Jet(j) => {
                if !pt(j.at) || !dir(j.dir) || !(j.thrust.is_finite() && (0.0..=200_000.0).contains(&j.thrust)) {
                    bail!("part #{i} (jet) is out of range: at={:?} dir={:?} thrust={}", j.at, j.dir, j.thrust);
                }
            }
            Part::Motor(m) => {
                if !(m.power.is_finite() && (0.0..=200_000.0).contains(&m.power)) {
                    bail!("part #{i} (motor) is out of range: power={}", m.power);
                }
            }
        }
    }
    Ok(())
}

/// Persistent rigid-body dynamic state for a placed element with `parts()`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RigidBody {
    /// Linear velocity in world m/s.
    pub vel: [f32; 3],
    /// Angular velocity in world rad/s.
    pub ang_vel: [f32; 3],
    /// Whether this body is actively stepping (moving, airborne, or under active forces).
    pub awake: bool,
}

impl RigidBody {
    pub fn is_at_rest(&self) -> bool {
        !self.awake && len3(self.vel) < 1e-5 && len3(self.ang_vel) < 1e-5
    }

    pub fn format_record(&self, id: u32) -> String {
        format!(
            "body {} vel {} {} {} ang {} {} {} awake {}",
            id, self.vel[0], self.vel[1], self.vel[2], self.ang_vel[0], self.ang_vel[1], self.ang_vel[2], self.awake as u8
        )
    }

    pub fn parse_record(line: &str, line_no: usize) -> Result<(u32, RigidBody)> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.len() != 12 || tok[0] != "body" || tok[2] != "vel" || tok[6] != "ang" || tok[10] != "awake" {
            bail!("line {line_no}: malformed body record `{line}`");
        }
        let id: u32 = tok[1].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad body id: {e}"))?;
        let pf = |i: usize| -> Result<f32> {
            let v: f32 = tok[i].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad float: {e}"))?;
            if !v.is_finite() {
                bail!("line {line_no}: non-finite body velocity");
            }
            Ok(v)
        };
        let vel = [pf(3)?, pf(4)?, pf(5)?];
        let ang_vel = [pf(7)?, pf(8)?, pf(9)?];
        let awake = match tok[11] {
            "0" => false,
            "1" => true,
            other => bail!("line {line_no}: bad body awake flag `{other}`"),
        };
        Ok((id, RigidBody { vel, ang_vel, awake }))
    }
}

/// What medium and ground contact one part probe sees in the world.
#[derive(Clone, Copy, Debug)]
pub struct PartProbe {
    /// World position of the part anchor.
    pub world_pos: [f32; 3],
    /// Whether the part is submerged in water (or at the waterline for paddles/props).
    pub in_water: bool,
    /// Water surface height at this horizontal position, if water is present.
    pub water_y: Option<f32>,
    /// Air/cloud/mist density (kg/m³) when not in water.
    pub air_density: f32,
    /// Air/cloud/mist drag multiplier when not in water (`1.0` clear air, `1.35` cloud, `1.15` mist).
    pub air_drag: f32,
    /// Non-solid medium material if inside `Cloud` or `Mist`.
    pub air_material: Option<Material>,
    /// Solid ground contact directly below a wheel or leg: `(ground_y, surface_normal, material)`.
    pub ground: Option<(f32, [f32; 3], Material)>,
}

impl Default for PartProbe {
    fn default() -> Self {
        PartProbe {
            world_pos: [0.0; 3],
            in_water: false,
            water_y: None,
            air_density: AIR_DENSITY,
            air_drag: 1.0,
            air_material: None,
            ground: None,
        }
    }
}

/// Output of one deterministic force evaluation over all parts of an element.
#[derive(Clone, Debug, Default)]
pub struct StepForces {
    pub force: [f32; 3],
    pub torque: [f32; 3],
    /// Total mass (element + aboard sitters/pack), kg.
    pub mass: f32,
    /// Diagonal principal inertia in world approximation `[Ix, Iy, Iz]` (kg·m²).
    pub inertia: [f32; 3],
    /// Number of wheels/legs currently touching solid ground.
    pub grounded_contacts: usize,
    /// Average ground normal of touching wheels/legs.
    pub ground_normal: [f32; 3],
    /// Fraction `[0, 1]` of the body submerged in water.
    pub submerged: f32,
    /// Water surface height if submerged.
    pub water_y: Option<f32>,
    /// Total upward aerodynamic lift (N) generated by wings/rotors.
    pub aero_lift: f32,
    /// Number of parts that produced non-zero propulsion/lift force in their medium this step.
    pub working_parts: usize,
    /// Whether any part is currently inside a `Cloud` or `Mist` volume.
    pub in_cloud_or_mist: Option<Material>,
}

/// Computes all forces and torques on an element from its declared `parts`, current `body` velocity,
/// world `probes` (one per part, plus `center_probe` at the element's center of mass), `phys`,
/// `tf`, `aboard_kg`, `inputs` (one per part), and the area's `rules`.
#[allow(clippy::too_many_arguments)]
pub fn compute_part_forces(
    parts: &[Part],
    inputs: &[PartInput],
    probes: &[PartProbe],
    center_probe: &PartProbe,
    phys: &ObjectPhysics,
    tf: PlacementTransform,
    body: &RigidBody,
    aboard_kg: f32,
    rules: &PhysicsRules,
) -> StepForces {
    let s = tf.scale.max(1e-4);
    let s2 = s * s;
    let s3 = s2 * s;
    let mass = (phys.world_mass_kg + aboard_kg).max(0.05 * s3);
    let g = GRAVITY * rules.gravity;

    // Bounding extents in element-local space scaled to world.
    let wx = ((phys.local_hi[0] - phys.local_lo[0]) * s).max(0.1 * s);
    let wy = ((phys.local_hi[1] - phys.local_lo[1]) * s).max(0.1 * s);
    let wz = ((phys.local_hi[2] - phys.local_lo[2]) * s).max(0.1 * s);
    let span = wx.max(wy).max(wz);
    let aabb_vol = wx * wy * wz;
    let min_i = 0.08 * mass * span * span;
    let inertia = [
        (mass * (wy * wy + wz * wz) / 12.0).max(min_i),
        (mass * (wx * wx + wz * wz) / 12.0).max(min_i),
        (mass * (wx * wx + wy * wy) / 12.0).max(min_i),
    ];

    let com = tf.local_to_world_point(phys.local_center);
    let (min_y_off, max_y_off) = phys.rotated_y_extents(tf.rot, s);
    let bottom_y = tf.pos[1] + min_y_off;
    let body_h = (max_y_off - min_y_off).max(0.05 * s);

    let mut out = StepForces {
        force: [0.0, -mass * g, 0.0], // Gravity
        torque: [0.0; 3],
        mass,
        inertia,
        grounded_contacts: 0,
        ground_normal: [0.0, 1.0, 0.0],
        submerged: 0.0,
        water_y: center_probe.water_y,
        aero_lift: 0.0,
        working_parts: 0,
        in_cloud_or_mist: center_probe.air_material,
    };

    // Helper: lookup clamped input for part index `i`.
    let input_of = |idx: usize| -> PartInput {
        inputs
            .iter()
            .rev()
            .find(|inp| inp.part as usize == idx)
            .copied()
            .unwrap_or_default()
            .clamped()
    };

    // 1. Count grounded wheels & legs, and detect cloud/mist immersion.
    let mut normal_sum = [0.0f32; 3];
    for (i, part) in parts.iter().enumerate() {
        let pr = probes.get(i).copied().unwrap_or(*center_probe);
        if out.in_cloud_or_mist.is_none() && pr.air_material.is_some() {
            out.in_cloud_or_mist = pr.air_material;
        }
        match part {
            Part::Wheel(_) | Part::Leg(_) => {
                if let Some((_, n, mat)) = pr.ground
                    && material_props(mat).solid
                    && n[1] >= 0.55
                {
                    out.grounded_contacts += 1;
                    for a in 0..3 {
                        normal_sum[a] += n[a];
                    }
                }
            }
            _ => {}
        }
    }
    if out.grounded_contacts > 0 {
        out.ground_normal = normalize3(normal_sum, [0.0, 1.0, 0.0]);
    }
    let is_grounded = out.grounded_contacts > 0;

    // 2. Buoyancy & hydrodynamic drag (from declared `Hull` parts, or the solid body volume itself).
    let hull_indices: Vec<usize> = parts.iter().enumerate().filter_map(|(i, p)| matches!(p, Part::Hull(_)).then_some(i)).collect();
    if !hull_indices.is_empty() {
        let raw_vol: f32 = hull_indices
            .iter()
            .map(|&i| match parts[i] {
                Part::Hull(h) => h.volume * s3,
                _ => 0.0,
            })
            .sum();
        let cap_vol = (aabb_vol * 0.85).max(phys.local_volume_m3 * s3);
        let vol_scale = if raw_vol > cap_vol && raw_vol > 1e-9 { cap_vol / raw_vol } else { 1.0 };
        let mut max_sub = 0.0f32;
        let mut avg_drag = 0.0f32;
        for &i in &hull_indices {
            let Part::Hull(h) = parts[i] else { continue };
            let pr = probes.get(i).copied().unwrap_or(*center_probe);
            if let Some(wy_surf) = pr.water_y {
                out.water_y = Some(out.water_y.map_or(wy_surf, |w| w.max(wy_surf)));
                let sub = ((wy_surf - bottom_y) / body_h).clamp(0.0, 1.0);
                if sub > 0.0 {
                    max_sub = max_sub.max(sub);
                    avg_drag += h.drag;
                    let v_disp = h.volume * s3 * vol_scale * sub;
                    let f_buoy = [0.0, WATER_DENSITY * v_disp * g, 0.0];
                    add_force_at(&mut out, f_buoy, pr.world_pos, com);
                }
            }
        }
        out.submerged = max_sub;
        if max_sub > 0.0 {
            let drag_factor = (avg_drag / hull_indices.len() as f32).clamp(0.1, 4.0);
            apply_water_drag(&mut out, tf, body, wx, wy, wz, mass, max_sub, drag_factor);
        }
    } else if let Some(wy_surf) = center_probe.water_y {
        // No declared hull: the element's own solid volume displaces water (stone sinks, wood floats).
        let sub = ((wy_surf - bottom_y) / body_h).clamp(0.0, 1.0);
        out.submerged = sub;
        if sub > 0.0 {
            let v_disp = phys.local_volume_m3 * s3 * sub;
            out.force[1] += WATER_DENSITY * v_disp * g;
            apply_water_drag(&mut out, tf, body, wx, wy, wz, mass, sub, 1.8);
        }
    }

    // 3. Determine which motor-driven parts are currently in their working medium so motors feed
    //    their power into loaded parts (e.g. amphibious car feeds wheels on land, water prop in water).
    let mut part_in_medium = vec![false; parts.len()];
    for (i, part) in parts.iter().enumerate() {
        let pr = probes.get(i).copied().unwrap_or(*center_probe);
        part_in_medium[i] = match *part {
            Part::Wheel(w) => w.driven && pr.ground.is_some_and(|(_, n, m)| material_props(m).solid && n[1] >= 0.55),
            Part::Propeller(p) => match p.medium {
                Medium::Water => pr.in_water,
                Medium::Air => !pr.in_water,
            },
            Part::Rotor(_) => !pr.in_water && rules.allow_flight,
            _ => false,
        };
    }

    // Distribute signed mechanical power (watts) from each motor to the active driven parts it feeds.
    let mut part_power = vec![0.0f32; parts.len()];
    for (mi, part) in parts.iter().enumerate() {
        let Part::Motor(motor) = *part else { continue };
        let throttle = input_of(mi).effort;
        if throttle.abs() <= 1e-5 {
            continue;
        }
        let active: Vec<usize> = (0..parts.len())
            .filter(|&j| Part::motor_feeds(motor.drives, j, &parts[j]) && part_in_medium[j])
            .collect();
        if active.is_empty() {
            continue;
        }
        let share = (motor.power * s3 * throttle) / active.len() as f32;
        for j in active {
            let local_eff = input_of(j).effort;
            let p_j = if local_eff.abs() > 1e-4 { share.abs() * local_eff } else { share };
            part_power[j] += p_j;
        }
    }

    // 4. Evaluate every non-hull, non-motor part strictly in its medium.
    let grounded_n = out.grounded_contacts.max(1) as f32;
    let wind = rules.wind;
    let air_rho_center = center_probe.air_density;
    let air_drag_center = center_probe.air_drag;

    for (i, part) in parts.iter().enumerate() {
        let pr = probes.get(i).copied().unwrap_or(*center_probe);
        let inp = input_of(i);
        let r_arm = sub3(pr.world_pos, com);
        let v_pt = add3(body.vel, cross3(body.ang_vel, r_arm));

        match *part {
            Part::Wheel(w) => {
                // Wheels work ONLY when touching solid ground with traversable slope (`n.y >= 0.55`).
                let Some((_, n, mat)) = pr.ground else { continue };
                let props = material_props(mat);
                if !props.solid || n[1] < 0.55 {
                    continue;
                }
                let mu = (props.grip * rules.grip).clamp(0.05, 3.0);
                // Normal load on this wheel: downward gravitational force not already supported by water buoyancy!
                let net_weight = (-out.force[1]).max(0.0).min(mass * g);
                let normal_load = (net_weight * n[1]) / grounded_n;
                if normal_load <= 1e-4 {
                    continue;
                }
                let max_trac = mu * normal_load;

                let steer = if w.steered { inp.steer * w.max_steer } else { 0.0 };
                let local_fwd = [-math::sin(steer), 0.0, -math::cos(steer)];
                let raw_fwd = tf.local_to_world_dir(local_fwd);
                // Project wheel heading onto the ground tangent plane.
                let wf = normalize3(sub3(raw_fwd, scale3(n, dot3(raw_fwd, n))), [0.0, 0.0, -1.0]);
                let wr = normalize3(cross3(wf, n), [1.0, 0.0, 0.0]);

                let v_fwd = dot3(v_pt, wf);
                let v_lat = dot3(v_pt, wr);
                let m_w = mass / grounded_n;

                let mut f_long = 0.0f32;
                if w.driven && part_power[i].abs() > 1e-4 {
                    let denom = v_fwd.abs().max(2.0 * s);
                    f_long += part_power[i] / denom;
                    out.working_parts += 1;
                }
                // Gentle rolling resistance.
                if v_fwd.abs() > 1e-3 {
                    let roll = 0.025 * normal_load * (v_fwd / v_fwd.abs().max(0.25));
                    f_long -= roll;
                }
                // Braking force (never reverses velocity in one step).
                if w.braked && inp.brake > 1e-4 && v_fwd.abs() > 1e-4 {
                    let stop_f = (v_fwd * m_w / VEHICLE_DT) * 0.5;
                    let max_b = inp.brake * max_trac;
                    f_long -= stop_f.clamp(-max_b, max_b);
                }

                // Lateral tire grip (resists sideways skidding; creates steering yaw torque on steered wheels!).
                let f_lat = (-v_lat * (m_w / VEHICLE_DT) * 0.35).clamp(-max_trac, max_trac);

                // Traction circle limit (`sqrt(f_long² + f_lat²) <= mu * N`).
                let mag = (f_long * f_long + f_lat * f_lat).sqrt();
                let (f_long, f_lat) = if mag > max_trac && mag > 1e-6 {
                    let k = max_trac / mag;
                    (f_long * k, f_lat * k)
                } else {
                    (f_long, f_lat)
                };

                let f_wheel = add3(scale3(wf, f_long), scale3(wr, f_lat));
                add_force_at(&mut out, f_wheel, pr.world_pos, com);
            }

            Part::Paddle(p) => {
                // Paddles work ONLY when in water!
                if !pr.in_water {
                    continue;
                }
                if inp.effort.abs() <= 1e-4 {
                    continue;
                }
                let d_w = normalize3(tf.local_to_world_dir(p.dir), [0.0, 0.0, -1.0]);
                let area_w = p.area * s2;
                let v_blade = inp.effort * 3.8 * s.sqrt();
                let v_rel = v_blade - dot3(v_pt, d_w);
                let cap = 2400.0 * area_w;
                let f_mag = (0.5 * WATER_DENSITY * area_w * 1.6 * v_rel * v_rel.abs()).clamp(-cap, cap);
                if f_mag.abs() > 1e-3 {
                    out.working_parts += 1;
                    add_force_at(&mut out, scale3(d_w, f_mag), pr.world_pos, com);
                }
            }

            Part::Propeller(p) => {
                let in_right_medium = match p.medium {
                    Medium::Water => pr.in_water,
                    Medium::Air => !pr.in_water,
                };
                if !in_right_medium {
                    continue;
                }
                // Air propeller cannot sustain flight in a no-flying zone once airborne.
                if p.medium == Medium::Air && !rules.allow_flight && !is_grounded {
                    continue;
                }
                let power = part_power[i];
                if power.abs() <= 1e-4 {
                    continue;
                }
                let rho = match p.medium {
                    Medium::Water => WATER_DENSITY,
                    Medium::Air => pr.air_density,
                };
                let area_w = PI * (p.radius * s) * (p.radius * s);
                // Optional steerable thrust vectoring (like an outboard motor) around local +y:
                // `+steer` (left turn) angles stern thrust toward +x so the stern swings right and nose turns left.
                let vec_angle = inp.steer * 0.65;
                let local_dir = if vec_angle.abs() > 1e-4 {
                    let (sa, ca) = (math::sin(vec_angle), math::cos(vec_angle));
                    [p.dir[0] * ca - p.dir[2] * sa, p.dir[1], p.dir[0] * sa + p.dir[2] * ca]
                } else {
                    p.dir
                };
                let d_w = normalize3(tf.local_to_world_dir(local_dir), [0.0, 0.0, -1.0]);
                let v_med = match p.medium {
                    Medium::Water => v_pt,
                    Medium::Air => sub3(v_pt, wind),
                };
                let v_flow = dot3(v_med, d_w);
                let v_ind = cbrt_pos(power.abs() / (2.0 * rho * area_w).max(1e-6));
                let v_eff = v_ind.max((v_flow * power.signum()).max(0.0) + 0.5 * v_ind);
                let thrust = power.signum() * (power.abs() / v_eff.max(0.25)) * 0.78;
                if thrust.abs() > 1e-3 {
                    out.working_parts += 1;
                    add_force_at(&mut out, scale3(d_w, thrust), pr.world_pos, com);
                }
            }

            Part::Wing(w) => {
                // Wings lift ONLY when moving through air (or cloud/mist), and respect `allow_flight`.
                if pr.in_water {
                    continue;
                }
                let v_air = sub3(v_pt, wind);
                let speed = len3(v_air);
                if speed < 0.2 {
                    continue;
                }
                let v_hat = scale3(v_air, 1.0 / speed);
                let n_w = normalize3(tf.local_to_world_dir(w.normal), [0.0, 1.0, 0.0]);
                let area_w = w.area * s2;
                let q = 0.5 * pr.air_density * speed * speed * area_w;

                // Is this an upward lifting surface or a vertical stabilizer/rudder?
                let is_lifting = w.normal[1].abs() >= 0.5;
                let camber = if is_lifting && w.lift > 1.05 { 0.08 } else { 0.0 };
                let sin_alpha = (-dot3(v_hat, n_w) + camber + inp.effort * 0.42).clamp(-0.65, 0.65);
                let mut cl = (2.0 * PI * w.lift * sin_alpha).clamp(-1.6 * w.lift, 1.6 * w.lift);
                // "No flying here": disable upward aerodynamic lift (rudders/horizontal drag still work).
                if is_lifting && !rules.allow_flight {
                    cl = 0.0;
                }

                // Lift direction perpendicular to airflow in the (v_hat, n_w) plane.
                let perp = sub3(n_w, scale3(v_hat, dot3(n_w, v_hat)));
                let lift_dir = normalize3(perp, n_w);
                let f_lift = scale3(lift_dir, q * cl);

                // Parasitic + induced drag, increased by cloud/mist drag multiplier.
                let cd = (0.035 + 0.07 * cl * cl) * pr.air_drag;
                let f_drag = scale3(v_hat, -q * cd);

                if cl.abs() > 1e-3 {
                    out.working_parts += 1;
                    if f_lift[1] > 0.0 {
                        out.aero_lift += f_lift[1];
                    }
                }
                add_force_at(&mut out, add3(f_lift, f_drag), pr.world_pos, com);
            }

            Part::Rotor(r) => {
                // Rotors lift ONLY in air, powered by a motor, and only when flight is allowed.
                if pr.in_water || !rules.allow_flight {
                    continue;
                }
                let power = part_power[i];
                if power.abs() <= 1e-4 {
                    continue;
                }
                let area_w = PI * (r.radius * s) * (r.radius * s);
                // Optional cyclic tilt from `steer` (pitch/yaw steering).
                let tilt = inp.steer * 0.25;
                let local_dir = [r.dir[0] + math::sin(tilt) * 0.3, r.dir[1], r.dir[2] - tilt.abs() * 0.1];
                let d_w = normalize3(tf.local_to_world_dir(local_dir), [0.0, 1.0, 0.0]);
                let v_flow = dot3(sub3(v_pt, wind), d_w);
                let v_ind = cbrt_pos(power.abs() / (2.0 * pr.air_density * area_w).max(1e-6));
                let v_eff = v_ind.max((v_flow * power.signum()).max(0.0) + 0.5 * v_ind);
                let thrust = power.signum() * (power.abs() / v_eff.max(0.25)) * 0.72;
                if thrust.abs() > 1e-3 {
                    out.working_parts += 1;
                    if thrust * d_w[1] > 0.0 {
                        out.aero_lift += thrust * d_w[1];
                    }
                    add_force_at(&mut out, scale3(d_w, thrust), pr.world_pos, com);
                }
            }

            Part::Sail(sail) => {
                // Sails catch wind ONLY in air. Zero wind = zero force!
                if pr.in_water {
                    continue;
                }
                let w_rel = sub3(wind, v_pt);
                if len3(w_rel) < 0.05 {
                    continue;
                }
                let trim = inp.effort * 1.1;
                let (st, ct) = (math::sin(trim), math::cos(trim));
                let local_n = [sail.normal[0] * ct + sail.normal[2] * st, sail.normal[1], -sail.normal[0] * st + sail.normal[2] * ct];
                let n_w = normalize3(tf.local_to_world_dir(local_n), [0.0, 0.0, -1.0]);
                let v_n = dot3(w_rel, n_w);
                let area_w = sail.area * s2;
                let f_mag = 0.5 * pr.air_density * area_w * 1.4 * v_n * v_n.abs();
                if f_mag.abs() > 1e-3 {
                    out.working_parts += 1;
                    add_force_at(&mut out, scale3(n_w, f_mag), pr.world_pos, com);
                }
            }

            Part::Leg(leg) => {
                // Legs push ONLY when touching solid ground, capped by grip and leg force.
                let Some((_, n, mat)) = pr.ground else { continue };
                let props = material_props(mat);
                if !props.solid || n[1] < 0.55 {
                    continue;
                }
                let mu = (props.grip * rules.grip).clamp(0.05, 3.0);
                let normal_load = (mass * g * n[1]) / grounded_n;
                let max_f = (leg.force * s3).min(mu * normal_load);
                if inp.effort.abs() > 1e-4 || inp.steer.abs() > 1e-4 {
                    let raw_fwd = tf.local_to_world_dir([0.0, 0.0, -1.0]);
                    let fwd = normalize3(sub3(raw_fwd, scale3(n, dot3(raw_fwd, n))), [0.0, 0.0, -1.0]);
                    let f_push = scale3(fwd, inp.effort * max_f);
                    out.working_parts += 1;
                    add_force_at(&mut out, f_push, pr.world_pos, com);
                    out.torque[1] += inp.steer * max_f * span * 0.4;
                }
            }

            Part::Jet(jet) => {
                // Jets push in air (not submerged in water), blocked from flight if `!allow_flight`.
                if pr.in_water {
                    continue;
                }
                if !rules.allow_flight && !is_grounded {
                    continue;
                }
                let throttle = inp.effort.clamp(0.0, 1.0);
                if throttle <= 1e-4 {
                    continue;
                }
                let d_w = normalize3(tf.local_to_world_dir(jet.dir), [0.0, 0.0, -1.0]);
                let f_mag = jet.thrust * s3 * throttle;
                if f_mag > 1e-3 {
                    out.working_parts += 1;
                    if f_mag * d_w[1] > 0.0 {
                        out.aero_lift += f_mag * d_w[1];
                    }
                    add_force_at(&mut out, scale3(d_w, f_mag), pr.world_pos, com);
                }
            }

            Part::Hull(_) | Part::Motor(_) => {}
        }
    }

    // 5. Aerodynamic body drag & rotational air damping (always present).
    let v_air = sub3(body.vel, wind);
    let speed = len3(v_air);
    if speed > 1e-4 {
        let cross_area = (wx * wy).max(0.15 * span * span);
        let f_drag = -0.5 * air_rho_center * cross_area * 0.45 * air_drag_center * speed;
        for a in 0..3 {
            out.force[a] += v_air[a] * f_drag;
        }
    }
    // Gentle aerodynamic rotational damping so spinning bodies settle cleanly.
    let ang_damp = 0.28 * air_rho_center * air_drag_center * span * span * span;
    for a in 0..3 {
        out.torque[a] -= body.ang_vel[a] * ang_damp * (1.0 + 0.25 * speed);
    }

    // 6. Ground normal support for grounded vehicles (cancels downward gravity into the floor and
    //    gently damps pitch/roll toward the ground normal so cars stay upright on grass).
    if is_grounded && out.submerged < 0.5 {
        let n = out.ground_normal;
        let f_into = dot3(out.force, n);
        if f_into < 0.0 {
            for a in 0..3 {
                out.force[a] -= n[a] * f_into;
            }
        }
        // Upright restoring torque toward the ground normal (vehicles with wings keep pitch free
        // to rotate nose-up on takeoff; roll stays level on landing gear).
        let has_wings = parts.iter().any(|p| matches!(p, Part::Wing(_)));
        let up = tf.local_to_world_dir([0.0, 1.0, 0.0]);
        let tilt = cross3(up, n);
        let right = tf.local_to_world_dir([1.0, 0.0, 0.0]);
        for a in 0..3 {
            out.torque[a] += tilt[a] * inertia[a] * 18.0 - body.ang_vel[a] * inertia[a] * 3.5;
        }
        if has_wings {
            // Remove pitch-restoring lock along the wing's pitch axis (`right`) so elevator can rotate nose-up.
            let pitch_lock = dot3(tilt, right);
            let pitch_damp = dot3(body.ang_vel, right);
            for a in 0..3 {
                out.torque[a] -= right[a] * (pitch_lock * inertia[a] * 14.0 - pitch_damp * inertia[a] * 2.5);
            }
        }
        // Keep yaw free for steering (undo excessive yaw damping from the roll/pitch term above).
        out.torque[1] += body.ang_vel[1] * inertia[1] * 2.4;
    }

    out
}

/// Hydrodynamic drag, keel resistance, and upright righting torque when floating in water.
#[allow(clippy::too_many_arguments)]
fn apply_water_drag(
    out: &mut StepForces,
    tf: PlacementTransform,
    body: &RigidBody,
    wx: f32,
    wy: f32,
    wz: f32,
    mass: f32,
    sub: f32,
    drag_factor: f32,
) {
    let fwd = normalize3(tf.local_to_world_dir([0.0, 0.0, -1.0]), [0.0, 0.0, -1.0]);
    let right = normalize3(tf.local_to_world_dir([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    let v_fwd = dot3(body.vel, fwd);
    let v_lat = dot3(body.vel, right);

    let area_front = (wx * wy * 0.35 * sub).max(0.02);
    let area_side = (wz * wy * 0.65 * sub).max(0.04);

    let f_fwd = -0.5 * WATER_DENSITY * area_front * (0.28 * drag_factor) * v_fwd * v_fwd.abs() - mass * 0.45 * sub * v_fwd;
    let f_lat = -0.5 * WATER_DENSITY * area_side * (1.8 * drag_factor) * v_lat * v_lat.abs() - mass * 2.8 * sub * v_lat;
    let f_vert = -mass * 5.0 * sub * body.vel[1];

    for a in 0..3 {
        out.force[a] += fwd[a] * f_fwd + right[a] * f_lat;
    }
    out.force[1] += f_vert;

    // Upright hydrostatic restoring torque (pitch & roll) + yaw damping in water.
    let up = tf.local_to_world_dir([0.0, 1.0, 0.0]);
    let tilt = cross3(up, [0.0, 1.0, 0.0]);
    for a in 0..3 {
        let damp = if a == 1 { 1.6 } else { 5.5 };
        out.torque[a] += tilt[a] * out.inertia[a] * 14.0 * sub - body.ang_vel[a] * out.inertia[a] * damp * sub;
    }
}

fn add_force_at(out: &mut StepForces, f: [f32; 3], at: [f32; 3], com: [f32; 3]) {
    for a in 0..3 {
        out.force[a] += f[a];
    }
    let tau = cross3(sub3(at, com), f);
    for a in 0..3 {
        out.torque[a] += tau[a];
    }
}

/// Deterministic cube root of a positive finite number using IEEE arithmetic and `crate::math`.
fn cbrt_pos(x: f32) -> f32 {
    if x <= 0.0 || !x.is_finite() {
        return 0.0;
    }
    let mut y = math::exp2(math::log2(x) / 3.0).max(1e-12);
    // Two Newton-Raphson steps refine to full f32 precision.
    for _ in 0..2 {
        y = (2.0 * y + x / (y * y)) / 3.0;
    }
    y
}

/// Deterministic rotation quaternion for angular displacement `w` (`|w|` radians about `w / |w|`).
pub fn quat_from_ang(w: [f32; 3]) -> [f32; 4] {
    let angle = len3(w);
    if angle < 1e-7 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let half = 0.5 * angle;
    let s = math::sin(half) / angle;
    [w[0] * s, w[1] * s, w[2] * s, math::cos(half)]
}

#[inline]
pub fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
pub fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn scale3(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

#[inline]
pub fn len3(a: [f32; 3]) -> f32 {
    dot3(a, a).sqrt()
}

#[inline]
pub fn normalize3(a: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let l = len3(a);
    if l > 1e-6 { scale3(a, 1.0 / l) } else { fallback }
}

/// Rotates a local vector by `rot`, exposed for sibling physics modules.
#[inline]
pub fn rotate_vec(rot: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    quat_rotate(rot, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_produces_no_force_in_air_and_pushes_on_grass() {
        let parts = vec![
            Part::Wheel(WheelPart { at: [0.0, 0.3, 0.0], radius: 0.3, driven: true, steered: false, braked: true, max_steer: 0.0 }),
            Part::Motor(MotorPart { power: 10_000.0, drives: 0 }),
        ];
        check_parts(&parts).unwrap();
        let phys = ObjectPhysics {
            local_lo: [-1.0, 0.0, -1.5],
            local_hi: [1.0, 1.0, 1.5],
            local_center: [0.0, 0.5, 0.0],
            local_volume_m3: 0.5,
            dominant_material: Material::Wood,
            material_mask: 1 << Material::Wood as u32,
            world_mass_kg: 300.0,
            world_span: 3.0,
            rooted: false,
            solid_triangles: 12,
        };
        let tf = PlacementTransform::with_rot([0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0);
        let body = RigidBody::default();
        let inputs = vec![PartInput { part: 1, effort: 1.0, steer: 0.0, brake: 0.0 }];
        let rules = PhysicsRules::default();

        // In mid-air: zero forward thrust, zero working parts.
        let air_probes = vec![PartProbe { world_pos: [0.0, 5.0, 0.0], ..PartProbe::default() }, PartProbe::default()];
        let f_air = compute_part_forces(&parts, &inputs, &air_probes, &PartProbe::default(), &phys, tf, &body, 0.0, &rules);
        assert_eq!(f_air.working_parts, 0);
        assert!(f_air.force[2].abs() < 1e-4, "no forward force in air: {:?}", f_air.force);

        // On flat grass: forward thrust along -z, bounded by grass grip * weight!
        let grass_probes = vec![
            PartProbe { world_pos: [0.0, 0.3, 0.0], ground: Some((0.0, [0.0, 1.0, 0.0], Material::Grass)), ..PartProbe::default() },
            PartProbe::default(),
        ];
        let f_grass = compute_part_forces(&parts, &inputs, &grass_probes, &PartProbe::default(), &phys, tf, &body, 0.0, &rules);
        assert_eq!(f_grass.working_parts, 1);
        assert!(f_grass.force[2] < -100.0, "pushes forward (-z) on grass: {:?}", f_grass.force);
        let max_grip = material_props(Material::Grass).grip * phys.world_mass_kg * GRAVITY + 1.0;
        assert!(f_grass.force[2].abs() <= max_grip, "capped by grip: {} vs {max_grip}", f_grass.force[2].abs());
    }

    #[test]
    fn wing_lifts_in_air_and_respects_no_flight_rule() {
        let parts = vec![Part::Wing(WingPart { at: [0.0, 0.5, 0.0], normal: [0.0, 1.0, 0.0], area: 12.0, lift: 1.2 })];
        let phys = ObjectPhysics {
            local_lo: [-3.0, 0.0, -2.0],
            local_hi: [3.0, 1.2, 2.0],
            local_center: [0.0, 0.5, 0.0],
            local_volume_m3: 0.3,
            dominant_material: Material::Wood,
            material_mask: 1 << Material::Wood as u32,
            world_mass_kg: 180.0,
            world_span: 6.0,
            rooted: false,
            solid_triangles: 12,
        };
        let tf = PlacementTransform::with_rot([0.0, 10.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0);
        let flying = RigidBody { vel: [0.0, 0.0, -18.0], ang_vel: [0.0; 3], awake: true };
        let probes = vec![PartProbe { world_pos: [0.0, 10.5, 0.0], ..PartProbe::default() }];

        let f_ok = compute_part_forces(&parts, &[], &probes, &probes[0], &phys, tf, &flying, 0.0, &PhysicsRules::default());
        assert!(f_ok.aero_lift > 1000.0, "moving wing lifts in air: {}", f_ok.aero_lift);

        let no_fly = PhysicsRules { allow_flight: false, ..PhysicsRules::default() };
        let f_no = compute_part_forces(&parts, &[], &probes, &probes[0], &phys, tf, &flying, 0.0, &no_fly);
        assert_eq!(f_no.aero_lift, 0.0, "no flying rule zeroes wing lift");
    }
}
