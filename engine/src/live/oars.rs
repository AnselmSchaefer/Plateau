//! Oars go through nothing (docs/HAND_FINDINGS.md, G16): where something solid is in the way of one, it
//! gives way, as one held loosely in its lock does: it is lifted, or swung along its boat, by as little
//! as clears it. It is only shown so (`play::scene`): what it pushes with is its part (`vehicle`), and
//! the boat goes where its hull goes. Water, cloud and leaves it dips into.

use std::collections::BTreeMap;

use super::World;
use super::moves::Except;
use crate::compose::{PlacementTransform, quat_mul, quat_normalize, quat_rotate};
use crate::math::Exact;
use crate::vehicle::{add, cross, dot, len, scale, sub, unit};
use crate::{Instance, LARGEST, PartKind, SMALLEST, Scene};

/// By how much more each time an oar is lifted or swung to find where it is clear, in degrees, and the
/// most.
const STEP: f32 = 3.0;
const MOST: f32 = 87.0;
/// How far from anything it is kept, as a share of its length.
const CLEAR: f32 = 0.01;
/// How far apart the points of an oar are that are asked, as a share of its length (a boat's side is
/// thin), and the most of them.
const GAP: f32 = 0.02;
const POINTS: usize = 256;
/// How long an oar that has not moved is as it was found, in ticks: what is about it may have.
const KEPT: u64 = 30;

/// An oar as it was found: how it was, when it was asked, its points from its oarlock (as it is made,
/// not turned) and how it is turned.
pub(super) struct Asked {
    was: Instance,
    at: u64,
    points: std::sync::Arc<Vec<[f32; 3]>>,
    turn: Option<[f32; 4]>,
}

impl World {
    /// How each oar within `far` of `eye` is turned about its oarlock to be clear of what is solid about
    /// it, in the world: by whose it is and its instance. None that is clear as it is.
    pub fn oars_aside(&mut self, eye: [f32; 3], far: f32) -> BTreeMap<(u32, u32), [f32; 4]> {
        let mut out = BTreeMap::new();
        let there = self.runtime.with_parts();
        self.oars.retain(|k, _| there.contains(&k.0));
        for id in there {
            let Some(parts) = self.runtime.parts_of(id) else { continue };
            let paddles: Vec<[f32; 3]> = parts.parts.iter().filter(|p| p.kind == PartKind::Paddle).map(|p| p.at).collect();
            if paddles.is_empty() || !self.is_vehicle(id) {
                continue;
            }
            let Some(tf) = self.find(id).map(|p| p.transform()).filter(|tf| len(sub(tf.pos, eye)) < far) else { continue };
            let Some(scene) = self.runtime.local_scene_of(id).cloned() else { continue };
            // Each paddle is worked by what its script moves nearest it.
            let mut oars: Vec<Instance> = Vec::new();
            for at in paddles {
                let near = |i: &Instance| scene.meshes[i.mesh as usize].vertices.iter().map(|v| len(sub(crate::scene::instance_local_to_world(v.pos, i), at))).fold(f32::INFINITY, |a, b| a.least(b));
                let oar = scene.instances.iter().filter(|i| i.id != 0 && !i.solid && (i.mesh as usize) < scene.meshes.len()).map(|i| (near(i), i)).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, i)) = oar.filter(|(_, i)| oars.iter().all(|o| o.id != i.id)) {
                    oars.push(*i);
                }
            }
            for oar in oars {
                let Some(now) = self.scene.dynamic.get(&(id, oar.id)).filter(|l| l.visible).map(|l| l.instance) else { continue };
                let key = (id, oar.id);
                let known = self.oars.get(&key).filter(|o| (o.was.mesh, o.was.scale) == (now.mesh, now.scale));
                let turn = match known.filter(|o| o.was == now && self.clock.wrapping_sub(o.at) < KEPT) {
                    Some(o) => o.turn,
                    None => {
                        let points = known.map(|o| o.points.clone()).unwrap_or_else(|| points_of(&scene, now));
                        let turn = self.turned_clear(id, &points, tf, now);
                        self.oars.insert(key, Asked { was: now, at: self.clock, points, turn });
                        turn
                    }
                };
                if let Some(turn) = turn {
                    out.insert(key, turn);
                }
            }
        }
        out
    }

    /// The turn about where it is held that takes the oar `now` of the boat `id`, of those `points`, clear,
    /// if it is not.
    fn turned_clear(&mut self, id: u32, points: &[[f32; 3]], tf: PlacementTransform, now: Instance) -> Option<[f32; 4]> {
        let arms: Vec<[f32; 3]> = points.iter().map(|p| quat_rotate(now.rot, *p)).collect();
        let long = arms.iter().map(|a| len(*a)).fold(0.0f32, |a, b| a.most(b));
        if long <= 0.0 {
            return None;
        }
        let mut ex = Except::one(id);
        ex.elements.extend(self.held_ids());
        let clear = |world: &mut World, turns: &[[f32; 4]]| -> Vec<bool> {
            let pts: Vec<[f32; 3]> = turns.iter().flat_map(|q| arms.iter().map(|a| add(now.pos, quat_rotate(*q, *a)))).collect();
            let far = 2.0 * CLEAR * long;
            let (d, _, gave) = world.solid_distances_marked(&pts, long.clamp(SMALLEST, LARGEST), far, far, Some(far), &ex, &[]);
            d.chunks(arms.len()).zip(gave.chunks(arms.len())).map(|(d, g)| d.iter().zip(g).all(|(d, gave)| *gave || *d > CLEAR * long)).collect()
        };
        if clear(self, &[[0.0, 0.0, 0.0, 1.0]])[0] {
            return None;
        }
        // Lifted about the way across it, and swung about the boat's upright.
        let up = tf.local_to_world_dir([0.0, 1.0, 0.0]);
        let end = arms.iter().copied().fold([0.0f32; 3], |m, a| if len(a) > len(m) { a } else { m });
        let along = unit(sub(end, scale(up, dot(end, up))));
        let across = cross(along, up);
        let turn = |lift: f32, swing: f32| {
            let about = |axis: [f32; 3], degrees: f32| {
                let half = 0.5 * degrees.to_radians();
                let s = crate::math::sin(half);
                [axis[0] * s, axis[1] * s, axis[2] * s, crate::math::cos(half)]
            };
            quat_normalize(quat_mul(about(up, swing), about(across, lift)))
        };
        let mut by = STEP;
        while by <= MOST {
            let ways = [turn(by, 0.0), turn(0.0, by), turn(0.0, -by), turn(0.7 * by, 0.7 * by), turn(0.7 * by, -0.7 * by)];
            if let Some(k) = clear(self, &ways).iter().position(|c| *c) {
                return Some(ways[k]);
            }
            by += STEP;
        }
        Some(turn(MOST, 0.0))
    }
}

/// Points all over the oar `now` of `scene`, from its oarlock, not turned.
fn points_of(scene: &Scene, now: Instance) -> std::sync::Arc<Vec<[f32; 3]>> {
    let mesh = scene.meshes.get(now.mesh as usize).cloned().unwrap_or_default();
    let still = Instance { mesh: 0, solid: true, pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], ..now };
    let long = mesh.vertices.iter().map(|v| len(crate::scene::instance_local_to_world(v.pos, &still))).fold(0.0f32, |a, b| a.most(b));
    let alone = Scene { meshes: vec![mesh], instances: vec![still], lights: Vec::new() };
    std::sync::Arc::new(super::relations::skin_points(&alone, GAP * long, POINTS))
}
