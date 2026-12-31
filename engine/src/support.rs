//! What still holds together, and what holds it up (`WORLD_PLAN.md`, phase G): the arithmetic of
//! support, apart from the world that asks it (`live::falls`).
//!
//! - **Cells**: an element's solid, sampled at the centres of a grid in its own frame, about
//!   `CELLS` along its longest side, solid where the surface is within a quarter of a cell.
//! - **Parts**: the grid's solid cells joined face to face (`Grid::parts`), numbered from the
//!   lowest cell up, so every machine numbers them alike. Before a part comes away, wood thinner
//!   than a cell is looked for between it and the rest (`Grid::join_thin`).
//! - **A plane between**: a part comes away as a new piece cut along a plane that has it on one side
//!   and the rest on the other (`separating_plane`), so a piece is still its element with a clip.
//!   Where no single plane parts them (interlocking, a ring cut round), `mask_boxes` covers the
//!   other part's cells in a small set of rounded box carves (element-local `Edit`s) kept with the
//!   piece, leaving its own cells untouched.
//! - **Footing**: whether a centre of mass stands over the points that hold it (`overhang`), and if
//!   not, which edge it tips over, asked along sixteen directions. A cross-section holds what is
//!   above it while the mass overhangs it by at most `SECTION_GRIP` of the section's width that way
//!   (wood holds a little in tension); a body resting on its contacts has no such grip.
//!
//! Only IEEE arithmetic (`+ - * /`, `sqrt`) and constants: the same bits on every machine.

use std::collections::{BTreeMap, BTreeSet};

use crate::cut::ClipPlane;
use crate::edit::{Edit, Shape};
use crate::math::Exact;

/// Cells along an element's longest side.
pub const CELLS: usize = 48;
/// Fine cells a side of a cell, where wood thinner than a cell is looked for (`Grid::join_thin`).
const FINE: usize = 4;
/// Most cells in a grid, whatever its shape.
pub const MAX_CELLS: usize = 48 * 48 * 48;
/// Most box carves one non-planar component mask may take (`mask_boxes`).
pub const MAX_MASK_BOXES: usize = 128;
/// A cross-section holds what is above it while the mass overhangs it by at most this share of the
/// section's width in that direction: a notch half through holds, one about three-fifths through
/// does not.
pub const SECTION_GRIP: f32 = 0.25;

/// Sixteen directions round the horizontal, as (x, z), from +x towards +z.
pub const DIRECTIONS: [[f32; 2]; 16] = [
    [1.0, 0.0],
    [0.923_879_5, 0.382_683_43],
    [0.707_106_77, 0.707_106_77],
    [0.382_683_43, 0.923_879_5],
    [0.0, 1.0],
    [-0.382_683_43, 0.923_879_5],
    [-0.707_106_77, 0.707_106_77],
    [-0.923_879_5, 0.382_683_43],
    [-1.0, 0.0],
    [-0.923_879_5, -0.382_683_43],
    [-0.707_106_77, -0.707_106_77],
    [-0.382_683_43, -0.923_879_5],
    [0.0, -1.0],
    [0.382_683_43, -0.923_879_5],
    [0.707_106_77, -0.707_106_77],
    [0.923_879_5, -0.382_683_43],
];

/// A grid of cells over an element's local box.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// The corner of the first cell, in the element's frame.
    pub lo: [f32; 3],
    /// A cell's side, in the element's frame.
    pub cell: f32,
    pub dims: [usize; 3],
    pub solid: Vec<bool>,
}

impl Grid {
    /// A grid over `lo..hi` (grown by a cell each way), `cells` along its longest side, all empty;
    /// `None` if the box is empty or not finite.
    pub fn over(lo: [f32; 3], hi: [f32; 3], cells: usize) -> Option<Grid> {
        let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let longest = ext[0].most(ext[1]).most(ext[2]);
        if !(longest.is_finite() && longest > 1e-6) || ext.iter().any(|e| !(e.is_finite() && *e >= 0.0)) {
            return None;
        }
        let mut cell = longest / cells.max(2) as f32;
        let mut dims = [0usize; 3];
        loop {
            for a in 0..3 {
                dims[a] = ((ext[a] / cell) as usize + 3).max(3);
            }
            if dims[0] * dims[1] * dims[2] <= MAX_CELLS {
                break;
            }
            cell *= 1.25;
        }
        let lo = [lo[0] - cell, lo[1] - cell, lo[2] - cell];
        Some(Grid { lo, cell, dims, solid: vec![false; dims[0] * dims[1] * dims[2]] })
    }

    pub fn len(&self) -> usize {
        self.solid.len()
    }

    pub fn is_empty(&self) -> bool {
        self.solid.is_empty()
    }

    pub fn index(&self, c: [usize; 3]) -> usize {
        (c[2] * self.dims[1] + c[1]) * self.dims[0] + c[0]
    }

    pub fn coords(&self, i: usize) -> [usize; 3] {
        let x = i % self.dims[0];
        let y = (i / self.dims[0]) % self.dims[1];
        let z = i / (self.dims[0] * self.dims[1]);
        [x, y, z]
    }

    /// The centre of cell `i`, in the element's frame.
    pub fn centre(&self, i: usize) -> [f32; 3] {
        let c = self.coords(i);
        [0, 1, 2].map(|a| self.lo[a] + (c[a] as f32 + 0.5) * self.cell)
    }

    /// The part (`labels`, from `parts`) of the solid cell nearest `p` (in the element's frame): the
    /// part a point on or in it belongs to. 0 if no cell is solid.
    pub fn part_at(&self, labels: &[u32], p: [f32; 3]) -> u32 {
        let d2 = |i: usize| {
            let c = self.centre(i);
            (0..3).map(|a| (c[a] - p[a]) * (c[a] - p[a])).sum::<f32>()
        };
        (0..labels.len().min(self.len())).filter(|&i| labels[i] != 0).min_by(|&a, &b| d2(a).total_cmp(&d2(b)).then(a.cmp(&b))).map_or(0, |i| labels[i])
    }

    /// How near the solid each cell's centre is, by `ask` (signed distances to it at points of the
    /// element's frame, never too long): those surely farther than `far` cells from all of it left out,
    /// four a side at once, at infinity. And which were asked.
    pub fn nearness(&self, far: f32, ask: &mut dyn FnMut(&[[f32; 3]]) -> Vec<f32>) -> (Vec<f32>, Vec<usize>) {
        let dims = self.dims;
        let mut near = vec![f32::INFINITY; self.len()];
        let blocks: Vec<[usize; 3]> = (0..dims[2]).step_by(4).flat_map(|z| (0..dims[1]).step_by(4).flat_map(move |y| (0..dims[0]).step_by(4).map(move |x| [x, y, z]))).collect();
        let middles: Vec<_> = blocks.iter().map(|b| [0, 1, 2].map(|a| self.lo[a] + (b[a] as f32 + 2.0) * self.cell)).collect();
        let mut asked = Vec::new();
        for (b, _) in blocks.iter().zip(ask(&middles)).filter(|(_, d)| *d <= (far + 3.5) * self.cell) {
            for (z, y, x) in (0..4).flat_map(|z| (0..4).flat_map(move |y| (0..4).map(move |x| (b[2] + z, b[1] + y, b[0] + x)))) {
                if x < dims[0] && y < dims[1] && z < dims[2] {
                    asked.push(self.index([x, y, z]));
                }
            }
        }
        for (&i, d) in asked.iter().zip(ask(&asked.iter().map(|&i| self.centre(i)).collect::<Vec<_>>())) {
            near[i] = d;
        }
        (near, asked)
    }

    /// Gives every cell that may hold any of the solid, by how `near` it is (`nearness`), to one of the
    /// parts in `labels`: that of the cells it is next to, from those outwards, or else the nearest's.
    /// So each bit of the solid, thinner than a cell too, is somebody's.
    pub fn share_out(&self, labels: &mut [u32], near: &[f32]) {
        let holds = |i: usize| near[i] <= 0.867 * self.cell;
        let beside = |i: usize| {
            let c = self.coords(i);
            (0..27usize).filter(|k| *k != 13).filter_map(move |k| {
                let step = [k % 3, k / 3 % 3, k / 9];
                let mut n = c;
                for a in 0..3 {
                    n[a] = (c[a] + step[a]).checked_sub(1).filter(|v| *v < self.dims[a])?;
                }
                // By a face, an edge or a corner.
                Some((self.index(n), 4 >> step.iter().filter(|s| **s != 1).count().saturating_sub(1)))
            })
        };
        let mut next: BTreeSet<usize> = (0..labels.len()).filter(|&i| labels[i] != 0).flat_map(beside).map(|(j, _)| j).filter(|&j| labels[j] == 0 && holds(j)).collect();
        while !next.is_empty() {
            let given: Vec<(usize, u32)> = next
                .iter()
                .map(|&i| {
                    let mut by: BTreeMap<u32, u32> = BTreeMap::new();
                    for (j, w) in beside(i).filter(|(j, _)| labels[*j] != 0) {
                        *by.entry(labels[j]).or_default() += w;
                    }
                    (i, by.into_iter().max_by_key(|&(l, w)| (w, std::cmp::Reverse(l))).map_or(0, |(l, _)| l))
                })
                .collect();
            for &(i, l) in &given {
                labels[i] = l;
            }
            next = given.iter().flat_map(|&(i, _)| beside(i)).map(|(j, _)| j).filter(|&j| labels[j] == 0 && holds(j)).collect();
        }
        let apart: Vec<(usize, u32)> = (0..labels.len()).filter(|&i| labels[i] == 0 && holds(i)).map(|i| (i, self.part_at(labels, self.centre(i)))).collect();
        for (i, l) in apart {
            labels[i] = l;
        }
    }

    /// The solid cells joined face to face: each cell's part (0 for empty, else from 1), and how
    /// many parts. Parts are numbered in the order their first cell comes.
    pub fn parts(&self) -> (Vec<u32>, u32) {
        let mut label = vec![0u32; self.solid.len()];
        let mut count = 0u32;
        let mut stack = Vec::new();
        for start in 0..self.solid.len() {
            if !self.solid[start] || label[start] != 0 {
                continue;
            }
            count += 1;
            label[start] = count;
            stack.push(start);
            while let Some(i) = stack.pop() {
                let c = self.coords(i);
                for (a, step) in [(0usize, -1isize), (0, 1), (1, -1), (1, 1), (2, -1), (2, 1)] {
                    let n = c[a] as isize + step;
                    if n < 0 || n as usize >= self.dims[a] {
                        continue;
                    }
                    let mut nc = c;
                    nc[a] = n as usize;
                    let j = self.index(nc);
                    if self.solid[j] && label[j] == 0 {
                        label[j] = count;
                        stack.push(j);
                    }
                }
            }
        }
        (label, count)
    }

    /// Joins the parts `of` (in `labels`, from `parts`) to whatever wood thinner than a cell joins them
    /// to: the empty cells next to them that some wood is in are asked in `FINE` cells a side, and
    /// those beyond, as far as that wood goes. `ask` gives the signed distances to the solid at points
    /// in the element's frame, in its units. Parts joined take the lowest of their labels.
    ///
    /// (Whether a limb of 3 to 5 cm shows as an unbroken row of cells of 7 cm depends on where the grid
    /// begins, and that on the height it was sawn at: hand test, G42.)
    pub fn join_thin(&self, labels: &mut [u32], of: &[u32], mut ask: impl FnMut(&[[f32; 3]]) -> Vec<f32>) {
        const ALL: usize = FINE * FINE * FINE;
        let top = labels.iter().copied().max().unwrap_or(0) as usize;
        // Whose is whose: the parts first, then the fine cells, as they are found.
        let mut whose: Vec<usize> = (0..=top).collect();
        fn root(whose: &mut [usize], mut i: usize) -> usize {
            while whose[i] != i {
                whose[i] = whose[whose[i]];
                i = whose[i];
            }
            i
        }
        // The lower is the root, so a part is, of any that has one.
        let join = |whose: &mut Vec<usize>, a: usize, b: usize| {
            let (a, b) = (root(whose, a), root(whose, b));
            whose[a.max(b)] = a.min(b);
        };
        let beside = |i: usize| {
            let c = self.coords(i);
            [(0usize, false), (0, true), (1, false), (1, true), (2, false), (2, true)].into_iter().filter_map(move |(a, up)| {
                let mut n = c;
                n[a] = if up { c[a] + 1 } else { c[a].checked_sub(1)? };
                (n[a] < self.dims[a]).then(|| (a, up, self.index(n)))
            })
        };
        let sub = |k: usize| [k % FINE, k / FINE % FINE, k / (FINE * FINE)];
        let fine = self.cell / FINE as f32;
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut cells: BTreeMap<usize, [Option<usize>; ALL]> = BTreeMap::new();
        let mut next: Vec<usize> = (0..labels.len()).filter(|&i| labels[i] != 0 && of.contains(&labels[i])).flat_map(beside).map(|(_, _, j)| j).filter(|&j| labels[j] == 0 && seen.insert(j)).collect();
        while !next.is_empty() {
            let centres: Vec<[f32; 3]> = next.iter().map(|&i| self.centre(i)).collect();
            let near: Vec<usize> = next.iter().zip(ask(&centres)).filter(|(_, d)| *d <= 0.866_025_4 * self.cell).map(|(&i, _)| i).collect();
            let pts: Vec<[f32; 3]> = near
                .iter()
                .flat_map(|&i| {
                    let c = self.coords(i);
                    (0..ALL).map(move |k| [0, 1, 2].map(|a| self.lo[a] + c[a] as f32 * self.cell + (sub(k)[a] as f32 + 0.5) * fine))
                })
                .collect();
            let d = ask(&pts);
            next = Vec::new();
            for (n, &i) in near.iter().enumerate() {
                let mut its = [None; ALL];
                for (k, one) in its.iter_mut().enumerate() {
                    if d[n * ALL + k] <= 0.25 * fine {
                        *one = Some(whose.len());
                        whose.push(whose.len());
                    }
                }
                for k in 0..ALL {
                    let Some(me) = its[k] else { continue };
                    for (a, stride) in [(0, 1), (1, FINE), (2, FINE * FINE)] {
                        if sub(k)[a] + 1 < FINE
                            && let Some(other) = its[k + stride]
                        {
                            join(&mut whose, me, other);
                        }
                    }
                }
                for (a, up, j) in beside(i) {
                    let stride = [1, FINE, FINE * FINE][a];
                    let side = if up { FINE - 1 } else { 0 };
                    let mut reaches = false;
                    for k in (0..ALL).filter(|&k| sub(k)[a] == side) {
                        let Some(me) = its[k] else { continue };
                        reaches = true;
                        if labels[j] != 0 {
                            join(&mut whose, me, labels[j] as usize);
                        } else if let Some(other) = cells.get(&j).and_then(|c| c[if up { k + stride - FINE * stride } else { k + FINE * stride - stride }]) {
                            join(&mut whose, me, other);
                        }
                    }
                    if reaches && labels[j] == 0 && seen.insert(j) {
                        next.push(j);
                    }
                }
                cells.insert(i, its);
            }
        }
        for l in labels.iter_mut().filter(|l| **l != 0) {
            *l = root(&mut whose, *l as usize) as u32;
        }
    }
}

/// Directions a plane between two parts is looked for along, in the element's frame: its three
/// axes, the twelve between pairs of them, and `extra` (the world's up, in that frame).
fn plane_normals(extra: [f32; 3]) -> Vec<[f32; 3]> {
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let mut ns = vec![[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    for (a, b) in [(0, 1), (1, 2), (0, 2)] {
        for s in [1.0, -1.0] {
            let mut n = [0.0; 3];
            n[a] = H;
            n[b] = H * s;
            ns.push(n);
        }
    }
    let l = (extra[0] * extra[0] + extra[1] * extra[1] + extra[2] * extra[2]).sqrt();
    if l > 1e-6 {
        ns.insert(0, extra.map(|c| c / l));
    }
    ns
}

/// A plane, in the element's frame, with every cell of `part` on its kept side and every other solid
/// cell on the other, half way across the gap between them: level in the world (`up`, the world's
/// up in the element's frame) if a level plane parts them, so what is not solid (leaves) goes with
/// the part above; else along whichever direction looked at leaves the widest gap. `None` if none
/// parts them.
pub fn separating_plane(grid: &Grid, labels: &[u32], part: u32, up: [f32; 3]) -> Option<ClipPlane> {
    let mut best: Option<(f32, ClipPlane)> = None;
    let half = 0.5 * grid.cell;
    for (k, n) in plane_normals(up).into_iter().enumerate() {
        if k == 1 && best.is_some() {
            break;
        }
        // How far a cell reaches along `n` from its centre.
        let reach = half * (n[0].abs() + n[1].abs() + n[2].abs());
        let (mut part_lo, mut part_hi, mut rest_lo, mut rest_hi) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
        for (i, &l) in labels.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let c = grid.centre(i);
            let d = n[0] * c[0] + n[1] * c[1] + n[2] * c[2];
            if l == part {
                part_lo = part_lo.least(d);
                part_hi = part_hi.most(d);
            } else {
                rest_lo = rest_lo.least(d);
                rest_hi = rest_hi.most(d);
            }
        }
        if !part_lo.is_finite() || !rest_lo.is_finite() {
            continue;
        }
        // The part above the rest along `n`, or below it.
        for (gap, plane) in [
            ((part_lo - reach) - (rest_hi + reach), ClipPlane::new(n, 0.5 * (part_lo + rest_hi))),
            ((rest_lo - reach) - (part_hi + reach), ClipPlane::new(n, 0.5 * (rest_lo + part_hi)).flipped()),
        ] {
            if gap >= 0.0 && best.as_ref().is_none_or(|(g, _)| gap > *g) {
                best = Some((gap, plane));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// Element-local `Op::Carve` boxes (`Shape::Box`, `blend = 0`) that take every cell whose label is to be
/// removed (`remove`) and nothing of any other: used when no single `separating_plane` parts two
/// components (interlocking or ring-cut pieces), and to saw a limb off (`limb`).
///
/// Every cell with any of the solid in it has a label (`Grid::share_out`), and the boxes end at the
/// cells' faces. So the boxes for either side, each the other's, leave each bit of the solid to one of
/// the two. (With boxes padded instead, what was too thin for the cells to see stayed with both: hand
/// test, G72.) Cells without one are in nobody's way and are merged into large slabs, so a ring cut
/// needs few boxes. Returns `None` if either side is empty or the cover would exceed `MAX_MASK_BOXES`.
pub fn mask_boxes(grid: &Grid, labels: &[u32], remove: impl Fn(u32) -> bool, stamp_size: f32) -> Option<Vec<Edit>> {
    let [nx, ny, nz] = grid.dims;
    let total = grid.len();
    if labels.len() != total || total == 0 {
        return None;
    }
    let mut blocked = vec![false; total];
    let mut uncovered = vec![false; total];
    let (mut any_keep, mut any_remove) = (false, false);
    for (i, &l) in labels.iter().enumerate() {
        if l == 0 {
            continue;
        }
        if remove(l) {
            uncovered[i] = true;
            any_remove = true;
        } else {
            blocked[i] = true;
            any_keep = true;
        }
    }
    if !any_keep || !any_remove {
        return None;
    }

    // 3D prefix sum over `blocked` for O(1) box emptiness checks (`i32` avoids unsigned underflow
    // during inclusion-exclusion; max sum is MAX_CELLS = 110_592).
    let (px, py) = (nx + 1, ny + 1);
    let pidx = |x: usize, y: usize, z: usize| (z * py + y) * px + x;
    let mut pref = vec![0i32; px * py * (nz + 1)];
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let v = blocked[grid.index([x, y, z])] as i32;
                pref[pidx(x + 1, y + 1, z + 1)] = v
                    + pref[pidx(x, y + 1, z + 1)]
                    + pref[pidx(x + 1, y, z + 1)]
                    + pref[pidx(x + 1, y + 1, z)]
                    - pref[pidx(x, y, z + 1)]
                    - pref[pidx(x, y + 1, z)]
                    - pref[pidx(x + 1, y, z)]
                    + pref[pidx(x, y, z)];
            }
        }
    }
    let has_blocked = |lo: [usize; 3], hi: [usize; 3]| -> bool {
        let s = pref[pidx(hi[0], hi[1], hi[2])]
            - pref[pidx(lo[0], hi[1], hi[2])]
            - pref[pidx(hi[0], lo[1], hi[2])]
            - pref[pidx(hi[0], hi[1], lo[2])]
            + pref[pidx(lo[0], lo[1], hi[2])]
            + pref[pidx(lo[0], hi[1], lo[2])]
            + pref[pidx(hi[0], lo[1], lo[2])]
            - pref[pidx(lo[0], lo[1], lo[2])];
        s != 0
    };

    const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let mut boxes: Vec<([usize; 3], [usize; 3])> = Vec::new();
    // The box from `lo` to `hi` grown as far as nothing is in its way, whichever way of growing it takes
    // the most cells not yet taken.
    let grown = |from: ([usize; 3], [usize; 3]), uncovered: &[bool]| {
        let mut candidates: Vec<([usize; 3], [usize; 3])> = Vec::with_capacity(6);
        for order in ORDERS {
            let (mut lo, mut hi) = from;
            for a in order {
                while lo[a] > 0 {
                    let mut try_lo = lo;
                    try_lo[a] -= 1;
                    if has_blocked(try_lo, hi) {
                        break;
                    }
                    lo = try_lo;
                }
                while hi[a] < grid.dims[a] {
                    let mut try_hi = hi;
                    try_hi[a] += 1;
                    if has_blocked(lo, try_hi) {
                        break;
                    }
                    hi = try_hi;
                }
            }
            if !candidates.contains(&(lo, hi)) {
                candidates.push((lo, hi));
            }
        }
        let mut best = candidates[0];
        let mut best_score = (0usize, 0usize);
        for (lo, hi) in candidates {
            let row = |z: usize, y: usize| uncovered[grid.index([lo[0], y, z])..grid.index([lo[0], y, z]) + hi[0] - lo[0]].iter().filter(|u| **u).count();
            let covered = (lo[2]..hi[2]).flat_map(|z| (lo[1]..hi[1]).map(move |y| (z, y))).map(|(z, y)| row(z, y)).sum::<usize>();
            let vol = (hi[0] - lo[0]) * (hi[1] - lo[1]) * (hi[2] - lo[2]);
            if (covered, vol) > best_score {
                best_score = (covered, vol);
                best = (lo, hi);
            }
        }
        best
    };
    let removed = uncovered.clone();
    for i in 0..total {
        if !uncovered[i] {
            continue;
        }
        if boxes.len() >= MAX_MASK_BOXES {
            return None;
        }
        let c = grid.coords(i);
        let (lo, hi) = grown((c, c.map(|v| v + 1)), &uncovered);
        for (z, y) in (lo[2]..hi[2]).flat_map(|z| (lo[1]..hi[1]).map(move |y| (z, y))) {
            let row = grid.index([lo[0], y, z]);
            uncovered[row..row + hi[0] - lo[0]].fill(false);
        }
        boxes.push((lo, hi));
    }
    // Where two boxes only meet, what they took is as if there still, a sheet without thickness: a point
    // there is no way from open. So cells side by side that are all taken are all in one box.
    for step in [[1, 1, 1], [1, 1, 0], [1, 0, 1], [0, 1, 1], [1, 0, 0], [0, 1, 0], [0, 0, 1]] {
        for i in (0..total).filter(|&i| !blocked[i]) {
            let lo = grid.coords(i);
            let hi = [0, 1, 2].map(|a| lo[a] + step[a] + 1);
            let some = || (lo[2]..hi[2]).any(|z| (lo[1]..hi[1]).any(|y| (lo[0]..hi[0]).any(|x| removed[grid.index([x, y, z])])));
            if (0..3).any(|a| hi[a] > grid.dims[a]) || !some() || has_blocked(lo, hi) || boxes.iter().any(|(l, h)| (0..3).all(|a| l[a] <= lo[a] && h[a] >= hi[a])) {
                continue;
            }
            if boxes.len() >= MAX_MASK_BOXES {
                break;
            }
            boxes.push(grown((lo, hi), &removed));
        }
    }
    let stamp = stamp_size.most(1e-4);
    let edit = |(lo, hi): ([usize; 3], [usize; 3])| {
        let (lo, hi) = (lo.map(|v| v as f32), hi.map(|v| v as f32));
        let center = [0, 1, 2].map(|a| grid.lo[a] + 0.5 * (lo[a] + hi[a]) * grid.cell);
        Edit::carve(Shape::Box { half: [0, 1, 2].map(|a| 0.5 * (hi[a] - lo[a]) * grid.cell), round: 0.0 }, center, 0.0, None, stamp)
    };
    Some(boxes.into_iter().map(edit).collect())
}

/// How a mass at `com` stands over the points `points` that hold it, all seen from above as (x, z):
/// `None` if it stands; else the direction it tips (from the sixteen) and which of `points` it tips
/// over (the farthest that way). `grip` is how far it may overhang, as a share of the points' width
/// that way. Nothing to stand on, it tips (over nothing).
pub fn overhang(points: &[[f32; 2]], com: [f32; 2], grip: f32) -> Option<([f32; 2], usize)> {
    if points.is_empty() {
        return Some(([1.0, 0.0], 0));
    }
    let mut worst: Option<(f32, [f32; 2], usize)> = None;
    for u in DIRECTIONS {
        let (mut hi, mut lo, mut at) = (f32::NEG_INFINITY, f32::INFINITY, 0);
        for (i, p) in points.iter().enumerate() {
            let d = (p[0] - com[0]) * u[0] + (p[1] - com[1]) * u[1];
            if d > hi {
                hi = d;
                at = i;
            }
            lo = lo.least(d);
        }
        let width = (hi - lo).most(0.0);
        // Beyond its farthest point that way, by more than it may.
        let over = -hi - grip * width;
        if over > 0.0 && worst.as_ref().is_none_or(|(w, _, _)| over > *w) {
            worst = Some((over, u, at));
        }
    }
    worst.map(|(_, u, at)| (u, at))
}

/// The mean of `points`.
pub fn mean(points: &[[f32; 3]]) -> Option<[f32; 3]> {
    if points.is_empty() {
        return None;
    }
    let mut s = [0.0f64; 3];
    for p in points {
        for a in 0..3 {
            s[a] += p[a] as f64;
        }
    }
    let n = points.len() as f64;
    Some(s.map(|v| (v / n) as f32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_and_the_plane_between_them() {
        let mut g = Grid::over([0.0; 3], [1.0, 4.0, 1.0], 16).unwrap();
        // A post with a gap a cell high half way up.
        for i in 0..g.len() {
            let c = g.centre(i);
            let in_post = (0.25..0.75).contains(&c[0]) && (0.25..0.75).contains(&c[2]) && (0.0..4.0).contains(&c[1]);
            g.solid[i] = in_post && !(1.9..2.2).contains(&c[1]);
        }
        let (labels, n) = g.parts();
        assert_eq!(n, 2);
        let top = labels[(0..g.len()).find(|&i| g.solid[i] && g.centre(i)[1] > 3.0).unwrap()];
        let plane = separating_plane(&g, &labels, top, [0.0, 1.0, 0.0]).unwrap();
        assert_eq!(plane.normal, [0.0, 1.0, 0.0]);
        assert!((1.9..2.2).contains(&plane.offset), "{plane:?}");
    }

    #[test]
    fn wood_thinner_than_a_cell_joins_its_parts() {
        // Two knobs and a rod between them, a third of a cell in radius and aslant, whole or with a gap.
        let rod = |gap: f32| {
            move |p: &[f32; 3]| {
                let len = |v: [f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                let (a, b) = ([0.4, 0.4, 0.4], [3.1, 1.5, 0.7]);
                let to = |q: [f32; 3]| [0, 1, 2].map(|k| p[k] - q[k]);
                let ab = [0, 1, 2].map(|k| b[k] - a[k]);
                let t = ((to(a)[0] * ab[0] + to(a)[1] * ab[1] + to(a)[2] * ab[2]) / (len(ab) * len(ab))).clamp(0.0, 1.0);
                let along = len(to([0, 1, 2].map(|k| a[k] + t * ab[k]))) - 0.07;
                let gone = 0.5 * gap - (t - 0.5).abs() * len(ab);
                (len(to(a)) - 0.35).least(len(to(b)) - 0.35).least(along.most(gone))
            }
        };
        for (gap, whole) in [(0.0, true), (0.4, false)] {
            let solid = rod(gap);
            let mut g = Grid::over([0.0; 3], [3.5, 1.9, 1.1], 17).unwrap();
            for i in 0..g.len() {
                g.solid[i] = solid(&g.centre(i)) <= 0.0;
            }
            let (mut labels, n) = g.parts();
            assert!(n > 1, "its cells alone say it is in {n} parts");
            let of: Vec<u32> = (2..=n).collect();
            g.join_thin(&mut labels, &of, |pts| pts.iter().map(&solid).collect());
            let at = |p: [f32; 3]| labels[(0..g.len()).min_by(|&a, &b| {
                let d = |i: usize| { let c = g.centre(i); (0..3).map(|k| (c[k] - p[k]) * (c[k] - p[k])).sum::<f32>() };
                d(a).total_cmp(&d(b))
            }).unwrap()];
            assert_eq!(at([0.4, 0.4, 0.4]) == at([3.1, 1.5, 0.7]), whole, "with a gap of {gap}");
        }
    }

    #[test]
    fn a_mass_overhanging_tips_over_the_far_edge() {
        let disc: Vec<[f32; 2]> = (0..64).map(|k| k as f32 / 64.0 * std::f32::consts::TAU).map(|a| [crate::math::cos(a), crate::math::sin(a)]).collect();
        assert!(overhang(&disc, [0.0, 0.0], 0.0).is_none(), "over its middle it stands");
        let (u, at) = overhang(&disc, [1.3, 0.0], 0.0).expect("beyond its edge it tips");
        assert_eq!(u, [1.0, 0.0]);
        assert_eq!(at, 0, "over the point farthest east");
        // Half a disc, the mass over its straight edge: held with grip, not without.
        let half: Vec<[f32; 2]> = disc.iter().copied().filter(|p| p[0] <= 0.0).collect();
        assert!(overhang(&half, [0.05, 0.0], SECTION_GRIP).is_none());
        let third: Vec<[f32; 2]> = disc.iter().copied().filter(|p| p[0] <= -0.5).collect();
        assert!(overhang(&third, [0.0, 0.0], SECTION_GRIP).is_some());
    }

    #[test]
    fn a_ring_cut_island_has_no_separating_plane_and_splits_by_mask_boxes() {
        let mut g = Grid::over([-1.0, 0.0, -1.0], [1.0, 0.5, 1.0], 24).unwrap();
        // A hollow outer ring surrounding a central island at the same height, with a 1-cell gap.
        for i in 0..g.len() {
            let c = g.centre(i);
            if !(0.05..0.45).contains(&c[1]) {
                continue;
            }
            let r = (c[0] * c[0] + c[2] * c[2]).sqrt();
            g.solid[i] = r <= 0.28 || (0.62..=0.95).contains(&r);
        }
        let (labels, n) = g.parts();
        assert_eq!(n, 2);
        let island = labels[(0..g.len()).find(|&i| g.solid[i] && g.centre(i)[0].abs() < 0.1 && g.centre(i)[2].abs() < 0.1).unwrap()];
        assert!(separating_plane(&g, &labels, island, [0.0, 1.0, 0.0]).is_none(), "surrounded on all sides");

        let for_ring = mask_boxes(&g, &labels, |l| l == island, g.cell).expect("boxes covering the island");
        let for_island = mask_boxes(&g, &labels, |l| l != island, g.cell).expect("boxes covering the ring");
        assert!(for_ring.len() <= 8, "compact cover of island: {}", for_ring.len());
        assert!(for_island.len() <= 24, "compact cover of ring: {}", for_island.len());
        for boxes in [&for_ring, &for_island] {
            for e in boxes {
                e.validate().unwrap();
            }
        }
        // Every removed cell is carved whole; every kept cell stays untouched, to its corners.
        for (i, &l) in labels.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let taken = |boxes: &[Edit], p: [f32; 3]| boxes.iter().any(|e| e.distance(p) < 0.0);
            let c = g.centre(i);
            for corner in 0..8 {
                let p = [0, 1, 2].map(|a| c[a] + if corner >> a & 1 == 0 { -0.49 } else { 0.49 } * g.cell);
                assert_eq!((taken(&for_ring, p), taken(&for_island, p)), (l == island, l != island), "cell {i}");
            }
            // Among cells all taken no two boxes only meet: a corner of eight is a cell deep in one.
            let at = g.coords(i);
            for (boxes, takes_island) in [(&for_ring, true), (&for_island, false)] {
                let round = (0..8).map(|k| labels[g.index([0, 1, 2].map(|a| at[a] + (k >> a & 1)))]);
                if (l == island) == takes_island && round.into_iter().all(|x| x == 0 || (x == island) == takes_island) {
                    let p = c.map(|v| v + 0.5 * g.cell);
                    assert!(boxes.iter().any(|e| e.distance(p) < -0.99 * g.cell), "by cell {i}");
                }
            }
        }
    }

    #[test]
    fn whatever_is_too_thin_for_the_cells_is_one_part_s_only() {
        // Two posts, and on each a thorn a tenth of a cell thick that reaches past the other's side.
        let solid = |p: &[f32; 3]| {
            let bar = |lo: [f32; 3], hi: [f32; 3]| (0..3).map(|a| (lo[a] - p[a]).most(p[a] - hi[a])).fold(f32::NEG_INFINITY, f32::most);
            let post = |x: f32| bar([x, 0.0, 0.0], [x + 0.6, 2.0, 0.6]);
            post(0.0).least(post(1.4)).least(bar([0.5, 0.93, 0.93], [1.9, 0.95, 0.95])).least(bar([0.5, 0.9, 0.3], [0.55, 0.95, 0.95]))
        };
        let mut g = Grid::over([0.0; 3], [2.0, 2.0, 1.0], 12).unwrap();
        for i in 0..g.len() {
            g.solid[i] = solid(&g.centre(i)) <= 0.0;
        }
        let (mut labels, n) = g.parts();
        assert_eq!(n, 2, "the thorn is not seen");
        let mut ask = |pts: &[[f32; 3]]| pts.iter().map(solid).collect::<Vec<_>>();
        let (near, _) = g.nearness(1.0, &mut ask);
        g.share_out(&mut labels, &near);
        let boxes = [1, 2].map(|l| mask_boxes(&g, &labels, |x| x == l, g.cell).unwrap());
        for k in 0..400 {
            let p = [0.5 + 1.4 * (k as f32 + 0.5) / 400.0, 0.94, 0.94];
            let left = boxes.iter().filter(|b| b.iter().all(|e| e.distance(p) > 0.0)).count();
            assert_eq!(left, 1, "at {p:?}");
        }
    }
}
