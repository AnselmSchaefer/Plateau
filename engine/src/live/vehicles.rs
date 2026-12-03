//! Parts-driven rigid-body vehicle physics in the live world (`WORLD_PLAN.md`, phase N).
//!
//! Every placed element that declares `parts()` is simulated by fixed-rate (`VEHICLE_DT = 1/60 s`)
//! deterministic rigid-body dynamics within a per-action query budget (`VEHICLE_BUDGET`). All
//! forces come strictly from gravity, buoyancy, ground contact, aerodynamic/hydrodynamic drag, and
//! each declared part working only in its medium; every displacement is swept through Phase P's
//! `World::move_solid` so nothing enters a solid and riders/cargo move along.

use super::action::{Actor, Outcome, Summary};
use super::moves::{Except, Mover, Pose};
use super::World;
use crate::body::GRAVITY;
use crate::compose::{PlacementTransform, quat_mul, quat_normalize};
use crate::cut::ObjectPhysics;
use crate::parts::{
    MAX_ANG_SPEED, MAX_SPEED, MAX_VEHICLE_STEPS, Part, PartInput, PartProbe, RigidBody, StepForces, VEHICLE_BUDGET, VEHICLE_DT, add3,
    compute_part_forces, dot3, len3, normalize3, quat_from_ang, scale3, sub3,
};
use crate::physics::{BuoyancyState, compute_buoyancy_with_hull, material_props, probe_water_surface_y};
use crate::{Material, chunk};

impl World {
    /// Returns the rigid-body state of element `id`, if it has one.
    pub fn rigid_body_of(&self, id: u32) -> Option<RigidBody> {
        self.bodies.get(&id).copied()
    }

    /// Whether any parts-driven element is currently awake (moving, airborne, or pushed by wind)
    /// and should receive `Action::StepBodies`.
    pub fn has_awake_vehicles(&self) -> bool {
        for id in self.runtime.part_bearers() {
            if self.bodies.get(&id).is_some_and(|b| b.awake) {
                return true;
            }
            // A sailboat in non-zero wind should wake automatically.
            if let (Some(parts), Some(pl)) = (self.runtime.parts_of(id), self.find(id)) {
                let has_sail = parts.iter().any(|p| matches!(p, Part::Sail(_)));
                if has_sail {
                    let wind = self.rules.physics_rules_at(pl.pos).wind;
                    if len3(wind) > 0.1 {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Evaluates medium and ground-contact probes for all declared `parts` (and center) of `id`.
    fn probe_parts(
        &mut self,
        id: u32,
        parts: &[Part],
        phys: &ObjectPhysics,
        tf: PlacementTransform,
        spent: &mut usize,
    ) -> (Vec<PartProbe>, PartProbe) {
        let s = tf.scale.max(1e-4);
        let probe_size = (phys.world_span * 0.5).clamp(crate::SMALLEST, crate::LARGEST);
        let com = tf.local_to_world_point(phys.local_center);
        let (min_y_off, max_y_off) = phys.rotated_y_extents(tf.rot, s);
        let body_h = (max_y_off - min_y_off).max(0.1 * s);

        // 1. Batch-sample SDF at every part position + center to detect water / cloud / mist.
        let mut pts = Vec::with_capacity(parts.len() + 1);
        for p in parts {
            pts.push(tf.local_to_world_point(p.at()));
        }
        pts.push(com);
        let mut out = Vec::new();
        let _ = chunk::sample(&mut self.region, &pts, probe_size, &mut out);
        *spent += pts.len();

        let make_base = |wp: [f32; 3], ans: Option<crate::Answer>| -> PartProbe {
            let mut pr = PartProbe { world_pos: wp, ..PartProbe::default() };
            if let Some(a) = ans
                && a.distance <= 0.0
            {
                match a.material {
                    Material::Water => {
                        pr.in_water = true;
                    }
                    Material::Cloud | Material::Mist => {
                        let mp = material_props(a.material);
                        pr.air_material = Some(a.material);
                        pr.air_density = mp.density_kg_m3;
                        pr.air_drag = mp.drag;
                    }
                    _ => {}
                }
            }
            pr
        };

        let mut probes: Vec<PartProbe> = (0..parts.len()).map(|i| make_base(pts[i], out.get(i).copied())).collect();
        let mut center_probe = make_base(com, out.last().copied());

        // 2. Water surface probe at center (and hulls if present) whenever near/in water or buoyant.
        let scan_top = tf.pos[1] + max_y_off + body_h.max(0.8 * s);
        let scan_bot = tf.pos[1] + min_y_off - (body_h * 2.5).max(1.5 * s);
        let center_water = probe_water_surface_y(&mut self.region, com[0], com[2], scan_top, scan_bot, probe_size).ok().flatten();
        *spent += 18;
        center_probe.water_y = center_water;
        if let Some(wy) = center_water
            && com[1] <= wy
        {
            center_probe.in_water = true;
        }
        for (i, part) in parts.iter().enumerate() {
            match *part {
                Part::Hull(_) => {
                    let wp = probes[i].world_pos;
                    let wy = if len3(sub3(wp, com)) < 0.25 * s {
                        center_water
                    } else {
                        *spent += 18;
                        probe_water_surface_y(&mut self.region, wp[0], wp[2], scan_top, scan_bot, probe_size).ok().flatten()
                    };
                    probes[i].water_y = wy;
                    if let Some(wy) = wy
                        && wp[1] <= wy
                    {
                        probes[i].in_water = true;
                    }
                }
                Part::Paddle(_) => {
                    // An oar blade works only when water is present and the blade dips into/at it.
                    let wp = probes[i].world_pos;
                    let wy = if probes[i].in_water {
                        center_water.or(Some(wp[1] + 0.1 * s))
                    } else {
                        *spent += 18;
                        probe_water_surface_y(&mut self.region, wp[0], wp[2], wp[1] + 0.6 * s, wp[1] - 0.8 * s, probe_size).ok().flatten()
                    };
                    probes[i].water_y = wy;
                    if let Some(wy) = wy
                        && wp[1] <= wy + 0.25 * s
                    {
                        probes[i].in_water = true;
                    }
                }
                Part::Propeller(prop) if prop.medium == crate::Medium::Water => {
                    let wp = probes[i].world_pos;
                    let wy = if probes[i].in_water {
                        center_water.or(Some(wp[1] + 0.1 * s))
                    } else {
                        *spent += 18;
                        probe_water_surface_y(&mut self.region, wp[0], wp[2], wp[1] + 0.8 * s, wp[1] - 0.8 * s, probe_size).ok().flatten()
                    };
                    probes[i].water_y = wy;
                    if let Some(wy) = wy
                        && wp[1] <= wy + prop.radius * s * 0.5
                    {
                        probes[i].in_water = true;
                    }
                }
                _ => {}
            }
        }

        // 3. Ground contact probes for every `Wheel` and `Leg` against all solids (terrain + elements).
        let mut ground_parts: Vec<(usize, [f32; 3], f32)> = Vec::new();
        for (i, part) in parts.iter().enumerate() {
            match *part {
                Part::Wheel(w) => {
                    let wp = probes[i].world_pos;
                    let r_w = w.radius * s;
                    ground_parts.push((i, [wp[0], wp[1] - r_w, wp[2]], (0.16 * r_w + 0.06 * s).max(0.05 * s)));
                }
                Part::Leg(l) => {
                    let wp = probes[i].world_pos;
                    let reach = l.length * s;
                    ground_parts.push((i, [wp[0], wp[1] - reach, wp[2]], (0.15 * reach + 0.06 * s).max(0.05 * s)));
                }
                _ => {}
            }
        }
        if !ground_parts.is_empty() {
            let eps = (0.04 * s).max(0.01);
            let offs = [[eps, -eps, -eps], [-eps, -eps, eps], [-eps, eps, -eps], [eps, eps, eps]];
            let mut qpts = Vec::with_capacity(ground_parts.len() * 5);
            for &(_, bot, _) in &ground_parts {
                qpts.push(bot);
                for o in offs {
                    qpts.push([bot[0] + o[0], bot[1] + o[1], bot[2] + o[2]]);
                }
            }
            let ex = Except::one(id);
            let far = (0.6 * s).max(0.25);
            let (dists, nodes) = self.solid_distances(&qpts, probe_size, far, &ex, None);
            *spent += qpts.len();

            // Sample terrain material at contacting points (non-terrain solids default to Wood/Stone).
            let mut mat_pts = Vec::new();
            let mut mat_map = Vec::new();
            for (gi, &(pi, bot, tol)) in ground_parts.iter().enumerate() {
                let d = dists[gi * 5];
                if d <= tol && d >= -0.45 * s {
                    mat_pts.push([bot[0], bot[1] - d.max(0.0) - 0.02 * s, bot[2]]);
                    mat_map.push((gi, pi, bot, d, nodes[gi * 5].clone()));
                }
            }
            let mut mat_out = Vec::new();
            if !mat_pts.is_empty() {
                let _ = chunk::sample(&mut self.region, &mat_pts, probe_size, &mut mat_out);
                *spent += mat_pts.len();
            }

            for (mi, (gi, pi, bot, d, node)) in mat_map.into_iter().enumerate() {
                let mut gvec = [0.0f32; 3];
                for (oi, o) in offs.iter().enumerate() {
                    let di = dists[gi * 5 + 1 + oi];
                    for a in 0..3 {
                        gvec[a] += o[a] * di;
                    }
                }
                let normal = normalize3(gvec, [0.0, 1.0, 0.0]);
                let mat = match node {
                    crate::graph::Node::Element(other_id) => self.runtime.physics_of(other_id).map_or(Material::Wood, |p| p.dominant_material),
                    crate::graph::Node::Object(..) => Material::Wood,
                    _ => {
                        let a = mat_out.get(mi).copied();
                        a.filter(|ans| ans.material.is_solid()).map_or(Material::Soil, |ans| ans.material)
                    }
                };
                if material_props(mat).solid && normal[1] >= 0.55 {
                    probes[pi].ground = Some((bot[1] - d, normal, mat));
                }
            }
        }

        (probes, center_probe)
    }

    /// Drives and steps a single parts-bearing element `id` for `steps` fixed substeps (`VEHICLE_DT`)
    /// using `inputs` (from `Command::Drive`), carrying `actor` if seated/working it.
    pub(super) fn step_vehicle(
        &mut self,
        actor: &mut Actor<'_>,
        id: u32,
        inputs: &[PartInput],
        steps: u32,
    ) -> (Vec<super::Moved>, StepForces) {
        let _span = tracing::info_span!("vehicle_step", id, steps).entered();
        let steps = steps.clamp(1, MAX_VEHICLE_STEPS);
        let mut spent = 0usize;
        let mut all_moved = Vec::new();
        let mut last_forces = StepForces::default();

        // Store the latest inputs for this element so `Action::StepBodies` knows nothing is stuck.
        self.part_inputs.insert(id, inputs.to_vec());

        for _ in 0..steps {
            if spent >= VEHICLE_BUDGET {
                break;
            }
            let (moved, forces) = self.step_one_vehicle_substep(id, inputs, Some(actor), &mut spent);
            all_moved.extend(moved);
            last_forces = forces;
        }
        (all_moved, last_forces)
    }

    /// `Action::StepBodies { steps }`: advances all awake parts-bearing elements (coasting cars,
    /// gliding/falling planes, sailboats in wind) for `steps` fixed substeps (`VEHICLE_DT`), within
    /// `VEHICLE_BUDGET`.
    pub(super) fn step_bodies(&mut self, actor: &mut Actor<'_>, steps: u32) -> Outcome {
        let _span = tracing::info_span!("step_bodies", steps).entered();
        let steps = steps.clamp(1, MAX_VEHICLE_STEPS);
        let ids = self.runtime.part_bearers();
        let mut awake_ids: Vec<u32> = Vec::new();
        for id in ids {
            let is_awake = self.bodies.get(&id).is_some_and(|b| b.awake);
            let wind_wake = !is_awake
                && self.runtime.parts_of(id).is_some_and(|p| p.iter().any(|x| matches!(x, Part::Sail(_))))
                && self.find(id).is_some_and(|pl| len3(self.rules.physics_rules_at(pl.pos).wind) > 0.1);
            if is_awake || wind_wake {
                awake_ids.push(id);
            }
        }
        if awake_ids.is_empty() {
            return Outcome::Unchanged("no vehicles in motion".into());
        }
        let mut spent = 0usize;
        let mut moved = Vec::new();
        for _ in 0..steps {
            if spent >= VEHICLE_BUDGET {
                break;
            }
            for &id in &awake_ids {
                if spent >= VEHICLE_BUDGET {
                    break;
                }
                // Coasting: no active player throttle unless the player is actively working it via `Work`.
                let (m, _) = self.step_one_vehicle_substep(id, &[], Some(actor), &mut spent);
                moved.extend(m);
            }
        }
        self.dirty = true;
        Outcome::Done(Summary { edits: self.edits.len(), elements: self.placed.len(), moved, ..Summary::default() })
    }

    /// Executes one deterministic `VEHICLE_DT` substep of element `id` with `inputs`.
    fn step_one_vehicle_substep(
        &mut self,
        id: u32,
        inputs: &[PartInput],
        mut actor: Option<&mut Actor<'_>>,
        spent: &mut usize,
    ) -> (Vec<super::Moved>, StepForces) {
        let Some(parts) = self.runtime.parts_of(id).map(|p| p.to_vec()) else {
            return (Vec::new(), StepForces::default());
        };
        if parts.is_empty() {
            return (Vec::new(), StepForces::default());
        }
        let (Some(pl), Some(phys)) = (self.find(id).cloned(), self.runtime.physics_of(id)) else {
            return (Vec::new(), StepForces::default());
        };
        let tf = pl.transform();
        let s = tf.scale.max(1e-4);
        let mut body = self.bodies.get(&id).copied().unwrap_or_default();
        let rules = self.rules.physics_rules_at(tf.pos);

        let aboard_kg = match &actor {
            Some(a) => self.aboard_kg(id, Some((a.id, a.body.size))),
            None => self.aboard_kg(id, None),
        };

        let (probes, center_probe) = self.probe_parts(id, &parts, &phys, tf, spent);
        let forces = compute_part_forces(&parts, inputs, &probes, &center_probe, &phys, tf, &body, aboard_kg, &rules);

        // Integrate velocities (semi-implicit Euler).
        for a in 0..3 {
            body.vel[a] += (forces.force[a] / forces.mass) * VEHICLE_DT;
            body.ang_vel[a] += (forces.torque[a] / forces.inertia[a]) * VEHICLE_DT;
        }
        let grounded_drive = forces.grounded_contacts > 0
            && forces.submerged < 0.5
            && forces.aero_lift < forces.mass * GRAVITY * rules.gravity * 0.85
            && body.vel[1] <= 0.15;

        if grounded_drive {
            // Do not accumulate downward velocity into the floor while wheels/legs support the body.
            let vn = dot3(body.vel, forces.ground_normal);
            if vn < 0.0 {
                for a in 0..3 {
                    body.vel[a] -= forces.ground_normal[a] * vn;
                }
            }
        }

        // Clamp speeds to prevent tunneling.
        let spd = len3(body.vel);
        if spd > MAX_SPEED {
            body.vel = scale3(body.vel, MAX_SPEED / spd);
        }
        let aspd = len3(body.ang_vel);
        if aspd > MAX_ANG_SPEED {
            body.ang_vel = scale3(body.ang_vel, MAX_ANG_SPEED / aspd);
        }

        let dpos = scale3(body.vel, VEHICLE_DT);
        let drot = quat_from_ang(scale3(body.ang_vel, VEHICLE_DT));
        let from = Pose::of_transform(tf);
        let to_rot = quat_normalize(quat_mul(drot, from.rot));

        let actor_rides = actor.as_ref().is_some_and(|a| {
            self.seat_of(a.id).is_some_and(|(e, _)| e == id) || self.work_of(a.id).is_some_and(|(e, _)| e == id)
        });

        let mut moved = Vec::new();
        let want_move = len3(dpos) > 1e-6 || len3(body.ang_vel) > 1e-5;
        if want_move {
            let do_move = |w: &mut World, target: Pose, act: &mut Option<&mut Actor<'_>>| {
                let rider = if actor_rides {
                    act.as_mut().map(|a| (a.id, &mut *a.body))
                } else {
                    None
                };
                w.move_solid(Mover::Element(id), target, rider, true)
            };

            if grounded_drive {
                let hstep = (dpos[0] * dpos[0] + dpos[2] * dpos[2]).sqrt();
                let rise = (0.32 * hstep).min(0.08 * s);
                let target = Pose { pos: [from.pos[0] + dpos[0], from.pos[1] + dpos[1].max(0.0) + rise, from.pos[2] + dpos[2]], rot: to_rot, scale: from.scale };
                match do_move(self, target, &mut actor) {
                    Ok(m) => {
                        let actual_h = ((m.to[0] - m.from[0]).powi(2) + (m.to[2] - m.from[2]).powi(2)).sqrt();
                        let blocked_wall = m.met.is_some() && hstep > 1e-4 && actual_h < 0.45 * hstep;
                        moved.push(m);
                        // Settle gently back down onto the ground surface (if not taking off!).
                        if rise > 1e-6
                            && let Some(now) = self.pose_of(Mover::Element(id))
                        {
                            let down = Pose { pos: [now.pos[0], now.pos[1] - 1.35 * rise - 0.01 * s, now.pos[2]], ..now };
                            if let Ok(md) = do_move(self, down, &mut actor) {
                                moved.push(md);
                            }
                        }
                        if blocked_wall {
                            // Hit a wall or steep obstacle: kill horizontal velocity into it!
                            body.vel[0] *= 0.1;
                            body.vel[2] *= 0.1;
                            body.ang_vel[1] *= 0.25;
                        }
                    }
                    Err(_) => {
                        // Blocked right against an obstacle: allow turning in place if clear, kill push into wall.
                        let turn_only = Pose { rot: to_rot, ..from };
                        if let Ok(mt) = do_move(self, turn_only, &mut actor) {
                            moved.push(mt);
                        }
                        body.vel[0] = 0.0;
                        body.vel[2] = 0.0;
                    }
                }
            } else {
                // Airborne, floating in water, or falling: strict 3D sweep!
                let target = Pose { pos: add3(from.pos, dpos), rot: to_rot, scale: from.scale };
                match do_move(self, target, &mut actor) {
                    Ok(m) => {
                        let blocked = m.met.is_some();
                        let actual = sub3(m.to, m.from);
                        moved.push(m);
                        if blocked {
                            // Resolve inelastic collision: if vertical fell onto ground/floor, keep horizontal slide;
                            // if horizontal hit a wall/cliff, kill velocity into the wall.
                            let h_want = (dpos[0] * dpos[0] + dpos[2] * dpos[2]).sqrt();
                            let h_got = (actual[0] * actual[0] + actual[2] * actual[2]).sqrt();
                            let v_blocked = dpos[1].abs() > 1e-4 && actual[1].abs() < 0.5 * dpos[1].abs();
                            let h_blocked = h_want > 1e-4 && h_got < 0.5 * h_want;
                            if v_blocked {
                                body.vel[1] = 0.0;
                                // If we hit ground while moving forward (landing!), try completing the horizontal slide.
                                if !h_blocked
                                    && h_want > 1e-4
                                    && let Some(now) = self.pose_of(Mover::Element(id))
                                {
                                    let rem = Pose { pos: [now.pos[0] + dpos[0] - actual[0], now.pos[1], now.pos[2] + dpos[2] - actual[2]], ..now };
                                    if let Ok(ms) = do_move(self, rem, &mut actor) {
                                        moved.push(ms);
                                    }
                                }
                            }
                            if h_blocked {
                                // Check whether rotation alone (e.g. tailwheel brushing ground on takeoff)
                                // caused the stop; if pure translation ahead is clear, keep airspeed and damp rotation!
                                let rem = sub3(dpos, actual);
                                let now = self.pose_of(Mover::Element(id)).unwrap_or(from);
                                let trans_rem = Pose { pos: add3(now.pos, rem), rot: from.rot, scale: from.scale };
                                if let Ok(mt) = do_move(self, trans_rem, &mut actor) {
                                    let got = len3(sub3(mt.to, mt.from));
                                    moved.push(mt);
                                    if got > 0.4 * len3(rem) {
                                        body.ang_vel = scale3(body.ang_vel, 0.25);
                                    } else {
                                        body.vel[0] = 0.0;
                                        body.vel[2] = 0.0;
                                        body.ang_vel = scale3(body.ang_vel, 0.25);
                                    }
                                } else {
                                    body.vel[0] = 0.0;
                                    body.vel[2] = 0.0;
                                    body.ang_vel = scale3(body.ang_vel, 0.25);
                                }
                            }
                        }
                    }
                    Err(_) => {
                        // First try pure translation without rotation (e.g. tailwheel clipping grass during takeoff rotation).
                        let trans_only = Pose { pos: add3(from.pos, dpos), rot: from.rot, scale: from.scale };
                        if let Ok(mt) = do_move(self, trans_only, &mut actor) {
                            body.ang_vel = scale3(body.ang_vel, 0.25);
                            moved.push(mt);
                        } else {
                            // Try horizontal-only slide (resting on floor/ground) before killing velocity!
                            let horiz = Pose { pos: [from.pos[0] + dpos[0], from.pos[1], from.pos[2] + dpos[2]], rot: from.rot, scale: from.scale };
                            if dpos[1] <= 0.05 && let Ok(mh) = do_move(self, horiz, &mut actor) {
                                body.vel[1] = 0.0;
                                if mh.met.is_some() {
                                    body.vel[0] *= 0.1;
                                    body.vel[2] *= 0.1;
                                }
                                moved.push(mh);
                            } else {
                                // Try vertical-only (sliding down a vertical cliff face under gravity!).
                                let vert = Pose { pos: [from.pos[0], from.pos[1] + dpos[1], from.pos[2]], rot: from.rot, scale: from.scale };
                                if let Ok(mv) = do_move(self, vert, &mut actor) {
                                    body.vel[0] = 0.0;
                                    body.vel[2] = 0.0;
                                    if mv.met.is_some() {
                                        body.vel[1] = 0.0;
                                    }
                                    moved.push(mv);
                                } else {
                                    body.vel = [0.0; 3];
                                    body.ang_vel = [0.0; 3];
                                }
                            }
                        }
                    }
                }
            }
        }

        // Update floating state for buoyancy / graph consistency.
        if let Some(now_tf) = self.find(id).map(|p| p.transform()) {
            let hull_vol = self.runtime.hull_volume_of(id);
            if forces.submerged > 0.01 {
                if let Ok(b @ BuoyancyState::Floating { .. }) = compute_buoyancy_with_hull(&phys, now_tf, &mut self.region, aboard_kg, hull_vol) {
                    self.floating.insert(id, super::CachedBuoyancy { state: b, world_rev: self.edits.revision(), rider_kg: aboard_kg });
                } else {
                    self.floating.remove(&id);
                }
            } else {
                self.floating.remove(&id);
            }
        }

        // Sleep vs awake decision: stay awake if moving, airborne, or under active forces.
        let net_accel = len3(forces.force) / forces.mass;
        let supported = forces.grounded_contacts > 0 || self.floating.contains_key(&id);
        let slow = len3(body.vel) < 0.03 && len3(body.ang_vel) < 0.03;
        if slow && supported && forces.working_parts == 0 && net_accel < 0.45 && inputs.iter().all(|i| i.effort.abs() < 1e-4) {
            body.vel = [0.0; 3];
            body.ang_vel = [0.0; 3];
            body.awake = false;
            self.bodies.insert(id, body);
            self.settle_relations(id);
        } else {
            body.awake = true;
            self.bodies.insert(id, body);
            // While airborne or rolling briskly, keep rests_on fresh (clear stale contacts).
            if !supported || len3(body.vel) > 0.25 {
                let old: Vec<_> = self
                    .graph
                    .from_node(crate::graph::Kind::RestsOn, &crate::graph::Node::Element(id))
                    .collect();
                for r in old {
                    self.unrelate(&r);
                }
            } else {
                self.settle_relations(id);
            }
        }

        // Keep any seated actor synchronized with the moved seat.
        if let Some(a) = actor.as_mut() {
            self.follow_seat(a.id, a.body);
        }

        (moved, forces)
    }
}
