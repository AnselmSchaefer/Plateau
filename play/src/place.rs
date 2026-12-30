//! Interactive standalone `.wasm` element placement, cavity fitting & preview ghost in `plateau-play` (Step 8b / Phase C).
//!
//! Toggle Place Element mode with `P`:
//! - **Left-click**: place selected element at aimed surface (or snapped cavity fit), scaled to current player size
//! - **Right-click** or **`X`**: remove aimed placed element
//! - **`O`**: auto-fit / snap selected element to the aimed branch anchor or carved opening (or its authored `element.site`)
//! - **`Tab`**: cycle element palette (`elements/modules/*.wasm`, `made/elements/*/element.wasm`, the Gallery's
//!   `catalog/<sha256>/`, `--element`)
//! - **`/`**: search the palette (`light`, `a door for a round opening`): `Enter` finds the Gallery's answers,
//!   best first, and `Tab` then goes through those alone; `/` then `Enter` ends the search
//! - **`R` / `T`**: rotate placement yaw (-15° / +15°)
//! - **Mouse wheel** or **`[` / `]`**: fine-adjust placement scale relative to player size
//! - **`Ctrl+R`**: rescan disk for newly built Claude elements live without restarting
//! - **`Z` / `Y`** (or **`Ctrl+Z` / `Ctrl+Y`**): unified undo/redo across sculpt edits & placed elements

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::input::keyboard::Key;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::compose::{CompiledElement, ElementCatalog, PlacementTransform, euler_quat};
use plateau_engine::gallery::{self, Gallery, Kind, Row, names, terms};
use plateau_engine::graph::Opening;
use plateau_engine::live::World;
use plateau_engine::live::feet::New;
use plateau_engine::site::SiteContext;
use plateau_engine::{ElementBounds, Region, SIZES};

use crate::scene::build_merged_mesh;

/// Person height in metres (default scale = `player_size / PERSON_HEIGHT`).
const PERSON_HEIGHT: f32 = SIZES[1].1;

/// Active cavity/site auto-fit snap locked in Place Mode via `O`.
#[derive(Clone, Debug)]
pub struct FittedSnap {
    pub module: String,
    pub transform: PlacementTransform,
    pub summary: String,
    /// Where the opening it fits was measured (it fills it once placed); none for what hangs on a
    /// wall.
    pub opening: Option<Opening>,
    /// What it is given to fit it (`host.params`): the site's, if it makes itself for them.
    pub params: Vec<f32>,
    /// Whether it may be turned where it is (about the anchor it is mounted at).
    pub turns: bool,
}

/// Take the nearest stable support on the aimed body. The ghost and the
/// placement use exactly the same world point, including after a reload.
pub fn anchor_snap(world: &World, host: u32, hit: [f32; 3], module: &str, yaw: f32, scale: f32) -> Option<FittedSnap> {
    let anchors = world.body_anchors(host).ok()?;
    let distance = |p: &[f32; 3]| Vec3::from_array(*p).distance_squared(Vec3::from_array(hit));
    let (&id, &at) = anchors.iter().min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))?;
    Some(FittedSnap {
        module: module.to_string(),
        transform: PlacementTransform::new(at, yaw, scale),
        summary: format!("anchor #{id} on {}", world.element_name(host)),
        opening: None,
        params: Vec::new(),
        turns: true,
    })
}

#[derive(Resource)]
pub struct PlaceMode {
    pub active: bool,
    pub palette: Vec<Arc<CompiledElement>>,
    pub selected: usize,
    /// `--element` modules offered beside those found on disk.
    pub extra_paths: Vec<PathBuf>,
    pub yaw: f32,
    pub scale_mult: f32,
    pub aim: Option<([f64; 3], [f32; 3])>,
    /// How what is selected comes to be where it is aimed, or why it may not be there (`World::place_for`, G11,
    /// G91), what that was asked of, and when it is asked again; and what is asked of it, of what.
    stands: Option<(Stood, Result<PlacementTransform, String>, Instant)>,
    new: Option<((String, u64), New)>,
    pub fitted: Option<FittedSnap>,
    pub last_site: Option<SiteContext>,
    /// Where the Gallery is looked in (the world's root).
    pub root: PathBuf,
    /// What the server's Gallery says of what may be placed, in a shared world: searched instead.
    pub rows: Option<Vec<Row>>,
    /// The palette searched (`/`): what is typed, the words last searched for, and the modules
    /// found, best first; `Tab` goes through those alone while there are any.
    pub typing: Option<String>,
    pub searched: String,
    pub found: Vec<String>,
    /// The words the first of them does not answer.
    pub lacks: Vec<String>,
    /// The largest scale at which what is selected could be planted (`World::most_scale`), and what
    /// that was asked for: the element, the turn, the seed, the world's own limit.
    pub most: Option<(Asked, Option<f32>)>,
}

/// How often at most it is asked whether what is selected may be placed where it is aimed: and no more than a
/// tenth of the time.
const ASKED_AGAIN: Duration = Duration::from_millis(60);

/// The element, where it is aimed, its turn, and its scale.
type Stood = (String, [f64; 3], f32, f32);
type Asked = (String, f32, u64, Option<u32>);

/// The most ghosts kept made: each hole measured makes another of the same door.
const MOST_GHOSTS: usize = 256;
/// The longest search typed.
const MOST_TYPED: usize = 60;

impl PlaceMode {
    /// The palette: the elements found under the world's root, and `extra_paths`.
    pub fn new(extra_paths: Vec<PathBuf>, world: &mut World) -> PlaceMode {
        let palette = palette_of(&mut world.catalog, &extra_paths);
        PlaceMode {
            active: false,
            palette,
            selected: 0,
            extra_paths,
            yaw: 0.0,
            scale_mult: 1.0,
            aim: None,
            stands: None,
            new: None,
            fitted: None,
            last_site: None,
            root: world.root.clone(),
            rows: None,
            typing: None,
            searched: String::new(),
            found: Vec::new(),
            lacks: Vec::new(),
            most: None,
        }
    }

    /// The palette's elements that answer `words`, best first, and the first of them selected: those
    /// the Gallery finds (ISLAND_PLAN.md, I4: by name, tags, what they are observed to do), then
    /// any others whose name has one of the words; but first of all what answers every word. Nothing found leaves the selection; empty words
    /// end the search. How many were found.
    pub fn search(&mut self, words: &str) -> usize {
        self.searched = words.trim().to_string();
        self.found.clear();
        self.lacks.clear();
        if self.searched.is_empty() {
            return 0;
        }
        let query = gallery::Query { words: self.searched.clone(), kind: Some(Kind::Element), ..Default::default() };
        let hits = match &self.rows {
            Some(rows) => query.rank(rows),
            None => Gallery::at(&self.root).search(&query).unwrap_or_default(),
        };
        let wanted = terms(&self.searched);
        let lacking = |has: &dyn Fn(&String) -> bool| wanted.iter().filter(|&t| !has(t)).cloned().collect::<Vec<_>>();
        // Each module that answers, and the words it does not.
        let mut found: Vec<(String, Vec<String>)> = Vec::new();
        for hit in &hits {
            let lacks = lacking(&|t| hit.matched.contains(t));
            for e in self.palette.iter().filter(|e| e.sha256 == hit.row.sha256) {
                found.push((e.module.clone(), lacks.clone()));
            }
        }
        for e in &self.palette {
            let named = gallery::words(&e.name);
            let lacks = lacking(&|t| named.iter().any(|w| names(t, w)));
            if lacks.len() < wanted.len() && !found.iter().any(|(m, _)| *m == e.module) {
                found.push((e.module.clone(), lacks));
            }
        }
        found.sort_by_key(|(_, lacks)| !lacks.is_empty());
        self.lacks = found.first().map(|(_, lacks)| lacks.clone()).unwrap_or_default();
        self.found = found.into_iter().map(|(m, _)| m).collect();
        if let Some(i) = self.found.first().and_then(|m| self.palette.iter().position(|e| &e.module == m)) {
            self.select(i);
        }
        self.found.len()
    }

    /// A key pressed while the palette is shown: `/` begins a search, `Enter` makes it, `Esc` ends
    /// it (and an empty one ends the last). Whether the key was the search's.
    pub fn press(&mut self, key: &Key, text: Option<&str>, again: bool) -> bool {
        match (&mut self.typing, key) {
            (None, Key::Character(c)) if c.as_str() == "/" && !again => self.typing = Some(String::new()),
            (None, _) => return false,
            (Some(_), Key::Enter) if !again => {
                let words = self.typing.take().unwrap_or_default();
                self.search(&words);
            }
            (Some(_), Key::Escape) => {
                self.typing = None;
            }
            (Some(line), Key::Backspace) => drop(line.pop()),
            (Some(line), _) => {
                let room = MOST_TYPED.saturating_sub(line.chars().count());
                line.extend(text.unwrap_or_default().chars().filter(|c| !c.is_control()).take(room));
            }
        }
        true
    }

    /// What the search says in the place line.
    pub fn search_line(&self) -> Option<String> {
        if let Some(line) = &self.typing {
            return Some(format!("find: {line}_   (Enter finds it in the Gallery, Esc does not)"));
        }
        (!self.searched.is_empty()).then(|| match self.found.len() {
            0 => format!("nothing answers \"{}\" (/ to search again)", self.searched),
            n if self.lacks.is_empty() => format!("{n} answer \"{}\": Tab goes through them (/ then Enter ends it)", self.searched),
            n => format!("nothing answers all of \"{}\"; {n} answer a part, the first not \"{}\": Tab goes through them", self.searched, self.lacks.join(" ")),
        })
    }

    /// Looks on disk again for elements (rebuilt or newly made), keeping the world's placed ones
    /// loaded; how many there are.
    pub fn rescan(&mut self, world: &mut World) -> usize {
        let prev_mod = self.current().map(|e| e.module.clone());
        let needed = world.modules_needed();
        world.catalog.forget_drafts(&needed);
        self.palette = palette_of(&mut world.catalog, &self.extra_paths);
        self.selected = prev_mod.and_then(|m| self.palette.iter().position(|e| e.module == m)).unwrap_or(0);
        self.fitted = None;
        let searched = self.searched.clone();
        let (selected, scale) = (self.selected, self.scale_mult);
        self.search(&searched);
        (self.selected, self.scale_mult) = (selected, scale);
        self.palette.len()
    }

    pub fn current(&self) -> Option<&Arc<CompiledElement>> {
        self.palette.get(self.selected)
    }

    /// What is about to be placed, and where: fitted, or where it is aimed, turned as it would stand there.
    pub fn aimed(&self, player_size: f32) -> Option<(&Arc<CompiledElement>, PlacementTransform)> {
        let elem = self.current()?;
        let transform = match self.fitted.as_ref().filter(|s| s.module == elem.module) {
            Some(snap) => snap.transform,
            None => {
                let (at, scale) = (self.aim?.0, self.placement_scale(player_size));
                let as_aimed = PlacementTransform::with_rot(at.map(|c| c as f32), euler_quat(self.yaw, 0.0, 0.0), scale);
                match self.asked(player_size) {
                    Some(((_, was, yaw, s), Ok(tf))) => {
                        // Asked a moment ago, a little aside: it goes with the aim.
                        let by = [0, 1, 2].map(|a| (at[a] - was[a]) as f32);
                        if (*yaw, *s) == (self.yaw, scale) { PlacementTransform { pos: [0, 1, 2].map(|a| tf.pos[a] + by[a]), ..*tf } } else { as_aimed }
                    }
                    _ => as_aimed,
                }
            }
        };
        Some((elem, transform))
    }

    /// What was last answered of what is selected, if it was about where it is aimed.
    fn asked(&self, player_size: f32) -> Option<(&Stood, &Result<PlacementTransform, String>)> {
        let (module, (at, _)) = (&self.current()?.module, self.aim?);
        let (stood, answer, _) = self.stands.as_ref()?;
        let near = (0..3).all(|a| (stood.1[a] - at[a]).abs() < 0.1 * f64::from(player_size));
        (stood.0 == *module && near).then_some((stood, answer))
    }

    /// Why what is selected may not be placed where it is aimed: it would fall over there, or has no room.
    pub fn why_not(&self, player_size: f32) -> Option<&str> {
        let snapped = self.current().is_some_and(|e| self.fitted.as_ref().is_some_and(|s| s.module == e.module));
        self.asked(player_size).filter(|_| !snapped)?.1.as_ref().err().map(String::as_str)
    }

    /// Asks `world` how what is selected comes to be where it is aimed, if that is not known yet: what is loose is
    /// put on its feet there, turned as the ground under them slopes, and all of it needs room. `now`: before it
    /// is placed, however lately it was asked.
    pub fn ask_stand(&mut self, world: &mut World, player_size: f32, now: bool) {
        let (Some(elem), Some((at, _))) = (self.current().cloned(), self.aim) else { return };
        // What opens the ground has its own place found for it, and a landform is ground.
        if elem.is_sdf() || self.fitted.as_ref().is_some_and(|s| s.module == elem.module) {
            self.stands = None;
            return;
        }
        let of = (elem.module.clone(), world.next_seed());
        if self.new.as_ref().is_none_or(|(n, _)| *n != of) {
            self.new = Some((of, New::of(&elem, world.next_seed(), &[]).unwrap_or_default()));
        }
        let scale = self.placement_scale(player_size);
        let asked = (elem.module.clone(), at, self.yaw, scale);
        // The world may have changed under it meanwhile.
        if self.stands.as_ref().is_some_and(|(a, _, again)| !now && Instant::now() < if *a == asked { *again + 10 * ASKED_AGAIN } else { *again }) {
            return;
        }
        let began = Instant::now();
        let new = self.new.as_ref().map(|(_, n)| n).expect("made above");
        let answer = world.place_for(new, at.map(|c| c as f32), self.yaw, scale, player_size);
        self.stands = Some((asked, answer, Instant::now() + (10 * began.elapsed()).max(ASKED_AGAIN)));
    }

    /// What is given to what is aimed, to fit where it is snapped; else nothing.
    pub fn params(&self) -> &[f32] {
        let Some(elem) = self.current() else { return &[] };
        self.fitted.as_ref().filter(|s| s.module == elem.module).map_or(&[], |s| &s.params)
    }

    pub fn next_element(&mut self) {
        let found: Vec<usize> = self.found.iter().filter_map(|m| self.palette.iter().position(|e| &e.module == m)).collect();
        if !found.is_empty() {
            let at = found.iter().position(|&i| i == self.selected).map_or(0, |k| (k + 1) % found.len());
            self.select(found[at]);
        } else if !self.palette.is_empty() {
            self.select((self.selected + 1) % self.palette.len());
        }
    }

    /// Selects the palette's `i`th, at its own size: not the scale the wheel gave the one before (a small lake's
    /// was an oak's too; hand test, G88).
    fn select(&mut self, i: usize) {
        if self.selected != i {
            self.scale_mult = 1.0;
        }
        self.selected = i;
        self.fitted = None;
    }

    /// Turned by `by`: about the anchor it is mounted at, if it is; what is fitted to an opening or a
    /// wall otherwise is let go of.
    pub fn turn(&mut self, by: f32) {
        self.yaw += by;
        match &mut self.fitted {
            Some(snap) if snap.turns => snap.transform = PlacementTransform::new(snap.transform.pos, self.yaw, snap.transform.scale),
            fitted => *fitted = None,
        }
    }

    /// How far it is turned, in whole degrees.
    pub fn yaw_deg(&self) -> i32 {
        self.yaw.to_degrees().rem_euclid(360.0).round() as i32
    }

    /// Placed: whatever it was fitted to has it, and the next follows the aim again (hand test, G41:
    /// after a sign was hung a second click hung another inside it).
    pub fn placed(&mut self) {
        self.fitted = None;
    }

    pub fn adjust_scale(&mut self, factor: f32, player_size: f32) {
        // From the scale it is shown at, which may be less than was asked for.
        let shown = self.placement_scale(player_size) / (player_size / PERSON_HEIGHT);
        self.scale_mult = (self.scale_mult.min(shown) * factor).clamp(0.25, 4.0);
        self.fitted = None;
    }

    /// Returns the `element.site` file beside a site-authored element module, if one exists.
    pub fn element_site_path(&self, module: &str, root: &Path) -> Option<PathBuf> {
        let p = Path::new(module);
        let full = if p.is_absolute() { p.to_path_buf() } else { root.join(p) };
        let site = full.with_extension("site");
        site.exists().then_some(site)
    }

    /// World placement scale for the player's current height (`1.0` at person height with
    /// `scale_mult = 1.0`), no larger than what is selected could be planted at all.
    pub fn placement_scale(&self, player_size: f32) -> f32 {
        let asked = ((player_size / PERSON_HEIGHT) * self.scale_mult).clamp(0.002, 50.0);
        self.most_scale().map_or(asked, |most| asked.min(most))
    }

    /// Whether it is shown smaller than asked for, since larger it could be planted nowhere.
    pub fn is_most(&self, player_size: f32) -> bool {
        self.most_scale().is_some_and(|most| self.placement_scale(player_size) == most)
    }

    fn most_scale(&self) -> Option<f32> {
        let ((module, ..), most) = self.most.as_ref()?;
        most.filter(|_| self.current().is_some_and(|e| e.module == *module))
    }

    /// Asks `world` how large what is selected could be planted, if that is not known yet.
    pub fn ask_most(&mut self, world: &World) {
        let Some(elem) = self.current() else { return };
        let of = (elem.module.clone(), self.yaw, world.next_seed(), world.rules.growth_room);
        if self.most.as_ref().is_none_or(|(asked, _)| *asked != of) {
            self.most = Some((of, world.most_scale(elem, self.yaw)));
        }
    }
}

/// The elements found under `catalog`'s root, then `extra_paths` not among them.
fn palette_of(catalog: &mut ElementCatalog, extra_paths: &[PathBuf]) -> Vec<Arc<CompiledElement>> {
    let mut palette = catalog.discover();
    for p in extra_paths {
        let key = p.to_string_lossy().into_owned();
        if let Ok(el) = catalog.get_or_load(&key)
            && !palette.iter().any(|e| e.module == el.module)
        {
            palette.push(el);
        }
    }
    palette
}

/// Marker component for the translucent 3D element placement preview ghost.
#[derive(Component)]
pub struct ElementGhost;

#[derive(Resource)]
pub struct PreviewAssets {
    /// By the module, and the bits of the params it is given.
    cache: HashMap<(String, Vec<u32>), Handle<Mesh>>,
    fallback_box: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

pub fn spawn_ghost(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let fallback_box = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.60, 0.92, 0.72, 0.36),
        emissive: LinearRgba::rgb(0.14, 0.36, 0.22),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Mesh3d(fallback_box.clone()),
        MeshMaterial3d(material.clone()),
        Transform::default(),
        Visibility::Hidden,
        ElementGhost,
    ));
    commands.insert_resource(PreviewAssets { cache: HashMap::new(), fallback_box, material });
}

/// Builds a quick translucent preview mesh for an SDF landform element (voxelized coarse surface
/// inside `bounds.lo..bounds.hi` so the ghost shows the real silhouette of hills, arches, etc.).
fn build_sdf_preview_mesh(elem: &CompiledElement, params: &[f32], bounds: ElementBounds) -> Option<Mesh> {
    const N: usize = 16;
    let mut inst = elem.compiled.instantiate_with(1, params).ok()?;
    let span = [bounds.hi[0] - bounds.lo[0], bounds.hi[1] - bounds.lo[1], bounds.hi[2] - bounds.lo[2]];
    let step = [span[0] / N as f32, span[1] / N as f32, span[2] / N as f32];
    let mut pts = Vec::with_capacity((N + 1) * (N + 1) * (N + 1));
    for iz in 0..=N {
        for iy in 0..=N {
            for ix in 0..=N {
                pts.push([
                    bounds.lo[0] + ix as f32 * step[0],
                    bounds.lo[1] + iy as f32 * step[1],
                    bounds.lo[2] + iz as f32 * step[2],
                ]);
            }
        }
    }
    let mut ans = Vec::new();
    inst.sample(&pts, 1.7, &mut ans).ok()?;
    let idx = |x: usize, y: usize, z: usize| (z * (N + 1) + y) * (N + 1) + x;

    // Emit surface quads between adjacent solid/air grid cells (clean blocky-smooth preview).
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut push_quad = |c: [f32; 3], u: [f32; 3], v: [f32; 3], n: [f32; 3]| {
        let base = positions.len() as u32;
        let p0 = [c[0] - u[0] - v[0], c[1] - u[1] - v[1], c[2] - u[2] - v[2]];
        let p1 = [c[0] + u[0] - v[0], c[1] + u[1] - v[1], c[2] + u[2] - v[2]];
        let p2 = [c[0] + u[0] + v[0], c[1] + u[1] + v[1], c[2] + u[2] + v[2]];
        let p3 = [c[0] - u[0] + v[0], c[1] - u[1] + v[1], c[2] - u[2] + v[2]];
        positions.extend_from_slice(&[p0, p1, p2, p3]);
        normals.extend_from_slice(&[n, n, n, n]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    };

    let (hx, hy, hz) = (step[0] * 0.5, step[1] * 0.5, step[2] * 0.5);
    for iz in 0..N {
        for iy in 0..N {
            for ix in 0..N {
                let d0 = ans[idx(ix, iy, iz)].distance;
                let s0 = d0 <= 0.0;
                // +X face
                let dx = ans[idx(ix + 1, iy, iz)].distance;
                if s0 != (dx <= 0.0) {
                    let sign = if s0 { 1.0 } else { -1.0 };
                    let c = [bounds.lo[0] + (ix as f32 + 0.5) * step[0], bounds.lo[1] + iy as f32 * step[1], bounds.lo[2] + iz as f32 * step[2]];
                    push_quad(c, [0.0, hy, 0.0], [0.0, 0.0, hz * sign], [sign, 0.0, 0.0]);
                }
                // +Y face
                let dy = ans[idx(ix, iy + 1, iz)].distance;
                if s0 != (dy <= 0.0) {
                    let sign = if s0 { 1.0 } else { -1.0 };
                    let c = [bounds.lo[0] + ix as f32 * step[0], bounds.lo[1] + (iy as f32 + 0.5) * step[1], bounds.lo[2] + iz as f32 * step[2]];
                    push_quad(c, [hx, 0.0, 0.0], [0.0, 0.0, -hz * sign], [0.0, sign, 0.0]);
                }
                // +Z face
                let dz = ans[idx(ix, iy, iz + 1)].distance;
                if s0 != (dz <= 0.0) {
                    let sign = if s0 { 1.0 } else { -1.0 };
                    let c = [bounds.lo[0] + ix as f32 * step[0], bounds.lo[1] + iy as f32 * step[1], bounds.lo[2] + (iz as f32 + 0.5) * step[2]];
                    push_quad(c, [hx * sign, 0.0, 0.0], [0.0, hy, 0.0], [0.0, 0.0, sign]);
                }
            }
        }
    }
    if indices.is_empty() {
        return None;
    }
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    out.insert_indices(Indices::U32(indices));
    Some(out)
}

/// `elem`'s ghost, as it makes itself for `params`: a door fitted into a hole is seen as it will fill it
/// (hand test, G36: it was seen as made for none, and hung low in it).
pub fn preview_mesh_for(elem: &CompiledElement, params: &[f32], meshes: &mut Assets<Mesh>, assets: &mut PreviewAssets) -> Handle<Mesh> {
    let key = (elem.module.clone(), params.iter().map(|p| p.to_bits()).collect::<Vec<u32>>());
    if let Some(handle) = assets.cache.get(&key) {
        return handle.clone();
    }
    let fitted = if params.is_empty() { None } else { elem.compiled.instantiate_with(1, params).and_then(|mut made| made.scene()).ok() };
    let built = build_merged_mesh(fitted.as_ref().unwrap_or(&elem.preview_scene), false)
        .map(|(m, _)| m)
        .or_else(|| elem.sdf_bounds_for(params).and_then(|b| build_sdf_preview_mesh(elem, params, b)));
    let handle = match built {
        Some(m) => meshes.add(m),
        None => assets.fallback_box.clone(),
    };
    if assets.cache.len() >= MOST_GHOSTS {
        assets.cache.clear();
    }
    assets.cache.insert(key, handle.clone());
    handle
}

/// Clears cached preview meshes (called on `Ctrl+R` palette rescan so edited elements refresh).
pub fn clear_preview_cache(assets: &mut PreviewAssets) {
    assets.cache.clear();
}

/// Positions, rotates, and scales the translucent element preview ghost at the player's aim point.
#[allow(clippy::too_many_arguments)]
pub fn place_ghost(
    place: Res<PlaceMode>,
    build: Res<crate::build::Build>,
    world: NonSend<crate::Live>,
    player: Res<crate::Player>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut assets: ResMut<PreviewAssets>,
    mut ghost_q: Query<(&mut Transform, &mut Visibility, &mut Mesh3d), With<ElementGhost>>,
) {
    let Ok((mut tf, mut vis, mut mesh3d)) = ghost_q.single_mut() else { return };
    let shown = if let Some((module, params, stf)) = build.ghost(&world.0) {
        let elem = place.palette.iter().find(|e| e.module == module);
        elem.map(|e| (preview_mesh_for(e, params, &mut meshes, &mut assets), stf, (Color::srgba(0.60, 0.92, 0.72, 0.36), LinearRgba::rgb(0.14, 0.36, 0.22))))
    } else {
        place.aimed(player.body.size).filter(|_| place.active).map(|(elem, stf)| {
            let snapped = place.fitted.as_ref().is_some_and(|s| s.module == elem.module);
            let tint = if place.why_not(player.body.size).is_some() {
                crate::carry::NO_ROOM
            } else if snapped {
                (Color::srgba(0.98, 0.84, 0.42, 0.44), LinearRgba::rgb(0.36, 0.26, 0.06))
            } else if elem.is_sdf() {
                (Color::srgba(0.55, 0.85, 0.95, 0.36), LinearRgba::rgb(0.14, 0.30, 0.42))
            } else {
                (Color::srgba(0.60, 0.92, 0.72, 0.36), LinearRgba::rgb(0.14, 0.36, 0.22))
            };
            (preview_mesh_for(elem, place.params(), &mut meshes, &mut assets), stf, tint)
        })
    };
    let Some((handle, stf, (base_color, emissive))) = shown else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    if mesh3d.0 != handle {
        mesh3d.0 = handle;
    }
    if let Some(mut mat) = materials.get_mut(&assets.material) {
        mat.base_color = base_color;
        mat.emissive = emissive;
    }
    let player_size = player.body.size;
    // What the world is drawn about (`Player::recentre`).
    let eye = player.origin;
    let draw_scale = (crate::DRAWN_AS / player_size) as f64;
    tf.translation = Vec3::from_array([0, 1, 2].map(|k| ((stf.pos[k] as f64 - eye[k]) * draw_scale) as f32));
    tf.rotation = Quat::from_array(stf.rot).normalize();
    tf.scale = Vec3::splat(stf.scale * draw_scale as f32);
    vis.set_if_neq(Visibility::Visible);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_mode_scales_with_player_size_and_clamps() {
        let mut pm = PlaceMode {
            active: false,
            palette: Vec::new(),
            selected: 0,
            extra_paths: Vec::new(),
            yaw: 0.0,
            scale_mult: 1.0,
            aim: None,
            stands: None,
            new: None,
            fitted: None,
            last_site: None,
            root: PathBuf::new(),
            rows: None,
            typing: None,
            searched: String::new(),
            found: Vec::new(),
            lacks: Vec::new(),
            most: None,
        };
        assert!((pm.placement_scale(PERSON_HEIGHT) - 1.0).abs() < 1e-5);
        assert!((pm.placement_scale(SIZES[0].1) - (SIZES[0].1 / PERSON_HEIGHT)).abs() < 1e-5);
        pm.adjust_scale(100.0, PERSON_HEIGHT);
        assert!((pm.scale_mult - 4.0).abs() < 1e-6);
        pm.adjust_scale(0.001, PERSON_HEIGHT);
        assert!((pm.scale_mult - 0.25).abs() < 1e-6);
        assert!(pm.placement_scale(0.0001) >= 0.002);
        pm.next_element(); // empty palette must not panic
    }

    /// A door fitted into a hole is seen as large as it will be there, not as made for none (G36).
    #[test]
    fn the_ghost_is_made_for_the_hole_it_fits() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let module = "elements/modules/hobbit-door.wasm";
        let door = CompiledElement::load(module, &std::fs::read(root.join(module)).unwrap(), plateau_engine::Limits::default()).unwrap();
        let params = SiteContext::load(&root.join("made/elements/oak-hollow-door/element.site")).unwrap().params();
        let mut meshes = Assets::<Mesh>::default();
        let mut assets = PreviewAssets { cache: HashMap::new(), fallback_box: Handle::default(), material: Handle::default() };
        let size = |mesh: &Mesh| {
            let at = mesh.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()).unwrap();
            [0, 1].map(|a| at.iter().map(|p| p[a]).fold(f32::NEG_INFINITY, f32::max) - at.iter().map(|p| p[a]).fold(f32::INFINITY, f32::min))
        };
        let (plain, fitted) = (preview_mesh_for(&door, &[], &mut meshes, &mut assets), preview_mesh_for(&door, &params, &mut meshes, &mut assets));
        let placed = door.compiled.instantiate_with(1, &params).unwrap().scene().unwrap();
        let as_placed = size(&build_merged_mesh(&placed, false).unwrap().0);
        assert_eq!(size(meshes.get(&fitted).unwrap()), as_placed);
        assert_ne!(size(meshes.get(&plain).unwrap()), as_placed);
        // Made once for each.
        assert_eq!(preview_mesh_for(&door, &params, &mut meshes, &mut assets), fitted);
        assert_eq!(preview_mesh_for(&door, &[], &mut meshes, &mut assets), plain);
    }

    /// What is mounted at an anchor is turned about it (G29); any other fit is let go of by turning, and
    /// every one by placing it (G41: a sign hung on a wall kept its snap).
    #[test]
    fn a_snap_is_turned_about_its_anchor_and_let_go_of_once_placed() {
        let snap = |turns| FittedSnap { module: "m".into(), transform: PlacementTransform::new([1.0, 2.0, 3.0], 0.0, 0.5), summary: String::new(), opening: None, params: vec![], turns };
        let mut pm = PlaceMode {
            active: true, palette: Vec::new(), selected: 0, extra_paths: Vec::new(), yaw: 0.0, scale_mult: 1.0, aim: None, stands: None, new: None, fitted: Some(snap(true)), last_site: None,
            root: PathBuf::new(), rows: None, typing: None, searched: String::new(), found: Vec::new(), lacks: Vec::new(), most: None,
        };
        (0..2).for_each(|_| pm.turn(15f32.to_radians()));
        let at = pm.fitted.as_ref().expect("still at its anchor").transform;
        assert_eq!((at.pos, at.scale, pm.yaw_deg()), ([1.0, 2.0, 3.0], 0.5, 30));
        assert_eq!(at.rot, PlacementTransform::new([0.0; 3], pm.yaw, 1.0).rot);
        for turns in [true, false] {
            pm.fitted = Some(snap(turns));
            pm.placed();
            assert!(pm.fitted.is_none());
        }
        pm.fitted = Some(snap(false));
        pm.turn(0.1);
        assert!(pm.fitted.is_none(), "turned, a sign follows the aim again");
    }

    /// `/`, words, `Enter`: the palette goes to what the Gallery finds, and `Tab` through those alone.
    #[test]
    fn the_palette_is_searched_through_the_gallery() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let dir = std::env::temp_dir().join(format!("plateau-palette-search-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let load = |m: &str| {
            let bytes = std::fs::read(root.join("elements/modules").join(m)).unwrap();
            CompiledElement::load(format!("elements/modules/{m}"), &bytes, plateau_engine::Limits::default()).unwrap()
        };
        let palette: Vec<Arc<CompiledElement>> = ["bench.wasm", "lantern.wasm", "lamp.wasm", "tree.wasm"].map(load).into();
        // Only the lantern and the lamp are in this Gallery; the tree is found by its name alone.
        let gallery = plateau_engine::gallery::Gallery::in_dir(dir.join(plateau_engine::gallery::DIR));
        for m in &palette[1..3] {
            let stem = plateau_engine::compose::namespace_of(&m.module);
            let bytes = std::fs::read(root.join(&m.module)).unwrap();
            let authored = plateau_engine::gallery::Authored {
                name: stem.clone(),
                description: String::new(),
                tags: Vec::new(),
                author: "test".into(),
                license: "test".into(),
                reuse: plateau_engine::gallery::Reuse::Remix,
                tests: Default::default(),
            };
            let intake = plateau_engine::gallery::Intake {
                kind: plateau_engine::gallery::Kind::Element,
                stem,
                authored,
                lineage: plateau_engine::gallery::Lineage::NEW,
                source: None,
                pictures: Vec::new(),
                prompt: None,
                imported_from: None,
                toolchain: "test".into(),
            };
            gallery.add(&bytes, intake).unwrap();
        }
        let mut pm = PlaceMode {
            active: true,
            palette,
            selected: 0,
            extra_paths: Vec::new(),
            yaw: 0.0,
            scale_mult: 1.0,
            aim: None, stands: None, new: None,
            fitted: None,
            last_site: None,
            root: dir,
            rows: None,
            typing: None,
            searched: String::new(),
            found: Vec::new(),
            lacks: Vec::new(),
            most: None,
        };
        let mut talk = crate::beside::Talk::default();
        let mut key = |pm: &mut PlaceMode, c: &str| talk.route(pm, true, &Key::Character(c.into()), Some(c), false);
        assert_eq!(key(&mut pm, "l"), (false, None), "not searching, a key is a key");
        for c in ["/", "l", "i", "g", "h", "t", "x"] {
            assert_eq!(key(&mut pm, c), (true, None));
        }
        assert_eq!(talk.route(&mut pm, true, &Key::Backspace, None, false), (true, None));
        assert_eq!(talk.route(&mut pm, true, &Key::Enter, None, false), (true, None));
        // Enter submitted the search. Only the next Enter starts chat, which owns its slashes.
        assert_eq!(talk.route(&mut pm, true, &Key::Enter, None, false), (true, None));
        assert_eq!(talk.route(&mut pm, true, &Key::Character("/".into()), Some("/"), false), (true, None));
        assert_eq!(talk.route(&mut pm, true, &Key::Enter, None, false), (true, Some("/".into())));
        assert!(pm.typing.is_none());
        assert_eq!(pm.searched, "light");
        let found = pm.found.clone();
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().any(|m| m == "elements/modules/lantern.wasm") && found.iter().any(|m| m == "elements/modules/lamp.wasm"), "{found:?}");
        assert_eq!(pm.current().unwrap().module, found[0]);
        pm.next_element();
        assert_eq!(pm.current().unwrap().module, found[1]);
        pm.next_element();
        assert_eq!(pm.current().unwrap().module, found[0], "Tab goes through what was found alone");
        assert!(pm.search_line().unwrap().starts_with("2 answer"));

        assert_eq!(pm.search("tree"), 1, "a name the Gallery has not is found by itself");
        assert_eq!(pm.current().unwrap().module, "elements/modules/tree.wasm");
        assert_eq!(pm.search("gnarled tree"), 1);
        assert!(pm.search_line().unwrap().contains("the first not \"gnarled\""), "{:?}", pm.search_line());
        assert_eq!(pm.search("spaceship"), 0);
        assert_eq!(pm.current().unwrap().module, "elements/modules/tree.wasm", "nothing found leaves it");
        pm.search("");
        pm.next_element();
        assert_eq!(pm.current().unwrap().module, "elements/modules/bench.wasm", "the whole palette again");
        assert!(pm.search_line().is_none());

        // In a shared world there is no Gallery at its root, but what the server's says.
        pm.root = pm.root.join("nothing here");
        assert_eq!(pm.search("light"), 0);
        pm.rows = Some(gallery.index().unwrap().rows);
        assert_eq!(pm.search("light"), 2);
        assert_eq!(pm.found, found, "the same answers alone and together");
    }
}
