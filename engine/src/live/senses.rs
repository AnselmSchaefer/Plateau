//! What a living element is told as it wakes besides whether it is wet and whether something is
//! where it will grow (ISLAND_PLAN.md, I5). Each is read once, at that wake, at the probe's point,
//! from what the world already keeps: nothing is reckoned for what sleeps, and nothing is saved, for
//! whoever replays the world reads the same.
//!
//! | what | unit | where from |
//! |---|---|---|
//! | season | share of the year gone, 0 to 1, from the first day of spring | the clock and the rule book's `year` |
//! | light | share of the open sky seen from there, 0 to 1 | nine rays, straight up counted four times; ground, things and leaves are in their way |
//! | warmth | degrees Celsius | the season, how high it is, and what burns within eight metres (`fire`) |
//! | damp | 1 at water, 0 four metres from any | the water's own shape (`Answer::water`) |
//! | kin | how many others from its module live within eight metres | the tiles about it |
//!
//! Every hour of the day is alike: the world has no night.

use super::{TICK_HZ, World};
use crate::compose::{Composed, Marked, PlacedElement};
use crate::math::{self, Exact, len3, sub3};
use crate::rules::tile_of_point;
use crate::wasm::life::Fact;

/// How far off what is in the sky's way is looked for, and water, kin and fires (metres).
const SKY: f32 = 24.0;
const DAMP: f32 = 4.0;
pub(super) const NEAR: f32 = 8.0;
/// How warm it is over the year at the height of nought, how much warmer at its height and colder in
/// its depth (degrees), how much of the year after the longest day it is warmest, and how much colder
/// each metre higher.
const MEAN: f32 = 10.0;
const SWING: f32 = 12.0;
const LATE: f32 = 0.08;
const LAPSE: f32 = 0.0065;

impl World {
    /// How much of the year is gone at this tick of the clock: 0 on the first day of spring, 0.25 on
    /// the first of summer.
    pub fn season(&self) -> f32 {
        let year = u64::from(self.rules.year_long()) * TICK_HZ as u64;
        ((self.clock % year) as f64 / year as f64) as f32
    }

    /// What `need` is at `at`, for the living element `pl`; `None`: it cannot be told there.
    pub(super) fn sense(&self, pl: &PlacedElement, need: Fact, at: [f32; 3]) -> Option<f32> {
        match need {
            Fact::Season => Some(self.season()),
            Fact::Light => self.open_sky(pl.id, at),
            Fact::Warmth => {
                let late = (self.season() - LATE) * std::f32::consts::TAU;
                Some(MEAN + SWING * math::sin(late) - LAPSE * at[1].most(0.0) + self.warmed_by_fires(at))
            }
            Fact::Damp => {
                let mut out = Vec::new();
                self.field_at(&[at], &mut out)?;
                Some((1.0 - out[0].water.most(0.0) / DAMP).clamp(0.0, 1.0))
            }
            Fact::Kin => {
                let [lo, hi] = [-NEAR, NEAR].map(|r| tile_of_point([at[0] + r, 0.0, at[2] + r]));
                let tiles = (lo[0]..=hi[0]).flat_map(|x| (lo[1]..=hi[1]).map(move |z| [x, z]));
                let near = tiles.flat_map(|t| self.wakes.living_on(t)).filter(|&id| {
                    id != pl.id && self.find(id).is_some_and(|o| o.module == pl.module && len3(sub3(o.pos, at)) <= NEAR)
                });
                Some(near.count() as f32)
            }
            Fact::Wet | Fact::Occupied => None,
        }
    }

    /// The ground and the water at `points`, as `observations` asks them.
    fn field_at(&self, points: &[[f32; 3]], out: &mut Vec<crate::Answer>) -> Option<()> {
        let atlas = self.atlas.for_probes(&self.region.region, points).ok()?;
        let mut field = Composed::new(atlas, self.composed());
        field.sample_marked(points, 1.0, out, &mut Marked { skip: &[], water: true, who: Vec::new() }).ok()?;
        out.iter().all(|a| a.distance.is_finite() && a.water.is_finite()).then_some(())
    }

    /// The share of the sky open to `at`, but for the element `id` itself.
    fn open_sky(&self, id: u32, at: [f32; 3]) -> Option<f32> {
        // The tiles any ray may pass over.
        let s = SKY * std::f32::consts::FRAC_1_SQRT_2;
        let about: Vec<[f32; 3]> = [-s, 0.0, s].into_iter().flat_map(|x| [-s, 0.0, s].map(|z| [at[0] + x, at[1], at[2] + z])).collect();
        let atlas = self.atlas.for_probes(&self.region.region, &about).ok()?;
        let mut field = Composed::new(atlas, self.composed());
        let mut out = Vec::new();
        let (mut open, mut all) = (0.0f32, 0.0f32);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        let level = [[0.0, 0.0], [1.0, 0.0], [h, h], [0.0, 1.0], [-h, h], [-1.0, 0.0], [-h, -h], [0.0, -1.0], [h, -h]];
        for (k, [x, z]) in level.into_iter().enumerate() {
            let (dir, share) = if k == 0 { ([0.0, 1.0, 0.0], 4.0) } else { ([x * h, h, z * h], 1.0) };
            all += share;
            if self.scene.shades(at, dir, SKY, id) {
                continue;
            }
            // A little off what it stands on.
            let from = [0, 1, 2].map(|a| f64::from(at[a] + 0.05 * dir[a]));
            let met = crate::body::look_with(from, dir, 1.0, SKY, true, &mut |p| {
                out.clear();
                field.sample_marked(&[p], 1.0, &mut out, &mut Marked { skip: &[id], water: true, who: Vec::new() })?;
                Ok(out[0])
            });
            if met.ok()?.is_none() {
                open += share;
            }
        }
        Some(open / all)
    }
}
