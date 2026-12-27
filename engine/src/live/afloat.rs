//! What water bears of a thing in it: all of it (it floats free), or its share, while the bottom, the
//! bank or another thing bears the rest.
//!
//! `compute_buoyancy` says at which height a thing would float, by the water at five points of its
//! box. Whether it can come to that height is asked here, of its wood: where the bottom is nearer than
//! the water it needs, or the ground is in its way, it is not afloat but falls as anything does
//! (`falls`), the water easing what it weighs (`World::load_over`). Lying so, with water enough round
//! it to be paddled off, it is aground (`CachedBuoyancy::aground`).

use super::falls::{STAND_TOLERANCE, STOP, bounds};
use super::relations::LEVEL;
use super::World;
use crate::compose::PlacementTransform;
use crate::math::Exact;
use crate::physics::{BuoyancyState, WATER_DENSITY};
use crate::{LARGEST, Material, Region, SMALLEST, support};

/// The points of a body asked whether they are in water, at most.
const WET_SAMPLES: usize = 128;
/// Water that bears more than this share of a thing's weight leaves too little on the ground to say
/// where it presses.
const MOST_BORNE: f32 = 0.95;
/// The share of a floating thing's points that may be in the ground: a hull touching the bank is
/// afloat, a trunk longer than the pool it is over is not.
const IN_BANK: usize = 10;

/// How a thing is in the water it would float in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Afloat {
    /// The water alone bears it.
    Free,
    /// It lies on the bottom, and stands so.
    Aground,
    /// Neither: it falls.
    Not,
}

impl World {
    /// Over which point (x, z) the element `id` at `tf` weighs on what it stands on: under its centre
    /// of mass `com`, or in water, which bears each part of it that is in it, away from there. `solid`
    /// is points taken evenly from its solid, in its frame.
    pub(super) fn load_over(&mut self, id: u32, solid: &[[f32; 3]], tf: PlacementTransform, com: [f32; 3]) -> [f32; 2] {
        let dry = [com[0], com[2]];
        // Carved, water does not float it, nor ease it (`settle_buoyancy_for`).
        let Some(phys) = self.physics_of(id).filter(|_| !self.find(id).is_some_and(|p| p.is_promoted())) else { return dry };
        let step = solid.len().div_ceil(WET_SAMPLES).max(1);
        let pts: Vec<[f32; 3]> = solid.iter().step_by(step).map(|&p| tf.local_to_world_point(p)).collect();
        let mut out = Vec::new();
        if pts.is_empty() || self.region.sample(&pts, phys.world_span.clamp(SMALLEST, LARGEST), &mut out).is_err() {
            return dry;
        }
        let wet: Vec<[f32; 3]> = pts.iter().zip(&out).filter(|(_, a)| a.material == Material::Water && a.distance <= 0.0).map(|(p, _)| *p).collect();
        let Some(mid) = support::mean(&wet) else { return dry };
        let volume = phys.local_volume_m3 * tf.scale * tf.scale * tf.scale;
        let borne = volume * WATER_DENSITY * (wet.len() as f32 / pts.len() as f32) / phys.world_mass_kg.most(1e-9);
        if borne >= MOST_BORNE {
            return dry;
        }
        [0, 2].map(|a| (com[a] - borne * mid[a]) / (1.0 - borne))
    }

    /// How the element `id`, now at `tf`, is in water that would bear it at the height `y`, if the
    /// bottom is not nearer (`aground`).
    pub(super) fn how_afloat(&mut self, id: u32, tf: PlacementTransform, y: f32, aground: bool) -> Afloat {
        let Some(span) = self.physics_of(id).map(|p| p.world_span.most(1e-4)) else { return Afloat::Free };
        if !aground {
            let there = PlacementTransform { pos: [tf.pos[0], y, tf.pos[2]], ..tf };
            let Some((local, radii)) = self.body_points(id) else { return Afloat::Free };
            let pts: Vec<[f32; 3]> = local.iter().map(|&p| there.local_to_world_point(p)).collect();
            let Some(field) = self.terrain_field(&pts, span.clamp(SMALLEST, LARGEST)) else { return Afloat::Free };
            let inside = field.iter().zip(&radii).filter(|&(d, r)| d - r < -STOP * span).count();
            return if inside * IN_BANK > pts.len() { Afloat::Not } else { Afloat::Free };
        }
        let Some((local, radii)) = self.balls_of(id) else { return Afloat::Free };
        let pts: Vec<[f32; 3]> = local.iter().map(|&p| tf.local_to_world_point(p)).collect();
        let mut stands = vec![false; pts.len()];
        for touch in self.touching(id, &pts, Some(&radii), STAND_TOLERANCE, STAND_TOLERANCE * span, LEVEL).into_values() {
            stands.iter_mut().zip(touch).for_each(|(s, t)| *s |= t);
        }
        let on: Vec<[f32; 2]> = pts.iter().zip(&stands).filter(|(_, s)| **s).map(|(p, _)| [p[0], p[2]]).collect();
        let (solid, com) = self.solid_and_com(id, &local);
        let over = self.load_over(id, &solid, tf, tf.local_to_world_point(com));
        if on.is_empty() || support::overhang(&on, over, 0.0).is_some() { Afloat::Not } else { Afloat::Aground }
    }

    /// Points taken evenly from the element `id`'s solid (its cells; else its `points`), and its centre
    /// of mass, in its own frame.
    pub(super) fn solid_and_com(&mut self, id: u32, points: &[[f32; 3]]) -> (Vec<[f32; 3]>, [f32; 3]) {
        let mid = self.physics_of(id).map_or_else(|| { let (lo, hi) = bounds(points); [0, 1, 2].map(|a| 0.5 * (lo[a] + hi[a])) }, |p| p.local_center);
        match self.solid_centres(id) {
            Some(c) => { let com = support::mean(&c).unwrap_or(mid); (c, com) }
            None => (points.to_vec(), mid),
        }
    }

    /// The element `id`, paddled to where the water bears it as `buoy` says: off the bottom, it rests on
    /// nothing any more.
    pub(super) fn paddled(&mut self, id: u32, buoy: &BuoyancyState) {
        if matches!(buoy, BuoyancyState::Floating { aground: false, .. })
            && let Some(c) = self.floating.get_mut(&id).filter(|c| c.aground)
        {
            c.aground = false;
            // Worked out again where it is next shown.
            c.world_rev = u64::MAX;
            self.rest_on(id, &[]);
        }
    }

    /// The element `id`, slid over the bottom it lies aground on: afloat, if it is deep enough there.
    pub(super) fn refloat(&mut self, id: u32) {
        if self.floating.contains_key(&id) {
            let _ = self.settle_buoyancy_for(id, 0.0);
        }
    }
}
