//! The limb aimed at with a saw (hand test, G6): a bough, a chair's leg, a rail. `K` sawed the whole
//! thing through at that height, wherever one aimed; now the stroke goes across the part that is hit,
//! and what comes off is what hangs on it alone.
//!
//! Told from the solid itself, whatever made it, in its element's frame:
//!
//! 1. in from the point hit, through the solid, half way: the limb's middle there;
//! 2. the plane through that which cuts the least: across the limb, if it goes on so for a way;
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

/// What comes off, and how the two are parted.
pub struct Limb {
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

/// The section of the limb hit at `hit`, across it, if what is hit there is a limb: something that
/// goes on for a way about as thick as it is there. `long` is the solid's longest side.
fn section(ask: &mut impl Ask, hit: [f32; 3], long: f32) -> Option<Section> {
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
    let r = 0.5 * (t - start);
    if r < eps {
        return None;
    }
    let p = along(hit, inwards, 0.5 * (t + start));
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
    ((on[0] && on[1]) || (on[2] && on[3])).then_some(best)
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
/// or none that comes off by itself. `lo` and `hi` are the solid's bounds; `stamp` is who saws, in the
/// element's units.
pub fn limb(mut ask: impl Ask, lo: [f32; 3], hi: [f32; 3], hit: [f32; 3], stamp: f32) -> Option<Limb> {
    let ask = &mut ask;
    let long = (0..3).map(|a| hi[a] - lo[a]).fold(0.0, f32::most);
    let cut = section(ask, hit, long)?;
    let mut cell = (0.66 * cut.mean()).most(long / 400.0);
    // In cells as fine as there is room for about all that comes off.
    for _ in 0..6 {
        let mut lattice = Lattice { at: cut.at, cell, known: BTreeMap::new() };
        let (part, up) = follow(ask, &cut, &mut lattice)?;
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
        return masks(ask, &lattice, &part, first, dims, plane, &cut, (lo, hi), stamp);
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
    // How near the solid each cell is, those far from all of it left out four a side at once.
    let mut near = vec![f32::INFINITY; grid.len()];
    let blocks: Vec<[usize; 3]> = (0..dims[2]).step_by(4).flat_map(|z| (0..dims[1]).step_by(4).flat_map(move |y| (0..dims[0]).step_by(4).map(move |x| [x, y, z]))).collect();
    let middles: Vec<_> = blocks.iter().map(|b| [0, 1, 2].map(|a| corner[a] + (b[a] as f32 + 2.0) * cell)).collect();
    let mut asked = Vec::new();
    for (b, _) in blocks.iter().zip(ask(&middles)).filter(|(_, d)| *d <= 4.5 * cell) {
        for (z, y, x) in (0..4).flat_map(|z| (0..4).flat_map(move |y| (0..4).map(move |x| (b[2] + z, b[1] + y, b[0] + x)))) {
            if x < dims[0] && y < dims[1] && z < dims[2] {
                asked.push(grid.index([x, y, z]));
            }
        }
    }
    for (&i, d) in asked.iter().zip(ask(&asked.iter().map(|&i| grid.centre(i)).collect::<Vec<_>>())) {
        near[i] = d;
    }
    // Whose each is: a cell only grazed by the limb is the limb's, where it is next to no other's.
    let mut labels = vec![0u32; grid.len()];
    for &i in &asked {
        if part.contains(&of(i)) {
            labels[i] = PART;
        } else if near[i] <= 0.5 * cell {
            labels[i] = 1;
        }
    }
    let mut grazed = Vec::new();
    for &i in asked.iter().filter(|&&i| labels[i] == 0 && near[i] <= 0.9 * cell) {
        let mut touches = [false; 3];
        for n in beside(of(i)) {
            let n = [0, 1, 2].map(|a| n[a] - first[a]);
            if (0..3).all(|a| n[a] >= 0 && (n[a] as usize) < dims[a]) {
                touches[labels[grid.index(n.map(|c| c as usize))] as usize] = true;
            }
        }
        if touches[PART as usize] && !touches[1] {
            grazed.push(i);
        }
    }
    for i in grazed {
        labels[i] = PART;
    }
    for (i, l) in labels.iter().enumerate() {
        grid.solid[i] = *l != 0;
    }
    // At the cut the plane says what goes: the boxes there may reach beyond it, and take nothing there.
    let wide = 1.6 * cut.widest() + 2.0 * cell;
    let place = |i: usize| {
        let c = grid.centre(i);
        let v = [0, 1, 2].map(|a| c[a] - cut.at[a]);
        let s = dot(v, plane.normal);
        (s, (dot(v, v) - s * s).most(0.0).sqrt())
    };
    let at_cut: Vec<bool> = (0..grid.len()).map(|i| labels[i] != 0 && { let (s, r) = place(i); r <= wide && s.abs() <= 3.0 * cell }).collect();
    let taken = |from: u32| -> Option<Vec<Edit>> {
        let to = 3 - from;
        let keeps = if from == PART { plane.flipped() } else { plane };
        let mut out = Vec::new();
        // First what is taken at the cut, halved by it: what is kept there is on its other side.
        let (mut some, mut far) = (labels.clone(), labels.clone());
        for i in 0..labels.len() {
            let mine = labels[i] == from;
            if at_cut[i] {
                // (What is kept and yet on the side taken, as a trunk beside its bough, stays in the way.)
                if mine { far[i] = 0 } else if (place(i).0 > 0.0) == (to == PART) { some[i] = 0 }
            } else if mine {
                some[i] = 0;
            }
        }
        if some.contains(&from) {
            // With nothing else to keep in sight, one box does.
            let boxes = if some.contains(&to) { mask_boxes(&grid, &some, |l| l == from, stamp)? } else { vec![all_of(&grid, &some, from, stamp)?] };
            for mut e in boxes {
                if let Shape::Box { half, .. } = e.shape {
                    e.shape = Shape::Box { half, round: 0.0 };
                }
                e.cut = Some(keeps);
                out.push(e);
            }
        }
        if far.contains(&from) {
            let boxes = if far.contains(&to) { mask_boxes(&grid, &far, |l| l == from, stamp)? } else { vec![all_of(&grid, &far, from, stamp)?] };
            out.extend(boxes.into_iter().map(all));
        }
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
            // (A cell over what was looked at, where nothing of what comes off is: with none, a skin was left.)
            if beyond { l[k] = b[k] - cell } else { h[k] = a[k] + cell }
            if h[k] > l[k] {
                let half = [0, 1, 2].map(|k| 0.5 * (h[k] - l[k]));
                for_part.push(all(Edit::carve(Shape::Box { half, round: 0.0 }, [0, 1, 2].map(|k| 0.5 * (h[k] + l[k])), 0.0, None, stamp)));
            }
        }
        (lo[k], hi[k]) = (lo[k].most(a[k]), hi[k].least(b[k]));
    }
    Some(Limb { plane, for_rest, for_part, grid, labels })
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
