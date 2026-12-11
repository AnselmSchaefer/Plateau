//! Where a player says they are, held to how they can go (`WORLD_PLAN.md`, R5). Each window walks its
//! own player, so that walking waits for no one; the session, told where they are, sees that they
//! went no faster than they can and through nothing solid. If they did, it does not refuse what they
//! ask: it has them stand as far along as they could have come, and their window moves them there
//! (`session::Replica::take_moved`).
//!
//! It is no simulation of their walk: a claim is checked in itself, at the cost of a ray or three.
//! - **How far**: each player has some seconds of going at their run saved up, spent by the ground
//!   they say they covered and saved again as time passes, so that a connection that held its tongue
//!   and then says it all at once is believed. Falling is free.
//! - **What was done to them** goes on top: a script's push, being thrown from a seat, stepping off
//!   something moving. As fast as that was, for as long as they may be in the air of it.
//! - **Through what**: the straight way from where they were, at three heights of their body, one of
//!   which must be clear. Who is inside something already (built around them) may come out.
//!
//! Not seen: hanging in the air, or being taller than there is room to be.

use crate::body::{Body, GRAVITY};
use crate::math::Exact;
use crate::{Region, Result, SIZES};

/// The most seconds of going saved up.
const MOST_SAVED: f32 = 3.0;
/// How much faster than they can a player may seem to go: their clock is not the session's.
const SPARE: f32 = 1.25;
/// The fastest anyone is pushed: twice what a script may.
const FASTEST_PUSH: f32 = 2.0 * crate::wasm::MAX_IMPULSE;
/// The longest a push is said to carry anyone, in seconds.
const LONGEST_FLIGHT: f32 = 20.0;
/// The heights of a body one of which must have come through clear, as parts of its own.
const CLEAR_AT: [f32; 3] = [0.5, 0.7, 0.9];
/// What is no movement at all, as a part of a body's height.
const STILL: f32 = 0.02;

/// What one player has saved up.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// Seconds of running.
    saved: f32,
    /// How fast they were pushed or carried, and how much longer that may still carry them.
    pushed: f32,
    lasts: f32,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace { saved: MOST_SAVED, pushed: 0.0, lasts: 0.0 }
    }
}

impl Pace {
    /// `dt` seconds have passed.
    pub fn pass(&mut self, dt: f32) {
        self.saved = (self.saved + dt.most(0.0)).least(MOST_SAVED);
        self.lasts = (self.lasts - dt.most(0.0)).most(0.0);
        if self.lasts == 0.0 {
            self.pushed = 0.0;
        }
    }

    /// They, `size` tall, were pushed, or left what moved, at `speed`.
    pub fn push(&mut self, speed: f32, size: f32) {
        let speed = speed.least(FASTEST_PUSH);
        let gravity = GRAVITY * size / SIZES[1].1;
        self.pushed = self.pushed.most(speed);
        self.lasts = self.lasts.most((2.0 + 2.0 * speed / gravity).least(LONGEST_FLIGHT));
    }

    /// Where `was`, who says they are now at `to` (and `size` tall), may be: `None` if there.
    pub fn held(&mut self, area: &mut dyn Region, was: &Body, to: [f64; 3], size: f32) -> Result<Option<[f64; 3]>> {
        let by = [0, 1, 2].map(|a| to[a] - was.feet[a]);
        let far = by.iter().map(|c| c * c).sum::<f64>().sqrt() as f32;
        if far <= STILL * size.least(was.size) {
            return Ok(None);
        }
        // Shrinking, they went as they could when they were tall.
        let as_tall = Body::of_size(size.most(was.size));
        let run = was.run_speed().most(as_tall.run_speed());
        let jump = was.jump_height().most(as_tall.jump_height());
        let leap = (2.0 * GRAVITY * size.most(was.size) / SIZES[1].1 * jump).sqrt();
        let heights = CLEAR_AT.map(|h| h * size.least(was.size));
        let across = ((by[0] * by[0] + by[2] * by[2]).sqrt() as f32) / (SPARE * run + self.pushed);
        let up_clear = (by[1] as f32).most(0.0) / (SPARE * run.most(leap) + self.pushed);
        let takes_clear = across.most(up_clear);
        if takes_clear <= self.saved {
            let (inside, clear) = was.way_clear(area, to, &heights)?;
            if !inside && !clear {
                return Ok(Some(was.feet));
            }
            // Lifted out of what was built about them, they are up at once.
            self.saved -= if inside { across } else { takes_clear };
            return Ok(None);
        }
        // Further than their budget reaches: check whether they are inside something already (so
        // lifting out is free), otherwise cast only as far as their budget lets them go.
        if was.inside_at(area, &heights)? {
            if across <= self.saved {
                self.saved -= across;
                return Ok(None);
            }
            let part = (self.saved / across) as f64;
            self.saved = 0.0;
            return Ok(Some([0, 1, 2].map(|a| was.feet[a] + by[a] * part)));
        }
        if self.saved <= 0.0 {
            return Ok(Some(was.feet));
        }
        let part = (self.saved / takes_clear) as f64;
        let clamped = [0, 1, 2].map(|a| was.feet[a] + by[a] * part);
        let (_, clear) = was.way_clear(area, clamped, &heights)?;
        if !clear {
            return Ok(Some(was.feet));
        }
        self.saved = 0.0;
        Ok(Some(clamped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Answer, Description, Material};

    /// Open air everywhere: lets `Pace` be exercised without a full world.
    struct Air;

    impl Region for Air {
        fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
            out.clear();
            out.resize(points.len(), Answer::new(100.0, Material::Soil));
            Ok(())
        }

        fn describe(&mut self) -> Result<Description> {
            unreachable!()
        }
    }

    #[test]
    fn a_push_raises_the_speed_cap_until_it_expires() {
        let mut area = Air;
        let body = Body::of_size(SIZES[1].1);
        let far = [0.0, 0.0, 30.0];

        // Without a push, 30 m in one step exceeds `MOST_SAVED * SPARE * run_speed` and is clamped.
        let mut plain = Pace::default();
        let clamped = plain.held(&mut area, &body, far, body.size).unwrap().expect("clamped without push");
        assert!(clamped[2] > 10.0 && clamped[2] < 30.0, "{clamped:?}");

        // With a push of 15 m/s, the same 30 m step is allowed without holding back.
        let mut pushed = Pace::default();
        pushed.push(15.0, body.size);
        assert_eq!(pushed.held(&mut area, &body, far, body.size).unwrap(), None);

        // Once the flight window expires, the push clears and normal clamping resumes.
        pushed.pass(LONGEST_FLIGHT);
        assert!(pushed.held(&mut area, &body, far, body.size).unwrap().is_some());
    }
}
