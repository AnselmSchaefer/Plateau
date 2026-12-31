//! The limb aimed at with a saw (hand test, G6): a bough, a chair's leg, a rail. `K` sawed the whole
//! thing through at that height, wherever one aimed; now the stroke goes across the part that is hit,
//! and what comes off is what hangs on it alone.
//!
//! Told from the solid itself, whatever made it, in its element's frame:
//!
//! 1. in from the point hit, through the solid, half way: the limb's middle there;
//! 2. the plane through that which cuts the least: across the limb, if it goes on so for a way; what
//!    ends sooner is the stub of one, and is cut where it leaves what bears it (G75);
//! 3. all the wood joined to it on either side of that cut, in cells a third as wide as the limb:
//!    the side that ends first is what comes off, unless the two are joined elsewhere (a ring);
//! 4. what each piece leaves to the other, in boxes (`support::mask_boxes`), those at the cut halved by
//!    its plane (`Edit::cut`), so both have a flat face there.

use std::collections::{BTreeMap, BTreeSet};

use crate::cut::ClipPlane;
use crate::edit::{Edit, Shape};
use crate::math::{Exact, cos, sin};
use crate::support::{Grid, MAX_CELLS, mask_boxes};

/// Rays about a limb's middle its cross-section is measured by, and how many ways across are tried.
const SPOKES: usize = 12;
const WAYS: usize = 60;
/// Most cells either side of a cut is followed for.
const MOST: usize = 30_000;

/// The signed distances to the solid at points of its element's frame, in that frame's units.
pub trait Ask: FnMut(&[[f32; 3]]) -> Vec<f32> {}
impl<F: FnMut(&[[f32; 3]]) -> Vec<f32>> Ask for F {}

/// What a saw finds where it is aimed.
pub enum Found {
    Limb(Limb),
    /// The stub of a limb, so short that nothing of it comes off by itself.
    Stub,
}

/// What comes off, and how the two are parted.
pub struct Limb {
    /// Whether it is the stub of one, or a limb's last stretch.
    pub stub: bool,
    /// Across the limb, what comes off on its kept side.
    pub plane: ClipPlane,
    /// What is taken from what stays, and from what comes off.
    pub for_rest: Vec<Edit>,
    pub for_part: Vec<Edit>,
    /// Whose each cell about it is: 1 what stays, `PART` what comes off.
    pub grid: Grid,
    pub labels: Vec<u32>,
}

pub const PART: u32 = 2;

impl Limb {
    /// Whether the cell `p` is in comes off.
    pub fn holds(&self, p: [f32; 3]) -> bool {
        let at = [0, 1, 2].map(|a| (p[a] - self.grid.lo[a]) / self.grid.cell);
        (0..3).all(|a| at[a] >= 0.0 && at[a] < self.grid.dims[a] as f32) && self.labels[self.grid.index(at.map(|c| c as usize))] == PART
    }
}

fn along(p: [f32; 3], d: [f32; 3], t: f32) -> [f32; 3] {
    [p[0] + d[0] * t, p[1] + d[1] * t, p[2] + d[2] * t]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(v, v).sqrt();
    (l > 1e-9).then(|| v.map(|c| c / l))
}

/// Two directions square to `n` and to one another.
fn across(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let a = if n[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = unit([a[1] * n[2] - a[2] * n[1], a[2] * n[0] - a[0] * n[2], a[0] * n[1] - a[1] * n[0]]).unwrap_or([1.0, 0.0, 0.0]);
    (u, [n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]])
}

/// A cross-section: square to `way` through `at`, how far the solid goes from there at each spoke.
#[derive(Clone)]
struct Section {
    at: [f32; 3],
    way: [f32; 3],
    far: [f32; SPOKES],
}

impl Section {
    fn area(&self) -> f32 {
        self.far.iter().map(|r| r * r).sum()
    }

    fn mean(&self) -> f32 {
        self.far.iter().sum::<f32>() / SPOKES as f32
    }

    fn widest(&self) -> f32 {
        self.far.iter().copied().fold(0.0, f32::most)
    }

    fn middle(&self) -> [f32; 3] {
        let (u, v) = across(self.way);
        let mut p = self.at;
        let mut whole = 0.0f32;
        let mut off = [0.0f32; 2];
        for (k, r) in self.far.iter().enumerate() {
            let a = std::f32::consts::TAU * k as f32 / SPOKES as f32;
            // The sector's own middle is two thirds out, and it weighs as the square.
            off = [off[0] + r * r * r * 2.0 / 3.0 * cos(a), off[1] + r * r * r * 2.0 / 3.0 * sin(a)];
            whole += r * r;
        }
        if whole > 0.0 {
            p = along(along(p, u, off[0] / whole), v, off[1] / whole);
        }
        p
    }
}

/// The sections of the solid square to each of `ways` through each of `at`, looked at no farther than
/// four times `r`; `None` where it goes on farther some way, or `at` is not in it.
fn sections(ask: &mut impl Ask, at: &[([f32; 3], [f32; 3])], r: f32) -> Vec<Option<Section>> {
    const STEPS: usize = 32;
    let step = 4.0 * r / STEPS as f32;
    let mut pts = Vec::with_capacity(at.len() * SPOKES * STEPS);
    for &(p, way) in at {
        let (u, v) = across(way);
        for k in 0..SPOKES {
            let a = std::f32::consts::TAU * k as f32 / SPOKES as f32;
            let d = [0, 1, 2].map(|i| u[i] * cos(a) + v[i] * sin(a));
            pts.extend((0..STEPS).map(|j| along(p, d, j as f32 * step)));
        }
    }
    let d = ask(&pts);
    at.iter()
        .enumerate()
        .map(|(n, &(at, way))| {
            let mut far = [0.0f32; SPOKES];
            for (k, r) in far.iter_mut().enumerate() {
                let ray = &d[(n * SPOKES + k) * STEPS..][..STEPS];
                let out = ray.iter().position(|d| *d > 0.0).filter(|&j| j > 0)?;
                let (a, b) = (-ray[out - 1], ray[out]);
                *r = step * (out as f32 - 1.0 + if a + b > 0.0 { a / (a + b) } else { 1.0 });
            }
            Some(Section { at, way, far })
        })
        .collect()
}

/// Where to cut what is hit at `hit`: the section of the limb there, across it, if it is one, something
/// that goes on for a way about as thick as it is there; or those of the stub of one, the first where it
/// leaves what bears it, the rest farther out (and whether it is one). `long` is the solid's longest side.
fn section(ask: &mut impl Ask, hit: [f32; 3], long: f32, whole: ClipPlane, all: ([f32; 3], [f32; 3])) -> Option<(Vec<Section>, bool)> {
    let eps = 0.0005 * long;
    let d = ask(&[0, 1, 2].iter().flat_map(|&a| [1.0f32, -1.0].map(|s| { let mut p = hit; p[a] += s * eps; p })).chain([hit]).collect::<Vec<_>>());
    if d[6] > 0.02 * long {
        return None;
    }
    let inwards = unit([d[1] - d[0], d[3] - d[2], d[5] - d[4]])?;
    // From just within, through to the other side.
    let mut t = d[6] + 2.0 * eps;
    let start = t;
    for _ in 0..400 {
        let d = ask(&[along(hit, inwards, t)])[0];
        if d > 0.0 {
            break;
        }
        t += (-d).most(eps);
        if t > long {
            return None;
        }
    }
    let (mut r, mut deep) = (0.5 * (t - start), 0.5 * (t + start));
    // Hit at its end, as on the face of a cut, that way goes along it: its middle is as far in as it is
    // from its sides, where one comes no farther from all of them by going on.
    const IN: usize = 64;
    let step = (t - start) / IN as f32;
    let far: Vec<f32> = ask(&(0..IN).map(|i| along(hit, inwards, start + i as f32 * step)).collect::<Vec<_>>()).into_iter().map(|d| -d).collect();
    let level = (1..IN).find(|&i| far[i] > 0.0 && (i..IN).take_while(|&j| (j - i) as f32 * step <= far[i]).all(|j| far[j] <= 1.03 * far[i]));
    let end = level.is_some_and(|i| r > 1.5 * far[i]);
    if let Some(i) = level.filter(|_| end) {
        (r, deep) = (far[i], start + i as f32 * step);
    }
    // Hit at an edge, that way goes through its corner only: then from there to wherever one is farthest
    // from its sides.
    let through = (r > eps).then(|| across_at(ask, along(hit, inwards, deep), r, end, whole, all)).flatten();
    // What ends sooner than it is thick may be no stub, but a corner or a knob of the limb that bears it:
    // that is looked for too, and is no limb where it is all there is to saw through.
    let short = through.as_ref().is_some_and(|(cuts, stub)| *stub && cuts.len() < 4);
    if through.is_some() && !short {
        return through;
    }
    let mut deeper = || {
        let (mut p, mut far) = (along(hit, inwards, start), 0.0);
        for _ in 0..60 {
            let d = ask(&[0, 1, 2].iter().flat_map(|&a| [1.0f32, -1.0].map(|s| { let mut q = p; q[a] += s * eps; q })).chain([p]).collect::<Vec<_>>());
            if far > eps && -d[6] < 1.03 * far {
                break;
            }
            far = -d[6];
            p = along(p, unit([d[1] - d[0], d[3] - d[2], d[5] - d[4]])?, (0.5 * far).most(eps));
        }
        (far > eps).then(|| across_at(ask, p, far, true, whole, all)).flatten()
    };
    match (through, deeper()) {
        (Some(through), Some((cuts, stub))) => {
            let better = if stub { cuts.len() >= 4 } else { slight(ask, &cuts[0], whole, all) };
            Some(if better { (cuts, stub) } else { through })
        }
        (through, bearer) => bearer.or(through),
    }
}

/// Whether the cut `whole` across all of the solid cuts through more than twice as much as `cut` does.
fn slight(ask: &mut impl Ask, cut: &Section, whole: ClipPlane, all: ([f32; 3], [f32; 3])) -> bool {
    2.0 * cut.area() * 0.5 * std::f32::consts::TAU / (SPOKES as f32) < sawn_by(ask, whole, all)
}

/// `section` through `p`, about the middle of what is hit, `r` from its sides; `end` if it was hit at its
/// end.
fn across_at(ask: &mut impl Ask, p: [f32; 3], r: f32, end: bool, whole: ClipPlane, all: ([f32; 3], [f32; 3])) -> Option<(Vec<Section>, bool)> {
    // The way that cuts the least, over half of all there are, then nearer about the best.
    let golden = 2.399_963_2f32;
    let ways: Vec<_> = (0..WAYS)
        .map(|k| {
            let y = (k as f32 + 0.5) / WAYS as f32;
            let ring = (1.0 - y * y).most(0.0).sqrt();
            let a = golden * k as f32;
            (p, [ring * cos(a), y, ring * sin(a)])
        })
        .collect();
    let least = |of: Vec<Option<Section>>| of.into_iter().flatten().fold(None::<Section>, |b, s| if b.as_ref().is_none_or(|b| s.area() < b.area()) { Some(s) } else { b });
    let mut best = least(sections(ask, &ways, r))?;
    for lean in [0.25f32, 0.12, 0.06, 0.03, 0.015] {
        for _ in 0..3 {
            let (u, v) = across(best.way);
            let near: Vec<_> = [(u, 1.0f32), (u, -1.0), (v, 1.0), (v, -1.0)].iter().filter_map(|&(s, k)| Some((best.at, unit(along(best.way, s, k * lean))?))).collect();
            match least(sections(ask, &near, r)) {
                Some(s) if s.area() < 0.999 * best.area() => best = s,
                _ => break,
            }
        }
        if let Some(s) = sections(ask, &[(best.middle(), best.way)], r).pop().flatten() {
            best = s;
        }
    }
    let mean = best.mean();
    if best.widest() > 3.0 * mean {
        return None;
    }
    // Two of its own thicknesses on, to one side at least, it is still about as thick.
    let on: Vec<_> = [1.0f32, 2.0, -1.0, -2.0].iter().map(|k| (along(best.at, best.way, 2.0 * k * mean), best.way)).collect();
    let on: Vec<bool> = sections(ask, &on, 1.5 * mean).into_iter().map(|s| s.is_some_and(|s| s.area() < 2.0 * best.area() && s.area() > 0.2 * best.area())).collect();
    let mut limb = (on[0] && on[1]) || (on[2] && on[3]);
    if end || !limb {
        let (a, b) = (goes_on(ask, &best, 1.0), goes_on(ask, &best, -1.0));
        let out = match (a.1, b.1) {
            (Goes::Ends, Goes::Borne) => Some((b.0, a.0)),
            (Goes::Borne, Goes::Ends) => Some((a.0, b.0)),
            _ => None,
        };
        // (Not where it is all there is to saw through, as at a pillar's top.)
        if let Some((to_base, to_end)) = out.filter(|_| slight(ask, &best, whole, all)) {
            return Some((to_base.into_iter().rev().chain([best]).chain(to_end).collect(), true));
        }
        limb |= a.1 == Goes::On || b.1 == Goes::On;
    }
    limb.then(|| (vec![best], false))
}

/// How what is cut across somewhere goes on from there: for long, till its end, or till what bears it.
#[derive(Clone, Copy, PartialEq)]
enum Goes {
    On,
    Ends,
    Borne,
}

/// How much of the solid, which is within `all`, the plane `whole` cuts through.
fn sawn_by(ask: &mut impl Ask, whole: ClipPlane, all: ([f32; 3], [f32; 3])) -> f32 {
    const ACROSS: usize = 96;
    let (u, v) = across(whole.normal);
    let mid = [0, 1, 2].map(|a| 0.5 * (all.0[a] + all.1[a]));
    let at = along(mid, whole.normal, whole.offset - dot(mid, whole.normal));
    let wide = [0, 1, 2].map(|a| all.1[a] - all.0[a]);
    let step = dot(wide, wide).sqrt() / ACROSS as f32;
    let place = |k: usize| (k as f32 + 0.5 - 0.5 * ACROSS as f32) * step;
    let pts: Vec<_> = (0..ACROSS * ACROSS).map(|k| along(along(at, u, place(k % ACROSS)), v, place(k / ACROSS))).collect();
    ask(&pts).into_iter().filter(|d| *d <= 0.0).count() as f32 * step * step
}

/// The sections of what is cut at `best`, square to it, from there on one way (`sign`) as long as it is
/// about as thick, and what comes then.
fn goes_on(ask: &mut impl Ask, best: &Section, sign: f32) -> (Vec<Section>, Goes) {
    let mean = best.mean();
    let mut its = Vec::new();
    let mut at = best.at;
    for _ in 0..16 {
        at = along(at, best.way, sign * 0.5 * mean);
        if ask(&[at])[0] > 0.0 {
            return (its, Goes::Ends);
        }
        let Some(s) = sections(ask, &[(at, best.way)], 1.5 * mean).pop().flatten().filter(|s| s.area() < 1.5 * best.area()) else {
            return (its, Goes::Borne);
        };
        // Along it, should it bend.
        at = s.middle();
        its.push(s);
    }
    (its, Goes::On)
}

type Cell = [i32; 3];

/// Cells of side `cell` about `at`, the wood in them asked for once.
struct Lattice {
    at: [f32; 3],
    cell: f32,
    known: BTreeMap<Cell, bool>,
}

impl Lattice {
    fn centre(&self, c: Cell) -> [f32; 3] {
        [0, 1, 2].map(|a| self.at[a] + (c[a] as f32 + 0.5) * self.cell)
    }

    /// Whether there is wood in each of `cells`, asked of those not yet known.
    fn learn(&mut self, ask: &mut impl Ask, cells: &BTreeSet<Cell>) {
        let new: Vec<Cell> = cells.iter().copied().filter(|c| !self.known.contains_key(c)).collect();
        if new.is_empty() {
            return;
        }
        let d = ask(&new.iter().map(|&c| self.centre(c)).collect::<Vec<_>>());
        self.known.extend(new.into_iter().zip(d.into_iter().map(|d| d <= 0.5 * self.cell)));
    }
}

fn beside(c: Cell) -> impl Iterator<Item = Cell> {
    (0..27).filter(|k| *k != 13).map(move |k| [c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1])
}

/// What of the solid is joined to the limb cut at `cut` on the side that ends first, and whether that is
/// the side `cut.way` points to; `None` if the two are joined elsewhere, or neither ends soon.
fn follow(ask: &mut impl Ask, cut: &Section, lattice: &mut Lattice) -> Option<(BTreeSet<Cell>, bool)> {
    let wide = 1.6 * cut.widest() + lattice.cell;
    let place = |l: &Lattice, c: Cell| {
        let p = l.centre(c);
        let v = [0, 1, 2].map(|a| p[a] - cut.at[a]);
        let s = dot(v, cut.way);
        (s, (dot(v, v) - s * s).most(0.0).sqrt())
    };
    // The cells at the cut, each side its own.
    let n = (cut.widest() / lattice.cell) as i32 + 2;
    let about: BTreeSet<Cell> = (-n..n).flat_map(|x| (-n..n).flat_map(move |y| (-n..n).map(move |z| [x, y, z]))).filter(|&c| {
        let (s, r) = place(lattice, c);
        s.abs() <= 1.5 * lattice.cell && r <= cut.widest()
    }).collect();
    lattice.learn(ask, &about);
    let mut found: [BTreeSet<Cell>; 2] = [true, false].map(|up| about.iter().copied().filter(|&c| lattice.known[&c] && (place(lattice, c).0 > 0.0) == up).collect());
    if found.iter().any(BTreeSet::is_empty) {
        return None;
    }
    let mut front = found.clone();
    loop {
        for side in 0..2 {
            let next: BTreeSet<Cell> = front[side]
                .iter()
                .flat_map(|&c| {
                    let (s, r) = place(lattice, c);
                    let l = &*lattice;
                    // Not through the cut.
                    beside(c).filter(move |&n| {
                        let (t, q) = place(l, n);
                        (s > 0.0) == (t > 0.0) || r > wide || q > wide
                    })
                })
                .filter(|c| !found[side].contains(c))
                .collect();
            lattice.learn(ask, &next);
            let next: BTreeSet<Cell> = next.into_iter().filter(|c| lattice.known[c]).collect();
            if next.iter().any(|c| found[1 - side].contains(c)) {
                return None;
            }
            if next.is_empty() {
                return Some((std::mem::take(&mut found[side]), side == 0));
            }
            found[side].extend(next.iter().copied());
            if found[side].len() > MOST {
                return None;
            }
            front[side] = next;
        }
    }
}

/// The limb of a solid that is hit at `hit`, and how it comes off: `None` if what is hit is no limb,
/// or none that comes off by itself. `long` is the solid's longest side, `all` a box that nothing of it
/// is outside of; `whole` is the cut across all of it there; `stamp` is who saws, in the element's units.
pub fn limb(mut ask: impl Ask, long: f32, all: ([f32; 3], [f32; 3]), hit: [f32; 3], whole: ClipPlane, stamp: f32) -> Option<Found> {
    let ask = &mut ask;
    let (cuts, stub) = section(ask, hit, long, whole, all)?;
    let found = cuts.iter().find_map(|cut| parted(ask, cut, long, all, stamp));
    found.map(|limb| Found::Limb(Limb { stub, ..limb })).or(stub.then_some(Found::Stub))
}

/// What comes off cut at `cut`, if it does by itself.
fn parted(ask: &mut impl Ask, cut: &Section, long: f32, all: ([f32; 3], [f32; 3]), stamp: f32) -> Option<Limb> {
    let mut cell = (0.66 * cut.mean()).most(long / 400.0);
    // In cells as fine as there is room for about all that comes off.
    for _ in 0..6 {
        let mut lattice = Lattice { at: cut.at, cell, known: BTreeMap::new() };
        let (part, up) = follow(ask, cut, &mut lattice)?;
        let (mut first, mut last) = ([i32::MAX; 3], [i32::MIN; 3]);
        for c in &part {
            for a in 0..3 {
                first[a] = first[a].min(c[a] - 3);
                last[a] = last[a].max(c[a] + 4);
            }
        }
        let dims = [0, 1, 2].map(|a| (last[a] - first[a]) as usize);
        if dims[0] * dims[1] * dims[2] > MAX_CELLS {
            cell *= 1.3;
            continue;
        }
        let way = if up { cut.way } else { cut.way.map(|c| -c) };
        let plane = ClipPlane::new(way, dot(way, cut.at));
        return masks(ask, &lattice, &part, first, dims, plane, cut, all, stamp);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn masks(ask: &mut impl Ask, lattice: &Lattice, part: &BTreeSet<Cell>, first: Cell, dims: [usize; 3], plane: ClipPlane, cut: &Section, (lo, hi): ([f32; 3], [f32; 3]), stamp: f32) -> Option<Limb> {
    let cell = lattice.cell;
    let corner = [0, 1, 2].map(|a| lattice.at[a] + first[a] as f32 * cell);
    let mut grid = Grid { lo: corner, cell, dims, solid: vec![false; dims[0] * dims[1] * dims[2]] };
    let of = |i: usize| {
        let c = grid.coords(i);
        [0, 1, 2].map(|a| c[a] as i32 + first[a])
    };
    // How near the solid each cell is, those far from all of it left out.
    let (near, asked) = grid.nearness(1.0, ask);
    // Whose each is, those only grazed too: every cell with any of the solid in it is somebody's.
    let mut labels = vec![0u32; grid.len()];
    for &i in &asked {
        if part.contains(&of(i)) {
            labels[i] = PART;
        } else if near[i] <= 0.5 * cell {
            labels[i] = 1;
        }
    }
    grid.share_out(&mut labels, &near);
    // The outermost cells are the one's that stays, and so is all beyond them.
    let edge: Vec<bool> = (0..grid.len()).map(|i| (0..3).any(|a| [0, dims[a] - 1].contains(&grid.coords(i)[a]))).collect();
    for i in (0..labels.len()).filter(|&i| edge[i]) {
        labels[i] = labels[i].min(1);
    }
    for (i, l) in labels.iter().enumerate() {
        grid.solid[i] = *l != 0;
    }
    // About the cut the plane says whose each point is, not the cell it is in; but for what is on the
    // other's side of it and not at it, as a trunk beside its bough.
    let wide = 1.6 * cut.widest() + 2.0 * cell;
    let reach = 0.867 * cell;
    let off: Vec<f32> = (0..grid.len()).map(|i| dot([0, 1, 2].map(|a| grid.centre(i)[a] - cut.at[a]), plane.normal)).collect();
    let at_cut: Vec<bool> = (0..grid.len())
        .map(|i| {
            let v = [0, 1, 2].map(|a| grid.centre(i)[a] - cut.at[a]);
            let aside = (dot(v, v) - off[i] * off[i]).most(0.0).sqrt();
            labels[i] != 0 && !edge[i] && aside <= wide && off[i].abs() <= 3.0 * cell && ((labels[i] == PART) == (off[i] > 0.0) || off[i].abs() <= reach)
        })
        .collect();
    // What is taken from the one that is not `from`: all that is `from`'s.
    let taken = |from: u32| -> Option<Vec<Edit>> {
        const TAKE: u32 = 1;
        const KEEP: u32 = 2;
        let (halves, side) = if from == PART { (plane.flipped(), 1.0) } else { (plane, -1.0) };
        // How far on the side taken each cell at the cut is.
        let beyond = |i: usize| side * off[i];
        let boxes = |what: Vec<u32>| -> Option<Vec<Edit>> {
            if !what.contains(&TAKE) {
                return Some(Vec::new());
            }
            // With nothing to keep in sight, one box does.
            if what.contains(&KEEP) { mask_boxes(&grid, &what, |l| l == TAKE, stamp) } else { Some(vec![all_of(&grid, &what, TAKE, stamp)?]) }
        };
        let each = |of: &dyn Fn(usize) -> u32| (0..labels.len()).map(|i| if labels[i] == 0 { 0 } else { of(i) }).collect::<Vec<_>>();
        // First what is taken at the cut, halved by it: what is kept there is on its other side.
        let mut out = boxes(each(&|i| match (at_cut[i], labels[i] == from) {
            (true, _) => if beyond(i) > -reach { TAKE } else { 0 },
            (false, mine) => if mine { 0 } else { KEEP },
        }))?;
        for e in &mut out {
            e.cut = Some(halves);
        }
        out.extend(boxes(each(&|i| match (at_cut[i], labels[i] == from) {
            (true, _) => if beyond(i) < reach { KEEP } else { 0 },
            (false, mine) => if mine { TAKE } else { KEEP },
        }))?.into_iter().map(all));
        Some(out)
    };
    let for_rest = taken(PART)?;
    let mut for_part = taken(1)?;
    // And all there is beyond what was looked at.
    let (a, b) = (corner, [0, 1, 2].map(|k| corner[k] + dims[k] as f32 * cell));
    let pad = 2.0 * cell;
    let (mut lo, mut hi) = ([0, 1, 2].map(|k| lo[k] - pad), [0, 1, 2].map(|k| hi[k] + pad));
    for k in 0..3 {
        for beyond in [false, true] {
            let (mut l, mut h) = (lo, hi);
            // (The outermost cells of what was looked at too: with none, a skin was left.)
            if beyond { l[k] = b[k] - cell } else { h[k] = a[k] + cell }
            if h[k] > l[k] {
                let half = [0, 1, 2].map(|k| 0.5 * (h[k] - l[k]));
                for_part.push(all(Edit::carve(Shape::Box { half, round: 0.0 }, [0, 1, 2].map(|k| 0.5 * (h[k] + l[k])), 0.0, None, stamp)));
            }
        }
        (lo[k], hi[k]) = (lo[k].most(a[k]), hi[k].least(b[k]));
    }
    Some(Limb { stub: false, plane, for_rest, for_part, grid, labels })
}

/// `e`, a box of a mask, taken whole: beneath a plane above all of it. (What has a plane parted two
/// pieces, and is no notch that weakens one: `World::breaking`.)
fn all(mut e: Edit) -> Edit {
    if let Shape::Box { half, .. } = e.shape {
        e.shape = Shape::Box { half, round: 0.0 };
        e.cut = Some(ClipPlane { normal: [0.0, 1.0, 0.0], offset: e.center[1] + 2.0 * half[1] });
    }
    e
}

/// One box over all the cells of `labels` that are `of`.
fn all_of(grid: &Grid, labels: &[u32], of: u32, stamp: f32) -> Option<Edit> {
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for i in (0..labels.len()).filter(|&i| labels[i] == of) {
        let c = grid.centre(i);
        for a in 0..3 {
            (lo[a], hi[a]) = (lo[a].least(c[a] - 0.8 * grid.cell), hi[a].most(c[a] + 0.8 * grid.cell));
        }
    }
    lo[0].is_finite().then(|| Edit::carve(Shape::Box { half: [0, 1, 2].map(|a| 0.5 * (hi[a] - lo[a])), round: 0.0 }, [0, 1, 2].map(|a| 0.5 * (hi[a] + lo[a])), 0.0, None, stamp))
}
