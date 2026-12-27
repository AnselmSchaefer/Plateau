//! What a player built that would fall between a chunk's corners (`chunk`; `docs/HAND_FINDINGS.md`,
//! G57). A chunk is asked at the corners of its cells, and in cells of 25 cm a lintel of 20 cm lies
//! between two rows of them, wherever the grid happens to run: it is not there at all, until one
//! comes close enough for finer cells. An area draws its thin things a cell thick for a far viewer
//! (`chunk::level_size`); a stroke keeps its shape, so a chunk that would lose one is made of finer
//! ones instead (`chunk::make_scattered`), as far as is worth it.
//!
//! **How it is told**, from the corners asked anyway. A surface near a corner crosses one of the
//! edges that meet there, unless what it is of ends before the next corner. So a corner near a
//! surface, all of whose neighbours are on its own side of it, is looked at: what is behind that
//! surface is followed along each axis to the next rows of corners. Where it reaches neither, and is
//! worth showing, it is lost. What is only a corner or an edge of something larger reaches one, and is
//! drawn. So are all things alike: a slab, a beam, a slit, a niche, and the wall left between two
//! rooms that were dug. What reaches one row only, and that just within its side, is drawn as a needle
//! or a blade (`withered`): that is as good as lost.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::chunk::{Key, Mesh};
use crate::math::Exact;
use crate::{Region, Result};

/// How near a corner a surface is looked for, in cells. What is thinner than a cell and wider than a
/// fifth of one comes so near to one row of corners or another.
const NEAR: f32 = 0.4;
/// How far behind the surface what is there is followed from, in cells.
const BEHIND: f32 = 0.05;
/// A row of corners so near the side of what it is alone in, in cells, may draw it too thin.
const JUST_WITHIN: f32 = 0.15;
/// How many corners are looked at at once: it is mostly told from the first few.
const AT_ONCE: usize = 64;

/// The corners of a chunk, as they were asked.
pub struct Corners<'a> {
    /// How many there are a side, and where each is.
    pub side: usize,
    pub at: &'a dyn Fn([usize; 3]) -> [f32; 3],
    pub distance: &'a [f32],
    pub cell: f32,
}

/// Whether something at least `worth` thick, that has only one row of `corners` in it along some axis,
/// is drawn less than half as thick as it is: the surface is put where the distance would be nought were
/// it to change evenly between two corners, and it does not where the one is just within a side.
fn withered(area: &mut dyn Region, corners: &Corners<'_>, asked: &[[usize; 3]], size: f32, worth: f32) -> Result<(bool, usize)> {
    let (n, cell) = (corners.side, corners.cell);
    let of = |i: [usize; 3]| corners.distance[(i[0] * n + i[1]) * n + i[2]];
    let mut alone: Vec<([f32; 3], bool, usize, f32)> = Vec::new();
    for &i in asked {
        let d = of(i);
        if d.abs() >= JUST_WITHIN * cell || i.iter().any(|&c| c == 0 || c + 1 >= n) {
            continue;
        }
        for a in 0..3 {
            let beside = |c: usize| {
                let mut j = i;
                j[a] = c;
                of(j)
            };
            let (lo, hi) = (beside(i[a] - 1), beside(i[a] + 1));
            if (lo < 0.0) != (d < 0.0) && (hi < 0.0) != (d < 0.0) {
                let d = d.abs();
                alone.push(((corners.at)(i), of(i) < 0.0, a, cell * (d / (d + lo.abs()).most(1e-9) + d / (d + hi.abs()).most(1e-9))));
            }
        }
    }
    let by = JUST_WITHIN * cell;
    alone.retain(|(p, ..)| area.built(p.map(|c| c - by), p.map(|c| c + by)));
    let step = alone.len().div_ceil(AT_ONCE).max(1);
    let (mut out, mut samples) = (Vec::new(), 0);
    // To the next corners on both sides, a sixteenth of a cell at a time.
    const STEPS: usize = 16;
    for first in 0..step {
        let some: Vec<&([f32; 3], bool, usize, f32)> = alone.iter().skip(first).step_by(step).collect();
        let across: Vec<[f32; 3]> = some.iter().flat_map(|&&(p, _, a, _)| (1..=STEPS).flat_map(move |k| [1.0, -1.0].map(|way| {
            let mut q = p;
            q[a] += way * cell * k as f32 / STEPS as f32;
            q
        }))).collect();
        crate::chunk::sample(area, &across, size, &mut out)?;
        samples += across.len();
        let thin = some.iter().zip(out.as_chunks::<{ 2 * STEPS }>().0).any(|(&&(_, solid, _, drawn), s)| {
            let way = |side: usize| (0..STEPS).take_while(|k| (s[2 * k + side].drawn() < 0.0) == solid).count();
            let thick = cell * (way(0) + way(1)) as f32 / STEPS as f32;
            thick >= worth && drawn < 0.5 * worth
        });
        if thin {
            return Ok((true, samples));
        }
    }
    Ok((false, samples))
}

/// Whether anything a player built or carved in `area`, at least `worth` metres thick, is between
/// `corners` and reaches none of them, looked for at those of `asked_at`, for a viewer `size` tall; and
/// how many points were asked for it.
pub fn between(area: &mut dyn Region, corners: &Corners<'_>, asked_at: &[[usize; 3]], size: f32, worth: f32) -> Result<(bool, usize)> {
    let (n, cell) = (corners.side, corners.cell);
    let of = |i: [usize; 3]| corners.distance[(i[0] * n + i[1]) * n + i[2]];
    let near: Vec<[usize; 3]> = asked_at.iter().copied().filter(|&i| {
        let d = of(i);
        d.abs() < NEAR * cell
            && i.iter().all(|&c| c > 0 && c + 1 < n)
            && (0..3).all(|a| [i[a] - 1, i[a] + 1].iter().all(|&c| {
                let mut j = i;
                j[a] = c;
                (of(j) < 0.0) == (d < 0.0)
            }))
    }).collect();
    let near: Vec<([f32; 3], f32)> = near.into_iter().map(|i| ((corners.at)(i), of(i))).filter(|(p, _)| {
        let by = NEAR * cell;
        area.built(p.map(|c| c - by), p.map(|c| c + by))
    }).collect();
    let mut out = Vec::new();
    let mut samples = 0;
    // Spread over all of the chunk, so that what is lost along a whole wall is met at once.
    let step = near.len().div_ceil(AT_ONCE).max(1);
    for first in 0..step {
        let some: Vec<([f32; 3], f32)> = near.iter().skip(first).step_by(step).copied().collect();
        // Which way the surface is.
        let h = 0.25 * BEHIND * cell;
        let moved = |p: [f32; 3], a: usize, by: f32| {
            let mut q = p;
            q[a] += by;
            q
        };
        let about: Vec<[f32; 3]> = some.iter().flat_map(|&(p, _)| [0, 1, 2].into_iter().flat_map(move |a| [moved(p, a, h), moved(p, a, -h)])).collect();
        crate::chunk::sample(area, &about, size, &mut out)?;
        samples += about.len();
        let behind: Vec<([f32; 3], bool)> = some.iter().zip(out.as_chunks::<6>().0).filter_map(|(&(p, d), s)| {
            let slope = [0, 1, 2].map(|a| s[2 * a].drawn() - s[2 * a + 1].drawn());
            let long = crate::math::dot3(slope, slope).sqrt();
            let by = if d < 0.0 { d.abs() + BEHIND * cell } else { -(d + BEHIND * cell) };
            (long > 0.5 * h).then(|| ([0, 1, 2].map(|a| p[a] + slope[a] / long * by), d >= 0.0))
        }).collect();
        // What is there, and at the rows of corners to either side of it along each axis.
        let rows = |c: f32| [(c / cell).floor() * cell, (c / cell).floor() * cell + cell];
        let asked: Vec<[f32; 3]> = behind.iter().flat_map(|&(q, _)| {
            std::iter::once(q).chain([0, 1, 2].into_iter().flat_map(move |a| rows(q[a]).map(|c| {
                let mut r = q;
                r[a] = c;
                r
            })))
        }).collect();
        crate::chunk::sample(area, &asked, size, &mut out)?;
        samples += asked.len();
        let lost: Vec<([f32; 3], bool, usize)> = behind.iter().zip(out.as_chunks::<7>().0).filter(|((_, solid), s)| (s[0].drawn() < 0.0) == *solid).flat_map(|(&(q, solid), s)| {
            let is = |k: usize| (s[k].drawn() < 0.0) == solid;
            [0, 1, 2].into_iter().filter(|a| !is(1 + 2 * a) && !is(2 + 2 * a)).map(|a| (q, solid, a)).collect::<Vec<_>>()
        }).collect();
        // How thick it is along that axis, to an eighth of what is worth it.
        const EIGHTHS: usize = 8;
        let across: Vec<[f32; 3]> = lost.iter().flat_map(|&(q, _, a)| (1..=EIGHTHS).flat_map(move |k| {
            let by = worth * k as f32 / EIGHTHS as f32;
            [moved(q, a, by), moved(q, a, -by)]
        })).collect();
        crate::chunk::sample(area, &across, size, &mut out)?;
        samples += across.len();
        let thick = lost.iter().zip(out.as_chunks::<{ 2 * EIGHTHS }>().0).any(|(&(_, solid, _), s)| {
            let way = |side: usize| (0..EIGHTHS).take_while(|k| (s[2 * k + side].drawn() < 0.0) == solid).count();
            way(0) + way(1) + 1 >= EIGHTHS
        });
        if thick {
            return Ok((true, samples));
        }
    }
    let (thin, more) = withered(area, corners, asked_at, size, worth)?;
    Ok((thin, samples + more))
}

/// What a chunk made of finer ones was made of, kept from one time it is made to the next: where the
/// world changed within it, only those of them it reaches are made again. A house of thin parts is up to
/// some sixty of them, a second and a half together, and the next stroke touches a few.
#[derive(Default)]
pub struct Finer(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    /// The world's, as they were made.
    revision: u64,
    made: HashMap<(Key, i32), (Part, u64)>,
    corners: usize,
    clock: u64,
}

/// One of them, for the viewer whose finest level is so.
#[derive(Clone)]
pub(crate) enum Part {
    /// It is made of finer ones again.
    OfFiner,
    /// What it draws, and its surface before that was simplified.
    Whole(Arc<(Option<Mesh>, Mesh)>),
}

impl Part {
    fn corners(&self) -> usize {
        match self {
            Part::OfFiner => 0,
            Part::Whole(m) => m.0.as_ref().map_or(0, |m| m.positions.len()) + m.1.positions.len(),
        }
    }
}

/// The most corners kept, all together: some hundred megabytes.
const MOST_CORNERS: usize = 2_000_000;

impl Finer {
    /// The world is at `revision` now: what `affects` says it changed, of a chunk for a viewer, is let go.
    pub fn changed(&self, revision: u64, affects: &dyn Fn(Key, i32) -> bool) {
        let Ok(mut kept) = self.0.lock() else { return };
        kept.revision = revision;
        kept.made.retain(|&(key, viewer), _| !affects(key, viewer));
        kept.corners = kept.made.values().map(|(p, _)| p.corners()).sum();
    }

    /// The chunk `key` for `viewer`, if it was made of the world as it is at `revision`.
    pub(crate) fn get(&self, key: Key, viewer: i32, revision: u64) -> Option<Part> {
        let mut kept = self.0.lock().ok()?;
        if kept.revision != revision {
            return None;
        }
        kept.clock += 1;
        let now = kept.clock;
        kept.made.get_mut(&(key, viewer)).map(|(part, used)| {
            *used = now;
            part.clone()
        })
    }

    /// Keeps it, unless the world has changed since `revision`. What was not asked for longest goes first.
    pub(crate) fn put(&self, key: Key, viewer: i32, revision: u64, part: Part) {
        let Ok(mut kept) = self.0.lock() else { return };
        if kept.revision != revision {
            return;
        }
        kept.clock += 1;
        let now = kept.clock;
        kept.corners += part.corners();
        if let Some((was, _)) = kept.made.insert((key, viewer), (part, now)) {
            kept.corners -= was.corners();
        }
        if kept.corners > MOST_CORNERS {
            let mut used: Vec<u64> = kept.made.values().map(|(_, used)| *used).collect();
            used.sort_unstable();
            let middle = used[used.len() / 2];
            kept.made.retain(|_, (_, used)| *used > middle);
            kept.corners = kept.made.values().map(|(p, _)| p.corners()).sum();
        }
    }
}
