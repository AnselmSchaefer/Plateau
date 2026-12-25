//! What the world is like at a place and time, for whatever grows, burns or decays there
//! (ISLAND_PLAN.md, I5). Each is worked out from what the world already holds, when it is asked: the
//! clock, the ground's water, what stands between a place and the sky. None is kept, none is chance,
//! so every replica and every replay finds the same.
//!
//! | Fact | Unit | From |
//! |---|---|---|
//! | season | 0 to 1, spring first | the clock, over the rule book's `year` (48 minutes unless it says) |
//! | warmth | °C of the air | the season, and 6.5 °C less a kilometre up |
//! | light | 0 to 1 | the season's sun, and how much of the sky five rays from the place see, 12 m out |
//! | moisture | 0 to 1 | how near water is in the ground, and the season's rain |
//! | kin | how many | other living things within 8 m in a form of the same name |
//!
//! They are asked as a life is (at its wakes, at most sixteen a tick), and by what is warm every half
//! second (`toil`).

use super::World;
use crate::compose::PlacedElement;
use crate::math::{Exact, cos, sin};
use crate::wasm::life::Form;
use crate::{Material, Result};

/// Ticks in a year if the rule book does not say.
pub const YEAR: u64 = 48 * 60 * 60;
/// How near another is to be kin (metres).
pub const KIN_WITHIN: f32 = 8.0;
/// The most living things looked at for kin.
const MOST_KIN: usize = 64;
/// How near water dampens the ground (metres).
const DAMP_WITHIN: f32 = 4.0;
/// The ways to the sky, and how far along each it is asked whether anything is in the way.
const RAYS: [[f32; 3]; 5] = [[0.0, 1.0, 0.0], [0.6, 0.8, 0.0], [-0.6, 0.8, 0.0], [0.0, 0.8, 0.6], [0.0, 0.8, -0.6]];
const ALONG: [f32; 6] = [0.35, 0.8, 1.6, 3.2, 6.0, 12.0];

const TURN: f32 = std::f32::consts::TAU;

impl World {
    /// How far through its year the world is: 0 the first of spring, 0.25 of summer, 0.5 of autumn.
    pub fn season(&self) -> f32 {
        let year = self.rules.year.map_or(YEAR, |m| u64::from(m) * 60 * 60).max(1);
        (self.clock % year) as f32 / year as f32
    }

    /// The air's warmth at `p`, in degrees Celsius.
    pub fn warmth(&self, p: [f32; 3]) -> f32 {
        12.0 + 12.0 * sin(TURN * self.season()) - 0.0065 * p[1].most(0.0)
    }

    /// How strong the sun is this season, 0 to 1.
    fn sun(&self) -> f32 {
        0.65 + 0.35 * sin(TURN * self.season())
    }

    /// How much of the sky is seen from each of `at`, 0 to 1, whatever `id` itself is in the way of.
    fn sky(&self, id: u32, at: &[[f32; 3]]) -> Result<Vec<f32>> {
        let mut points = Vec::with_capacity(at.len() * RAYS.len() * ALONG.len());
        for p in at {
            for ray in RAYS {
                points.extend(ALONG.iter().map(|t| [0, 1, 2].map(|a| p[a] + ray[a] * t)));
            }
        }
        let mut blocked = vec![false; points.len()];
        for (b, a) in blocked.iter_mut().zip(self.field_at(id, &points, crate::SIZES[1].1)?) {
            *b = a.is_some_and(|a| a.material.is_solid() && a.distance <= 0.0);
        }
        if !points.is_empty() {
            let (mut rlo, mut rhi) = (points[0], points[0]);
            for p in &points[1..] {
                for a in 0..3 {
                    rlo[a] = rlo[a].least(p[a]);
                    rhi[a] = rhi[a].most(p[a]);
                }
            }
            let overlaps = |(a, b): ([f32; 3], [f32; 3])| (0..3).all(|k| a[k] <= rhi[k] && b[k] >= rlo[k]);
            let mut boxes = self.scene.area_solid_boxes_overlapping(rlo, rhi);
            boxes.extend(self.runtime.solid_bounds_except(id, &[]).filter(|&b| overlaps(b)));
            boxes.extend(
                self.region
                    .log
                    .sdf_elements
                    .iter()
                    .filter(|e| e.placed.id != id && e.placed.is_promoted() && overlaps((e.world_lo, e.world_hi)))
                    .map(|e| (e.world_lo, e.world_hi)),
            );
            if !boxes.is_empty() {
                for (b, p) in blocked.iter_mut().zip(&points) {
                    if !*b && boxes.iter().any(|&(lo, hi)| (0..3).all(|k| lo[k] <= p[k] && hi[k] >= p[k])) {
                        *b = true;
                    }
                }
            }
        }
        Ok(blocked
            .chunks(RAYS.len() * ALONG.len())
            .map(|of| of.chunks(ALONG.len()).filter(|ray| !ray.iter().any(|b| *b)).count() as f32 / RAYS.len() as f32)
            .collect())
    }

    /// The light at `p`, 0 to 1.
    pub fn light_at(&self, id: u32, p: [f32; 3]) -> Result<f32> {
        Ok(self.sun() * self.sky(id, &[p])?[0])
    }

    /// How damp the ground is at `p`, 0 to 1.
    pub fn moisture_at(&self, id: u32, p: [f32; 3]) -> Result<f32> {
        // Below the surface too: a brook's water is near the ground beside it, not the air above.
        let points = [p, [p[0], p[1] - 0.3, p[2]]];
        let near = self.field_at(id, &points, crate::SIZES[1].1)?.into_iter().flatten().map(|a| if a.material == Material::Water && a.distance < 0.0 { 0.0 } else { a.water.most(0.0) }).fold(f32::INFINITY, f32::least);
        // Rain in spring and autumn.
        let rain = 0.2 + 0.1 * cos(2.0 * TURN * self.season());
        Ok((1.0 - near / DAMP_WITHIN).most(rain).clamp(0.0, 1.0))
    }

    /// How many other living things near `pl` are in a form named as `form` is.
    fn kin(&self, pl: &PlacedElement, form: &Form) -> f32 {
        let near = self.lives.records.iter().filter(|(id, _)| **id != pl.id).filter_map(|(id, r)| {
            let other = self.find(*id)?;
            let d = [0, 1, 2].map(|a| other.pos[a] - pl.pos[a]);
            if crate::math::dot3(d, d) > KIN_WITHIN * KIN_WITHIN || self.is_held(*id) {
                return None;
            }
            let theirs = self.catalog.get(&other.module)?.definition.form(r.value.form).ok()?;
            (theirs.name == form.name).then_some(())
        });
        near.take(MOST_KIN).count() as f32
    }

    /// What the measured fact `fact` is for `pl`, in `form`, at the world point `p`.
    pub(super) fn measured(&self, pl: &PlacedElement, form: &Form, fact: crate::wasm::life::Fact, p: [f32; 3]) -> Result<f32> {
        use crate::wasm::life::Fact;
        Ok(match fact {
            Fact::Season => self.season(),
            Fact::Warmth => self.warmth(p),
            Fact::Light => self.light_at(pl.id, p)?,
            Fact::Moisture => self.moisture_at(pl.id, p)?,
            Fact::Kin => self.kin(pl, form),
            Fact::Wet | Fact::Occupied => unreachable!("answered by yes or no"),
        })
    }
}
