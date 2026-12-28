//! Engine-managed hydrostatic water bodies & dynamic pond expansion (Phase A).
//!
//! Solves the SDF water limitation (`POC_PLAN.md`, step 1 & Phase A):
//! - Base `.wasm` areas bake their original ponds into `sample()` with a fixed horizontal reach,
//!   so carving outward from a pond bank previously left dry air (and even notched the pond water).
//! - `WaterLog` maintains engine-owned `WaterBody` volumes (`level` + `Vec<WaterBasin>`) composited
//!   **after** all solid `Edit`s and placed SDF elements via exact 1-Lipschitz `water_d.cut(solid_d)`.
//! - Whenever a player carves a solid `Edit` that connects to `Material::Water` (in the base area
//!   or an existing `WaterBody`) below `level`, `WaterLog::expand_from_carve` detects the water
//!   surface level and floods both the new carve and any transitively connected pre-dug dry cavities
//!   at that exact hydrostatic level—while solid `Op::Add` dams automatically cut cleanly through
//!   water and dry pits far from water remain dry!

use std::collections::VecDeque;
use crate::math::Exact;

use wasmtime::bail;

use crate::chunk;
use crate::edit::{Edit, EditLog, Op, Shape};
use crate::{Answer, Material, Region, Result};

/// One geometric pocket belonging to a `WaterBody` (exact `Shape` + `center` expanded by `pad`
/// so the water presses seamlessly into carved dirt walls when cut by `solid_d`, without sticking
/// out into open air).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WaterBasin {
    pub shape: Shape,
    pub center: [f32; 3],
    pub pad: f32,
}

impl WaterBasin {
    pub fn from_edit(edit: &Edit) -> WaterBasin {
        // Pad past the full `smooth_cut` blend radius proportionally to the edit's own scale
        // (tiny 1.7 cm carves get millimetre padding; person carves get proportionate padding)
        // so `d_body == p.y - level` across the entire transition band where `Op::Carve` touched
        // existing pond water (zero seam, zero recession at every scale!).
        let pad = edit.blend + max_f32(0.15 * edit.shape.radius(), 0.002);
        WaterBasin { shape: edit.shape, center: edit.center, pad }
    }

    pub fn validate(&self) -> Result<()> {
        self.shape.validate()?;
        if !self.center.iter().all(|c| c.is_finite()) {
            bail!("water basin center must be finite, got {:?}", self.center);
        }
        if !self.pad.is_finite() || self.pad < 0.0 {
            bail!("water basin pad must be finite and non-negative, got {}", self.pad);
        }
        Ok(())
    }

    /// World AABB enclosing this basin up to `level`.
    pub fn bounds(&self, level: f32) -> ([f32; 3], [f32; 3]) {
        let h = self.shape.half_extents();
        let lo = [self.center[0] - h[0] - self.pad, self.center[1] - h[1] - self.pad, self.center[2] - h[2] - self.pad];
        let hi = [
            self.center[0] + h[0] + self.pad,
            min_f32(self.center[1] + h[1] + self.pad, level),
            self.center[2] + h[2] + self.pad,
        ];
        (lo, hi)
    }

    /// Exact 1-Lipschitz SDF of this basin capped at hydrostatic surface `y = level`.
    #[inline]
    pub fn distance(&self, p: [f32; 3], level: f32) -> f32 {
        let q = [p[0] - self.center[0], p[1] - self.center[1], p[2] - self.center[2]];
        let d_shape = self.shape.distance(q) - self.pad;
        max_f32(p[1] - level, d_shape)
    }
}

/// One hydrostatic water body (an expanded pond/channel or placed spring) at constant height `level`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WaterBody {
    pub id: u32,
    pub level: f32,
    pub seed_point: [f32; 3],
    pub basins: Vec<WaterBasin>,
    pub author: Option<String>,
}

impl WaterBody {
    pub fn validate(&self) -> Result<()> {
        if self.id == 0 {
            bail!("water body id must be >= 1");
        }
        if !self.level.is_finite() {
            bail!("water level must be finite, got {}", self.level);
        }
        if !self.seed_point.iter().all(|c| c.is_finite()) {
            bail!("water seed_point must be finite, got {:?}", self.seed_point);
        }
        if let Some(a) = &self.author
            && (a.is_empty() || a.chars().any(char::is_whitespace))
        {
            bail!("invalid water author `{a}`");
        }
        for b in &self.basins {
            b.validate()?;
        }
        Ok(())
    }

    /// World AABB enclosing all basins of this water body (clipped to `y <= level`).
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for b in &self.basins {
            let (blo, bhi) = b.bounds(self.level);
            if bhi[1] <= blo[1] {
                continue;
            }
            for a in 0..3 {
                lo[a] = min_f32(lo[a], blo[a]);
                hi[a] = max_f32(hi[a], bhi[a]);
            }
        }
        (lo[0].is_finite() && hi[0] > lo[0]).then_some((lo, hi))
    }

    /// Exact 1-Lipschitz SDF of this water body (`min` over all basins).
    #[inline]
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        let mut best = f32::INFINITY;
        for b in &self.basins {
            best = min_f32(best, b.distance(p, self.level));
        }
        best
    }
}

/// Immutable, thread-safe collection of engine-managed `WaterBody`s composited after solid edits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaterLog {
    bodies: Vec<WaterBody>,
    /// Precomputed world AABB per body (`None` if empty or wholly above water level).
    bounds: Vec<Option<([f32; 3], [f32; 3])>>,
    /// Union AABB of all active bodies for fast batch rejection.
    all_bounds: Option<([f32; 3], [f32; 3])>,
    revision: u64,
}

impl WaterLog {
    pub fn new() -> WaterLog {
        WaterLog::default()
    }

    pub fn from_bodies(bodies: Vec<WaterBody>) -> Result<WaterLog> {
        for b in &bodies {
            b.validate()?;
        }
        let mut log = WaterLog { bodies, bounds: Vec::new(), all_bounds: None, revision: 1 };
        log.rebuild_bounds();
        Ok(log)
    }

    pub fn bodies(&self) -> &[WaterBody] {
        &self.bodies
    }

    pub fn is_empty(&self) -> bool {
        self.all_bounds.is_none()
    }

    pub fn all_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        self.all_bounds
    }

    /// Tight world AABB enclosing all basins that differ between `self` and `other` (for targeted
    /// chunk invalidation on undo/redo without rebuilding unrelated chunks).
    pub fn diff_bounds(&self, other: &WaterLog) -> Option<([f32; 3], [f32; 3])> {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut any = false;
        let mut include = |blo: [f32; 3], bhi: [f32; 3]| {
            if bhi[1] <= blo[1] {
                return;
            }
            any = true;
            for a in 0..3 {
                lo[a] = min_f32(lo[a], blo[a]);
                hi[a] = max_f32(hi[a], bhi[a]);
            }
        };
        let contains_basin = |log: &WaterLog, level: f32, basin: &WaterBasin| {
            log.bodies.iter().any(|b| (b.level - level).abs() <= 1e-4 && b.basins.contains(basin))
        };
        for body in &self.bodies {
            for b in &body.basins {
                if !contains_basin(other, body.level, b) {
                    let (blo, bhi) = b.bounds(body.level);
                    include(blo, bhi);
                }
            }
        }
        for body in &other.bodies {
            for b in &body.basins {
                if !contains_basin(self, body.level, b) {
                    let (blo, bhi) = b.bounds(body.level);
                    include(blo, bhi);
                }
            }
        }
        any.then_some((lo, hi))
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn next_id(&self) -> u32 {
        self.bodies.iter().map(|b| b.id).max().unwrap_or(0) + 1
    }

    /// Adds a standalone water body (e.g., player-placed spring/pool) and returns its id.
    pub fn push_body(&mut self, mut body: WaterBody) -> Result<u32> {
        if body.id == 0 {
            body.id = self.next_id();
        }
        body.validate()?;
        let id = body.id;
        self.bodies.push(body);
        self.revision += 1;
        self.rebuild_bounds();
        Ok(id)
    }

    fn rebuild_bounds(&mut self) {
        self.bounds.clear();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut any = false;
        for body in &self.bodies {
            let b = body.bounds();
            if let Some((blo, bhi)) = b {
                any = true;
                for a in 0..3 {
                    lo[a] = min_f32(lo[a], blo[a]);
                    hi[a] = max_f32(hi[a], bhi[a]);
                }
            }
            self.bounds.push(b);
        }
        self.all_bounds = any.then_some((lo, hi));
    }

    /// Composites all active `WaterBody` volumes onto `out` **after** solid edits & SDF elements:
    /// - Solid geometry (`cur.distance < 0`, non-water) always cuts water (`water_d = max(d_body, -solid_d)`),
    ///   so earth/stone dams and carved pond walls stay crisp and watertight.
    /// - Existing `Material::Water` from the base area unions smoothly with expanded basins.
    /// - Air (`cur.distance >= 0`) below `level` inside a basin fills with `Material::Water`, and
    ///   air above `level` receives accurate distance to the water surface.
    pub fn apply_batch(&self, points: &[[f32; 3]], out: &mut [Answer]) {
        let Some((alo, ahi)) = self.all_bounds else { return };
        if points.is_empty() {
            return;
        }
        let mut blo = [f32::INFINITY; 3];
        let mut bhi = [f32::NEG_INFINITY; 3];
        for p in points {
            for a in 0..3 {
                blo[a] = min_f32(blo[a], p[a]);
                bhi[a] = max_f32(bhi[a], p[a]);
            }
        }
        let batch_dist = aabb_to_aabb_distance(blo, bhi, alo, ahi);
        if batch_dist > 0.0 {
            let mut batch_max_d = f32::NEG_INFINITY;
            for ans in out.iter() {
                batch_max_d = max_f32(batch_max_d, ans.distance);
            }
            if batch_max_d <= batch_dist {
                return;
            }
        }

        for (body, b_opt) in self.bodies.iter().zip(&self.bounds) {
            let Some((wlo, whi)) = *b_opt else { continue };
            let bd = aabb_to_aabb_distance(blo, bhi, wlo, whi);
            if bd > 0.0 {
                let mut batch_max_d = f32::NEG_INFINITY;
                for ans in out.iter() {
                    batch_max_d = max_f32(batch_max_d, ans.distance);
                }
                if batch_max_d <= bd {
                    continue;
                }
            }
            for (&p, cur) in points.iter().zip(out.iter_mut()) {
                let pd = point_to_aabb_distance(p, wlo, whi);
                if pd > 0.0 && cur.distance <= pd {
                    continue;
                }
                let d_body = body.distance(p);
                // Its own shape, as an area's water is told apart (`Answer::water`).
                cur.water = min_f32(cur.water, d_body);
                if cur.material == Material::Water {
                    if d_body < cur.distance {
                        cur.distance = d_body;
                    }
                } else {
                    // Exact `water.cut(solid)`: never overwrites solid dirt/stone (`cur.distance < 0`),
                    // fills carved air cavities below `level` right up to the solid wall.
                    let d_water = max_f32(d_body, -cur.distance);
                    if d_water < cur.distance {
                        *cur = Answer { distance: d_water, material: Material::Water, water: cur.water };
                    }
                }
            }
        }
    }

    /// Detects whether a newly applied `Op::Carve` edit connects to existing water (in `world_before`,
    /// which should include the base area + existing edits + existing `WaterLog`). If connected,
    /// floods `new_edit` AND any transitively overlapping earlier `Op::Carve` edits in `edits`
    /// below the detected water level, returning the world AABB `(lo, hi)` of newly flooded basins
    /// for targeted chunk invalidation.
    pub fn expand_from_carve(
        &mut self,
        world_before: &mut dyn Region,
        edits: &EditLog,
        new_edit: &Edit,
        author: Option<String>,
    ) -> Result<Option<([f32; 3], [f32; 3])>> {
        if new_edit.op != Op::Carve {
            return Ok(None);
        }
        let Some((level, seed_point)) = detect_connected_water(world_before, new_edit)? else {
            return Ok(None);
        };
        self.flood_from_seed(world_before, level, seed_point, edits, new_edit, author)
    }

    /// Lets water standing at `level` into `new_edit`, not yet in `edits`, and into what it opens onto.
    /// Each stroke holds it up to the lowest ground on its rim (`levels`): a hole dug by a puddle on
    /// a slope fills to its lower edge, and no water stands over the lawn like a block.
    fn flood_from_seed(
        &mut self,
        world_before: &mut dyn Region,
        level: f32,
        seed_point: [f32; 3],
        edits: &EditLog,
        new_edit: &Edit,
        author: Option<String>,
    ) -> Result<Option<([f32; 3], [f32; 3])>> {
        if new_edit.influence_bounds().0[1] >= level || self.stands_all_over(new_edit, level) {
            return Ok(None);
        }
        let mut hollows = vec![Hollow::new(world_before, new_edit, self.level_in(new_edit), level)?];
        // What water already stands in at this level leads no further: only if the new stroke drains it.
        let mut onward = vec![0];
        let levels = loop {
            self.join_hollows(world_before, level, edits, &mut hollows, onward)?;
            let levels = levels(&hollows);
            onward = (0..hollows.len()).filter(|&i| !hollows[i].led && hollows[i].had.is_some_and(|had| levels[i].is_none_or(|l| l < had - SAME_LEVEL))).collect();
            if onward.is_empty() {
                break levels;
            }
        };

        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut changed = false;
        for (hollow, stands) in hollows.iter().zip(levels) {
            let basin = hollow.basin;
            let stands = stands.filter(|&l| l > basin.bounds(f32::INFINITY).0[1]);
            if hollow.had == stands || hollow.had.zip(stands).is_some_and(|(a, b)| (a - b).abs() <= SAME_LEVEL) {
                continue;
            }
            for body in self.bodies.iter_mut().filter(|b| b.basins.contains(&basin)) {
                body.basins.retain(|b| *b != basin);
            }
            if let Some(stands) = stands {
                // Joined to a body only at the very same height, so distinct pools at different
                // elevations (e.g. a tiny grotto pool 9.8 cm above the main pond!) never merge or
                // lift one another; and what is held in by its rim to none that stands above that.
                let over = if stands < level { 1e-4 } else { SAME_LEVEL };
                let same = self.bodies.iter().position(|b| b.level - stands <= over && stands - b.level <= SAME_LEVEL);
                let at = same.unwrap_or_else(|| {
                    let seed_point = if stands < level { [basin.center[0], stands, basin.center[2]] } else { seed_point };
                    self.bodies.push(WaterBody { id: self.next_id(), level: stands, seed_point, basins: Vec::new(), author: author.clone() });
                    self.bodies.len() - 1
                });
                self.bodies[at].basins.push(basin);
            }
            let (blo, bhi) = basin.bounds(max_f32(hollow.had.unwrap_or(f32::NEG_INFINITY), stands.unwrap_or(f32::NEG_INFINITY)));
            for a in 0..3 {
                lo[a] = min_f32(lo[a], blo[a]);
                hi[a] = max_f32(hi[a], bhi[a]);
            }
            changed = true;
        }
        if !changed {
            return Ok(None);
        }
        self.revision += 1;
        self.rebuild_bounds();
        Ok(Some((lo, hi)))
    }

    /// Whether these waters stand to `level` wherever `edit` digs already, so that it lets none in.
    fn stands_all_over(&self, edit: &Edit, level: f32) -> bool {
        let reach = WaterBasin { shape: edit.shape, center: edit.center, pad: edit.blend };
        let (lo, hi) = reach.bounds(level);
        self.bodies.iter().filter(|b| b.level >= level - SAME_LEVEL).any(|body| {
            let under = |p: [f32; 3]| body.basins.iter().any(|b| b.distance(p, f32::INFINITY) < 0.0);
            [lo[1], 0.5 * (lo[1] + hi[1]), hi[1]].into_iter().all(|y| around(16).all(|dir| under(reach.edge(dir, y))))
        })
    }

    /// How high water stands in what `edit` dug, if it let any in.
    fn level_in(&self, edit: &Edit) -> Option<f32> {
        let basin = WaterBasin::from_edit(edit);
        self.bodies.iter().filter(|b| b.basins.contains(&basin)).map(|b| b.level).reduce(max_f32)
    }

    /// Adds to `hollows` every stroke in `edits` that joins one of those at `onward` below `level`, and,
    /// through those not yet filled to it, every stroke that joins them, so digging a dry basin first
    /// and then breaching the pond's bank floods the whole of it.
    fn join_hollows(&self, world: &mut dyn Region, level: f32, edits: &EditLog, hollows: &mut Vec<Hollow>, onward: Vec<usize>) -> Result<()> {
        let mut queue: VecDeque<usize> = onward.into();
        while let Some(at) = queue.pop_front() {
            hollows[at].led = true;
            let cur = hollows[at].edit;
            let (clo, chi) = cur.influence_bounds();
            let cur_pad = max_f32(0.08 * cur.shape.radius(), 0.002);
            for (idx, candidate) in edits.edits().iter().enumerate() {
                if candidate.op != Op::Carve || hollows.iter().any(|h| h.index == Some(idx)) {
                    continue;
                }
                let (alo, ahi) = candidate.influence_bounds();
                if alo[1] >= level {
                    continue;
                }
                let overlap_x = ahi[0] + cur_pad >= clo[0] && alo[0] - cur_pad <= chi[0];
                let overlap_z = ahi[2] + cur_pad >= clo[2] && alo[2] - cur_pad <= chi[2];
                let lo_y = max_f32(alo[1], clo[1]);
                let hi_y = min_f32(min_f32(ahi[1], chi[1]), level);
                if overlap_x && overlap_z && hi_y + cur_pad >= lo_y {
                    let had = self.level_in(candidate);
                    let mut hollow = Hollow::new(world, candidate, had, max_f32(level, had.unwrap_or(level)))?;
                    hollow.index = Some(idx);
                    hollows.push(hollow);
                    if had.is_none_or(|had| had < level - SAME_LEVEL) {
                        queue.push_back(hollows.len() - 1);
                    }
                }
            }
        }
        Ok(())
    }

    /// What of this water no stroke let in, if `edits` and `another` are those there were: what the
    /// world was opened with, such as a trial's puddles. Basins a stroke made are its shape
    /// (`WaterBasin::from_edit`).
    pub fn given(&self, edits: &EditLog, another: &Edit) -> WaterLog {
        let mut bodies = self.bodies.clone();
        for body in &mut bodies {
            body.basins.retain(|b| {
                let made = |e: &Edit| e.op == Op::Carve && e.center == b.center && e.shape == b.shape && WaterBasin::from_edit(e) == *b;
                !made(another) && !edits.edits().iter().any(made)
            });
        }
        bodies.retain(|b| !b.basins.is_empty());
        let mut log = WaterLog { bodies, bounds: Vec::new(), all_bounds: None, revision: self.revision + 1 };
        log.rebuild_bounds();
        log
    }

    /// Recomputes water expansions deterministically from the water no edit made (`given`), given
    /// `base_region` and an `EditLog` (used on undo/redo so undoing a pond breach cleanly recedes
    /// the water). `authors` are the strokes', in their order.
    pub fn recompute_from_edits(base_region: &mut dyn Region, given: WaterLog, edits: &EditLog, authors: &[Option<String>]) -> Result<WaterLog> {
        let mut water = given;
        let mut replay = EditLog::new();
        for (i, &edit) in edits.edits().iter().enumerate() {
            if edit.op == Op::Carve {
                let detected = {
                    let mut view = ReplayView { base: base_region, edits: &replay, water: &water };
                    detect_connected_water(&mut view, &edit)?
                };
                if let Some((level, seed_point)) = detected {
                    // What stood before the stroke is what the strokes before it let in.
                    let before = water.clone();
                    let mut view = ReplayView { base: base_region, edits: &replay, water: &before };
                    water.flood_from_seed(&mut view, level, seed_point, &replay, &edit, authors.get(i).cloned().flatten())?;
                }
            }
            if let Some(mask) = edits.mask(i) {
                replay.push_masked(edit, std::sync::Arc::clone(mask))?;
            } else {
                replay.push(edit)?;
            }
        }
        Ok(water)
    }

    /// Serializes all `water` and `water-basin` records for `WorldSave`.
    pub fn write_records(&self, out: &mut String) {
        Self::write_body_records(&self.bodies, out);
    }

    /// Serializes a slice of `WaterBody` records without requiring `WaterLog::from_bodies` validation.
    pub(crate) fn write_body_records(bodies: &[WaterBody], out: &mut String) {
        for body in bodies {
            out.push_str(&format!(
                "water {} level {} seed {} {} {}",
                body.id, body.level, body.seed_point[0], body.seed_point[1], body.seed_point[2]
            ));
            if let Some(author) = &body.author {
                out.push_str(&format!(" author {author}"));
            }
            out.push('\n');
            for b in &body.basins {
                let [cx, cy, cz] = b.center;
                match b.shape {
                    Shape::Sphere { radius } => {
                        out.push_str(&format!("water-basin {} sphere {cx} {cy} {cz} {radius} pad {}\n", body.id, b.pad));
                    }
                    Shape::Box { half: [hx, hy, hz], round } => {
                        out.push_str(&format!("water-basin {} box {cx} {cy} {cz} {hx} {hy} {hz} round {round} pad {}\n", body.id, b.pad));
                    }
                    Shape::Cylinder { radius, half_height, round } => {
                        out.push_str(&format!(
                            "water-basin {} cyl {cx} {cy} {cz} {radius} {half_height} round {round} pad {}\n",
                            body.id, b.pad
                        ));
                    }
                }
            }
        }
    }

    pub fn parse_water_line(line: &str, line_no: usize) -> Result<WaterBody> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.len() != 8 && tok.len() != 10 {
            bail!("line {line_no}: expected 8 or 10 tokens in water record, got {}", tok.len());
        }
        let expect = |i: usize, kw: &str| -> Result<()> {
            if tok[i] == kw { Ok(()) } else { bail!("line {line_no}: expected `{kw}`, got `{}`", tok[i]) }
        };
        let pf = |i: usize| -> Result<f32> { tok[i].parse::<f32>().map_err(|e| wasmtime::format_err!("line {line_no}: bad float: {e}")) };
        let id: u32 = tok[1].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad water id: {e}"))?;
        expect(2, "level")?;
        let level = pf(3)?;
        expect(4, "seed")?;
        let seed_point = [pf(5)?, pf(6)?, pf(7)?];
        let author = if tok.len() == 10 {
            expect(8, "author")?;
            Some(tok[9].to_string())
        } else {
            None
        };
        let body = WaterBody { id, level, seed_point, basins: Vec::new(), author };
        body.validate()?;
        Ok(body)
    }

    pub fn parse_basin_line(line: &str, line_no: usize) -> Result<(u32, WaterBasin)> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        let pf = |i: usize| -> Result<f32> {
            tok.get(i)
                .ok_or_else(|| wasmtime::format_err!("line {line_no}: unexpected end of water-basin record"))?
                .parse::<f32>()
                .map_err(|e| wasmtime::format_err!("line {line_no}: bad float: {e}"))
        };
        let expect = |i: usize, kw: &str| -> Result<()> {
            match tok.get(i) {
                Some(&s) if s == kw => Ok(()),
                other => bail!("line {line_no}: expected `{kw}`, got {other:?}"),
            }
        };
        let id: u32 = tok
            .get(1)
            .ok_or_else(|| wasmtime::format_err!("line {line_no}: missing water-basin id"))?
            .parse()
            .map_err(|e| wasmtime::format_err!("line {line_no}: bad water-basin id: {e}"))?;
        let kind = tok.get(2).copied().unwrap_or("");
        let (shape, center, tail) = match kind {
            "sphere" => (Shape::Sphere { radius: pf(6)? }, [pf(3)?, pf(4)?, pf(5)?], 7),
            "box" => {
                let c = [pf(3)?, pf(4)?, pf(5)?];
                let h = [pf(6)?, pf(7)?, pf(8)?];
                expect(9, "round")?;
                (Shape::Box { half: h, round: pf(10)? }, c, 11)
            }
            "cyl" => {
                let c = [pf(3)?, pf(4)?, pf(5)?];
                let r = pf(6)?;
                let hh = pf(7)?;
                expect(8, "round")?;
                (Shape::Cylinder { radius: r, half_height: hh, round: pf(9)? }, c, 10)
            }
            _ => bail!("line {line_no}: unknown water-basin shape `{kind}`"),
        };
        expect(tail, "pad")?;
        let pad = pf(tail + 1)?;
        if tok.len() != tail + 2 {
            bail!("line {line_no}: trailing tokens in water-basin record");
        }
        let basin = WaterBasin { shape, center, pad };
        basin.validate()?;
        Ok((id, basin))
    }
}

/// Water within this of one height, in metres, is one body's.
const SAME_LEVEL: f32 = 0.005;

/// `n` directions across the ground, as `[x, z]` of length one.
pub(crate) fn around(n: usize) -> impl Iterator<Item = [f32; 2]> {
    (0..n).map(move |k| {
        let a = k as f32 * (std::f32::consts::TAU / n as f32);
        [crate::math::cos(a), crate::math::sin(a)]
    })
}

/// A stroke that water may stand in, and what of its rim is not ground.
struct Hollow {
    edit: Edit,
    /// Where it is among the strokes, if it is one of them yet.
    index: Option<usize>,
    basin: WaterBasin,
    /// How high water stood in it, if any did, and how high it could: all water about it.
    had: Option<f32>,
    most: f32,
    /// Whether the strokes that join it were asked after.
    led: bool,
    /// Points of its rim (the edge of its basin) below `most`, and what the world is there.
    rim: Vec<([f32; 3], Rim)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Rim {
    Ground,
    Water,
    Air,
}

impl Hollow {
    fn new(world: &mut dyn Region, edit: &Edit, had: Option<f32>, most: f32) -> Result<Hollow> {
        let basin = WaterBasin::from_edit(edit);
        let size = max_f32(edit.stamp_size, 0.017).least(crate::LARGEST);
        let rim = basin.rim(world, most, size)?;
        Ok(Hollow { edit: *edit, index: None, basin, had, most, led: false, rim })
    }
}

impl WaterBasin {
    /// Where the edge of this basin lies from its middle at the height `y`, along `[x, z]` (of length
    /// one): its shapes are upright and bulge nowhere inward, so it is crossed once.
    fn edge(&self, dir: [f32; 2], y: f32) -> [f32; 3] {
        let h = self.shape.half_extents();
        let (mut inside, mut outside) = (0.0, (h[0] + h[2]) + 2.0 * self.pad);
        let along = |t: f32| [self.center[0] + dir[0] * t, y, self.center[2] + dir[1] * t];
        for _ in 0..24 {
            let mid = 0.5 * (inside + outside);
            if self.distance(along(mid), f32::INFINITY) < 0.0 { inside = mid } else { outside = mid }
        }
        along(outside)
    }

    /// Its rim up to `level` in `world`: in 32 directions at 12 heights, and, where ground gives way to
    /// air or water between two of them, just there.
    fn rim(&self, world: &mut dyn Region, level: f32, size: f32) -> Result<Vec<([f32; 3], Rim)>> {
        const AROUND: usize = 32;
        const HEIGHTS: usize = 12;
        let (lo, hi) = self.bounds(level);
        if hi[1] <= lo[1] {
            return Ok(Vec::new());
        }
        let dirs: Vec<[f32; 2]> = around(AROUND).collect();
        let height = |k: usize| lo[1] + (hi[1] - lo[1]) * (k as f32 + 0.5) / HEIGHTS as f32;
        let mut out = Vec::new();
        let mut ask = |points: &[[f32; 3]]| -> Result<Vec<Rim>> {
            chunk::sample(world, points, size, &mut out)?;
            Ok(out
                .iter()
                .map(|a| match a.material {
                    _ if a.distance > 0.0 => Rim::Air,
                    Material::Water => Rim::Water,
                    m if m.is_solid() => Rim::Ground,
                    _ => Rim::Air,
                })
                .collect())
        };
        let points: Vec<[f32; 3]> = dirs.iter().flat_map(|&d| (0..HEIGHTS).map(move |k| (d, k))).map(|(d, k)| self.edge(d, height(k))).collect();
        let is = ask(&points)?;
        // The height the ground reaches, between the two it was asked at.
        let mut sills: Vec<([f32; 2], f32, f32, Rim)> = Vec::new();
        for (i, &d) in dirs.iter().enumerate() {
            for k in 1..HEIGHTS {
                if is[i * HEIGHTS + k - 1] == Rim::Ground && is[i * HEIGHTS + k] != Rim::Ground {
                    sills.push((d, height(k - 1), height(k), is[i * HEIGHTS + k]));
                }
            }
            if is[(i + 1) * HEIGHTS - 1] == Rim::Ground {
                sills.push((d, height(HEIGHTS - 1), hi[1], Rim::Ground));
            }
        }
        for _ in 0..8 {
            let mids: Vec<[f32; 3]> = sills.iter().map(|&(d, a, b, _)| self.edge(d, 0.5 * (a + b))).collect();
            if mids.is_empty() {
                break;
            }
            for ((_, a, b, over), is) in sills.iter_mut().zip(ask(&mids)?) {
                let mid = 0.5 * (*a + *b);
                if is == Rim::Ground {
                    *a = mid;
                } else {
                    (*b, *over) = (mid, is);
                }
            }
        }
        let mut rim: Vec<_> = points.into_iter().zip(is).collect();
        rim.extend(sills.into_iter().map(|(d, _, b, over)| (self.edge(d, b), over)));
        Ok(rim)
    }
}

/// How high water stands in each of `hollows` once it stands still, the first of them just opened onto
/// it: no higher than the lowest place on its rim where it would run out, or over into another that
/// stands lower; `None` where it does not get to.
fn levels(hollows: &[Hollow]) -> Vec<Option<f32>> {
    let new = &hollows[0].edit;
    // Each hollow's ways out: at what height, and into which others (none: out onto the ground).
    let ways: Vec<Vec<(f32, Vec<usize>)>> = hollows
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let mut ways = Vec::new();
            for &(p, is) in &h.rim {
                let from = new.center;
                if i != 0 && new.shape.distance([p[0] - from[0], p[1] - from[1], p[2] - from[2]]) < 0.0 {
                    ways.push((p[1], vec![0]));
                } else if is != Rim::Ground {
                    let into: Vec<usize> = (0..hollows.len()).filter(|&j| j != i && hollows[j].basin.distance(p, f32::INFINITY) < 0.0).collect();
                    // Water no stroke let in stands where it stood.
                    if !into.is_empty() || is == Rim::Air {
                        ways.push((p[1], into));
                    }
                }
            }
            ways
        })
        .collect();
    let mut level: Vec<f32> = hollows.iter().map(|h| h.most).collect();
    for _ in 0..=hollows.len() {
        let mut still = true;
        for (i, ways) in ways.iter().enumerate() {
            // A film as thin as this over the edge is not seen to stand.
            let film = max_f32(0.01 * hollows[i].edit.shape.radius(), 0.001);
            for (sill, into) in ways {
                let there = into.iter().map(|&j| level[j]).reduce(max_f32);
                let low = max_f32(*sill, there.unwrap_or(*sill));
                if low < level[i] - film {
                    level[i] = low;
                    still = false;
                }
            }
        }
        if still {
            break;
        }
    }
    // Which of them the new stroke's water gets to.
    let mut fed = vec![false; hollows.len()];
    fed[0] = true;
    let mut queue = VecDeque::from([0]);
    while let Some(i) = queue.pop_front() {
        let over = |from: usize, to: usize| ways[from].iter().any(|(sill, into)| *sill < level[i] && into.contains(&to));
        for (j, fed) in fed.iter_mut().enumerate().filter(|(_, fed)| !**fed) {
            if over(i, j) || over(j, i) {
                *fed = true;
                queue.push_back(j);
            }
        }
    }
    (0..hollows.len()).map(|i| if fed[i] { Some(level[i]) } else { hollows[i].had.map(|had| min_f32(had, level[i])) }).collect()
}

/// Probes deterministic vertical columns across and just outside `edit` to find if it touches
/// `Material::Water`, and if so refines the exact hydrostatic water surface `level`.
///
/// Uses 17 horizontal columns (center + 8 inner ring + 8 outer ring) × 16 vertical strata plus a
/// surface-transition pass at every air→solid crossing, so even a 0.5 mm razor-thin shoreline
/// meniscus on a gently sloping `ground * 0.65` beach is detected reliably at Tiny (1.7 cm) and
/// Person (1.7 m) scales.
fn detect_connected_water(region: &mut dyn Region, edit: &Edit) -> Result<Option<(f32, [f32; 3])>> {
    let (lo, hi) = edit.influence_bounds();
    let r = edit.shape.radius();
    let margin = max_f32(0.30 * r, 0.004);
    let plo = [lo[0] - margin, lo[1] - margin, lo[2] - margin];
    let phi = [hi[0] + margin, hi[1] + margin, hi[2] + margin];

    // 17 deterministic XZ columns covering center, inner ring (0.5x), and outer rim (1.0x).
    let cx = 0.5 * (plo[0] + phi[0]);
    let cz = 0.5 * (plo[2] + phi[2]);
    let rx = 0.5 * (phi[0] - plo[0]);
    let rz = 0.5 * (phi[2] - plo[2]);
    const DIAG: f32 = 0.707_106_77;
    const DIRS: [[f32; 2]; 8] = [
        [1.0, 0.0],
        [DIAG, DIAG],
        [0.0, 1.0],
        [-DIAG, DIAG],
        [-1.0, 0.0],
        [-DIAG, -DIAG],
        [0.0, -1.0],
        [DIAG, -DIAG],
    ];
    let mut cols = Vec::with_capacity(17);
    cols.push([cx, cz]);
    for &[dx, dz] in &DIRS {
        cols.push([cx + dx * rx * 0.5, cz + dz * rz * 0.5]);
    }
    for &[dx, dz] in &DIRS {
        cols.push([cx + dx * rx, cz + dz * rz]);
    }

    const NY: usize = 16;
    let mut probes = Vec::with_capacity(cols.len() * NY);
    for &[x, z] in &cols {
        for iy in 0..NY {
            let ty = iy as f32 / (NY - 1) as f32;
            let y = plo[1] + (phi[1] - plo[1]) * ty;
            probes.push([x, y, z]);
        }
    }
    let size = max_f32(edit.stamp_size, 0.017).least(crate::LARGEST);
    let mut out = Vec::new();
    chunk::sample(region, &probes, size, &mut out)?;

    // 1. Pick the highest probe point strictly submerged inside `Material::Water` (`distance <= 0.0`).
    let mut best_water: Option<[f32; 3]> = None;
    for (&p, ans) in probes.iter().zip(&out) {
        if ans.material == Material::Water && ans.distance <= 0.0 && best_water.is_none_or(|b| p[1] > b[1]) {
            best_water = Some(p);
        }
    }

    // 2. Surface-transition & shallow-water fallback:
    //    - Any air probe seeing `Material::Water` directly below steps down by a tiny dip.
    //    - Any vertical air→solid transition straddling a paper-thin (< y_step) beach meniscus
    //      (where `ground * 0.65` can hide shallow water from the air probe above!) probes 3
    //      sub-intervals right inside the transition bracket!
    if best_water.is_none() {
        let y_step = (phi[1] - plo[1]) / (NY - 1) as f32;
        let reach_limit = edit.blend + margin;
        let dip_primary = min_f32(max_f32(0.08 * r, 0.0004), 0.015);
        let mut fine_pts: Vec<[f32; 3]> = Vec::new();

        for ci in 0..cols.len() {
            let base_i = ci * NY;
            for iy in 0..NY {
                let p = probes[base_i + iy];
                let ans = out[base_i + iy];
                if ans.material == Material::Water && ans.distance > 0.0 && ans.distance <= y_step * 1.5 {
                    for dip in [dip_primary, 0.0002] {
                        let sub = [p[0], p[1] - ans.distance - dip, p[2]];
                        if edit.distance(sub) <= reach_limit {
                            fine_pts.push(sub);
                        }
                    }
                }
                if iy + 1 < NY {
                    let ans_up = out[base_i + iy + 1];
                    if ans.distance <= 0.0 && ans_up.distance > 0.0 {
                        let y0 = p[1];
                        let y1 = probes[base_i + iy + 1][1];
                        for frac in [0.15f32, 0.35, 0.55, 0.75] {
                            let sub = [p[0], y0 + (y1 - y0) * frac, p[2]];
                            if edit.distance(sub) <= reach_limit {
                                fine_pts.push(sub);
                            }
                        }
                    }
                }
            }
        }

        if !fine_pts.is_empty() {
            let mut fine_out = Vec::new();
            chunk::sample(region, &fine_pts, size, &mut fine_out)?;
            for (&p, ans) in fine_pts.iter().zip(&fine_out) {
                if ans.material == Material::Water && ans.distance <= 0.0 && best_water.is_none_or(|b| p[1] > b[1]) {
                    best_water = Some(p);
                }
            }
            // One final micro-dip if a fine transition point landed just millimetres above water.
            if best_water.is_none() {
                let mut micro_pts = Vec::new();
                for (&p, ans) in fine_pts.iter().zip(&fine_out) {
                    if ans.material == Material::Water && ans.distance > 0.0 && ans.distance <= y_step {
                        let sub = [p[0], p[1] - ans.distance - 0.0002, p[2]];
                        if edit.distance(sub) <= reach_limit {
                            micro_pts.push(sub);
                        }
                    }
                }
                if !micro_pts.is_empty() {
                    let mut micro_out = Vec::new();
                    chunk::sample(region, &micro_pts, size, &mut micro_out)?;
                    for (&p, ans) in micro_pts.iter().zip(&micro_out) {
                        if ans.material == Material::Water && ans.distance <= 0.0 && best_water.is_none_or(|b| p[1] > b[1]) {
                            best_water = Some(p);
                        }
                    }
                }
            }
        }
    }
    let Some(seed) = best_water else {
        return Ok(None);
    };

    // Refine exact hydrostatic water surface height straight up from the submerged `seed`.
    let mut y_in = seed[1];
    let mut step = max_f32(0.001, r * 0.1).least(0.5);
    let mut y_out = y_in;
    for _ in 0..80 {
        let test_y = y_in + step;
        chunk::sample(region, &[[seed[0], test_y, seed[2]]], size, &mut out)?;
        if out[0].material == Material::Water && out[0].distance <= 0.0 {
            y_in = test_y;
            step = min_f32(step * 1.4, 1.0);
        } else {
            y_out = test_y;
            break;
        }
    }
    if y_out <= y_in {
        y_out = y_in + step;
    }
    // 16 bisection steps -> sub-0.02 mm water surface accuracy so expanded water matches old water seamlessly.
    for _ in 0..16 {
        let mid = 0.5 * (y_in + y_out);
        chunk::sample(region, &[[seed[0], mid, seed[2]]], size, &mut out)?;
        if out[0].material == Material::Water && out[0].distance <= 0.0 {
            y_in = mid;
        } else {
            y_out = mid;
        }
    }
    let level = 0.5 * (y_in + y_out);
    Ok(Some((level, [seed[0], level, seed[2]])))
}

/// Helper `Region` combining base + partial `EditLog` + `WaterLog` during deterministic replay.
struct ReplayView<'a> {
    base: &'a mut dyn Region,
    edits: &'a EditLog,
    water: &'a WaterLog,
}

impl Region for ReplayView<'_> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        self.base.sample(points, size, out)?;
        self.edits.apply_batch(points, out);
        self.water.apply_batch(points, out);
        Ok(())
    }

    fn describe(&mut self) -> Result<crate::Description> {
        self.base.describe()
    }
}

/// Checks whether a world AABB `(lo, hi)` can affect chunk `key` (including border collar & AO), as
/// the viewer whose finest level is `viewer` sees it.
pub fn bounds_affect_chunk(lo: [f32; 3], hi: [f32; 3], key: chunk::Key, viewer: i32) -> bool {
    crate::math::bounds_affect_chunk(lo, hi, key, viewer)
}

use crate::math::{aabb_to_aabb_distance, max_f32, min_f32, point_to_aabb_distance};
