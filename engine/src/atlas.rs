//! Multi-area world atlas & seamless border stitching (POC_PLAN.md, step 9).
//!
//! Arranges one or more 64 m × 64 m areas on an integer tile grid `(gx, gz)`:
//! tile `(gx, gz)` covers world `x ∈ [gx * 64, (gx + 1) * 64]`, `z ∈ [gz * 64, (gz + 1) * 64]`.
//!
//! - **Single-tile fast path**: a 1-tile atlas at `(0, 0)` delegates directly to the underlying
//!   `Region` with zero overhead and bit-identical answers.
//! - **Seamless C¹ border blending**: within `SEAM_HALF` metres of any shared edge between two
//!   present tiles, `Atlas::sample` queries both tiles in local coordinates and blends their SDF
//!   distances with a symmetric deterministic smoothstep (extending bilinearly at 4-tile corners).
//!   Small border height or detail-noise differences become a gentle slope invisible to giants,
//!   persons, and tiny players alike.
//! - **Per-tile `Scene` & runtime plugins**: each tile keeps its own local `[0, 64]` coordinate
//!   space and isolated `SceneWorld` owner (`tile_owner(idx)`), so existing `.wasm` areas work at
//!   any grid position without recompiling and without colliding with player-placed elements.
//! - **Border extraction (`BorderProfile`)**: samples any `Region` along one of its four edges
//!   (ground heights, underwater bed heights, water level, and materials) to feed directly into
//!   `laws::borders_match` and Claude's adjacent-area prompt.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use crate::math::Exact;

use wasmtime::bail;

use crate::compose::PlacementTransform;
use crate::reach::{HIGHEST, LOWEST};
use crate::scene::{Applied, SceneWorld, tile_owner};
use crate::landscape::{Landscape, Window};
use crate::{Answer, Borders, Compiled, Description, Edge, ElementBounds, Material, Place, PlayerState, Region, Result, SIZES, Scene, Seen, WIDTH, Wasm, chunk, nearest, nearest_with};

/// Half-width in metres of the smooth C¹ SDF blend band on each side of a shared tile border.
/// At 1.5 m (3.0 m total band), the maximum blend slope contribution for a 0.15 m border tolerance
/// is `0.075` (4.3°), staying well below Lipschitz 1.0 and tiny-scale step limits while leaving
/// `START = (32, 60)` and interior features completely untouched.
pub const SEAM_HALF: f32 = 1.5;

/// Cardinal side of a 64 m square area (north `-z`, east `+x`, south `+z`, west `-x`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    North,
    East,
    South,
    West,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::North, Side::East, Side::South, Side::West];

    pub fn name(self) -> &'static str {
        match self {
            Side::North => "north",
            Side::East => "east",
            Side::South => "south",
            Side::West => "west",
        }
    }

    pub fn from_name(s: &str) -> Option<Side> {
        match s.trim().to_ascii_lowercase().as_str() {
            "north" | "n" => Some(Side::North),
            "east" | "e" => Some(Side::East),
            "south" | "s" => Some(Side::South),
            "west" | "w" => Some(Side::West),
            _ => None,
        }
    }

    pub fn opposite(self) -> Side {
        match self {
            Side::North => Side::South,
            Side::East => Side::West,
            Side::South => Side::North,
            Side::West => Side::East,
        }
    }

    /// Grid offset `[dgx, dgz]` from a tile to the neighbour on this side.
    pub fn step(self) -> [i32; 2] {
        match self {
            Side::North => [0, -1],
            Side::East => [1, 0],
            Side::South => [0, 1],
            Side::West => [-1, 0],
        }
    }

    /// The declared `Edge` on this side of `borders`.
    pub fn edge(self, borders: &Borders) -> &Edge {
        match self {
            Side::North => &borders.north,
            Side::East => &borders.east,
            Side::South => &borders.south,
            Side::West => &borders.west,
        }
    }

    /// Local `(x, z)` point along this edge at distance `s ∈ [0, WIDTH]` from its first corner
    /// (north/south run west→east along `x`; east/west run north→south along `z`).
    pub fn edge_point(self, s: f32) -> [f32; 2] {
        match self {
            Side::North => [s, 0.0],
            Side::East => [WIDTH, s],
            Side::South => [s, WIDTH],
            Side::West => [0.0, s],
        }
    }

    /// Unit inward horizontal normal `[nx, nz]` pointing from this edge into the area's interior.
    pub fn inward_normal(self) -> [f32; 2] {
        match self {
            Side::North => [0.0, 1.0],
            Side::East => [-1.0, 0.0],
            Side::South => [0.0, -1.0],
            Side::West => [1.0, 0.0],
        }
    }

    /// Coordinate axis that varies along this edge (`"x"` for north/south, `"z"` for east/west).
    pub fn along_axis(self) -> &'static str {
        match self {
            Side::North | Side::South => "x",
            Side::East | Side::West => "z",
        }
    }

    /// Human-readable equation of this edge in local metres.
    pub fn equation(self) -> &'static str {
        match self {
            Side::North => "z = 0",
            Side::East => "x = 64",
            Side::South => "z = 64",
            Side::West => "x = 0",
        }
    }
}

/// One sampled column along an area's border edge (as seen by a person, `1.7 m`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderSample {
    /// Coordinate along the edge (`0.0..=64.0` m).
    pub s: f32,
    /// Height of the topmost surface (water surface if water is present, else solid ground).
    pub surface_y: f32,
    /// Height of the topmost solid ground (below the water surface when `water.is_some()`).
    pub solid_y: f32,
    /// Material of the topmost surface (`Material::Water` when water is present).
    pub material: Material,
    /// Material of the solid ground (underwater bed material when `water.is_some()`, else `material`).
    pub solid_material: Material,
    /// Water surface height at this station, if water is present.
    pub water: Option<f32>,
}

/// Extracted profile of one edge of an area (`65` stations at `s = 0..=64` m), used both to brief
/// Claude when generating an adjacent area and to verify border continuity.
#[derive(Clone, Debug)]
pub struct BorderProfile {
    pub side: Side,
    pub area_name: String,
    pub samples: Vec<BorderSample>,
    pub declared: Edge,
}

impl BorderProfile {
    /// Extracts the 65-station (`0..=64` m) border profile along `side` of `area`.
    pub fn extract(area: &mut dyn Region, side: Side) -> Result<BorderProfile> {
        let d = area.describe()?;
        let samples = sample_edge(area, side, WIDTH as usize)?;
        Ok(BorderProfile { side, area_name: d.name, samples, declared: side.edge(&d.borders).clone() })
    }

    /// Ground heights at each integer metre `0..=64` (top solid ground, including underwater beds).
    pub fn solid_heights(&self) -> Vec<f32> {
        self.samples.iter().map(|s| s.solid_y).collect()
    }

    /// Common water level along this edge, if any sampled station has water.
    pub fn water_level(&self) -> Option<f32> {
        let mut sum = 0.0f32;
        let mut count = 0usize;
        for s in &self.samples {
            if let Some(w) = s.water {
                sum += w;
                count += 1;
            }
        }
        if count > 0 { Some(sum / count as f32) } else { self.declared.water }
    }

    /// Formats this neighbour's edge as instructions + a copy-pasteable Rust height table for the
    /// new area's matching edge `my_side` (`my_side == self.side.opposite()`).
    pub fn describe_for_prompt(&self, my_side: Side) -> String {
        let axis = my_side.along_axis();
        let const_name = format!("{}_GROUND", my_side.name().to_ascii_uppercase());
        let mut out = format!(
            "### {} edge (`{}`) — meets **{}** (its {} edge)\n\n",
            capitalize(my_side.name()),
            my_side.equation(),
            self.area_name,
            self.side.name()
        );

        // Copy-pasteable 65-element ground height array.
        out.push_str(&format!(
            "Solid ground heights every metre along `{axis} = 0..=64` (use `edge_height(&{const_name}, p.{axis})` to interpolate cleanly):\n\n```rust\nconst {const_name}: [f32; 65] = [\n"
        ));
        for row in self.samples.chunks(11) {
            out.push_str("    ");
            for (i, s) in row.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(&format!("{:.3},", s.solid_y));
            }
            out.push('\n');
        }
        out.push_str("];\n```\n\n");

        // Water summary.
        let water_runs = collect_runs(&self.samples, |s| s.water.is_some());
        if water_runs.is_empty() {
            out.push_str("- **Water along this edge**: none (keep dry land along this edge).\n");
        } else {
            let level = self.water_level().unwrap_or(0.0);
            let spans: Vec<String> = water_runs
                .iter()
                .map(|&(a, b)| format!("{axis} = {:.0}..{:.0} m", self.samples[a].s, self.samples[b].s))
                .collect();
            out.push_str(&format!(
                "- **Water along this edge**: water level `y = {level:.3}` m across {} (match this water level within 5 cm and continue the shoreline smoothly).\n",
                spans.join(", ")
            ));
        }

        // Material runs along the edge.
        let mut mat_runs: Vec<(usize, usize, Material, Material)> = Vec::new();
        for (i, s) in self.samples.iter().enumerate() {
            if let Some(last) = mat_runs.last_mut()
                && last.2 == s.material
                && last.3 == s.solid_material
            {
                last.1 = i;
            } else {
                mat_runs.push((i, i, s.material, s.solid_material));
            }
        }
        let mat_desc: Vec<String> = mat_runs
            .iter()
            .map(|&(a, b, m, sm)| {
                let range = if a == b {
                    format!("{axis} = {:.0} m", self.samples[a].s)
                } else {
                    format!("{axis} = {:.0}..{:.0} m", self.samples[a].s, self.samples[b].s)
                };
                if m == Material::Water {
                    format!("{range}: water (bed: {})", sm.name())
                } else {
                    format!("{range}: {}", m.name())
                }
            })
            .collect();
        out.push_str(&format!("- **Surface materials along this edge**: {}.\n", mat_desc.join("; ")));
        out.push_str(&format!(
            "- **Blend smoothly**: match these heights (within 15 cm), water level (within 5 cm), and materials right along `{}`, \
             fade into your interior terrain over 4–8 m, and keep walls, cliffs, or steep obstacles at least 3 m back from the seam.\n\n",
            my_side.equation()
        ));
        out
    }
}

/// Samples `steps + 1` evenly spaced columns from `s = 0.0` to `s = WIDTH` along `side` of `area`
/// (inset `0.05 m` into the area along `inward_normal`) at `Size::Person` (`1.7 m`), finding both
/// top surface and underwater solid ground height + materials.
pub fn sample_edge(area: &mut dyn Region, side: Side, steps: usize) -> Result<Vec<BorderSample>> {
    sample_edge_within(area, side, steps, &|_| (HIGHEST, LOWEST))
}

/// As `sample_edge`, each column looked down from and to the heights `span` gives at its local
/// `(x, z)` (on a landscape, a tile's ground is hundreds of metres up or below nought).
pub fn sample_edge_within(area: &mut dyn Region, side: Side, steps: usize, span: &dyn Fn([f32; 2]) -> (f32, f32)) -> Result<Vec<BorderSample>> {
    let n = steps + 1;
    let size = SIZES[1].1;
    let close = 0.015f32;
    let least = 0.04f32;
    let inset = 0.05f32;
    let normal = side.inward_normal();

    let coords: Vec<(f32, [f32; 2])> = (0..n)
        .map(|i| {
            let s = WIDTH * (i as f32 / steps as f32);
            let p = side.edge_point(s);
            (s, [p[0] + normal[0] * inset, p[1] + normal[1] * inset])
        })
        .collect();

    let spans: Vec<(f32, f32)> = coords.iter().map(|c| span(c.1)).collect();
    // Pass 1: march straight down from the top of its span to find the first surface (solid or water).
    let mut y: Vec<f32> = spans.iter().map(|s| s.0).collect();
    let mut prev_y = y.clone();
    let mut hit: Vec<Option<(f32, Material)>> = vec![None; n];
    let mut active: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    for _ in 0..400 {
        if active.is_empty() {
            break;
        }
        let pts: Vec<[f32; 3]> = active.iter().map(|&k| [coords[k].1[0], y[k], coords[k].1[1]]).collect();
        chunk::sample(area, &pts, size, &mut out)?;
        let mut still = Vec::with_capacity(active.len());
        for (j, &k) in active.iter().enumerate() {
            let a = out[j];
            if a.distance <= close {
                hit[k] = Some((y[k], a.material));
            } else {
                prev_y[k] = y[k];
                y[k] -= a.distance.most(least);
                if y[k] >= spans[k].1 {
                    still.push(k);
                }
            }
        }
        active = still;
    }

    // Refine first-hit heights with 10 bisection steps between `prev_y` (air) and `y - close` (solid).
    let mut refine: Vec<(usize, f32, f32, Material)> = hit
        .iter()
        .enumerate()
        .filter_map(|(k, h)| h.map(|(hy, m)| (k, prev_y[k], hy - close, m)))
        .collect();
    for _ in 0..10 {
        if refine.is_empty() {
            break;
        }
        let pts: Vec<[f32; 3]> = refine.iter().map(|&(k, hi, lo, _)| [coords[k].1[0], (hi + lo) * 0.5, coords[k].1[1]]).collect();
        chunk::sample(area, &pts, size, &mut out)?;
        for (j, r) in refine.iter_mut().enumerate() {
            let mid = (r.1 + r.2) * 0.5;
            if out[j].distance <= 0.0 {
                r.2 = mid;
                r.3 = out[j].material;
            } else {
                r.1 = mid;
            }
        }
    }
    for (k, hi, lo, m) in refine {
        hit[k] = Some(((hi + lo) * 0.5, m));
    }

    // Pass 2: for columns that hit Water, march down through the water to locate the solid floor.
    let mut solid_y: Vec<f32> = hit.iter().map(|h| h.map_or(0.0, |(hy, _)| hy)).collect();
    let mut solid_mat: Vec<Material> = hit.iter().map(|h| h.map_or(Material::Soil, |(_, m)| m)).collect();
    let mut water_cols: Vec<(usize, f32)> = hit
        .iter()
        .enumerate()
        .filter_map(|(k, h)| match h {
            Some((wy, Material::Water)) => Some((k, *wy - 0.04)),
            _ => None,
        })
        .collect();
    for _ in 0..300 {
        if water_cols.is_empty() {
            break;
        }
        let pts: Vec<[f32; 3]> = water_cols.iter().map(|&(k, cy)| [coords[k].1[0], cy, coords[k].1[1]]).collect();
        chunk::sample(area, &pts, size, &mut out)?;
        let mut still = Vec::with_capacity(water_cols.len());
        for (j, &(k, cy)) in water_cols.iter().enumerate() {
            let a = out[j];
            if a.material != Material::Water && a.distance <= close {
                solid_y[k] = cy;
                solid_mat[k] = a.material;
            } else {
                let next_y = cy - 0.05;
                if next_y >= spans[k].1 {
                    still.push((k, next_y));
                }
            }
        }
        water_cols = still;
    }

    Ok((0..n)
        .map(|k| {
            let (surface_y, material) = hit[k].unwrap_or((0.0, Material::Soil));
            let water = (material == Material::Water).then_some(surface_y);
            BorderSample {
                s: coords[k].0,
                surface_y,
                solid_y: solid_y[k],
                material,
                solid_material: solid_mat[k],
                water,
            }
        })
        .collect())
}

fn collect_runs<T>(items: &[T], pred: impl Fn(&T) -> bool) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut start = None;
    for (i, item) in items.iter().enumerate() {
        if pred(item) {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(a) = start.take() {
            runs.push((a, i - 1));
        }
    }
    if let Some(a) = start {
        runs.push((a, items.len() - 1));
    }
    runs
}

fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// One compiled area placed on the atlas tile grid.
#[derive(Clone)]
pub struct TileSpec {
    pub at: [i32; 2],
    pub seed: u64,
    pub compiled: Arc<Compiled>,
}

/// A compiled multi-area atlas ready to be instantiated per worker thread and physics loop.
#[derive(Clone)]
pub struct CompiledAtlas {
    tiles: Vec<TileSpec>,
    land: Option<LandSpec>,
    /// Shared cache of per-tile landscape windows across all worker threads so `Landscape::window`
    /// is computed at most once per tile coordinate.
    wild_windows: Arc<Mutex<HashMap<[i32; 2], Arc<Window>>>>,
}

/// The landscape a world lies on (WORLD_PLAN.md, phase T), and the module its wilderness is made
/// of: every tile no one made, on the landscape, with the world's seed.
#[derive(Clone)]
pub struct LandSpec {
    pub landscape: Arc<Landscape>,
    pub wild: Arc<Compiled>,
    pub seed: u64,
}

impl CompiledAtlas {
    /// A single area at grid tile `(0, 0)`.
    pub fn single(compiled: Arc<Compiled>, seed: u64) -> CompiledAtlas {
        CompiledAtlas { tiles: vec![TileSpec { at: [0, 0], seed, compiled }], land: None, wild_windows: Arc::new(Mutex::new(HashMap::new())) }
    }

    /// A grid of compiled areas; rejects empty lists or duplicate grid coordinates.
    pub fn new(tiles: Vec<TileSpec>) -> Result<CompiledAtlas> {
        if tiles.is_empty() {
            bail!("atlas must contain at least one area tile");
        }
        let mut seen = HashMap::new();
        for t in &tiles {
            if seen.insert(t.at, ()).is_some() {
                bail!("duplicate area tile at grid coordinate ({}, {})", t.at[0], t.at[1]);
            }
        }
        Ok(CompiledAtlas { tiles, land: None, wild_windows: Arc::new(Mutex::new(HashMap::new())) })
    }

    /// On a landscape: each tile given its part of it, and every tile no one made made of `wild`.
    pub fn with_land(mut self, land: LandSpec) -> CompiledAtlas {
        self.land = Some(land);
        self
    }

    /// The landscape it lies on, if any.
    pub fn land(&self) -> Option<&LandSpec> {
        self.land.as_ref()
    }

    pub fn len(&self) -> usize {
        self.tiles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    pub fn specs(&self) -> &[TileSpec] {
        &self.tiles
    }

    pub fn tile_coords(&self) -> Vec<[i32; 2]> {
        self.tiles.iter().map(|t| t.at).collect()
    }

    /// Instantiates every tile's Wasmtime module into an `Atlas<Wasm>`, each told where its tile
    /// lies (`tile_params`) and, on a landscape, given its part of it; its wilderness made when
    /// first asked about.
    pub fn instantiate(&self) -> Result<Atlas<Wasm>> {
        self.instantiate_tiles(self.tiles.iter())
    }

    /// A clean sampling atlas for a local observation batch. Include the
    /// neighbours that can contribute across seams, even at a four-way join.
    /// Use the live grid only as an index, never its script memories.
    pub(crate) fn for_probes(&self, live: &Atlas<Wasm>, points: &[[f32; 3]]) -> Result<Atlas<Wasm>> {
        let mut indices = std::collections::BTreeSet::new();
        for &[x, _, z] in points {
            for dx in [-SEAM_HALF, 0.0, SEAM_HALF] {
                for dz in [-SEAM_HALF, 0.0, SEAM_HALF] {
                    if let Some(i) = live.tile_index_at(f64::from(x + dx), f64::from(z + dz)) {
                        indices.insert(i);
                    }
                }
            }
        }
        self.instantiate_tiles(indices.into_iter().map(|i| &self.tiles[i]))
    }

    fn instantiate_tiles<'a>(&self, tiles: impl Iterator<Item = &'a TileSpec>) -> Result<Atlas<Wasm>> {
        let mut live = Vec::new();
        for t in tiles {
            let window = self.land.as_ref().map(|l| Arc::new(l.landscape.window(t.at)));
            live.push((t.at, t.compiled.instantiate_in(t.seed, &tile_params(t.at), window)?));
        }
        // A probe batch may lie entirely in wilderness.
        let atlas = Atlas::from_tiles(live, self.land.is_some())?;
        Ok(match &self.land {
            Some(l) => {
                let l = l.clone();
                let windows = self.wild_windows.clone();
                atlas.with_wild(Box::new(move |at| {
                    let window = {
                        let cached = windows.lock().unwrap().get(&at).cloned();
                        match cached {
                            Some(w) => w,
                            None => {
                                let w = Arc::new(l.landscape.window(at));
                                keep_window(&mut windows.lock().unwrap(), at, w.clone());
                                w
                            }
                        }
                    };
                    l.wild.instantiate_in(l.seed, &tile_params(at), Some(window))
                }))
            }
            None => atlas,
        })
    }
}

/// How many of the landscape's windows are kept: more than the tiles one viewer's chunks reach
/// over, and far fewer than a landscape has (16,384 of them 64 tiles to each side).
const MOST_WINDOWS: usize = 1024;

/// Keeps the window of the tile at `at`; past `MOST_WINDOWS`, those furthest from it are let go,
/// down to half: who walks on comes back for the near ones first, and one let go is made again.
fn keep_window(windows: &mut HashMap<[i32; 2], Arc<Window>>, at: [i32; 2], window: Arc<Window>) {
    if windows.len() >= MOST_WINDOWS {
        let off = |t: &[i32; 2]| (t[0] - at[0]).abs().max((t[1] - at[1]).abs());
        let mut tiles: Vec<[i32; 2]> = windows.keys().copied().collect();
        tiles.sort_unstable_by_key(|t| (off(t), *t));
        for t in &tiles[MOST_WINDOWS / 2..] {
            windows.remove(t);
        }
    }
    windows.insert(at, window);
}

/// What an area is given as its `params` where its tile is at `at` on the grid
/// (WORLD_PLAN.md phase S): `[gx, gz]`, so it can make its ground from where
/// it lies in the world and meet its neighbours without being told theirs.
pub fn tile_params(at: [i32; 2]) -> [f32; 2] {
    [at[0] as f32, at[1] as f32]
}

/// One live area tile inside an `Atlas`.
pub struct AtlasTile<R> {
    pub at: [i32; 2],
    pub owner: u32,
    pub region: R,
}

impl<R> AtlasTile<R> {
    /// World-space translation transform of this tile (`[gx * 64, 0, gz * 64]`).
    pub fn transform(&self) -> PlacementTransform {
        tile_transform(self.at)
    }

    /// World-space origin `(x0, z0)` of this tile's northwest corner.
    pub fn origin(&self) -> [f32; 2] {
        [self.at[0] as f32 * WIDTH, self.at[1] as f32 * WIDTH]
    }

    /// Its middle, at ground level, in the world: who is nearest it is nearest this.
    pub fn middle(&self) -> [f32; 3] {
        let [x, z] = self.origin();
        [x + 0.5 * WIDTH, 0.0, z + 0.5 * WIDTH]
    }
}

/// World-space `PlacementTransform` of grid tile `[gx, gz]`.
pub fn tile_transform(at: [i32; 2]) -> PlacementTransform {
    PlacementTransform::new([at[0] as f32 * WIDTH, 0.0, at[1] as f32 * WIDTH], 0.0, 1.0)
}

/// Reusable scratch buffers for `Atlas::sample` to avoid per-call heap allocations.
#[derive(Default)]
struct SampleScratch {
    single_pts: Vec<[f32; 3]>,
    tile_pts: Vec<Vec<[f32; 3]>>,
    tile_answers: Vec<Vec<Answer>>,
    plans: Vec<BlendPlan>,
}

/// One or more 64 m × 64 m `Region`s stitched side by side on an integer tile grid with smooth C¹
/// seam blending across every shared border.
pub struct Atlas<R> {
    tiles: Vec<AtlasTile<R>>,
    grid: HashMap<[i32; 2], usize>,
    seam_half: f32,
    /// The tiles no one made, on a landscape (phase T): made when first asked about.
    wild: Option<Wild<R>>,
    scratch: SampleScratch,
}

/// How many wilderness tiles an atlas keeps made at once: those not asked about longest are let go
/// (and made again if asked again; a tile's answers depend on nothing but where it is).
pub const WILD_KEPT: usize = 256;

/// The wilderness: tiles no one made, each made of one module on the landscape when first asked
/// about (`make`), at most `WILD_KEPT` kept.
pub struct Wild<R> {
    make: Box<dyn FnMut([i32; 2]) -> Result<R> + Send>,
    /// Each kept: where it is, it, and the batch it was last asked in.
    slots: Vec<([i32; 2], R, u64)>,
    at: HashMap<[i32; 2], usize>,
    batch: u64,
}

impl<R> Wild<R> {
    /// The slot of the wilderness tile at `at`, made if it is not kept: in place of the one not
    /// asked about longest, if as many are kept as may be and it was not asked in this batch.
    fn slot(&mut self, at: [i32; 2]) -> Result<usize> {
        if let Some(&k) = self.at.get(&at) {
            self.slots[k].2 = self.batch;
            return Ok(k);
        }
        let region = (self.make)(at)?;
        let oldest = (self.slots.len() >= WILD_KEPT).then(|| (0..self.slots.len()).min_by_key(|&k| (self.slots[k].2, k))).flatten().filter(|&k| self.slots[k].2 < self.batch);
        let k = match oldest {
            Some(k) => {
                self.at.remove(&self.slots[k].0);
                self.slots[k] = (at, region, self.batch);
                k
            }
            None => {
                self.slots.push((at, region, self.batch));
                self.slots.len() - 1
            }
        };
        self.at.insert(at, k);
        Ok(k)
    }
}

impl<R> Atlas<R> {
    /// Wraps a single area at grid `(0, 0)`.
    pub fn single(region: R) -> Atlas<R> {
        let mut grid = HashMap::new();
        grid.insert([0, 0], 0);
        Atlas { tiles: vec![AtlasTile { at: [0, 0], owner: tile_owner(0), region }], grid, seam_half: SEAM_HALF, wild: None, scratch: SampleScratch::default() }
    }

    /// Creates an atlas from `(grid_coord, region)` pairs.
    pub fn new(tiles: Vec<([i32; 2], R)>) -> Result<Atlas<R>> {
        Self::from_tiles(tiles, false)
    }

    fn from_tiles(tiles: Vec<([i32; 2], R)>, wild: bool) -> Result<Atlas<R>> {
        if tiles.is_empty() && !wild {
            bail!("atlas must contain at least one area tile");
        }
        let mut grid = HashMap::with_capacity(tiles.len());
        let mut built = Vec::with_capacity(tiles.len());
        for (idx, (at, region)) in tiles.into_iter().enumerate() {
            if grid.insert(at, idx).is_some() {
                bail!("duplicate area tile at grid coordinate ({}, {})", at[0], at[1]);
            }
            built.push(AtlasTile { at, owner: tile_owner(idx), region });
        }
        Ok(Atlas { tiles: built, grid, seam_half: SEAM_HALF, wild: None, scratch: SampleScratch::default() })
    }

    /// With wilderness about its tiles: every tile no one made made by `make` when first asked
    /// about (phase T), so nothing is asked of a tile outside its square but within its seam.
    pub fn with_wild(mut self, make: Box<dyn FnMut([i32; 2]) -> Result<R> + Send>) -> Self {
        self.wild = Some(Wild { make, slots: Vec::new(), at: HashMap::new(), batch: 0 });
        self
    }

    /// How many wilderness tiles are made and kept now.
    pub fn wild_kept(&self) -> usize {
        self.wild.as_ref().map_or(0, |w| w.slots.len())
    }

    pub fn tiles(&self) -> &[AtlasTile<R>] {
        &self.tiles
    }

    pub fn tile_coords(&self) -> Vec<[i32; 2]> {
        self.tiles.iter().map(|t| t.at).collect()
    }

    pub fn seam_half(&self) -> f32 {
        self.seam_half
    }

    /// Index of the tile containing world `(x, z)`, or `None` if outside all tiles.
    pub fn tile_index_at(&self, x: f64, z: f64) -> Option<usize> {
        let gx = (x / WIDTH as f64).floor() as i32;
        let gz = (z / WIDTH as f64).floor() as i32;
        self.grid.get(&[gx, gz]).copied()
    }

    /// Index of the tile nearest to `(x, z)` in world space.
    fn nearest_tile(&self, x: f32, z: f32) -> usize {
        nearest_tile(&self.tiles, x, z)
    }

    fn is_single_origin(&self) -> bool {
        self.tiles.len() == 1 && self.tiles[0].at == [0, 0] && self.wild.is_none()
    }
}

/// Index of the tile of `tiles` nearest to `(x, z)` in world space.
fn nearest_tile<R>(tiles: &[AtlasTile<R>], x: f32, z: f32) -> usize {
    let mut best_idx = 0;
    let mut best_d2 = f32::INFINITY;
    for (idx, tile) in tiles.iter().enumerate() {
        let ox = tile.at[0] as f32 * WIDTH;
        let oz = tile.at[1] as f32 * WIDTH;
        let dx = if x < ox {
            ox - x
        } else if x > ox + WIDTH {
            x - (ox + WIDTH)
        } else {
            0.0
        };
        let dz = if z < oz {
            oz - z
        } else if z > oz + WIDTH {
            z - (oz + WIDTH)
        } else {
            0.0
        };
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_idx = idx;
        }
    }
    best_idx
}

impl Atlas<Wasm> {
    /// What each made tile's module keeps between calls (`Wasm::memory`), in order. (The wilderness
    /// has no script.)
    pub fn script_memories(&self) -> Vec<crate::wasm::ScriptMemory> {
        self.tiles.iter().map(|t| t.region.memory()).collect()
    }

    /// Each made tile's module going on from `kept` (`Wasm::set_memory`), in the same order.
    pub fn set_script_memories(&mut self, kept: &[crate::wasm::ScriptMemory]) -> Result<()> {
        if kept.len() != self.tiles.len() {
            wasmtime::bail!("{} tiles' scripts for a world of {}", kept.len(), self.tiles.len());
        }
        self.tiles.iter_mut().zip(kept).try_for_each(|(t, m)| t.region.set_memory(m))
    }

    /// Whether each made tile's script has been stopped (`Wasm::is_stopped`), in order.
    pub fn stopped_scripts(&self) -> Vec<bool> {
        self.tiles.iter().map(|t| t.region.is_stopped()).collect()
    }
}

impl<R> Atlas<R> {
    /// The middle of the tile whose layer is `owner`'s, if there is one (`AtlasTile::middle`).
    pub fn middle_of(&self, owner: u32) -> Option<[f32; 3]> {
        self.tiles.iter().find(|t| t.owner == owner).map(AtlasTile::middle)
    }
}

impl<R: Region> Atlas<R> {
    /// Extracts each tile's `(owner, transform, local_scene)` for loading into `SceneWorld` and the renderer.
    pub fn scenes(&mut self) -> Result<Vec<(u32, PlacementTransform, Scene)>> {
        let mut out = Vec::with_capacity(self.tiles.len());
        for tile in &mut self.tiles {
            let tf = tile.transform();
            let sc = tile.region.scene()?;
            out.push((tile.owner, tf, sc));
        }
        Ok(out)
    }

    /// Extracts each tile's `(owner, world_scene)` with all instances and lights shifted into world space,
    /// while also registering each tile's local scene into `world` under its isolated owner namespace.
    pub fn load_scenes_into(&mut self, world: &mut SceneWorld) -> Result<Vec<(u32, Scene)>> {
        let mut out = Vec::with_capacity(self.tiles.len());
        for tile in &mut self.tiles {
            let tf = tile.transform();
            let local = tile.region.scene()?;
            world.add_layer(tile.owner, &local, Some(tf));
            let world_scene = Scene {
                meshes: local.meshes,
                instances: local.instances.into_iter().map(|i| tf.transform_instance(i)).collect(),
                lights: local.lights.into_iter().map(|l| tf.transform_light(l)).collect(),
            };
            out.push((tile.owner, world_scene));
        }
        Ok(out)
    }

    /// What each tile scatters (`Region::scatter`), with where the tile is (`[gx, gz]`): asked once.
    pub fn tile_scatters(&mut self) -> Result<Vec<([i32; 2], Vec<crate::Scatter>)>> {
        let mut out = Vec::with_capacity(self.tiles.len());
        for tile in &mut self.tiles {
            out.push((tile.at, tile.region.scatter()?));
        }
        Ok(out)
    }

    /// Describes every tile individually as `([gx, gz], Description)`.
    pub fn describe_tiles(&mut self) -> Result<Vec<([i32; 2], Description)>> {
        let mut out = Vec::with_capacity(self.tiles.len());
        for tile in &mut self.tiles {
            out.push((tile.at, tile.region.describe()?));
        }
        Ok(out)
    }

    /// Runs every area tile's scripts for `dt` (`Region::tick`), each told of the players nearest
    /// it in its own `[0, 64]` coordinates, applying what they ask to `world` under each tile's
    /// owner.
    pub fn tick_all(&mut self, dt: f32, time: f32, players: &[Seen], world: &mut SceneWorld) -> Vec<Applied> {
        let mut effects = Vec::new();
        for tile in &mut self.tiles {
            let tf = tile.transform();
            let near = nearest(players, tile.middle(), true, tile.owner, |p, target| to_tile_player_state(p, tile.at, target));
            match tile.region.tick(dt, time, &near) {
                Ok(cmds) if !cmds.is_empty() => {
                    effects.push(world.apply_for(tile.owner, &cmds, Some(tf)));
                }
                Ok(_) => {}
                Err(e) => eprintln!("area tile {:?} tick error: {e}", tile.at),
            }
        }
        effects
    }

    /// `who` (one of `players`) used an area tile (`Region::interact`): the one whose instance
    /// they aim at, or the one they stand in if they aim at none, applying what it asks under that
    /// tile's owner.
    pub fn interact_tile(&mut self, time: f32, players: &[Seen], who: usize, world: &mut SceneWorld) -> Option<Applied> {
        let seen = players.get(who)?;
        let (hit_owner, hit_id) = seen.hit;
        let feet = seen.state.feet;
        let idx = if hit_id > 0 {
            self.tiles.iter().position(|t| t.owner == hit_owner)?
        } else {
            self.tile_index_at(feet[0] as f64, feet[2] as f64).unwrap_or_else(|| self.nearest_tile(feet[0], feet[2]))
        };
        let tile = &mut self.tiles[idx];
        let tf = tile.transform();
        let local = |p: &PlayerState, target| to_tile_player_state(p, tile.at, target);
        let near = nearest_with(players, tile.middle(), true, tile.owner, Some(who), local);
        let me = local(&seen.state, seen.target_in(tile.owner));
        match tile.region.interact(time, &me, &near) {
            Ok(cmds) if !cmds.is_empty() => Some(world.apply_for(tile.owner, &cmds, Some(tf))),
            Ok(_) => None,
            Err(e) => {
                eprintln!("area tile {:?} interact error: {e}", tile.at);
                None
            }
        }
    }
}

fn to_tile_player_state(ps: &PlayerState, at: [i32; 2], target: u32) -> PlayerState {
    let ox = at[0] as f32 * WIDTH;
    let oz = at[1] as f32 * WIDTH;
    PlayerState {
        feet: [ps.feet[0] - ox, ps.feet[1], ps.feet[2] - oz],
        eye: [ps.eye[0] - ox, ps.eye[1], ps.eye[2] - oz],
        look: ps.look,
        velocity: ps.velocity,
        size: ps.size,
        grounded: ps.grounded,
        holding_use: ps.holding_use,
        target,
        aim: [ps.aim[0] - ox, ps.aim[1], ps.aim[2] - oz],
        spin: ps.spin,
    }
}

/// Deterministic C¹ smoothstep matching `plateau_sdk::ease`.
#[inline]
fn ease_f32(t: f32) -> f32 {
    let c = crate::math::clamp_f32(t, 0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

/// Up to 4 tile contributions `(tile_idx, sample_idx_in_tile_batch, weight)` for one world point.
#[derive(Clone, Copy)]
struct BlendPlan {
    len: u8,
    entries: [(u16, u32, f32); 4],
}

impl<R: Region> Region for Atlas<R> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        if self.is_single_origin() {
            return self.tiles[0].region.sample(points, size, out);
        }
        if points.is_empty() {
            out.clear();
            return Ok(());
        }
        let n_made = self.tiles.len();
        if let Some(w) = &mut self.wild {
            w.batch += 1;
        }
        let w = self.seam_half;
        // Fast path: check if every point in this batch falls strictly inside one tile with no
        // seam blending needed (true for the vast majority of interior chunks at all scales!).
        let gx0 = (points[0][0] / WIDTH).floor() as i32;
        let gz0 = (points[0][2] / WIDTH).floor() as i32;
        let ox0 = gx0 as f32 * WIDTH;
        let oz0 = gz0 as f32 * WIDTH;
        let is_made0 = self.grid.get(&[gx0, gz0]).copied();
        let has_wild = self.wild.is_some();
        if is_made0.is_some() || has_wild {
            // Wilderness tiles only blend with adjacent made tiles; made tiles blend across seams
            // with any neighbour. Check if every point stays clear of any active seam.
            let need_seam = if is_made0.is_some() {
                w > 0.0
            } else {
                // Wilderness tile: only needs seam checks if any of its 8 neighbours is a made tile.
                w > 0.0
                    && (-1..=1).any(|dx| (-1..=1).any(|dz| (dx != 0 || dz != 0) && self.grid.contains_key(&[gx0 + dx, gz0 + dz])))
            };
            let (lo_x, hi_x, lo_z, hi_z) = if need_seam { (ox0 + w, ox0 + WIDTH - w, oz0 + w, oz0 + WIDTH - w) } else { (ox0, ox0 + WIDTH, oz0, oz0 + WIDTH) };
            let all_interior = points.iter().all(|&[px, _, pz]| px >= lo_x && px < hi_x && pz >= lo_z && pz < hi_z);
            if all_interior {
                let tile_idx = match is_made0 {
                    Some(k) => k,
                    None => n_made + self.wild.as_mut().unwrap().slot([gx0, gz0])?,
                };
                self.scratch.single_pts.clear();
                self.scratch.single_pts.reserve(points.len());
                for &[px, py, pz] in points {
                    self.scratch.single_pts.push([px - ox0, py, pz - oz0]);
                }
                let region = if tile_idx < n_made { &mut self.tiles[tile_idx].region } else { &mut self.wild.as_mut().unwrap().slots[tile_idx - n_made].1 };
                return chunk::sample(region, &self.scratch.single_pts, size, out);
            }
        }

        // General path: reuse scratch buffers to avoid per-batch Vec allocations.
        let scratch = &mut self.scratch;
        for v in &mut scratch.tile_pts {
            v.clear();
        }
        if scratch.tile_pts.len() < n_made {
            scratch.tile_pts.resize_with(n_made, Vec::new);
        }
        scratch.plans.clear();
        scratch.plans.reserve(points.len());
        let tile_pts = &mut scratch.tile_pts;
        let plans = &mut scratch.plans;
        let inv_2w = if w > 0.0 { 1.0 / (2.0 * w) } else { 0.0 };
        let grid = &self.grid;
        let made = &self.tiles;
        let wild = &mut self.wild;
        // Which tile is at `at`: one made, else the wilderness's (made now if need be), else none.
        let mut tile_at = |at: [i32; 2]| -> Result<Option<usize>> {
            if let Some(&k) = grid.get(&at) {
                return Ok(Some(k));
            }
            match wild {
                Some(wild) => Ok(Some(n_made + wild.slot(at)?)),
                None => Ok(None),
            }
        };

        for &[px, py, pz] in points {
            let gx = (px / WIDTH).floor() as i32;
            let gz = (pz / WIDTH).floor() as i32;
            let mut plan = BlendPlan { len: 0, entries: [(0, 0, 0.0); 4] };

            let push_contrib = |plan: &mut BlendPlan, tile_pts: &mut Vec<Vec<[f32; 3]>>, tile_idx: usize, tile_at: [i32; 2], weight: f32| {
                if tile_pts.len() <= tile_idx {
                    tile_pts.resize_with(tile_idx + 1, Vec::new);
                }
                let sample_idx = tile_pts[tile_idx].len() as u32;
                tile_pts[tile_idx].push([px - tile_at[0] as f32 * WIDTH, py, pz - tile_at[1] as f32 * WIDTH]);
                let k = plan.len as usize;
                plan.entries[k] = (tile_idx as u16, sample_idx, weight);
                plan.len += 1;
            };

            if let Some(primary) = tile_at([gx, gz])? {
                let lx = px - gx as f32 * WIDTH;
                let lz = pz - gz as f32 * WIDTH;
                // A neighbour across a seam, blended with: two wilderness tiles are one ground and
                // meet without it.
                let mut across = |at: [i32; 2]| -> Result<Option<usize>> {
                    let k = tile_at(at)?;
                    Ok(k.filter(|&k| k < n_made || primary < n_made))
                };
                let west = if w > 0.0 && lx < w { across([gx - 1, gz])? } else { None };
                let east = if w > 0.0 && lx > WIDTH - w { across([gx + 1, gz])? } else { None };
                let (dx, nx, wx_nb) = match (west, east) {
                    (Some(k), _) => (-1, Some(k), 1.0 - ease_f32((lx + w) * inv_2w)),
                    (None, Some(k)) => (1, Some(k), ease_f32((lx - (WIDTH - w)) * inv_2w)),
                    _ => (0, None, 0.0),
                };
                let north = if w > 0.0 && lz < w { across([gx, gz - 1])? } else { None };
                let south = if w > 0.0 && lz > WIDTH - w { across([gx, gz + 1])? } else { None };
                let (dz, nz, wz_nb) = match (north, south) {
                    (Some(k), _) => (-1, Some(k), 1.0 - ease_f32((lz + w) * inv_2w)),
                    (None, Some(k)) => (1, Some(k), ease_f32((lz - (WIDTH - w)) * inv_2w)),
                    _ => (0, None, 0.0),
                };

                let w00 = (1.0 - wx_nb) * (1.0 - wz_nb);
                let w10 = wx_nb * (1.0 - wz_nb);
                let w01 = (1.0 - wx_nb) * wz_nb;
                let w11 = wx_nb * wz_nb;

                let diag = if dx != 0 && dz != 0 { across([gx + dx, gz + dz])? } else { None };
                let norm = if dx != 0 && dz != 0 && diag.is_none() { 1.0 / (w00 + w10 + w01) } else { 1.0 };

                push_contrib(&mut plan, tile_pts, primary, [gx, gz], w00 * norm);
                if let Some(nb) = nx {
                    push_contrib(&mut plan, tile_pts, nb, [gx + dx, gz], w10 * norm);
                }
                if let Some(nb) = nz {
                    push_contrib(&mut plan, tile_pts, nb, [gx, gz + dz], w01 * norm);
                }
                if let Some(d_idx) = diag {
                    push_contrib(&mut plan, tile_pts, d_idx, [gx + dx, gz + dz], w11);
                }
            } else {
                let nearest = nearest_tile(made, px, pz);
                let at = made[nearest].at;
                push_contrib(&mut plan, tile_pts, nearest, at, 1.0);
            }
            plans.push(plan);
        }

        // Dispatch one batch per tile that received points.
        let n_slots = self.scratch.tile_pts.len();
        if self.scratch.tile_answers.len() < n_slots {
            self.scratch.tile_answers.resize_with(n_slots, Vec::new);
        }
        for idx in 0..n_slots {
            if self.scratch.tile_pts[idx].is_empty() {
                continue;
            }
            let region = if idx < n_made { &mut self.tiles[idx].region } else { &mut self.wild.as_mut().expect("a wilderness slot").slots[idx - n_made].1 };
            chunk::sample(region, &self.scratch.tile_pts[idx], size, &mut self.scratch.tile_answers[idx])?;
        }

        // Reconstruct combined answers deterministically.
        out.clear();
        out.reserve(points.len());
        let tile_answers = &self.scratch.tile_answers;
        for &plan in &self.scratch.plans {
            if plan.len == 1 {
                let (ti, si, _) = plan.entries[0];
                out.push(tile_answers[ti as usize][si as usize]);
                continue;
            }
            let mut dist = 0.0f32;
            let primary_ans = {
                let (ti, si, _) = plan.entries[0];
                tile_answers[ti as usize][si as usize]
            };
            let mut best_solid_w = -1.0f32;
            let mut solid_mat = primary_ans.material;
            // The water's shape blended too when any contributing tile has water near (a dry
            // neighbour counted as what it draws, its distance, so a brook across the join is
            // drawn whole). When every contributing tile is dry, keep `DRY` so smooth carves across
            // a dry border are not clamped by a synthetic water field.
            let any_water = (0..plan.len as usize).any(|k| {
                let (ti, si, _) = plan.entries[k];
                tile_answers[ti as usize][si as usize].water < 0.5 * crate::DRY
            });
            let mut water = if any_water { 0.0f32 } else { crate::DRY };
            for k in 0..plan.len as usize {
                let (ti, si, weight) = plan.entries[k];
                let ans = tile_answers[ti as usize][si as usize];
                dist += weight * ans.distance;
                if any_water {
                    water += weight * if ans.water < 0.5 * crate::DRY { ans.water } else { ans.distance };
                }
                if ans.distance < 0.0 && weight > best_solid_w {
                    best_solid_w = weight;
                    solid_mat = ans.material;
                }
            }
            let material = if dist < 0.0 && best_solid_w >= 0.0 { solid_mat } else { primary_ans.material };
            out.push(Answer { distance: dist, material, water });
        }
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        if self.is_single_origin() {
            return self.tiles[0].region.describe();
        }
        let mut names = Vec::with_capacity(self.tiles.len());
        let mut places = Vec::new();
        let mut first_borders = None;
        for tile in &mut self.tiles {
            let d = tile.region.describe()?;
            let ox = tile.at[0] as f32 * WIDTH;
            let oz = tile.at[1] as f32 * WIDTH;
            names.push(d.name);
            for p in d.places {
                places.push(Place { name: p.name, size: p.size, at: [p.at[0] + ox, p.at[1], p.at[2] + oz] });
            }
            if first_borders.is_none() {
                first_borders = Some(d.borders);
            }
        }
        Ok(Description { name: names.join(" + "), places, borders: first_borders.unwrap() })
    }

    fn scene(&mut self) -> Result<Scene> {
        if self.is_single_origin() {
            return self.tiles[0].region.scene();
        }
        // Multi-tile scenes are loaded per-owner via `Atlas::scenes()` so each tile keeps its own
        // isolated dynamic IDs, lights, and `tick` / `interact` namespace.
        Ok(Scene::default())
    }

    fn tick(&mut self, dt: f32, time: f32, players: &[PlayerState]) -> Result<Vec<crate::Command>> {
        if self.is_single_origin() {
            return self.tiles[0].region.tick(dt, time, players);
        }
        Ok(Vec::new())
    }

    fn interact(&mut self, time: f32, who: &PlayerState, players: &[PlayerState]) -> Result<Vec<crate::Command>> {
        if self.is_single_origin() {
            return self.tiles[0].region.interact(time, who, players);
        }
        Ok(Vec::new())
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        if self.is_single_origin() {
            return self.tiles[0].region.element_bounds();
        }
        Ok(None)
    }

    fn scatter(&mut self) -> Result<Vec<crate::Scatter>> {
        if self.is_single_origin() {
            return self.tiles[0].region.scatter();
        }
        // Each tile's scatter grows on its own ground alone: `Atlas::tile_scatters`.
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_kept_are_bounded_and_the_near_ones_stay() {
        let window = || {
            let (heights, courses, lakes, ways) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            Arc::new(Window { west: 0.0, north: 0.0, spacing: 1.0, across: 0, heights, sea: 0.0, courses, lakes, ways })
        };
        let mut windows = HashMap::new();
        for x in 0..3 * MOST_WINDOWS as i32 {
            keep_window(&mut windows, [x, 0], window());
            assert!(windows.len() <= MOST_WINDOWS);
            assert!((0..=x.min(100)).all(|back| windows.contains_key(&[x - back, 0])), "at {x}");
        }
    }
}
