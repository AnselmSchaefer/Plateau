//! Material physics table, tool-material interaction capabilities, and Archimedes buoyancy
//! for floating & navigable procedural `Scene` objects (Phase B; AGENTS.md §1.3 & §2).
//!
//! Zero prefab enums, zero WIT changes, zero renderer dependencies:
//! - Every `Material` has deterministic physical properties (`density_kg_m3`, `hardness`,
//!   `fibrous`, `earthy`, `buoyant`).
//! - `Tool` (`All`, `Saw`, `Pickaxe`, `Shovel`, `Hands`) validates cutting (`K`) and sculpting (`B`)
//!   strictly against the aimed surface's `Material` (e.g. a Saw cuts wooden trees, bridges, and
//!   boats, but refuses Stone; a Pickaxe cuts/carves Stone & earth; a Shovel digs earth/mud/sand).
//! - `compute_buoyancy` and `step_floating_move` compute deterministic Archimedes displacement on
//!   **any** discrete `Scene` element (wooden boats, felled oak logs, stone cairns) directly against
//!   `Region` (`Composed<Atlas, ComposedLog>`), so boats and logs automatically float and sail across
//!   **both** base area ponds and Phase A dynamically expanded pond channels, while stones sink and
//!   oversized riders (e.g. a person stepping on a tiny-scale boat) swamp the hull!

use std::sync::Arc;

use crate::chunk;
use crate::compose::{PlacementTransform, quat_mul, quat_rotate};
use crate::cut::{ObjectPhysics, format_mass};
use crate::edit::Edit;
use crate::mesh_sdf::MeshSdf;
use crate::{Answer, Material, Region, Result, math};

use crate::math::PERSON_HEIGHT;
/// Water density in kg/m³.
pub const WATER_DENSITY: f32 = 1000.0;

/// Deterministic physical properties of one engine `Material`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MaterialProps {
    /// Physical bulk density in kg/m³ (`< 1000.0` floats naturally in water).
    pub density_kg_m3: f32,
    /// Relative hardness (`0` liquid, `1` soft foliage, `2` loose earth, `3` fibrous wood, `4` stone).
    pub hardness: u8,
    /// Fibrous organic material cuttable by a Saw (`Wood`, `Grass`, `Leaf`, `Moss`).
    pub fibrous: bool,
    /// Loose earth/granules diggable by a Shovel (`Soil`, `Mud`, `Sand`, `Grass`, `Moss`).
    pub earthy: bool,
    /// Naturally buoyant (`density_kg_m3 < WATER_DENSITY`).
    pub buoyant: bool,
    /// How well a wheel or a foot holds on it (`WORLD_PLAN.md`, phase N): the most it pushes along
    /// it, as a share of how hard it is pressed. Nought for what is not solid.
    pub grip: f32,
    /// How much more than its density alone it slows what moves through it (water and cloud; for
    /// the solids, what they would be as a fluid: unused).
    pub drag: f32,
}

/// Returns the deterministic physical properties of `mat`.
pub const fn material_props(mat: Material) -> MaterialProps {
    match mat {
        Material::Wood => MaterialProps { density_kg_m3: 600.0, hardness: 3, fibrous: true, earthy: false, buoyant: true, grip: 0.6, drag: 1.0 },
        Material::Stone => MaterialProps { density_kg_m3: 2200.0, hardness: 4, fibrous: false, earthy: false, buoyant: false, grip: 0.8, drag: 1.0 },
        Material::Soil => MaterialProps { density_kg_m3: 1400.0, hardness: 2, fibrous: false, earthy: true, buoyant: false, grip: 0.6, drag: 1.0 },
        Material::Mud => MaterialProps { density_kg_m3: 1450.0, hardness: 2, fibrous: false, earthy: true, buoyant: false, grip: 0.25, drag: 1.0 },
        Material::Sand => MaterialProps { density_kg_m3: 1500.0, hardness: 2, fibrous: false, earthy: true, buoyant: false, grip: 0.4, drag: 1.0 },
        Material::Water => MaterialProps { density_kg_m3: WATER_DENSITY, hardness: 0, fibrous: false, earthy: false, buoyant: false, grip: 0.0, drag: 1.0 },
        Material::Grass => MaterialProps { density_kg_m3: 180.0, hardness: 1, fibrous: true, earthy: true, buoyant: true, grip: 0.55, drag: 1.0 },
        Material::Leaf => MaterialProps { density_kg_m3: 160.0, hardness: 1, fibrous: true, earthy: false, buoyant: true, grip: 0.3, drag: 1.0 },
        Material::Moss => MaterialProps { density_kg_m3: 190.0, hardness: 1, fibrous: true, earthy: true, buoyant: true, grip: 0.35, drag: 1.0 },
        // Cloud: about as dense as air, and slows what flies through it some eight times as much.
        Material::Cloud => MaterialProps { density_kg_m3: 1.3, hardness: 0, fibrous: false, earthy: false, buoyant: false, grip: 0.0, drag: 8.0 },
        // Mist: thinner, three times air's drag.
        Material::Mist => MaterialProps { density_kg_m3: 1.25, hardness: 0, fibrous: false, earthy: false, buoyant: false, grip: 0.0, drag: 3.0 },
    }
}

/// How long a flame is held to `mat`, a metre of it, before it burns by itself (ticks). `None`: it
/// never does.
pub const fn catches(mat: Material) -> Option<u32> {
    match mat {
        Material::Leaf | Material::Grass => Some(60),
        Material::Moss => Some(120),
        Material::Wood => Some(360),
        _ => None,
    }
}

/// Scale-proportional body mass in kg (`75 kg` for a `1.7 m` person, scaling with `size^3`).
pub fn player_mass_kg(player_size: f32) -> f32 {
    let r = max_f32(player_size / PERSON_HEIGHT, 1e-4);
    75.0 * r * r * r
}

/// Active player tool governing material-aware cutting (`K`) and terrain/object carving (`B`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Tool {
    /// Workshop sandbox tool: cuts & carves every solid material.
    #[default]
    All,
    /// Wood & foliage saw: cuts trees, wooden bridges, logs, and boats; refuses Stone.
    Saw,
    /// Stone pickaxe/chisel: splits and carves Stone and earth; refuses fibrous Wood.
    Pickaxe,
    /// Earth shovel: digs Soil, Mud, Sand, Grass, and Moss; refuses Stone and Wood.
    Shovel,
    /// Bare hands: grab/carry/interact only; cannot cut or carve solid terrain/objects.
    Hands,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::All, Tool::Saw, Tool::Pickaxe, Tool::Shovel, Tool::Hands];

    pub fn name(self) -> &'static str {
        match self {
            Tool::All => "workshop (all)",
            Tool::Saw => "saw (wood)",
            Tool::Pickaxe => "pickaxe (stone/earth)",
            Tool::Shovel => "shovel (earth)",
            Tool::Hands => "hands (carry only)",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Tool::All => "Any (no limits)",
            Tool::Saw => "Saw",
            Tool::Pickaxe => "Pickaxe",
            Tool::Shovel => "Shovel",
            Tool::Hands => "Hands",
        }
    }

    /// Stable lowercase token used in `plateau-world 17` save files (`tool <name>`).
    pub fn save_name(self) -> &'static str {
        match self {
            Tool::All => "all",
            Tool::Saw => "saw",
            Tool::Pickaxe => "pickaxe",
            Tool::Shovel => "shovel",
            Tool::Hands => "hands",
        }
    }

    pub fn from_name(s: &str) -> Option<Tool> {
        match s {
            "all" | "workshop" => Some(Tool::All),
            "saw" => Some(Tool::Saw),
            "pickaxe" => Some(Tool::Pickaxe),
            "shovel" => Some(Tool::Shovel),
            "hands" => Some(Tool::Hands),
            _ => None,
        }
    }

    pub fn next(self) -> Tool {
        let i = Tool::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Tool::ALL[(i + 1) % Tool::ALL.len()]
    }

    /// Checks whether this tool can place/raise an SDF volume of material `mat` (`Op::Add`).
    pub fn can_add(self, mat: Material) -> std::result::Result<(), String> {
        let p = material_props(mat);
        match self {
            Tool::All => Ok(()),
            Tool::Saw => {
                if p.fibrous {
                    Ok(())
                } else {
                    let hint = if mat == Material::Stone { "Pickaxe" } else { "Shovel" };
                    Err(format!("Saw cannot place {} — switch to {hint}", mat.name()))
                }
            }
            Tool::Pickaxe => {
                if mat == Material::Stone || p.earthy {
                    Ok(())
                } else {
                    Err(format!("Pickaxe cannot place {} — switch to Saw", mat.name()))
                }
            }
            Tool::Shovel => {
                if p.earthy {
                    Ok(())
                } else {
                    let hint = if mat == Material::Stone { "Pickaxe" } else { "Saw" };
                    Err(format!("Shovel cannot place {} — switch to {hint}", mat.name()))
                }
            }
            Tool::Hands => Err("Bare hands cannot place terrain — switch tool".into()),
        }
    }

    /// Checks whether this tool can chop/split a discrete object made of `mat`.
    pub fn can_cut(self, mat: Material) -> std::result::Result<(), String> {
        let p = material_props(mat);
        match self {
            Tool::All => Ok(()),
            Tool::Saw => {
                if p.fibrous {
                    Ok(())
                } else {
                    Err(format!("Saw cannot cut {} — switch to Pickaxe", mat.name()))
                }
            }
            Tool::Pickaxe => {
                if mat == Material::Stone || p.earthy {
                    Ok(())
                } else {
                    Err(format!("Pickaxe cannot cleanly cut {} — switch to Saw", mat.name()))
                }
            }
            Tool::Shovel => {
                if p.earthy {
                    Ok(())
                } else {
                    let hint = if mat == Material::Stone { "Pickaxe" } else { "Saw" };
                    Err(format!("Shovel cannot cut {} — switch to {hint}", mat.name()))
                }
            }
            Tool::Hands => Err("Bare hands cannot cut — switch to Saw or Pickaxe".into()),
        }
    }

    /// The materials this tool may carve (cloud is never named: what is not solid is always taken,
    /// `Edit::only`, so masks are written as they were before it was a material).
    pub fn may_carve(self) -> crate::edit::Mask {
        crate::edit::Mask::of(Material::ALL.into_iter().filter(|&m| m != Material::Cloud && m != Material::Mist && self.can_carve(m).is_ok()))
    }

    /// Checks whether this tool can carve/excavate an SDF surface of material `mat`.
    pub fn can_carve(self, mat: Material) -> std::result::Result<(), String> {
        if !mat.is_solid() {
            return Ok(());
        }
        let p = material_props(mat);
        match self {
            Tool::All => Ok(()),
            Tool::Saw => {
                if p.fibrous {
                    Ok(())
                } else {
                    let hint = if mat == Material::Stone { "Pickaxe" } else { "Shovel" };
                    Err(format!("Saw cannot carve {} — switch to {hint}", mat.name()))
                }
            }
            Tool::Pickaxe => {
                if mat == Material::Stone || p.earthy {
                    Ok(())
                } else {
                    Err(format!("Pickaxe cannot carve {} — switch to Saw", mat.name()))
                }
            }
            Tool::Shovel => {
                if p.earthy {
                    Ok(())
                } else {
                    let hint = if mat == Material::Stone { "Pickaxe" } else { "Saw" };
                    Err(format!("Shovel cannot dig {} — switch to {hint}", mat.name()))
                }
            }
            Tool::Hands => Err("Bare hands cannot carve — switch tool".into()),
        }
    }
}

/// Whether building is free (`Workshop`) or governed by tools and carried materials (`World`)
/// (`WORLD_PLAN.md`, phase H).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum WorldMode {
    /// Sandbox for authors: `Tool::All` allowed, free `Add`, carves may repaint walls.
    #[default]
    Workshop,
    /// Play mode: `Tool::All` refused, carves may not repaint walls, `Add` gated by tool and
    /// inventory, carving yields material (volume × density) into inventory, and carrying weight
    /// counts inventory.
    World,
}

impl WorldMode {
    pub fn name(self) -> &'static str {
        match self {
            WorldMode::Workshop => "workshop",
            WorldMode::World => "world",
        }
    }

    pub fn from_name(s: &str) -> Option<WorldMode> {
        match s {
            "workshop" => Some(WorldMode::Workshop),
            "world" => Some(WorldMode::World),
            _ => None,
        }
    }

    /// Default tool when entering this mode (`Hands` in `world`, `All` in `workshop`).
    pub fn default_tool(self) -> Tool {
        match self {
            WorldMode::Workshop => Tool::All,
            WorldMode::World => Tool::Hands,
        }
    }

    /// Tools available to cycle through in this mode.
    pub fn tools(self) -> &'static [Tool] {
        const WORLD_TOOLS: [Tool; 4] = [Tool::Hands, Tool::Shovel, Tool::Pickaxe, Tool::Saw];
        match self {
            WorldMode::Workshop => &Tool::ALL,
            WorldMode::World => &WORLD_TOOLS,
        }
    }

    pub fn is_workshop(&self) -> bool {
        *self == WorldMode::Workshop
    }

    pub fn toggle(self) -> WorldMode {
        match self {
            WorldMode::Workshop => WorldMode::World,
            WorldMode::World => WorldMode::Workshop,
        }
    }
}

/// Per-player carried bulk materials in kilograms, indexed by `Material as usize`
/// (`WORLD_PLAN.md`, phase H). Deterministic and bit-exact.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Inventory {
    pub kg: [f32; Material::ALL.len()],
}

impl Inventory {
    pub fn new() -> Inventory {
        Inventory::default()
    }

    pub fn get(&self, mat: Material) -> f32 {
        self.kg[mat as usize]
    }

    pub fn total_mass_kg(&self) -> f32 {
        let mut sum = 0.0f32;
        for &m in &self.kg {
            sum += m;
        }
        sum
    }

    pub fn is_empty(&self) -> bool {
        self.kg.iter().all(|&m| m <= 0.0)
    }

    pub fn add(&mut self, mat: Material, kg: f32) {
        if kg.is_finite() && kg > 0.0 {
            self.kg[mat as usize] += kg;
        }
    }

    pub fn take(&mut self, mat: Material, kg: f32) -> std::result::Result<(), String> {
        if !kg.is_finite() || kg < 0.0 {
            return Err("invalid material amount".into());
        }
        let have = self.kg[mat as usize];
        // Tiny relative slack so placing back the exact scoop just dug never fails to float rounding.
        let slack = max_f32(kg * 1e-4, 1e-7);
        if have + slack < kg {
            return Err(format!(
                "not enough {} (have {}, need {}) — dig {} first",
                mat.name(),
                format_mass(have),
                format_mass(kg),
                mat.name()
            ));
        }
        let next = have - kg;
        self.kg[mat as usize] = if next <= 1e-9 { 0.0 } else { next };
        Ok(())
    }

    /// Applies a signed mass delta (used by undo/redo), clamping tiny residuals to zero.
    pub fn apply_delta(&mut self, mat: Material, delta_kg: f32) {
        if !delta_kg.is_finite() {
            return;
        }
        let next = self.kg[mat as usize] + delta_kg;
        self.kg[mat as usize] = if next <= 1e-9 { 0.0 } else { next };
    }

    /// Non-zero `(Material, kg)` entries in `Material::ALL` order.
    pub fn iter(&self) -> impl Iterator<Item = (Material, f32)> + '_ {
        Material::ALL.into_iter().filter_map(|m| {
            let v = self.kg[m as usize];
            (v > 0.0).then_some((m, v))
        })
    }

    /// Human-readable pack summary (e.g. `"soil 120 kg, stone 45 kg"`).
    pub fn summary(&self) -> String {
        let parts: Vec<String> = self.iter().map(|(m, kg)| format!("{} {}", m.name(), format_mass(kg))).collect();
        parts.join(", ")
    }
}

/// Outcome of the whole-brush material check before a carve (`WORLD_PLAN.md`, phase H).
#[derive(Clone, Debug, PartialEq)]
pub enum BrushCheck {
    /// Full brush fits without hitting any disallowed solid material.
    Ok { yield_kg: [f32; Material::ALL.len()] },
    /// Brush hit disallowed solid `blocked` and was shrunk to `edit` until only allowed materials remain.
    Shrunk { edit: Edit, blocked: Material, yield_kg: [f32; Material::ALL.len()] },
    /// Brush cannot fit at any valid size because of disallowed solid `blocked`.
    Refused { blocked: Material, reason: String },
    /// Brush hit disallowed solid `blocked`, and takes all the rest of what it reaches: `edit`
    /// takes only what the tool may (`Edit::only`; `WORLD_PLAN.md`, phases H and J).
    Masked { edit: Edit, blocked: Option<Material>, yield_kg: [f32; Material::ALL.len()] },
}

const BRUSH_GRID: usize = 5;
const SHRINK_STEPS: [f32; 4] = [0.75, 0.50, 0.35, 0.25];

/// What a brush stroke is checked against (`WORLD_PLAN.md`, phase H): only what the stroke will
/// actually change, so a tool is refused, and material is paid or yielded, for that alone.
pub enum BrushTarget<'a> {
    /// The SDF layer (terrain, landforms, promoted elements) in world space, with the scene
    /// elements the stroke reaches (`NearSolid`): the unpromoted ones' exact solids join it (a
    /// terrain carve promotes and cuts them), and all of them are asked for what is too thin for
    /// its points. The base areas' own scene meshes are never carved, so they are not counted.
    World { region: &'a mut dyn Region, near: &'a [NearSolid] },
    /// One element alone, in its own frame: its solid, carved by `edits` in order. Brushes and
    /// points given are in the element's frame; volumes count `scale³` times (its world size).
    Element { sdf: &'a MeshSdf, edits: &'a [Edit], scale: f32 },
}

impl BrushTarget<'_> {
    fn sample(&mut self, pts: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        match self {
            BrushTarget::World { region, near } => {
                chunk::sample(&mut **region, pts, size, out)?;
                for (p, ans) in pts.iter().zip(out.iter_mut()) {
                    *ans = sample_with_unpromoted(*p, *ans, near);
                }
            }
            BrushTarget::Element { sdf, edits, .. } => {
                out.clear();
                for &p in pts {
                    let mut ans = sdf.sample(p, f32::INFINITY).unwrap_or(Answer::new(1e4, Material::Stone));
                    for e in edits.iter() {
                        ans = e.apply(p, ans);
                    }
                    out.push(ans);
                }
            }
        }
        Ok(())
    }

    /// How many cubic metres one cubic unit of a brush here is.
    fn volume_scale(&self) -> f32 {
        match self {
            BrushTarget::World { .. } => 1.0,
            BrushTarget::Element { scale, .. } => scale * scale * scale,
        }
    }
}

/// A placed scene element a terrain stroke reaches, in world space: where it stands, its solid (cut
/// to its piece, `ClipPlane`s) and what carves it in its frame (its own strokes and the terrain's
/// since it was promoted, as `World::carving_of` has them; none unless `promoted`). A promoted
/// element is already in the SDF layer; an unpromoted one is not.
pub struct NearSolid {
    pub id: u32,
    pub tf: PlacementTransform,
    pub sdf: Arc<MeshSdf>,
    pub edits: Vec<crate::edit::Edit>,
    pub promoted: bool,
}

impl NearSolid {
    /// The first material of it `edit` reaches, however little, that `tool` may not carve.
    pub fn blocks(&self, tool: Tool, edit: &Edit) -> Option<Material> {
        thin_blocked(tool, edit, |p| self.answer(p))
    }

    /// Its solid at the world point `p`, as carved: a distance bound (exact if uncarved).
    pub fn answer(&self, p: [f32; 3]) -> Option<Answer> {
        let lp = self.tf.world_to_local_point(p);
        let a = self.sdf.sample(lp, f32::INFINITY)?;
        let a = self.edits.iter().fold(a, |a, e| e.apply(lp, a));
        Some(Answer { distance: a.distance * self.tf.scale, ..a })
    }
}

/// Combines `sdf` (from `region`) with exact signed distances of the unpromoted elements of `near`.
fn sample_with_unpromoted(p: [f32; 3], mut sdf: Answer, near: &[NearSolid]) -> Answer {
    for n in near.iter().filter(|n| !n.promoted) {
        if let Some(ans) = n.answer(p) {
            let d = ans.distance;
            if d < sdf.distance || (!sdf.material.is_solid() && d <= 0.0) {
                sdf = Answer { distance: d, material: ans.material, ..sdf };
            }
        }
    }
    sdf
}

/// The cell centres of a `5×5×5` grid over `edit`'s bounds that lie inside its shape (less any
/// box it spares; its centre alone if none do), what they answer in `target`, and how many cells
/// lie inside its full unspared shape (so a spared edit's per-cell volume is not inflated).
fn brush_cells(edit: &Edit, target: &mut BrushTarget<'_>) -> Result<(Vec<[f32; 3]>, Vec<Answer>, usize)> {
    let half = edit.shape.half_extents();
    let mut pts = Vec::with_capacity(BRUSH_GRID * BRUSH_GRID * BRUSH_GRID);
    let mut shape_cells = 0usize;
    for iz in 0..BRUSH_GRID {
        let uz = -1.0 + (2.0 * iz as f32 + 1.0) / BRUSH_GRID as f32;
        for iy in 0..BRUSH_GRID {
            let uy = -1.0 + (2.0 * iy as f32 + 1.0) / BRUSH_GRID as f32;
            for ix in 0..BRUSH_GRID {
                let ux = -1.0 + (2.0 * ix as f32 + 1.0) / BRUSH_GRID as f32;
                let q = [ux * half[0], uy * half[1], uz * half[2]];
                if edit.shape.distance(q) <= 0.0 {
                    shape_cells += 1;
                    let p = [edit.center[0] + q[0], edit.center[1] + q[1], edit.center[2] + q[2]];
                    if edit.spare.is_none_or(|sp| -sp.distance(p) <= 0.0) {
                        pts.push(p);
                    }
                }
            }
        }
    }
    if pts.is_empty() {
        pts.push(edit.center);
    }
    let total = shape_cells.max(pts.len());
    let mut out = Vec::new();
    target.sample(&pts, edit.stamp_size, &mut out)?;
    Ok((pts, out, total))
}

/// Evaluates the brush grid of `edit` against `target`: `(first_disallowed_material,
/// solid_cell_count, yield_kg_per_material)`. Only cells inside a solid count (signed distance
/// `<= 0`, not water), so carving air beside a solid neither yields nor is refused.
fn probe_carve_volume(tool: Tool, edit: &Edit, target: &mut BrushTarget<'_>) -> Result<(Option<Material>, usize, [f32; Material::ALL.len()])> {
    let (_pts, out, total) = brush_cells(edit, target)?;
    let per_cell_vol = edit.shape.volume_m3() * target.volume_scale() / total as f32;
    let mut blocked: Option<Material> = None;
    let mut solid_count = 0usize;
    let mut yield_kg = [0.0f32; Material::ALL.len()];
    for ans in &out {
        if ans.distance <= 0.0 && ans.material.is_solid() {
            let m = ans.material;
            solid_count += 1;
            if blocked.is_none() && tool.can_carve(m).is_err() {
                blocked = Some(m);
            }
            yield_kg[m as usize] += per_cell_vol * material_props(m).density_kg_m3;
        }
    }
    if blocked.is_none() && tool != Tool::All {
        blocked = match target {
            // The elements it reaches, promoted or not: a carved bridge's planks are as thin.
            BrushTarget::World { near, .. } => near.iter().find_map(|n| thin_blocked(tool, edit, |p| n.answer(p))),
            // Sculpting one element: its solid as carved so far (its edits keep it a distance bound).
            BrushTarget::Element { sdf, edits, .. } => thin_blocked(tool, edit, |p| {
                sdf.sample(p, f32::INFINITY).map(|a| edits.iter().fold(a, |a, e| e.apply(p, a)))
            }),
        };
    }
    Ok((blocked, solid_count, yield_kg))
}

/// The cells a side of the grid `thin_blocked` asks over a brush's bounds.
const THIN_GRID: usize = 9;

/// The first material `tool` may not carve of a solid that `edit` (with its blend) reaches, however
/// thin: a plank or a rail slips between `brush_cells`' points (a terrain carve would then promote
/// the element and cut it; a stroke on a bridge's stone footing would slice the planks beside it).
/// `solid` answers, in `edit`'s frame, a distance that grows no faster than the point moves (exact
/// for an unpromoted element; bounded so once carved), and the brush's is a distance too, so where
/// both are within half a cell's diagonal of a grid point they may meet: a solid within the brush is
/// never missed, one beside it is counted at most that far off.
fn thin_blocked(tool: Tool, edit: &Edit, mut solid: impl FnMut([f32; 3]) -> Option<Answer>) -> Option<Material> {
    let half = edit.shape.half_extents().map(|h| h + edit.blend);
    let cell = half.map(|h| 2.0 * h / THIN_GRID as f32);
    let slack = 0.5 * (cell[0] * cell[0] + cell[1] * cell[1] + cell[2] * cell[2]).sqrt();
    for iz in 0..THIN_GRID {
        for iy in 0..THIN_GRID {
            for ix in 0..THIN_GRID {
                let u = [ix, iy, iz].map(|i| -1.0 + (2.0 * i as f32 + 1.0) / THIN_GRID as f32);
                let p = [0, 1, 2].map(|a| edit.center[a] + u[a] * half[a]);
                if edit.distance(p) - edit.blend > slack {
                    continue;
                }
                let Some(ans) = solid(p) else { continue };
                if ans.distance <= slack && ans.material.is_solid() && tool.can_carve(ans.material).is_err() {
                    return Some(ans.material);
                }
            }
        }
    }
    None
}

/// Whether `edit`, with its blend, reaches anything of `target` that `tool` may not carve.
fn rim_blocked(tool: Tool, edit: &Edit, target: &mut BrushTarget<'_>) -> Result<bool> {
    if edit.blend <= 0.0 {
        return Ok(false);
    }
    let half = edit.shape.half_extents().map(|h| h + edit.blend);
    let mut points = Vec::with_capacity(THIN_GRID * THIN_GRID * THIN_GRID);
    for k in 0..THIN_GRID * THIN_GRID * THIN_GRID {
        let i = [k % THIN_GRID, k / THIN_GRID % THIN_GRID, k / (THIN_GRID * THIN_GRID)];
        let p = [0, 1, 2].map(|a| edit.center[a] + (-1.0 + (2.0 * i[a] as f32 + 1.0) / THIN_GRID as f32) * half[a]);
        if edit.distance(p) <= edit.blend {
            points.push(p);
        }
    }
    let mut out = Vec::new();
    target.sample(&points, edit.stamp_size, &mut out)?;
    Ok(out.iter().any(|a| a.distance <= 0.0 && a.material.is_solid() && tool.can_carve(a.material).is_err()))
}

/// What a carve of `edit` yields from `target` (kg per material), without any tool check.
pub fn carve_yield_kg(edit: &Edit, target: &mut BrushTarget<'_>) -> Result<[f32; Material::ALL.len()]> {
    Ok(probe_carve_volume(Tool::All, edit, target)?.2)
}

/// Checks the whole brush volume (`5×5×5` grid at `edit.stamp_size`) before carving (`WORLD_PLAN.md`,
/// phase H). If a disallowed solid material lies inside the brush, tries shrinking the brush toward
/// `hit` until only allowed materials remain; if it still cannot fit (or `hit` itself is disallowed),
/// refuses the stroke with a message naming the blocking material. `edit` and `hit` are in
/// `target`'s frame.
///
/// With `may_mask` (a terrain stroke, where nothing placed but what the tool may cut is in its
/// reach), a brush that hits a
/// disallowed solid is not shrunk: it takes everything else it reaches (`BrushCheck::Masked`).
pub fn check_carve_brush(tool: Tool, edit: Edit, hit: [f32; 3], target: &mut BrushTarget<'_>, may_mask: bool) -> Result<BrushCheck> {
    if tool == Tool::Hands {
        return Ok(BrushCheck::Refused { blocked: Material::Stone, reason: tool.can_carve(Material::Stone).unwrap_err() });
    }
    if tool == Tool::All {
        let (_, _, yield_kg) = probe_carve_volume(tool, &edit, target)?;
        return Ok(BrushCheck::Ok { yield_kg });
    }

    // 1. Check the aimed point itself first: shrinking around `hit` can never avoid `hit`.
    let r = edit.shape.radius();
    let hit_margin = max_f32(0.05 * r, 0.01 * edit.stamp_size);
    let mut hit_out = Vec::new();
    target.sample(&[hit], edit.stamp_size, &mut hit_out)?;
    let hit_mat = (hit_out[0].distance <= hit_margin && hit_out[0].material.is_solid()).then_some(hit_out[0].material);
    if let Some(m) = hit_mat
        && let Err(reason) = tool.can_carve(m)
    {
        return Ok(BrushCheck::Refused { blocked: m, reason });
    }

    // 2. Check the full brush volume.
    let (blocked, _, yield_kg) = probe_carve_volume(tool, &edit, target)?;
    // Nor is what only its soft rim reaches lowered with the rest.
    if blocked.is_none() && !(may_mask && rim_blocked(tool, &edit, target)?) {
        return Ok(BrushCheck::Ok { yield_kg });
    }

    // 3. Take what the tool may of what it reaches, if the stroke allows it.
    if may_mask && matches!(target, BrushTarget::World { .. }) {
        let only = tool.may_carve();
        let masked = Edit { only: Some(only), ..edit };
        let (_pts, out, total) = brush_cells(&masked, target)?;
        let per_cell_vol = masked.shape.volume_m3() * target.volume_scale() / total as f32;
        let mut yield_kg = [0.0f32; Material::ALL.len()];
        for ans in out.iter().filter(|a| a.distance <= 0.0 && a.material.is_solid() && only.has(a.material)) {
            yield_kg[ans.material as usize] += per_cell_vol * material_props(ans.material).density_kg_m3;
        }
        return Ok(BrushCheck::Masked { edit: masked, blocked, yield_kg });
    }
    let Some(blocked_mat) = blocked else {
        return Ok(BrushCheck::Ok { yield_kg });
    };

    // 4. Try shrinking the brush toward `hit` until only allowed materials lie inside it.
    let min_radius = max_f32(0.05 * edit.stamp_size, 0.003);
    for &s in &SHRINK_STEPS {
        let shape = edit.shape.scaled(s);
        if shape.radius() < min_radius {
            continue;
        }
        let center = [
            hit[0] + (edit.center[0] - hit[0]) * s,
            hit[1] + (edit.center[1] - hit[1]) * s,
            hit[2] + (edit.center[2] - hit[2]) * s,
        ];
        let shrunk = Edit { shape, center, blend: edit.blend * s, ..edit };
        let (b, solid_n, y_kg) = probe_carve_volume(tool, &shrunk, target)?;
        if b.is_none() && (solid_n > 0 || hit_mat.is_some()) {
            return Ok(BrushCheck::Shrunk { edit: shrunk, blocked: blocked_mat, yield_kg: y_kg });
        }
    }

    let detail = tool.can_carve(blocked_mat).unwrap_err();
    Ok(BrushCheck::Refused {
        blocked: blocked_mat,
        reason: format!("{} stopped at {} inside brush ({detail})", tool.short_name(), blocked_mat.name()),
    })
}

/// Estimates the mass (kg) of `mat` an `Add` of `edit` takes from the pack (`WORLD_PLAN.md`,
/// phase H): every brush cell it fills or turns into `mat` — open (air or water), or solid of
/// another material that the add takes over (`Edit::apply`: where the add is nearer than what is
/// there) — counts `shape.volume_m3() / cells × density_kg_m3`. Solid already of `mat` is free.
pub fn estimate_add_mass_kg(edit: &Edit, mat: Material, target: &mut BrushTarget<'_>) -> Result<f32> {
    let (pts, out, total) = brush_cells(edit, target)?;
    let mut changed = 0usize;
    for (&p, ans) in pts.iter().zip(&out) {
        let occupied = ans.distance <= 0.0 && ans.material.is_solid();
        let takes_over = edit.distance(p) < ans.distance;
        if !occupied || (takes_over && ans.material != mat) {
            changed += 1;
        }
    }
    let vol = edit.shape.volume_m3() * target.volume_scale() * (changed as f32 / total as f32);
    Ok(vol * material_props(mat).density_kg_m3)
}

/// Checks whether `edit`'s recorded tool could make it, under the mode it was made in
/// (`Edit::mode`), against `target` *without* shrinking (for server / save-replay verification of
/// recorded edits; `WORLD_PLAN.md`, phase H).
pub fn verify_edit_tool(edit: &Edit, target: &mut BrushTarget<'_>) -> Result<std::result::Result<(), String>> {
    if edit.mode == WorldMode::World {
        if edit.tool == Tool::All {
            return Ok(Err("workshop tool (all) is not allowed in world mode".into()));
        }
        if edit.op == crate::edit::Op::Carve && edit.material.is_some() {
            return Ok(Err("carving cannot repaint walls in world mode".into()));
        }
    }
    match edit.op {
        crate::edit::Op::Add => {
            if edit.mode == WorldMode::Workshop {
                return Ok(Ok(()));
            }
            let mat = edit.material.unwrap_or(Material::Soil);
            Ok(edit.tool.can_add(mat))
        }
        crate::edit::Op::Carve => {
            if edit.tool == Tool::All {
                return Ok(Ok(()));
            }
            if edit.tool == Tool::Hands {
                return Ok(Err(edit.tool.can_carve(Material::Stone).unwrap_err()));
            }
            // A carve that takes only some materials takes nothing else, whatever it reaches.
            if let Some(only) = edit.only {
                let may = edit.tool.may_carve();
                return Ok(if only.0 & !may.0 == 0 { Ok(()) } else { Err(format!("{} cannot take {}", edit.tool.short_name(), crate::edit::Mask(only.0 & !may.0).names())) });
            }
            let (blocked, _, _) = probe_carve_volume(edit.tool, edit, target)?;
            match blocked {
                None => Ok(Ok(())),
                Some(m) => Ok(Err(format!(
                    "{} cannot carve {} inside brush ({})",
                    edit.tool.short_name(),
                    m.name(),
                    edit.tool.can_carve(m).unwrap_err()
                ))),
            }
        }
    }
}

/// Deterministic buoyancy & resting result for a discrete `Scene` object at a given world placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BuoyancyState {
    /// No water directly beneath the object's footprint.
    Dry { floor_y: f32 },
    /// Object is positively buoyant and floats at hydrostatic surface `water_y`.
    Floating {
        water_y: f32,
        bed_y: f32,
        /// Resting `PlacementTransform::pos[1]` so the hull sits at its Archimedes draft
        /// (clamped above `bed_y` in shallow water: `aground`).
        target_y: f32,
        /// The bed is nearer than the water it needs to float free.
        aground: bool,
        /// Fraction `[0.15, 0.92]` of the object's vertical height submerged beneath `water_y`.
        submerged_fraction: f32,
        /// Gentle deterministic bobbing amplitude proportional to object scale.
        bob_amplitude: f32,
    },
    /// Object (plus any rider load) exceeds its maximum water displacement and sinks to `bed_y`.
    Sinking {
        water_y: f32,
        bed_y: f32,
        /// Resting `PlacementTransform::pos[1]` seated on the underwater pond bed.
        target_y: f32,
    },
}

impl BuoyancyState {
    pub fn is_floating(&self) -> bool {
        matches!(self, BuoyancyState::Floating { .. })
    }

    pub fn water_y(&self) -> Option<f32> {
        match *self {
            BuoyancyState::Floating { water_y, .. } | BuoyancyState::Sinking { water_y, .. } => Some(water_y),
            BuoyancyState::Dry { .. } => None,
        }
    }
}

/// Computes deterministic Archimedes displacement volume (m³) for a discrete object at `(rot, scale)`.
///
/// Solid objects and branching timber (e.g. felled oak logs, stone pillars) displace their own
/// solid volume (`V_solid`). Upright, low-profile hollow shells made primarily of buoyant material
/// (e.g. a wooden rowboat whose height is less than 65% of its narrower horizontal footprint and
/// whose planks occupy `< 45%` of its bounding box while enclosing an air-filled cockpit) displace
/// up to `55%` of their bounding hull volume — zero prefab tags required!
pub fn effective_displacement_m3(phys: &ObjectPhysics, rot: [f32; 4], scale: f32) -> f32 {
    let s3 = scale * scale * scale;
    let solid_vol = max_f32(phys.local_volume_m3 * s3, 1e-9);
    // Compute world-oriented AABB extents so capsized or cylindrical logs don't get hull boost.
    let mut wlo = [f32::INFINITY; 3];
    let mut whi = [f32::NEG_INFINITY; 3];
    for sx in [phys.local_lo[0], phys.local_hi[0]] {
        for sy in [phys.local_lo[1], phys.local_hi[1]] {
            for sz in [phys.local_lo[2], phys.local_hi[2]] {
                let p = quat_rotate(rot, [sx * scale, sy * scale, sz * scale]);
                for a in 0..3 {
                    wlo[a] = min_f32(wlo[a], p[a]);
                    whi[a] = max_f32(whi[a], p[a]);
                }
            }
        }
    }
    let wx = max_f32(whi[0] - wlo[0], 0.01 * scale);
    let wy = max_f32(whi[1] - wlo[1], 0.01 * scale);
    let wz = max_f32(whi[2] - wlo[2], 0.01 * scale);
    let aabb_vol = wx * wy * wz;
    let fill_ratio = solid_vol / max_f32(aabb_vol, 1e-9);
    let props = material_props(phys.dominant_material);
    let low_wide_hull = wy < 0.65 * min_f32(wx, wz);
    if props.buoyant && low_wide_hull && fill_ratio < 0.55 {
        // Upright hollow wooden/foliage vessel displaces water with its enclosed hull cavity.
        max_f32(solid_vol, aabb_vol * 0.55)
    } else {
        solid_vol
    }
}

/// Evaluates deterministic Archimedes buoyancy for an un-rooted `Scene` element at `tf` against
/// `region` (which sees both base-area ponds and Phase A dynamically expanded pond channels!).
pub fn compute_buoyancy(
    phys: &ObjectPhysics,
    tf: PlacementTransform,
    region: &mut dyn Region,
    extra_load_kg: f32,
) -> Result<BuoyancyState> {
    let scale = max_f32(tf.scale, 1e-4);
    let (min_y, max_y) = phys.rotated_y_extents(tf.rot, scale);
    let height = max_f32(max_y - min_y, 0.02 * scale);

    // Probe 5 horizontal points (center + 4 mid-hull quadrants) around the object's world footprint.
    let cx = phys.local_center[0];
    let cy = phys.local_center[1];
    let cz = phys.local_center[2];
    let hx = (phys.local_hi[0] - phys.local_lo[0]) * 0.32;
    let hz = (phys.local_hi[2] - phys.local_lo[2]) * 0.32;
    let local_probes = [
        [cx, cy, cz],
        [cx - hx, cy, cz - hz],
        [cx + hx, cy, cz - hz],
        [cx - hx, cy, cz + hz],
        [cx + hx, cy, cz + hz],
    ];
    let probe_size = max_f32(min_f32(phys.world_span * 0.6, crate::LARGEST), 0.017);
    let scan_top = tf.pos[1] + max_y + max_f32(height * 1.2, 0.6 * scale);
    let scan_bot = min_f32(tf.pos[1] + min_y - max_f32(height * 4.0, 4.0 * scale), tf.pos[1] + min_y - 3.0);

    let mut water_sum = 0.0f32;
    let mut water_hits = 0u32;
    let mut best_bed = f32::NEG_INFINITY;
    let mut any_bed = false;

    for lp in local_probes {
        let wp = tf.local_to_world_point(lp);
        let surface = probe_water_surface_y(region, wp[0], wp[2], scan_top, scan_bot, probe_size)?;
        if let Some(wy) = surface {
            water_sum += wy;
            water_hits += 1;
        }
        // Where there is water, its floor is under it: a stone over it (a bar a boat passes under,
        // `WORLD_PLAN.md` phase P) is no floor.
        let floor_top = surface.map_or(scan_top, |wy| min_f32(scan_top, wy + 0.01 * scale));
        if let Some(by) = probe_solid_floor_y(region, wp[0], wp[2], floor_top, scan_bot, probe_size)? {
            best_bed = max_f32(best_bed, by);
            any_bed = true;
        }
    }

    let floor_y = if any_bed { best_bed } else { tf.pos[1] + min_y };
    if water_hits == 0 {
        return Ok(BuoyancyState::Dry { floor_y });
    }

    let water_y = water_sum / water_hits as f32;
    let bed_y = if any_bed { min_f32(best_bed, water_y) } else { water_y - height };
    let seat_on_bed_y = bed_y - min_y - 0.02 * scale;

    // If the pond bed sits higher than the water surface here (beached on dry bank), stay dry.
    if bed_y >= water_y - 0.01 * scale {
        return Ok(BuoyancyState::Dry { floor_y: bed_y });
    }

    let total_mass = phys.world_mass_kg + max_f32(extra_load_kg, 0.0);
    let disp_m3 = effective_displacement_m3(phys, tf.rot, scale);
    let max_buoyant_kg = disp_m3 * WATER_DENSITY;

    if total_mass >= max_buoyant_kg {
        return Ok(BuoyancyState::Sinking { water_y, bed_y, target_y: seat_on_bed_y });
    }

    // Archimedes draft: fraction of hull height submerged beneath `water_y`.
    // Upright hollow hulls keep a dry cockpit freeboard until heavily loaded (`raw_ratio > 0.75`).
    let solid_vol = max_f32(phys.local_volume_m3 * scale * scale * scale, 1e-9);
    let is_hollow_hull = disp_m3 > solid_vol * 1.25;
    let raw_ratio = total_mass / max_f32(max_buoyant_kg, 1e-9);
    let submerged_fraction = if is_hollow_hull && raw_ratio < 0.75 {
        0.10 + (raw_ratio / 0.75) * 0.18
    } else {
        clamp_f32(raw_ratio, 0.16, 0.92)
    };
    let float_y = water_y - min_y - submerged_fraction * height;
    // Never clip below the solid pond floor in very shallow water!
    let target_y = max_f32(float_y, seat_on_bed_y);
    let bob_amplitude = clamp_f32(0.014 * scale, 0.0005, 0.20);

    Ok(BuoyancyState::Floating { water_y, bed_y, target_y, aground: seat_on_bed_y > float_y, submerged_fraction, bob_amplitude })
}

/// The least water a floating thing is paddled over, times its scale.
pub const LEAST_DEPTH: f32 = 0.04;

/// Advances a piloted floating object (e.g. a wooden rowboat or felled log raft) smoothly across
/// water for one tick `dt`, turning by `turn_rate` (rad/s) and paddling forward at `forward_speed`
/// (m/s along the object's local `-Z` / bow axis).
///
/// Stops cleanly against dry banks and solid terrain walls while sailing freely into Phase A
/// dynamically expanded pond channels!
#[allow(clippy::too_many_arguments)]
pub fn step_floating_move(
    phys: &ObjectPhysics,
    cur_tf: PlacementTransform,
    forward_speed: f32,
    turn_rate: f32,
    dt: f32,
    region: &mut dyn Region,
    extra_load_kg: f32,
    elapsed_time: f32,
) -> Result<(PlacementTransform, BuoyancyState)> {
    let dt = clamp_f32(dt, 0.0, 0.1);
    let dyaw = turn_rate * dt;
    let next_rot = if abs_f32(dyaw) > 1e-6 {
        let q_yaw = [0.0, math::sin(dyaw * 0.5), 0.0, math::cos(dyaw * 0.5)];
        quat_mul(q_yaw, cur_tf.rot)
    } else {
        cur_tf.rot
    };

    // Forward horizontal heading: local -Z rotated into world XZ (matching player forward convention).
    let fwd3 = quat_rotate(next_rot, [0.0, 0.0, -1.0]);
    let flen = (fwd3[0] * fwd3[0] + fwd3[2] * fwd3[2]).sqrt();
    let (fx, fz) = if flen > 1e-4 { (fwd3[0] / flen, fwd3[2] / flen) } else { (0.0, -1.0) };

    let mut candidate_pos = [
        cur_tf.pos[0] + fx * forward_speed * dt,
        cur_tf.pos[1],
        cur_tf.pos[2] + fz * forward_speed * dt,
    ];
    let candidate_tf = PlacementTransform::with_rot(candidate_pos, next_rot, cur_tf.scale);
    let scale = max_f32(cur_tf.scale, 1e-4);

    // Check buoyancy and ensure the bow/hull stays over navigable water (not driving onto dry land).
    let cand_buoy = compute_buoyancy(phys, candidate_tf, region, extra_load_kg)?;
    let (min_y, max_y) = phys.rotated_y_extents(next_rot, scale);
    let height = max_f32(max_y - min_y, 0.02 * scale);

    let can_advance = match cand_buoy {
        BuoyancyState::Floating { water_y, bed_y, .. } => {
            // Require at least a shallow water cushion AND open space (no solid wall) at bow!
            let enough_depth = (water_y - bed_y) >= LEAST_DEPTH * scale;
            let bow_clear = if abs_f32(forward_speed) > 1e-4 {
                let sign = if forward_speed >= 0.0 { 1.0 } else { -1.0 };
                let bow_dist = max_f32((phys.local_hi[2] - phys.local_lo[2]) * 0.52 * scale, 0.25 * scale);
                let bow = [
                    candidate_pos[0] + fx * sign * bow_dist,
                    water_y + height * 0.35,
                    candidate_pos[2] + fz * sign * bow_dist,
                ];
                let probe_size = max_f32(min_f32(phys.world_span * 0.6, crate::LARGEST), 0.017);
                let mut out = Vec::new();
                chunk::sample(region, &[bow], probe_size, &mut out)?;
                // Leaves give way: a boat noses through lily pads (`live::moves::gives_way`).
                matches!(out[0].material, Material::Water | Material::Leaf | Material::Cloud | Material::Mist) || out[0].distance > 0.08 * scale
            } else {
                true
            };
            enough_depth && bow_clear
        }
        BuoyancyState::Sinking { .. } | BuoyancyState::Dry { .. } => false,
    };

    let (final_xz, buoy) = if can_advance {
        ([candidate_pos[0], candidate_pos[2]], cand_buoy)
    } else {
        // Blocked by shore: keep current XZ, still allow turning in place!
        let stay_tf = PlacementTransform::with_rot(cur_tf.pos, next_rot, cur_tf.scale);
        ([cur_tf.pos[0], cur_tf.pos[2]], compute_buoyancy(phys, stay_tf, region, extra_load_kg)?)
    };

    candidate_pos[0] = final_xz[0];
    candidate_pos[2] = final_xz[1];
    candidate_pos[1] = match buoy {
        // Over the bottom it scrapes along no lower than it lies.
        BuoyancyState::Floating { target_y, aground: true, .. } => max_f32(target_y, cur_tf.pos[1]),
        BuoyancyState::Floating { target_y, bob_amplitude, .. } => {
            let bob = math::sin(elapsed_time * 2.2) * bob_amplitude;
            target_y + bob
        }
        BuoyancyState::Sinking { target_y, .. } => target_y,
        BuoyancyState::Dry { floor_y } => floor_y - min_y - 0.02 * scale,
    };

    Ok((PlacementTransform::with_rot(candidate_pos, next_rot, cur_tf.scale), buoy))
}

/// Finds the exact hydrostatic water surface Y along vertical column `(x, z)` between `top_y`
/// and `bot_y`, returning `None` if no `Material::Water` exists in that column.
fn probe_water_surface_y(
    region: &mut dyn Region,
    x: f32,
    z: f32,
    top_y: f32,
    bot_y: f32,
    size: f32,
) -> Result<Option<f32>> {
    const STEPS: usize = 18;
    let mut pts = Vec::with_capacity(STEPS);
    for i in 0..STEPS {
        let t = i as f32 / (STEPS - 1) as f32;
        pts.push([x, top_y + (bot_y - top_y) * t, z]);
    }
    let mut out = Vec::new();
    chunk::sample(region, &pts, size, &mut out)?;

    let mut y_in: Option<f32> = None;
    let mut y_out = top_y;
    for (p, ans) in pts.iter().zip(&out) {
        if ans.material == Material::Water && ans.distance <= 0.0 {
            y_in = Some(p[1]);
            break;
        }
        y_out = p[1];
    }
    // Shallow-water fallback: if an air sample sees `Material::Water` straight below, step into it.
    if y_in.is_none() {
        let dy = (top_y - bot_y) / (STEPS - 1) as f32;
        let mut sub_out = Vec::new();
        for (p, ans) in pts.iter().zip(&out) {
            if ans.material == Material::Water && ans.distance > 0.0 && ans.distance <= dy {
                for dip in [min_f32(0.02 * size, 0.015), 0.0005] {
                    let sy = p[1] - ans.distance - dip;
                    chunk::sample(region, &[[x, sy, z]], size, &mut sub_out)?;
                    if sub_out[0].material == Material::Water && sub_out[0].distance <= 0.0 {
                        y_in = Some(sy);
                        y_out = p[1];
                        break;
                    }
                }
                if y_in.is_some() {
                    break;
                }
            }
        }
    }
    let Some(mut lo) = y_in else { return Ok(None) };
    let mut hi = max_f32(y_out, lo + 0.05);
    // Ensure `hi` is strictly above water.
    for _ in 0..8 {
        chunk::sample(region, &[[x, hi, z]], size, &mut out)?;
        if out[0].material == Material::Water && out[0].distance <= 0.0 {
            let step = max_f32(0.25, (hi - lo) * 2.0);
            lo = hi;
            hi += step;
        } else {
            break;
        }
    }
    for _ in 0..12 {
        let mid = 0.5 * (lo + hi);
        chunk::sample(region, &[[x, mid, z]], size, &mut out)?;
        if out[0].material == Material::Water && out[0].distance <= 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(Some(0.5 * (lo + hi)))
}

/// The floor under `(x, z)` between `top_y` and `bot_y`: the first solid going down, but water and
/// leaves (a lily pad floats; a boat is not beached on it).
fn probe_solid_floor_y(
    region: &mut dyn Region,
    x: f32,
    z: f32,
    top_y: f32,
    bot_y: f32,
    size: f32,
) -> Result<Option<f32>> {
    const STEPS: usize = 14;
    let mut pts = Vec::with_capacity(STEPS);
    for i in 0..STEPS {
        let t = i as f32 / (STEPS - 1) as f32;
        pts.push([x, top_y + (bot_y - top_y) * t, z]);
    }
    let mut out = Vec::new();
    chunk::sample(region, &pts, size, &mut out)?;

    let mut hit_idx: Option<usize> = None;
    for (i, ans) in out.iter().enumerate() {
        if !matches!(ans.material, Material::Water | Material::Leaf | Material::Cloud | Material::Mist) && ans.distance <= 0.0 {
            hit_idx = Some(i);
            break;
        }
    }
    let Some(idx) = hit_idx else { return Ok(None) };
    if idx == 0 {
        return Ok(Some(pts[0][1]));
    }
    let mut hi = pts[idx - 1][1];
    let mut lo = pts[idx][1];
    for _ in 0..10 {
        let mid = 0.5 * (lo + hi);
        chunk::sample(region, &[[x, mid, z]], size, &mut out)?;
        if !matches!(out[0].material, Material::Water | Material::Leaf | Material::Cloud | Material::Mist) && out[0].distance <= 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(Some(0.5 * (lo + hi)))
}

use crate::math::{abs_f32, clamp_f32, max_f32, min_f32};
