//! Claude makes an area (POC_PLAN.md, step 5). Given a request in words, Claude writes the area's
//! program (`area.rs`, against the SDK) from the guide (`GUIDE.md`, with the SDK's source, the
//! world's interface and the walled garden as its example). The making loop:
//!
//! 1. The file is built to a module as `areas/build.sh` builds the areas (`Builder`). If it does
//!    not build, the compiler's words go back to Claude.
//! 2. It is checked and held to the laws (`judge`). What broke goes back to Claude, in the laws'
//!    own words, with where and at what size.
//! 3. When it keeps every law, Claude is shown its pictures and reach maps once (`pictures`), to
//!    make it better.
//!
//! At most `MOST_FIXES` answers go back for fixing, of either kind, and one look. The last version
//! that kept every law is the one kept. Claude is whatever `Writer` is given: `claude::Claude` in
//! use (the Claude Code command line, with the owner's own login), stand-ins in the tests, which
//! never call Claude (POC_PLAN.md, "Tests").

pub mod claude;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use plateau_engine::atlas::{BorderProfile, CompiledAtlas, Side, TileSpec, tile_params};
use plateau_engine::landscape::Landscape;
use plateau_engine::compose::CompiledElement;
use plateau_engine::fit::{SiteRegion, cavity_fit, ground_fit, span_fit, staged, style_fit, wall_fit};
use plateau_engine::picture::{Camera, Plan, map, picture, plan, plans, seam_camera, seam_plan, tint, views};
use plateau_engine::reach::World;
use plateau_engine::scene::{Combined, SceneWorld};
use plateau_engine::site::SiteContext;
use plateau_engine::sketch::Sketch;
use plateau_engine::world::{OpenWorld, Solids};
use plateau_engine::{Compiled, Description, Limits, PlayerState, Region, Size, Wasm, check, laws, points};

/// The seed every area is made and judged with.
pub const SEED: u64 = 7;
/// The most answers sent back for fixing, compiler's and laws' together.
pub const MOST_FIXES: usize = 3;
/// The most of the compiler's words sent back.
const MOST_WORDS: usize = 12_000;

/// What Claude answered: its words, what it is reckoned to have cost (the API's price for it: with
/// a subscription, nothing is paid but the plan's usage) and how long it took.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub text: String,
    pub cost: f64,
    pub seconds: f64,
}

/// Whoever writes the area: asked one thing after another, in one conversation.
pub trait Writer {
    /// The answer to `prompt`. With `pictures`, the writer may read the files in that folder.
    fn write(&mut self, prompt: &str, pictures: Option<&Path>) -> Result<Reply, String>;
}

/// How thoroughly an area is judged and pictured: thoroughly in use, quickly in the tests.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// Rays for each size of the laws that look along rays.
    pub rays: usize,
    /// How wide the views are, in pixels (16:9), and the plans (square).
    pub view_width: usize,
    pub plan_width: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { rays: 400, view_width: 640, plan_width: 512 }
    }
}

/// The guide Claude is given as its instructions: `GUIDE.md`, then the SDK's source, the world's
/// interface, and the walled garden, each whole.
pub fn guide(repo: &Path) -> Result<String, String> {
    let read = |p: &str| std::fs::read_to_string(repo.join(p)).map_err(|e| format!("{p}: {e}"));
    Ok(format!(
        "{}\n\n# The SDK: `sdk/src/lib.rs`\n\n```rust\n{}```\n\n# The procedural mesh & scene workshop: `sdk/src/mesh.rs`\n\n```rust\n{}```\n\n# The world's interface: `sdk/wit/region.wit`\n\n```wit\n{}```\n\n\
         # The walled garden: `areas/garden/area.rs`\n\n```rust\n{}```\n\n\
         # The landscape a tile may lie on: `sdk/src/land.rs`\n\n```rust\n{}```\n\n\
         # Open ground, on a landscape or not: `areas/ground/area.rs`\n\n```rust\n{}```\n",
        read("make/GUIDE.md")?,
        read("sdk/src/lib.rs")?,
        read("sdk/src/mesh.rs")?,
        read("sdk/wit/region.wit")?,
        read("areas/garden/area.rs")?,
        read("sdk/src/land.rs")?,
        read("areas/ground/area.rs")?
    ))
}

/// The guide Claude is given when authoring a standalone composable `.wasm` element.
pub fn element_guide(repo: &Path) -> Result<String, String> {
    let read = |p: &str| std::fs::read_to_string(repo.join(p)).map_err(|e| format!("{p}: {e}"));
    Ok(format!(
        "{}\n\n# The SDK: `sdk/src/lib.rs`\n\n```rust\n{}```\n\n# The procedural mesh & scene workshop: `sdk/src/mesh.rs`\n\n```rust\n{}```\n\n# The world's interface: `sdk/wit/region.wit`\n\n```wit\n{}```\n\n\
         # Example interactive Scene element: `elements/lantern/element.rs`\n\n```rust\n{}```\n\n\
         # Example carvable SDF element: `elements/hill/element.rs`\n\n```rust\n{}```\n",
        read("make/ELEMENT_GUIDE.md")?,
        read("sdk/src/lib.rs")?,
        read("sdk/src/mesh.rs")?,
        read("sdk/wit/region.wit")?,
        read("elements/lantern/element.rs")?,
        read("elements/hill/element.rs")?
    ))
}

/// The same, for an element made for a measured site: with the round door, made for openings, as its
/// example of a frame and a leaf.
pub fn element_guide_at(repo: &Path) -> Result<String, String> {
    let door = std::fs::read_to_string(repo.join("elements/hobbit-door/element.rs")).map_err(|e| format!("elements/hobbit-door/element.rs: {e}"))?;
    Ok(format!("{}\n\n# Example fitted Scene element: `elements/hobbit-door/element.rs`\n\n```rust\n{door}```\n", element_guide(repo)?))
}

/// The guide Claude is given when authoring a player-made `.wasm` character (`WORLD_PLAN.md`, phase L).
pub fn character_guide(repo: &Path) -> Result<String, String> {
    let read = |p: &str| std::fs::read_to_string(repo.join(p)).map_err(|e| format!("{p}: {e}"));
    Ok(format!(
        "{}\n\n# The character SDK: `sdk/src/character.rs`\n\n```rust\n{}```\n\n\
         # The procedural mesh builder: `sdk/src/mesh.rs`\n\n```rust\n{}```\n\n\
         # The character interface: `sdk/wit-character/character.wit`\n\n```wit\n{}```\n\n\
         # Example climbing tiny character: `characters/nimble-tiny/character.rs`\n\n```rust\n{}```\n\n\
         # Example strong slow person: `characters/strong-person/character.rs`\n\n```rust\n{}```\n",
        read("make/CHARACTER_GUIDE.md")?,
        read("sdk/src/character.rs")?,
        read("sdk/src/mesh.rs")?,
        read("sdk/wit-character/character.wit")?,
        read("characters/nimble-tiny/character.rs")?,
        read("characters/strong-person/character.rs")?
    ))
}

/// The area's source in an answer: its last ```rust block.
pub fn source_of(text: &str) -> Option<String> {
    let start = text.rfind("```rust")?;
    let body = &text[start + "```rust".len()..];
    let end = body.find("```")?;
    Some(body[..end].trim_start_matches('\n').to_string())
}

/// Builds areas to modules as `areas/build.sh` does: the repo's rustc, the SDK built once as one
/// rlib, the area as one file, the same fixed flags.
pub struct Builder {
    repo: PathBuf,
    sdk: PathBuf,
}

const FIXED: [&str; 11] =
    ["--edition", "2024", "--target", "wasm32-unknown-unknown", "-O", "-C", "codegen-units=1", "-C", "panic=abort", "-C", "strip=debuginfo"];

impl Builder {
    /// The SDK built, into `work`.
    pub fn new(repo: &Path, work: &Path) -> Result<Builder, String> {
        std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
        let sdk = work.join("libplateau_sdk.rlib");
        let out = Command::new("rustc")
            .current_dir(repo)
            .args(FIXED)
            .args(["--crate-type", "rlib", "--crate-name", "plateau_sdk", "--remap-path-prefix"])
            .arg(format!("{}={}", repo.join("sdk").display(), "/sdk"))
            .arg(repo.join("sdk/src/lib.rs"))
            .arg("-o")
            .arg(&sdk)
            .output()
            .map_err(|e| format!("rustc: {e}"))?;
        if !out.status.success() {
            return Err(format!("the SDK does not build: {}", String::from_utf8_lossy(&out.stderr)));
        }
        Ok(Builder { repo: repo.to_path_buf(), sdk })
    }

    /// The module `source` builds to, built in `dir` (as `dir/area.rs`), or the compiler's words.
    pub fn build(&self, source: &str, dir: &Path) -> Result<Vec<u8>, String> {
        std::fs::create_dir_all(dir.join("build")).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("area.rs"), source).map_err(|e| e.to_string())?;
        let out = Command::new("rustc")
            .current_dir(&self.repo)
            .args(["--crate-name", "area"])
            .args(FIXED)
            .args(["--crate-type", "cdylib", "-C", "link-arg=--max-memory=67108864", "-A", "warnings", "--remap-path-prefix"])
            .arg(format!("{}=/area", dir.display()))
            .arg("--extern")
            .arg(format!("plateau_sdk={}", self.sdk.display()))
            .arg(dir.join("area.rs"))
            .arg("-o")
            .arg(dir.join("build/area.wasm"))
            .output()
            .map_err(|e| format!("rustc: {e}"))?;
        if !out.status.success() {
            let mut words = String::from_utf8_lossy(&out.stderr).into_owned();
            if words.len() > MOST_WORDS {
                let cut = (0..=MOST_WORDS).rev().find(|&i| words.is_char_boundary(i)).unwrap_or(0);
                words.truncate(cut);
                words += "\n[... the rest left out]";
            }
            return Err(words);
        }
        std::fs::read(dir.join("build/area.wasm")).map_err(|e| e.to_string())
    }

    /// Builds a standalone element (`dir/element.rs`) to `dir/build/element.wasm`, returning the bytes
    /// or the compiler's words.
    pub fn build_element(&self, source: &str, dir: &Path) -> Result<Vec<u8>, String> {
        std::fs::create_dir_all(dir.join("build")).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("element.rs"), source).map_err(|e| e.to_string())?;
        let out = Command::new("rustc")
            .current_dir(&self.repo)
            .args(["--crate-name", "area"])
            .args(FIXED)
            .args(["--crate-type", "cdylib", "-C", "link-arg=--max-memory=67108864", "-A", "warnings", "--remap-path-prefix"])
            .arg(format!("{}=/element", dir.display()))
            .arg("--extern")
            .arg(format!("plateau_sdk={}", self.sdk.display()))
            .arg(dir.join("element.rs"))
            .arg("-o")
            .arg(dir.join("build/element.wasm"))
            .output()
            .map_err(|e| format!("rustc: {e}"))?;
        if !out.status.success() {
            let mut words = String::from_utf8_lossy(&out.stderr).into_owned();
            if words.len() > MOST_WORDS {
                let cut = (0..=MOST_WORDS).rev().find(|&i| words.is_char_boundary(i)).unwrap_or(0);
                words.truncate(cut);
                words += "\n[... the rest left out]";
            }
            return Err(words);
        }
        std::fs::read(dir.join("build/element.wasm")).map_err(|e| e.to_string())
    }

    /// Builds a player-made character (`dir/character.rs`) to `dir/build/character.wasm`, returning
    /// the bytes or the compiler's words.
    pub fn build_character(&self, source: &str, dir: &Path) -> Result<Vec<u8>, String> {
        std::fs::create_dir_all(dir.join("build")).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("character.rs"), source).map_err(|e| e.to_string())?;
        let out = Command::new("rustc")
            .current_dir(&self.repo)
            .args(["--crate-name", "character"])
            .args(FIXED)
            .args(["--crate-type", "cdylib", "-C", "link-arg=--max-memory=67108864", "-A", "warnings", "--remap-path-prefix"])
            .arg(format!("{}=/character", dir.display()))
            .arg("--extern")
            .arg(format!("plateau_sdk={}", self.sdk.display()))
            .arg(dir.join("character.rs"))
            .arg("-o")
            .arg(dir.join("build/character.wasm"))
            .output()
            .map_err(|e| format!("rustc: {e}"))?;
        if !out.status.success() {
            let mut words = String::from_utf8_lossy(&out.stderr).into_owned();
            if words.len() > MOST_WORDS {
                let cut = (0..=MOST_WORDS).rev().find(|&i| words.is_char_boundary(i)).unwrap_or(0);
                words.truncate(cut);
                words += "\n[... the rest left out]";
            }
            return Err(words);
        }
        std::fs::read(dir.join("build/character.wasm")).map_err(|e| e.to_string())
    }
}

/// What an area was found to be: what it says it is, if it could be asked, and each law it broke,
/// with why.
#[derive(Clone, Debug, Default)]
pub struct Judged {
    pub description: Option<Description>,
    pub broken: Vec<(String, String)>,
    /// What is not held against it, but told in the `look` round: how its materials go with its
    /// site, that it fits only its own opening.
    pub notes: Vec<String>,
    pub seconds: f64,
}

impl Judged {
    pub fn kept(&self) -> bool {
        self.broken.is_empty()
    }
}

/// An existing neighbouring area bordering one side of the area being made or checked (Step 9).
#[derive(Clone, Debug)]
pub struct Neighbor {
    /// Which side of the *new* area touches this neighbour (e.g. `Side::West` means this neighbour
    /// lies to the west of the new area, so its east edge meets the new area's west edge).
    pub side: Side,
    pub path: PathBuf,
    pub seed: u64,
    pub module: Vec<u8>,
    pub profile: BorderProfile,
}

impl Neighbor {
    /// Loads a neighbour `.wasm` module, instantiates it with `seed`, and extracts the border
    /// profile on the edge facing the new area (`side.opposite()`).
    pub fn load(side: Side, path: PathBuf, seed: u64) -> Result<Neighbor, String> {
        let module = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut wasm = Wasm::new(&module, seed, Limits::default()).map_err(|e| format!("{}: {e:#}", path.display()))?;
        let profile = BorderProfile::extract(&mut wasm, side.opposite()).map_err(|e| format!("{}: {e:#}", path.display()))?;
        Ok(Neighbor { side, path, seed, module, profile })
    }
}

/// Saves neighbour references to `dir/neighbors.txt` so `plateau check` can re-verify `borders_match`.
pub fn save_neighbors(dir: &Path, neighbors: &[Neighbor]) -> Result<(), String> {
    if neighbors.is_empty() {
        return Ok(());
    }
    let mut text = String::from("# Neighbouring areas for border continuity checks (side seed path)\n");
    for n in neighbors {
        text.push_str(&format!("{} {} {}\n", n.side.name(), n.seed, n.path.display()));
    }
    std::fs::write(dir.join("neighbors.txt"), text).map_err(|e| format!("neighbors.txt: {e}"))
}

/// Loads saved neighbour references from `dir/neighbors.txt` if present.
pub fn load_neighbors(dir: &Path) -> Result<Vec<Neighbor>, String> {
    let file = dir.join("neighbors.txt");
    if !file.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(3, char::is_whitespace);
        let side_s = parts.next().unwrap_or("");
        let seed_s = parts.next().unwrap_or("");
        let path_s = parts.next().unwrap_or("").trim();
        let side = Side::from_name(side_s).ok_or_else(|| format!("{}:{}: unknown side `{side_s}`", file.display(), idx + 1))?;
        let seed = seed_s.parse::<u64>().map_err(|e| format!("{}:{}: bad seed `{seed_s}`: {e}", file.display(), idx + 1))?;
        if path_s.is_empty() {
            return Err(format!("{}:{}: missing module path", file.display(), idx + 1));
        }
        out.push(Neighbor::load(side, PathBuf::from(path_s), seed)?);
    }
    Ok(out)
}

/// The tile of a landscape an area is made as (WORLD_PLAN.md, phase T): it is given the
/// landscape about its square (`land()`), judged and pictured as that tile, and held to
/// `laws::meets_the_landscape`, so it meets its neighbours, made or not, without being told them.
#[derive(Clone)]
pub struct OnLand {
    pub path: PathBuf,
    pub landscape: Arc<Landscape>,
    pub at: [i32; 2],
    pub window: Arc<plateau_engine::landscape::Window>,
}

impl OnLand {
    /// The tile at `at` of the landscape in the file at `path` (`plateau landscape`).
    pub fn load(path: &Path, at: [i32; 2]) -> Result<OnLand, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e} (plateau landscape makes one)", path.display()))?;
        let landscape = Landscape::decode(&bytes).map_err(|e| format!("{}: {e:#}", path.display()))?;
        if !landscape.holds_tile(at) {
            return Err(format!("the landscape {} does not reach the tile {at:?}", path.display()));
        }
        let window = Arc::new(landscape.window(at));
        Ok(OnLand { path: path.to_path_buf(), landscape: Arc::new(landscape), at, window })
    }

    /// The area made as this tile.
    pub fn instantiate(&self, compiled: &Compiled) -> plateau_engine::Result<Wasm> {
        compiled.instantiate_in(SEED, &tile_params(self.at), Some(self.window.clone()))
    }

    /// What the agent is told of its square: where it lies, what it must keep at its edges, and
    /// the landscape over it (heights, cover, rivers), in the area's own metres.
    pub fn describe_for_prompt(&self) -> String {
        let l = &self.landscape;
        let (west, north) = (64.0 * self.at[0] as f32, 64.0 * self.at[1] as f32);
        let mut s = format!(
            "This area is the tile at ({}, {}) of a landscape: its corner is at x = {west}, z = {north} of the world, and `land()` gives \
             you the landscape about its square, in your own metres (`plateau_sdk::Land`). Its edges are the landscape's: tiles on one \
             landscape meet because each is built on it, not because they are told each other's borders. The law `meets the \
             landscape` holds you to it, every half metre of every edge:\n\n\
             - Stand the ground on `land.height(x, z)`: swell and roughness of your own on it, but within {} of it at your edges.\n\
             - Coat it as `land.cover(x, z)` says at your edges (sand, grass, moss or stone); inside, as you like.\n\
             - Carry the landscape's rivers where it puts them: `land.rivers_at(p)` gives what they open, their sand and their water \
             (cut the ground with `open`, add the sand, and the water last with `Answer::with_water`, as `areas/ground` does). They \
             cross your edges at its level.\n\
             - Where the landscape is under the sea (`land.sea`, y = {:.1} m), water at that level.\n\
             - Fill the landscape's lakes to their level: `land.lakes_at(p)` is their water's own shape; add it with the rivers' and \
             the sea's, last, after every solid (`solid.with_water(min(rivers.water, min(p.y - land.sea, land.lakes_at(p))))`), and \
             keep none of your own swell on a lake's bed and shore (`land.lake_calm(x, z)`), as `areas/ground` does.\n\
             - Carry the landscape's paths and roads where it puts them: bring your ground to them with `land.ways_at(x, z, ground).height` \
             (your ground's height there in, theirs out: flat across each at its height, back to yours over its shoulder; before you \
             cut the rivers), and coat it as `land.cover(x, z)` says (soil on a path, stone on a road), as `areas/ground` does. Where \
             one crosses your edge, its surface is at its height across its middle (within {}). Divide your ground's distance by \
             `sqrt(1 + (land.steepest() + 1 + land.ways_steep())²)` so it stays never too long. Paths of your own may join them.\n\
             - Where a road crosses a river it does so on a bridge (`land.bridges`): `land.ways_at` leaves your ground its own under \
             its span, and you add its deck and low walls, stone, after cutting the rivers: \
             `.or(Answer::new(land.bridges_at(p), Material::Stone))`, as `areas/ground` does. The river runs under it at its level.\n\
             - Water of your own (a brook, a pond) must end inside your square: none may reach an edge where the landscape has no river, \
             lake or sea. Places, gates and walls keep clear of rivers' banks and lakes' shores.\n\n\
             The landscape's height every 8 m over your square (x across, z down, metres):\n\n```\n     ",
            self.at[0],
            self.at[1],
            laws::length(laws::JOIN_HEIGHT_TOL),
            l.sea,
            laws::length(laws::JOIN_WAY_TOL)
        );
        for i in 0..=8 {
            s += &format!("{:>7}", format!("x={}", i * 8));
        }
        s += "\n";
        for j in 0..=8 {
            s += &format!("z={:<3}", j * 8);
            for i in 0..=8 {
                s += &format!("{:>7.1}", l.ground(west + 8.0 * i as f32, north + 8.0 * j as f32));
            }
            s += "\n";
        }
        s += "```\n\nIts cover every 8 m (G grass, S sand, M moss, R stone, W the sea or a lake, = a road, - a path):\n\n```\n";
        for j in 0..=8 {
            for i in 0..=8 {
                let (x, z) = (west + 8.0 * i as f32, north + 8.0 * j as f32);
                let on = plateau_engine::landscape::ways_surface(&l.ways, &l.bridges, x, z, 0.0).1;
                s.push(match (on, l.ground_cover(x, z)) {
                    (Some(plateau_engine::landscape::WayKind::Road), _) => '=',
                    (Some(plateau_engine::landscape::WayKind::Path), _) => '-',
                    (None, plateau_engine::Material::Grass) => 'G',
                    (None, plateau_engine::Material::Sand) => 'S',
                    (None, plateau_engine::Material::Moss) => 'M',
                    (None, plateau_engine::Material::Water) => 'W',
                    _ => 'R',
                });
                s.push(' ');
            }
            s += "\n";
        }
        s += "```\n\n";
        let near: Vec<_> = self.window.courses.iter().filter(|c| c.points.iter().any(|q| (-8.0..=72.0).contains(&q[0]) && (-8.0..=72.0).contains(&q[1]))).collect();
        if near.is_empty() {
            s += "No river of the landscape crosses your square.\n\n";
        } else {
            s += "Its rivers through your square (`land.rivers_at` carves them; each point is x, z, and the water's level there):\n\n";
            for c in near {
                let pts: Vec<String> = c
                    .points
                    .iter()
                    .filter(|q| (-16.0..=80.0).contains(&q[0]) && (-16.0..=80.0).contains(&q[1]))
                    .map(|q| format!("({:.1}, {:.1}, {:.2})", q[0], q[1], q[2]))
                    .collect();
                s += &format!("- a river {:.1} m wide and {:.1} m deep: {}\n", c.width, c.depth, pts.join(" → "));
            }
            s += "\n";
        }
        if self.window.lakes.is_empty() {
            s += "No lake of the landscape reaches your square.\n\n";
        } else {
            s += "Its lakes about your square (`land.lakes_at` gives their water; each by its level and the part of your square its region covers):\n\n";
            let (first, across) = (self.window.west, self.window.across as usize);
            for lake in &self.window.lakes {
                let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
                for &c in &lake.cells {
                    let (x, z) = (first + (c as usize % across) as f32 * 8.0, self.window.north + (c as usize / across) as f32 * 8.0);
                    lo = [lo[0].min(x), lo[1].min(z)];
                    hi = [hi[0].max(x), hi[1].max(z)];
                }
                let (lo, hi) = ([lo[0].max(0.0), lo[1].max(0.0)], [hi[0].min(64.0), hi[1].min(64.0)]);
                if lo[0] <= hi[0] && lo[1] <= hi[1] {
                    s += &format!("- a lake at y = {:.2} m, its region over x = {:.0} to {:.0}, z = {:.0} to {:.0}\n", lake.level, lo[0], hi[0], lo[1], hi[1]);
                } else {
                    s += &format!("- a lake at y = {:.2} m, its region beside your square, not in it\n", lake.level);
                }
            }
            s += "\n";
        }
        let ways: Vec<_> = self.window.ways.iter().filter(|w| w.points.iter().any(|q| (-8.0..=72.0).contains(&q[0]) && (-8.0..=72.0).contains(&q[1]))).collect();
        if ways.is_empty() {
            s += "No path or road of the landscape crosses your square.\n\n";
        } else {
            s += "Its paths and roads through your square (`land.ways_at` lays them; each point is x, z, and its surface's height there):\n\n";
            for w in ways {
                let pts: Vec<String> = w
                    .points
                    .iter()
                    .filter(|q| (-16.0..=80.0).contains(&q[0]) && (-16.0..=80.0).contains(&q[1]))
                    .map(|q| format!("({:.1}, {:.1}, {:.2})", q[0], q[1], q[2]))
                    .collect();
                let what = match w.kind {
                    plateau_engine::landscape::WayKind::Path => "a path of worn earth",
                    plateau_engine::landscape::WayKind::Road => "a road of stone",
                };
                s += &format!("- {what}, {:.1} m wide: {}\n", w.width, pts.join(" → "));
            }
            s += "\n";
        }
        let bridges = plateau_engine::landscape::bridges(&self.window.ways, &self.window.courses);
        let bridges: Vec<_> = bridges.iter().filter(|b| [b.centre[0], b.centre[1]].iter().all(|v| (-b.span() - 8.0..=64.0 + b.span() + 8.0).contains(v))).collect();
        if !bridges.is_empty() {
            s += "Its bridges (`land.bridges_at` is their stone; each where the road's middle crosses the river, x, z):\n\n";
            for b in bridges {
                s += &format!(
                    "- at ({:.1}, {:.1}): the road's surface at y = {:.2} m, the river's water at {:.2} m under it, its deck reaching {:.1} m back along the road and {:.1} m on\n",
                    b.centre[0],
                    b.centre[1],
                    b.level,
                    b.water,
                    b.reach[0],
                    b.reach[1]
                );
            }
            s += "\n";
        }
        s
    }
}

/// Saves the tile an area is made as to `dir/landscape.txt`, so `plateau check` judges it as that tile.
pub fn save_land(dir: &Path, land: Option<&OnLand>) -> Result<(), String> {
    let Some(l) = land else { return Ok(()) };
    let text = format!("# The landscape this area is a tile of (tile path)\n{},{} {}\n", l.at[0], l.at[1], l.path.display());
    std::fs::write(dir.join("landscape.txt"), text).map_err(|e| format!("landscape.txt: {e}"))
}

/// The tile an area was made as, from `dir/landscape.txt`, if it was made on a landscape.
pub fn load_land(dir: &Path) -> Result<Option<OnLand>, String> {
    let file = dir.join("landscape.txt");
    let Ok(text) = std::fs::read_to_string(&file) else { return Ok(None) };
    let line = text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).ok_or_else(|| format!("{}: empty", file.display()))?;
    let (at, path) = line.split_once(char::is_whitespace).ok_or_else(|| format!("{}: `GX,GZ PATH`", file.display()))?;
    OnLand::load(Path::new(path.trim()), parse_tile(at)?).map(Some)
}

/// A tile's place, `GX,GZ`.
pub fn parse_tile(s: &str) -> Result<[i32; 2], String> {
    let (x, z) = s.split_once(',').ok_or_else(|| format!("`{s}`: a tile is GX,GZ"))?;
    let n = |v: &str| v.trim().parse::<i32>().map_err(|e| format!("`{s}`: {e}"));
    Ok([n(x)?, n(z)?])
}

/// The module checked (`check::check`), made with `SEED`, and held to the laws: sizes agree,
/// distances never too long, surfaces have an inside, gates are real, no traps, NaNs unseen, and
/// (when `sketch` is given) the sketch's two laws (`sketch_materials`, `sketch_places`). ("The
/// same everywhere" asks for hashes kept, which a new area has none of; it is the areas of `areas/`
/// that keep them.) A law that cannot be asked of it (the module traps, or runs out of fuel) is
/// broken.
pub fn judge(module: &[u8], sketch: Option<&Sketch>, settings: Settings) -> Judged {
    judge_with_neighbors(module, sketch, &[], settings)
}

/// Same as [`judge`], additionally holding the area to `laws::borders_match` against every
/// neighbouring area in `neighbors`.
pub fn judge_with_neighbors(module: &[u8], sketch: Option<&Sketch>, neighbors: &[Neighbor], settings: Settings) -> Judged {
    judge_on(module, sketch, neighbors, None, settings)
}

/// Same as [`judge_with_neighbors`], the area made as the tile `land` of a landscape (if given)
/// and held to `laws::meets_the_landscape` as well.
pub fn judge_on(module: &[u8], sketch: Option<&Sketch>, neighbors: &[Neighbor], land: Option<&OnLand>, settings: Settings) -> Judged {
    let started = Instant::now();
    let mut judged = Judged::default();
    if let Err(why) = check::check(module) {
        judged.broken.push(("the engine's check".into(), why.join("; ")));
        return judged;
    }
    let compiled = match Compiled::new(module, Limits::default()) {
        Ok(c) => c,
        Err(e) => {
            judged.broken.push(("the engine's check".into(), format!("{e:#}")));
            return judged;
        }
    };
    let fresh = || match land {
        Some(l) => l.instantiate(&compiled),
        None => compiled.instantiate(SEED),
    };
    let mut area = match fresh().and_then(|mut w| w.describe().map(|d| (w, d))) {
        Ok((area, d)) => {
            judged.description = Some(d);
            area
        }
        Err(e) => {
            judged.broken.push(("describing itself".into(), format!("{e:#}")));
            return judged;
        }
    };
    let d = judged.description.clone().unwrap();
    let ran = |law: &str, verdict: plateau_engine::Result<laws::Verdict>, broken: &mut Vec<(String, String)>| match verdict {
        Ok(Ok(())) => {}
        Ok(Err(why)) => broken.push((law.into(), why)),
        Err(e) => broken.push((law.into(), format!("asking the area for this law failed: {e:#}"))),
    };
    // Each law asks a module that has not failed before (a failed one is not to be asked again).
    macro_rules! with {
        ($law:expr, $f:expr) => {
            match fresh() {
                Ok(mut a) => ran($law, $f(&mut a), &mut judged.broken),
                Err(e) => judged.broken.push(($law.into(), format!("{e:#}"))),
            }
        };
    }
    with!("sizes agree", |a: &mut Wasm| laws::sizes_agree(a, &d, 1, settings.rays));
    with!("rings agree", |a: &mut Wasm| laws::rings_agree(a, &d, 1, settings.rays));
    with!("nothing floats far off", |a: &mut Wasm| laws::nothing_floats_far(a, &d));
    with!("distances never too long", |a: &mut Wasm| laws::never_too_long(a, &d, 1, settings.rays));
    with!("surfaces have an inside", |a: &mut Wasm| laws::surfaces_have_an_inside(a, &d, 1, settings.rays));
    with!("materials go down", |a: &mut Wasm| laws::materials_go_down(a, &d, 1, settings.rays));
    if let Some(s) = sketch {
        with!("sketch materials", |a: &mut Wasm| laws::sketch_materials(a, s));
    }
    for n in neighbors {
        match Wasm::new(&n.module, n.seed, Limits::default()) {
            Ok(mut nb) => {
                let law_name = format!("borders match ({})", n.side.name());
                with!(&law_name, |a: &mut Wasm| laws::borders_match(a, n.side, &mut nb));
            }
            Err(e) => judged.broken.push(("borders match".into(), format!("loading neighbour {}: {e:#}", n.path.display()))),
        }
    }
    if let Some(l) = land {
        with!("meets the landscape", |a: &mut Wasm| laws::meets_the_landscape(a, &l.landscape, l.at));
    }
    let mut world = World::new(&mut area, &d.places);
    match world.reach(&Size::ALL) {
        Ok(all) => {
            ran("gates are real", laws::gates_are_real(&mut world, &all, &d), &mut judged.broken);
            if let Some(s) = sketch {
                ran("sketch places", laws::sketch_places(&mut world, &all, &d, s), &mut judged.broken);
            }
            ran("no traps", laws::no_traps(&world, &all), &mut judged.broken);
        }
        Err(e) => judged.broken.push(("gates are real".into(), format!("working out where each size can go failed: {e:#}"))),
    }
    ran("NaNs unseen", laws::nans_unseen(module, SEED, &points(20_000, 30.0, 1)), &mut judged.broken);
    judged.seconds = started.elapsed().as_secs_f64();
    judged
}

/// Checks and judges a standalone composable `.wasm` element module:
/// - Wasmtime sandbox & export check (`check::check`), `describe()`, `element_bounds()`, `scene()`
/// - Runtime `tick()` and `interact()` smoke test
/// - Pure-Scene elements must emit at least one mesh+instance or light
/// - SDF landform elements (`element_bounds() == Some(bounds)`) are verified for bounds containment
///   (surface stays strictly inside `lo..hi`), non-empty interior, local Lipschitz safety
///   (`|d(p) - d(q)| <= 1.05 * |p - q|`), and `nans_unseen`.
pub fn judge_element(module: &[u8], _settings: Settings) -> Judged {
    let started = Instant::now();
    let mut judged = Judged::default();
    if let Err(why) = check::check(module) {
        judged.broken.push(("the engine's check".into(), why.join("; ")));
        return judged;
    }
    let mut elem = match Wasm::new(module, SEED, Limits::default()) {
        Ok(w) => w,
        Err(e) => {
            judged.broken.push(("loading element".into(), format!("{e:#}")));
            return judged;
        }
    };
    match elem.describe() {
        Ok(d) => judged.description = Some(d),
        Err(e) => {
            judged.broken.push(("describing itself".into(), format!("{e:#}")));
            return judged;
        }
    }
    let bounds = match elem.element_bounds() {
        Ok(b) => b,
        Err(e) => {
            judged.broken.push(("element bounds".into(), format!("{e:#}")));
            return judged;
        }
    };
    let scene = match elem.scene() {
        Ok(s) => s,
        Err(e) => {
            judged.broken.push(("procedural scene".into(), format!("{e:#}")));
            return judged;
        }
    };
    // Smoke-test runtime hooks in local coordinates.
    let ps = PlayerState {
        feet: [0.0, 0.0, 2.0],
        eye: [0.0, 1.5, 2.0],
        look: [0.0, 0.0, -1.0],
        velocity: [0.0; 3],
        size: 1.7,
        grounded: true,
        holding_use: false,
        target: scene.instances.iter().find(|i| i.id > 0).map_or(0, |i| i.id),
        aim: [0.0, 1.0, 0.0],
        spin: [0.0; 3],
    };
    if let Err(e) = elem.tick(0.016, 1.0, &[ps]) {
        judged.broken.push(("runtime tick".into(), format!("{e:#}")));
    }
    if let Err(e) = elem.interact(1.0, &ps, &[ps]) {
        judged.broken.push(("runtime interact".into(), format!("{e:#}")));
    }

    if let Some(b) = bounds {
        // 1. Bounds containment: all 6 faces of lo..hi must be outside solid (d >= -1e-4).
        let mut face_pts = Vec::new();
        let steps = 8usize;
        for a in 0..3 {
            let b1 = (a + 1) % 3;
            let b2 = (a + 2) % 3;
            for side in [b.lo[a], b.hi[a]] {
                for i in 0..=steps {
                    for j in 0..=steps {
                        let u = i as f32 / steps as f32;
                        let v = j as f32 / steps as f32;
                        let mut p = [0.0f32; 3];
                        p[a] = side;
                        p[b1] = b.lo[b1] + (b.hi[b1] - b.lo[b1]) * u;
                        p[b2] = b.lo[b2] + (b.hi[b2] - b.lo[b2]) * v;
                        face_pts.push(p);
                    }
                }
            }
        }
        // 2. Interior sampling for non-empty solid + local Lipschitz check.
        let mut grid_pts = Vec::new();
        let gn = 8usize;
        for iz in 0..=gn {
            for iy in 0..=gn {
                for ix in 0..=gn {
                    grid_pts.push([
                        b.lo[0] + (b.hi[0] - b.lo[0]) * (ix as f32 / gn as f32),
                        b.lo[1] + (b.hi[1] - b.lo[1]) * (iy as f32 / gn as f32),
                        b.lo[2] + (b.hi[2] - b.lo[2]) * (iz as f32 / gn as f32),
                    ]);
                }
            }
        }
        if let Ok(mut sdf_wasm) = Wasm::new(module, SEED, Limits::default()) {
            let mut out = Vec::new();
            let mut clip_err = None;
            let mut has_solid = false;
            let mut lip_err = None;
            for size in [Size::Tiny.height(), Size::Person.height()] {
                if let Err(e) = sdf_wasm.sample(&face_pts, size, &mut out) {
                    judged.broken.push(("sampling SDF bounds".into(), format!("{e:#}")));
                    break;
                }
                for (&p, ans) in face_pts.iter().zip(&out) {
                    if !ans.distance.is_finite() {
                        clip_err = Some(format!("non-finite distance {} at {p:?}", ans.distance));
                        break;
                    }
                    if ans.distance < -1e-3 && clip_err.is_none() {
                        clip_err = Some(format!(
                            "solid extends past declared bounds lo={:?} hi={:?} at {p:?} (d={:.4} for size={size})",
                            b.lo, b.hi, ans.distance
                        ));
                    }
                }
                if let Err(e) = sdf_wasm.sample(&grid_pts, size, &mut out) {
                    judged.broken.push(("sampling SDF interior".into(), format!("{e:#}")));
                    break;
                }
                let mut pairs_a = Vec::new();
                let mut pairs_b = Vec::new();
                let eps = (size * 0.05).clamp(0.005, 0.15);
                for (&p, ans) in grid_pts.iter().zip(&out) {
                    if ans.distance < 0.0 {
                        has_solid = true;
                    }
                    if ans.distance.abs() < 0.5 {
                        pairs_a.push((p, ans.distance));
                        pairs_b.push([p[0] + eps, p[1], p[2]]);
                        pairs_b.push([p[0], p[1] + eps, p[2]]);
                        pairs_b.push([p[0], p[1], p[2] + eps]);
                    }
                }
                if !pairs_b.is_empty() && lip_err.is_none() {
                    let mut out_b = Vec::new();
                    if sdf_wasm.sample(&pairs_b, size, &mut out_b).is_ok() {
                        for (i, &(p, da)) in pairs_a.iter().enumerate() {
                            for k in 0..3 {
                                let db = out_b[i * 3 + k].distance;
                                let slope = (db - da).abs() / eps;
                                if slope > 1.08 {
                                    lip_err = Some(format!(
                                        "distances grow {slope:.2}x too fast near {p:?} (size={size}): scale distances down so |grad d| <= 1"
                                    ));
                                    break;
                                }
                            }
                            if lip_err.is_some() {
                                break;
                            }
                        }
                    }
                }
            }
            if let Some(why) = clip_err {
                judged.broken.push(("element bounds containment".into(), why));
            }
            if !has_solid {
                judged.broken.push(("element has solid".into(), "SDF element has no solid volume inside its declared bounds".into()));
            }
            if let Some(why) = lip_err {
                judged.broken.push(("distances never too long".into(), why));
            }
        }
        match laws::nans_unseen(module, SEED, &grid_pts) {
            Ok(Ok(())) => {}
            Ok(Err(why)) => judged.broken.push(("NaNs unseen".into(), why)),
            Err(e) => judged.broken.push(("NaNs unseen".into(), format!("{e:#}"))),
        }
    } else if scene.instances.is_empty() && scene.lights.is_empty() {
        judged.broken.push((
            "non-empty element".into(),
            "element has sdf_bounds() == None and an empty scene() (no instances or lights)".into(),
        ));
    }

    judged.seconds = started.elapsed().as_secs_f64();
    judged
}

/// Which law of `fit` an element made for a site is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitLaw {
    /// The opening's if the site has one, else the ground's.
    Auto,
    Cavity,
    Ground,
    /// A bridge's (`fit::span_fit`): both ends on the banks, a gap between, walked across.
    Span,
    /// A shelf's or a sign's (`fit::wall_fit`): its back on the wall.
    Wall,
    /// None: the element is only told of the site (a lamp beside a door, a rug within).
    Free,
}

impl FitLaw {
    pub fn from_name(s: &str) -> Option<FitLaw> {
        match s {
            "auto" => Some(FitLaw::Auto),
            "cavity" => Some(FitLaw::Cavity),
            "ground" => Some(FitLaw::Ground),
            "span" => Some(FitLaw::Span),
            "wall" => Some(FitLaw::Wall),
            "none" => Some(FitLaw::Free),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            FitLaw::Auto => "auto",
            FitLaw::Cavity => "cavity",
            FitLaw::Ground => "ground",
            FitLaw::Span => "span",
            FitLaw::Wall => "wall",
            FitLaw::Free => "none",
        }
    }
}

/// A site an element is made for: its measure, the world it was measured in if that is there (else
/// it is judged and pictured in what its measure tells of it, `fit::SiteRegion`), and which law of
/// fitting it is held to.
pub struct Site {
    pub context: SiteContext,
    pub world: Option<OpenWorld>,
    pub law: FitLaw,
}

impl Site {
    /// The site's surroundings, for one thread, with `scene`'s solid geometry in them.
    fn region(&self, scene: Arc<SceneWorld>) -> plateau_engine::Result<Solids<Box<dyn Region>>> {
        let region: Box<dyn Region> = match &self.world {
            Some(w) => Box::new(w.region()?),
            None => Box::new(SiteRegion::new(self.context.clone())),
        };
        Ok(Solids { region, world: scene })
    }

    fn scene(&self) -> Arc<SceneWorld> {
        self.world.as_ref().map_or_else(|| Arc::new(SceneWorld::default()), |w| w.scene.clone())
    }

    /// The law it comes to.
    fn held_to(&self) -> FitLaw {
        match self.law {
            FitLaw::Auto if self.context.cavity.is_some() => FitLaw::Cavity,
            FitLaw::Auto => FitLaw::Ground,
            law => law,
        }
    }
}

/// The openings beside a site's an element made for it by its params is held to as well: as wide
/// and as high times its own, about its sill.
pub const OTHER_OPENINGS: [(f32, f32, &str); 4] =
    [(1.15, 1.0, "15% wider"), (0.85, 1.0, "15% narrower"), (1.0, 1.15, "15% higher"), (1.0, 0.85, "15% lower")];

/// `judge_element`, and the element held to its site as well, where it is placed for it, given the
/// site's params; if it reads them (`check::reads_params`), held as well to openings like the site's
/// (`OTHER_OPENINGS`), given theirs. How its materials go with the site is noted.
pub fn judge_element_at(module: &[u8], site: &Site, settings: Settings) -> Judged {
    let mut judged = judge_element(module, settings);
    if !judged.kept() {
        return judged;
    }
    let started = Instant::now();
    let law = site.held_to();
    let name = match law {
        FitLaw::Cavity => "cavity fit",
        FitLaw::Ground => "ground fit",
        FitLaw::Span => "span fit",
        FitLaw::Wall => "wall fit",
        _ => return judged,
    };
    match held_to_site(module, site, &site.context, law, true) {
        Ok(Ok(())) => {}
        Ok(Err(why)) => judged.broken.push((name.into(), why)),
        Err(e) => judged.broken.push((name.into(), format!("asking the element for this law failed: {e:#}"))),
    }
    if judged.kept() && law == FitLaw::Cavity {
        if check::reads_params(module) {
            for (wide, high, what) in OTHER_OPENINGS {
                let other = site.context.varied(wide, high);
                match held_to_site(module, site, &other, law, false) {
                    Ok(Ok(())) => {}
                    Ok(Err(why)) => judged.broken.push((
                        "cavity fit, other openings".into(),
                        format!("given the params of an opening like this one but {what}, placed in it: {why}"),
                    )),
                    Err(e) => judged.broken.push(("cavity fit, other openings".into(), format!("asking the element failed: {e:#}"))),
                }
            }
        } else {
            judged.notes.push(
                "it reads no `params()`, so it fits this opening alone: made from the params it is given, it would fit every opening like it".into(),
            );
        }
    }
    if let Ok(element) = CompiledElement::load("element", module, Limits::default())
        && let Ok(scene) = element.compiled.instantiate_with(SEED, &site.context.params()).and_then(|mut w| w.scene())
        && let Some(note) = style_fit(&site.context, &scene).note
    {
        judged.notes.push(note);
    }
    judged.seconds += started.elapsed().as_secs_f64();
    judged
}

/// `module` held to `context` (the site's own, or one like it), where it is placed for it, by
/// `law`, given `context`'s params; in the site's world if `own` and it is there, else in what the
/// measure tells of it.
fn held_to_site(module: &[u8], site: &Site, context: &SiteContext, law: FitLaw, own: bool) -> plateau_engine::Result<laws::Verdict> {
    let element = CompiledElement::load("element", module, Limits::default())?;
    let scene = site.scene();
    let mut region = if own { site.region(scene.clone())? } else { Solids { region: Box::new(SiteRegion::new(context.clone())) as Box<dyn Region>, world: scene.clone() } };
    // Given what the site gives it (`host.params`), as where it is placed for it.
    let params = context.params();
    let frame = context.frame;
    if law == FitLaw::Cavity {
        return Ok(cavity_fit(&mut region.region, &scene, context, &element, SEED, &params, frame)?.map(|_| ()));
    }
    if element.is_sdf() {
        return Ok(Ok(())); // A landform goes into the ground as it likes.
    }
    let made = element.compiled.instantiate_with(SEED, &params)?.scene()?;
    let mut combined = Combined { region: &mut region.region, world: &scene };
    match law {
        FitLaw::Span => span_fit(&mut combined, &SceneWorld::default(), &made, frame, &[context.size]),
        FitLaw::Wall => wall_fit(&mut combined, &SceneWorld::default(), &made, frame, context.size),
        _ => ground_fit(&mut combined, context.size, &made, frame),
    }
}

/// Pictures of a site as whoever measured it sees it, bare or (`module`) with an element placed there
/// and, if `F` changes it, once more after `F`: each its file name and what it shows, for Claude.
pub fn site_pictures(site: &Site, module: Option<&[u8]>, into: &Path, settings: Settings) -> Result<Vec<(String, String)>, String> {
    let e = |e: plateau_engine::Error| format!("{e:#}");
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let c = &site.context;
    let h = c.size;
    let tf = c.frame;
    let (w, high) = (settings.view_width, settings.view_width * 9 / 16);
    // Local metres: whoever measured it is 1.7 m tall in them.
    let at = |p: [f32; 3]| tf.local_to_world_point(p);
    let (middle, wide) = match &c.cavity {
        Some(cavity) => (c.local(cavity.drop()), c.local(cavity.width().max(cavity.height()))),
        None => (0.6, 3.0),
    };
    let off = (1.1 * wide).max(2.0);
    let camera = |eye: [f32; 3], look: [f32; 3]| Camera { eye: at(eye), at: at(look), fov: 70.0, size: h };
    let mut views = vec![
        ("ahead", camera([0.0, middle.max(0.9) + 0.2, off], [0.0, middle, 0.0]), "seen from straight before it".to_string()),
        ("aside", camera([0.75 * off, middle.max(0.9) + 0.6, 0.8 * off], [0.0, middle, 0.0]), "seen from the right before it".to_string()),
    ];
    if let Some(cavity) = &c.cavity
        && c.local(cavity.depth) > 1.6
    {
        let deep = -(0.8 * c.local(cavity.depth)).min(2.5);
        views.push(("within", camera([0.0, middle, deep], [0.0, middle, 1.0]), "seen from within, looking out".to_string()));
    }
    let mut stages: Vec<(&str, &str, Arc<SceneWorld>)> = Vec::new();
    match module {
        None => stages.push(("site", "the site as it is", site.scene())),
        Some(module) => {
            let element = CompiledElement::load("element", module, Limits::default()).map_err(e)?;
            let moves = element.preview_scene.instances.iter().any(|i| i.id > 0);
            let params = c.params();
            let stage = |pressed| staged(&site.scene(), c, &element, SEED, &params, tf, pressed).map(Arc::new).map_err(e);
            stages.push(("fitted", "your element in its place", stage(false)?));
            if moves {
                stages.push(("pressed", "your element after F was pressed before it", stage(true)?));
            }
        }
    }
    let mut shown = Vec::new();
    for (stage, what, scene) in stages {
        let make = || site.region(scene.clone());
        for (view, camera, seen) in &views {
            let pixels = picture(&make, camera, w, high).map_err(e)?;
            let file = format!("{stage}-{view}.png");
            write_png(&into.join(&file), &pixels, w, high)?;
            shown.push((file, format!("{what}, {seen}")));
        }
        if c.cavity.is_none() {
            let p = Plan { middle: [tf.pos[0], tf.pos[2]], half: 3.5 * h, top: tf.pos[1] + c.overhead.map_or(4.0 * h, |o| o * 0.9), size: h };
            let side = settings.plan_width;
            let pixels = plan(&make, &p, side).map_err(e)?;
            let file = format!("{stage}-plan.png");
            write_png(&into.join(&file), &pixels, side, side)?;
            shown.push((file, format!("{what}, straight down, north (-z of the world) at the top")));
        }
    }
    Ok(shown)
}

fn write_png(path: &Path, pixels: &[[u8; 3]], width: usize, height: usize) -> Result<(), String> {
    let w = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?);
    let mut encoder = png::Encoder::new(w, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().and_then(|mut h| h.write_image_data(pixels.as_flattened())).map_err(|e| e.to_string())
}

/// The area's pictures and reach maps, written into `into` as PNGs: each its file name and what it
/// shows, in words for Claude.
pub fn pictures(module: &[u8], into: &Path, settings: Settings) -> Result<Vec<(String, String)>, String> {
    pictures_on(module, None, into, settings)
}

/// Same as [`pictures`], the area made as the tile `land` of a landscape, if given.
pub fn pictures_on(module: &[u8], land: Option<&OnLand>, into: &Path, settings: Settings) -> Result<Vec<(String, String)>, String> {
    let e = |e: plateau_engine::Error| format!("{e:#}");
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let compiled = Compiled::new(module, Limits::default()).map_err(e)?;
    let make = || match land {
        Some(l) => l.instantiate(&compiled),
        None => compiled.instantiate(SEED),
    };
    let mut area = make().map_err(e)?;
    let d = area.describe().map_err(e)?;
    let write = |name: &str, pixels: &[[u8; 3]], width: usize, height: usize| -> Result<String, String> {
        let file = format!("{name}.png");
        let w = std::io::BufWriter::new(std::fs::File::create(into.join(&file)).map_err(|e| e.to_string())?);
        let mut encoder = png::Encoder::new(w, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header().and_then(|mut h| h.write_image_data(pixels.as_flattened())).map_err(|e| e.to_string())?;
        Ok(file)
    };
    let mut shown = Vec::new();
    let (w, h) = (settings.view_width, settings.view_width * 9 / 16);
    for (name, camera) in views(&mut area, &d).map_err(e)? {
        let Camera { size, .. } = camera;
        let what = if name == "over-the-area" {
            "the whole area from above its south edge".to_string()
        } else if name.ends_with("-at-the-start") {
            format!("standing at the start, looking north into the area, as {} sees it", a_size(size))
        } else {
            format!("a place you describe, looked at from near it, as {} sees it", a_size(size))
        };
        shown.push((write(&name, &picture(&make, &camera, w, h).map_err(e)?, w, h)?, what));
    }
    let mut world = World::new(&mut area, &d.places);
    let reaches = world.reaches().map_err(e)?;
    let places: Vec<_> = d.places.iter().map(|p| (p.size, p.at)).collect();
    let side = settings.plan_width;
    for (name, p, band) in plans(&d) {
        let mut pixels = plan(&make, &p, side).map_err(e)?;
        let about = if name == "plan" { "the whole area".to_string() } else { format!("the place {}", name.trim_start_matches("plan-")) };
        shown.push((write(&name, &pixels, side, side)?, format!("{about}, straight down, north at the top, cut away a little above it")));
        let m = map(&world, &reaches, &p, band, side);
        tint(&mut pixels, &m, &p, side, &places);
        let reach = name.replacen("plan", "reach", 1);
        shown.push((
            write(&reach, &pixels, side, side)?,
            format!(
                "{about}'s reach map: tinted orange where only those who have been tiny get to; \
                 left as it is where anyone gets; greyed where nobody stands at these heights, darkened where nobody stands at \
                 all; each place ringed in its size's colour"
            ),
        ));
    }
    Ok(shown)
}

/// Renders stitched overhead (`seam-<side>.png`) and elevated perspective (`seam-view-<side>.png`)
/// pictures across each shared border with `neighbors`, so Claude and humans can inspect how the
/// two areas meet side by side.
pub fn seam_pictures(module: &[u8], neighbors: &[Neighbor], into: &Path, settings: Settings) -> Result<Vec<(String, String)>, String> {
    if neighbors.is_empty() {
        return Ok(Vec::new());
    }
    let e = |e: plateau_engine::Error| format!("{e:#}");
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    let mine = Arc::new(Compiled::new(module, Limits::default()).map_err(e)?);
    let write = |name: &str, pixels: &[[u8; 3]], width: usize, height: usize| -> Result<String, String> {
        let file = format!("{name}.png");
        let w = std::io::BufWriter::new(std::fs::File::create(into.join(&file)).map_err(|e| e.to_string())?);
        let mut encoder = png::Encoder::new(w, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header().and_then(|mut h| h.write_image_data(pixels.as_flattened())).map_err(|e| e.to_string())?;
        Ok(file)
    };
    let mut shown = Vec::new();
    let side_px = settings.plan_width;
    let (w, h) = (settings.view_width, settings.view_width * 9 / 16);
    for n in neighbors {
        let nb = Arc::new(Compiled::new(&n.module, Limits::default()).map_err(e)?);
        let atlas = CompiledAtlas::new(vec![
            TileSpec { at: [0, 0], seed: SEED, compiled: mine.clone() },
            TileSpec { at: n.side.step(), seed: n.seed, compiled: nb },
        ])
        .map_err(e)?;
        let make = || atlas.instantiate();
        let p = seam_plan(n.side);
        let pixels = plan(&make, &p, side_px).map_err(e)?;
        let pname = format!("seam-{}", n.side.name());
        shown.push((
            write(&pname, &pixels, side_px, side_px)?,
            format!(
                "overhead view straddling the {} border ({}) where your area meets \"{}\"",
                n.side.name(),
                n.side.equation(),
                n.profile.area_name
            ),
        ));
        let cam = seam_camera(n.side);
        let vpixels = picture(&make, &cam, w, h).map_err(e)?;
        let vname = format!("seam-view-{}", n.side.name());
        shown.push((
            write(&vname, &vpixels, w, h)?,
            format!(
                "elevated perspective looking along the {} border ({}) where your area meets \"{}\"",
                n.side.name(),
                n.side.equation(),
                n.profile.area_name
            ),
        ));
    }
    Ok(shown)
}

fn a_size(size: f32) -> &'static str {
    if size < 0.1 {
        "a tiny person"
    } else {
        "a person"
    }
}

/// One round of the making: what was asked, and what came of the answer.
#[derive(Clone, Debug)]
pub struct Round {
    /// "write", "compile", "laws" or "look": what the round asked for.
    pub asked: &'static str,
    pub reply: Reply,
    /// What came of it: "no source", "does not build", "breaks: ...", "keeps every law".
    pub came: String,
}

/// An area made: the source of the last version that kept every law (written to `dir/area.rs`,
/// its module to `dir/area.wasm`), and every round.
#[derive(Clone, Debug)]
pub struct Made {
    pub kept: Option<String>,
    pub rounds: Vec<Round>,
    pub fixes: usize,
    pub looked: bool,
    pub seconds: f64,
}

impl Made {
    pub fn cost(&self) -> f64 {
        self.rounds.iter().map(|r| r.reply.cost).sum()
    }
}

/// What to say when the file did not build.
fn compiler_said(words: &str) -> String {
    format!(
        "It does not build. The compiler says:\n\n```\n{words}\n```\n\nAnswer with the whole of `area.rs` again, fixed, in one \
         ```rust block."
    )
}

/// What to say when it broke laws.
fn laws_said(broken: &[(String, String)]) -> String {
    let list: String = broken.iter().map(|(law, why)| format!("- **{law}**: {why}\n")).collect();
    format!(
        "It builds, but it breaks {}:\n\n{list}\nAnswer with the whole of `area.rs` again, fixed, in one ```rust block. Keep what \
         is right; change what the laws found.",
        if broken.len() == 1 { "a law" } else { "these laws" }
    )
}

/// What to say when it keeps every law: look at the pictures, then make it better.
fn look_said(dir: &Path, shown: &[(String, String)], has_sketch: bool, has_neighbors: bool) -> String {
    let list: String = shown.iter().map(|(file, what)| format!("- `{}`: {what}\n", dir.join(file).display())).collect();
    let sketch_note = if has_sketch {
        format!(
            " Compare `plan.png` and `reach.png` against the sketch at `{}` to make sure the layout, features and places match what \
             was drawn.",
            dir.join("sketch.png").display()
        )
    } else {
        String::new()
    };
    let neighbor_note = if has_neighbors {
        " Check the `seam-*.png` and `seam-view-*.png` pictures to verify the join with the neighbouring area looks completely natural and seamless."
    } else {
        ""
    };
    format!(
        "It builds and keeps every law. These are pictures of it, as the engine draws it (read them with your Read tool; start with \
         `over-the-area.png`, `plan.png`, `reach.png`, and each place's view and reach map):\n\n\
         {list}\nLook at them as the one who asked for it would.{sketch_note}{neighbor_note} Does it look like what was asked? Is each size's world \
         worth walking: the tiny's and a person's? Is anything missing, wrong, too plain, or broken up? Then answer with the \
         whole of `area.rs` again, made better, in one ```rust block, keeping every law. If it is already as good as you can make \
         it, answer with it unchanged."
    )
}

/// The first prompt, with optional sketch map and/or neighbouring area borders.
fn first_prompt(words: &str, sketch: Option<(&Path, &Sketch)>, neighbors: &[Neighbor], land: Option<&OnLand>) -> String {
    let mut prompt = format!("Make this area: {words}\n\n");
    if let Some(l) = land {
        prompt.push_str(&l.describe_for_prompt());
    }
    if let Some((path, s)) = sketch {
        prompt.push_str(&format!(
            "A sketch map from above is at `{}` — read it with your Read tool before writing. North is at the top (z = 0), south at \
             the bottom (z = 64), west on the left (x = 0), east on the right (x = 64). Below are the shapes the engine read from \
             the sketch in area metres:\n\n{}\
             Follow the sketch's layout and keep its two laws (materials within 3 m; orange places for the tiny only), \
             while making the world natural, rich and finished at every size.\n\n",
            path.display(),
            s.describe()
        ));
    }
    if !neighbors.is_empty() {
        prompt.push_str(
            "This area lies side by side with existing Plateau areas. Match every shared border below (ground height within 15 cm, \
             water level within 5 cm, and surface material continuous) so players of every size (`tiny`, `person`) can walk \
             straight across with no visible or physical seam:\n\n",
        );
        for n in neighbors {
            prompt.push_str(&n.profile.describe_for_prompt(n.side));
        }
    }
    prompt.push_str("Answer with the whole of `area.rs` in one ```rust block.");
    prompt
}

/// Makes an area of `words` (and an optional `sketch` PNG) with `writer`, in `dir`: each round's
/// answer and source kept in `dir/rounds/`, the version kept as `dir/area.rs` and `dir/area.wasm`,
/// its pictures in `dir/pictures/`, and any sketch copied to `dir/sketch.png`. `say` is told how
/// it goes, a line at a time.
pub fn make(
    writer: &mut dyn Writer,
    builder: &Builder,
    words: &str,
    sketch_path: Option<&Path>,
    dir: &Path,
    settings: Settings,
    say: &mut dyn FnMut(&str),
) -> Result<Made, String> {
    make_with_neighbors(writer, builder, words, sketch_path, &[], dir, settings, say)
}

/// Same as [`make`], additionally briefing Claude on `neighbors` and enforcing `laws::borders_match`.
#[allow(clippy::too_many_arguments)]
pub fn make_with_neighbors(
    writer: &mut dyn Writer,
    builder: &Builder,
    words: &str,
    sketch_path: Option<&Path>,
    neighbors: &[Neighbor],
    dir: &Path,
    settings: Settings,
    say: &mut dyn FnMut(&str),
) -> Result<Made, String> {
    make_on(writer, builder, words, sketch_path, neighbors, None, dir, settings, say)
}

/// Same as [`make_with_neighbors`], the area made as the tile `land` of a landscape, if given:
/// briefed with the landscape over its square, judged and pictured as that tile, and held to
/// `laws::meets_the_landscape` (WORLD_PLAN.md, phase T).
#[allow(clippy::too_many_arguments)]
pub fn make_on(
    writer: &mut dyn Writer,
    builder: &Builder,
    words: &str,
    sketch_path: Option<&Path>,
    neighbors: &[Neighbor],
    land: Option<&OnLand>,
    dir: &Path,
    settings: Settings,
    say: &mut dyn FnMut(&str),
) -> Result<Made, String> {
    let started = Instant::now();
    let rounds_dir = dir.join("rounds");
    std::fs::create_dir_all(&rounds_dir).map_err(|e| e.to_string())?;
    save_neighbors(dir, neighbors)?;
    save_land(dir, land)?;
    let sketch_info: Option<(PathBuf, Sketch)> = match sketch_path {
        Some(path) => {
            let parsed = Sketch::open(path)?;
            let copied = dir.join("sketch.png");
            std::fs::copy(path, &copied).map_err(|e| format!("{}: {e}", copied.display()))?;
            Some((copied, parsed))
        }
        None => None,
    };
    let sketch = sketch_info.as_ref().map(|(_, s)| s);
    let mut made = Made { kept: None, rounds: Vec::new(), fixes: 0, looked: false, seconds: 0.0 };
    let mut prompt = first_prompt(words, sketch_info.as_ref().map(|(p, s)| (p.as_path(), s)), neighbors, land);
    let mut asked = "write";
    let mut pictures_for: Option<PathBuf> = sketch_info.as_ref().map(|_| dir.to_path_buf());
    loop {
        say(&format!("round {}: asking Claude ({asked})", made.rounds.len() + 1));
        let reply = match writer.write(&prompt, pictures_for.take().as_deref()) {
            Ok(reply) => reply,
            Err(e) if made.kept.is_some() => {
                // A version that kept every law is never lost (CONCEPT.md): keep it if a later
                // round (such as the look) cannot reach Claude.
                say(&format!("round {}: stopped ({e}); keeping the last version that kept every law", made.rounds.len() + 1));
                break;
            }
            Err(e) => return Err(e),
        };
        let n = made.rounds.len() + 1;
        std::fs::write(rounds_dir.join(format!("{n}-{asked}-asked.md")), &prompt).ok();
        std::fs::write(rounds_dir.join(format!("{n}-{asked}-answer.md")), &reply.text).ok();
        say(&format!("round {n}: answered in {:.0} s, reckoned at ${:.2}", reply.seconds, reply.cost));
        if asked == "write" {
            pictures_for = None;
        }
        if asked == "look" {
            made.looked = true;
            pictures_for = None;
        }
        // What came of the answer, and what to ask next, if anything.
        let (came, next): (String, Option<(&'static str, String)>) = match source_of(&reply.text) {
            None => ("no source".into(), Some(("compile", "There is no ```rust block in your answer. Answer with the whole of `area.rs` in one ```rust block.".into()))),
            Some(source) => {
                std::fs::write(rounds_dir.join(format!("{n}.rs")), &source).ok();
                match builder.build(&source, &dir.join("build")) {
                    Err(words) => ("does not build".into(), Some(("compile", compiler_said(&words)))),
                    Ok(module) => {
                        let judged = judge_on(&module, sketch, neighbors, land, settings);
                        if judged.kept() {
                            std::fs::write(dir.join("area.rs"), &source).map_err(|e| e.to_string())?;
                            std::fs::write(dir.join("area.wasm"), &module).map_err(|e| e.to_string())?;
                            made.kept = Some(source);
                            if made.looked {
                                ("keeps every law".into(), None)
                            } else {
                                let pics = dir.join("pictures");
                                let mut shown = pictures_on(&module, land, &pics, settings)?;
                                shown.extend(seam_pictures(&module, neighbors, &pics, settings)?);
                                if let Some((copied, _)) = &sketch_info {
                                    std::fs::copy(copied, pics.join("sketch.png")).ok();
                                }
                                pictures_for = Some(pics.clone());
                                ("keeps every law".into(), Some(("look", look_said(&pics, &shown, sketch.is_some(), !neighbors.is_empty()))))
                            }
                        } else {
                            let names: Vec<_> = judged.broken.iter().map(|b| b.0.clone()).collect();
                            (format!("breaks: {}", names.join(", ")), Some(("laws", laws_said(&judged.broken))))
                        }
                    }
                }
            }
        };
        say(&format!("round {n}: {came}"));
        made.rounds.push(Round { asked, reply, came });
        let Some((kind, words)) = next else { break };
        if kind != "look" {
            if made.fixes >= MOST_FIXES {
                break;
            }
            made.fixes += 1;
        }
        asked = kind;
        prompt = words;
    }
    // The pictures of what is kept, whether or not it was looked at since.
    if let Some(source) = &made.kept {
        let module = builder.build(source, &dir.join("build"))?;
        pictures_on(&module, land, &dir.join("pictures"), settings)?;
        seam_pictures(&module, neighbors, &dir.join("pictures"), settings)?;
    }
    made.seconds = started.elapsed().as_secs_f64();
    Ok(made)
}

/// Makes a standalone composable `.wasm` element from `words` into `dir` (`dir/element.rs`,
/// `dir/element.wasm`, `dir/rounds/...`), verifying it with `judge_element` and retrying up to
/// `MOST_FIXES` rounds.
pub fn make_element(
    writer: &mut dyn Writer,
    builder: &Builder,
    words: &str,
    dir: &Path,
    settings: Settings,
    say: &mut dyn FnMut(&str),
) -> Result<Made, String> {
    make_element_with(writer, builder, words, None, dir, settings, say)
}

/// Makes an element for `site`: Claude is given its measures and pictures of it (`dir/site/`), the
/// element is held to the site's law of fitting too (`judge_element_at`), and, kept, Claude is shown
/// it in its place (`dir/pictures/`) once, to make it better. The site's file goes beside the element
/// (`dir/element.site`), so it can be placed and judged there again.
pub fn make_element_at(
    writer: &mut dyn Writer,
    builder: &Builder,
    words: &str,
    site: &Site,
    dir: &Path,
    settings: Settings,
    say: &mut dyn FnMut(&str),
) -> Result<Made, String> {
    make_element_with(writer, builder, words, Some(site), dir, settings, say)
}

/// The first prompt for an element made for a site.
fn site_prompt(words: &str, site: &Site, dir: &Path, shown: &[(String, String)]) -> String {
    let list: String = shown.iter().map(|(file, what)| format!("- `{}`: {what}\n", dir.join(file).display())).collect();
    let law = match site.held_to() {
        FitLaw::Cavity => {
            "It is made **for this opening** and is held to it (\"Fitting an opening\" in your guide): its frame meets the wall all the way round, going a \
             little into it; a leaf, if it has one, shuts it all, and `F` opens and shuts it; and whoever could walk in through the bare opening still can.\n\n"
        }
        FitLaw::Ground => "It is made **for this ground** and is held to it: it stands on the ground in every quarter of its footprint, where that is not water.\n\n",
        FitLaw::Span => {
            "It is made **to span this gap** and is held to it: its deck runs along its local x or z, both its ends rest on the ground on either side, \
             there is a gap under its middle, and someone as tall as whoever measured the site walks across it from end to end.\n\n"
        }
        FitLaw::Wall => {
            "It is made **for this wall** and is held to it: its back (its local -Z side, at z = 0) lies on the wall's face over at least three quarters \
             of it, neither standing off it nor sunk into it.\n\n"
        }
        _ => "It is made to go here, at the frame's origin; nothing holds it to the site but sense.\n\n",
    };
    format!(
        "Make this standalone composable Plateau element: {words}\n\n## Its site\n\n{}\n{law}Pictures of the site (read them with your Read tool before \
         writing):\n\n{list}\nAnswer with the whole of `element.rs` in one ```rust block.",
        site.context.describe_for_prompt()
    )
}

/// What to say when a site's element keeps every law: look at it in its place.
fn fitted_said(dir: &Path, shown: &[(String, String)], notes: &[String]) -> String {
    let list: String = shown.iter().map(|(file, what)| format!("- `{}`: {what}\n", dir.join(file).display())).collect();
    let noted: String = if notes.is_empty() {
        String::new()
    } else {
        format!("Noted, not held against it:\n\n{}\n", notes.iter().map(|n| format!("- {n}\n")).collect::<String>())
    };
    format!(
        "It builds, keeps every law, and fits. These are pictures of it in its place, as the engine draws its solid parts (read them with your Read tool; \
         tints and what is not solid are not drawn):\n\n{list}\n{noted}Look at them as the one who asked for it would. Does it look like what was asked, and as if it \
         had always been there? Is anything missing, wrong, or too plain? Then answer with the whole of `element.rs` again, made better, in one ```rust block, \
         keeping every law. If it is already as good as you can make it, answer with it unchanged."
    )
}

fn make_element_with(
    writer: &mut dyn Writer,
    builder: &Builder,
    words: &str,
    site: Option<&Site>,
    dir: &Path,
    settings: Settings,
    say: &mut dyn FnMut(&str),
) -> Result<Made, String> {
    let started = Instant::now();
    let rounds_dir = dir.join("rounds");
    std::fs::create_dir_all(&rounds_dir).map_err(|e| e.to_string())?;
    let mut made = Made { kept: None, rounds: Vec::new(), fixes: 0, looked: false, seconds: 0.0 };
    let mut pictures_for: Option<PathBuf> = None;
    let mut prompt = match site {
        None => format!(
            "Make this standalone composable Plateau element: {words}\n\n\
             Answer with the whole of `element.rs` in one ```rust block."
        ),
        Some(site) => {
            site.context.save(&dir.join("element.site")).map_err(|e| format!("{e:#}"))?;
            let folder = dir.join("site");
            let shown = site_pictures(site, None, &folder, settings)?;
            let prompt = site_prompt(words, site, &folder, &shown);
            pictures_for = Some(folder);
            prompt
        }
    };
    let mut asked = "write";
    loop {
        say(&format!("round {}: asking Claude ({asked})", made.rounds.len() + 1));
        let reply = match writer.write(&prompt, pictures_for.as_deref()) {
            Ok(reply) => reply,
            Err(e) if made.kept.is_some() => {
                say(&format!("round {}: stopped ({e}); keeping the last valid version", made.rounds.len() + 1));
                break;
            }
            Err(e) => return Err(e),
        };
        let n = made.rounds.len() + 1;
        std::fs::write(rounds_dir.join(format!("{n}-{asked}-asked.md")), &prompt).ok();
        std::fs::write(rounds_dir.join(format!("{n}-{asked}-answer.md")), &reply.text).ok();
        say(&format!("round {n}: answered in {:.0} s, reckoned at ${:.2}", reply.seconds, reply.cost));
        pictures_for = None;
        if asked == "look" {
            made.looked = true;
        }

        let (came, next): (String, Option<(&'static str, String)>) = match source_of(&reply.text) {
            None => (
                "no source".into(),
                Some(("compile", "There is no ```rust block in your answer. Answer with the whole of `element.rs` in one ```rust block.".into())),
            ),
            Some(source) => {
                std::fs::write(rounds_dir.join(format!("{n}.rs")), &source).ok();
                match builder.build_element(&source, &dir.join("build")) {
                    Err(words) => (
                        "does not build".into(),
                        Some((
                            "compile",
                            format!("It does not build. The compiler says:\n\n```\n{words}\n```\n\nAnswer with the whole of `element.rs` again, fixed, in one ```rust block."),
                        )),
                    ),
                    Ok(module) => {
                        let judged = match site {
                            Some(site) => judge_element_at(&module, site, settings),
                            None => judge_element(&module, settings),
                        };
                        if judged.kept() {
                            std::fs::write(dir.join("element.rs"), &source).map_err(|e| e.to_string())?;
                            std::fs::write(dir.join("element.wasm"), &module).map_err(|e| e.to_string())?;
                            made.kept = Some(source);
                            match site {
                                Some(site) => {
                                    let folder = dir.join("pictures");
                                    let shown = site_pictures(site, Some(&module), &folder, settings)?;
                                    if made.looked {
                                        ("keeps every law".into(), None)
                                    } else {
                                        pictures_for = Some(folder.clone());
                                        ("keeps every law".into(), Some(("look", fitted_said(&folder, &shown, &judged.notes))))
                                    }
                                }
                                None => ("keeps every law".into(), None),
                            }
                        } else {
                            let names: Vec<_> = judged.broken.iter().map(|b| b.0.clone()).collect();
                            let list: String = judged.broken.iter().map(|(law, why)| format!("- **{law}**: {why}\n")).collect();
                            (
                                format!("breaks: {}", names.join(", ")),
                                Some((
                                    "laws",
                                    format!("It builds, but it breaks:\n\n{list}\nAnswer with the whole of `element.rs` again, fixed, in one ```rust block."),
                                )),
                            )
                        }
                    }
                }
            }
        };
        say(&format!("round {n}: {came}"));
        made.rounds.push(Round { asked, reply, came });
        let Some((kind, words)) = next else { break };
        if kind != "look" {
            if made.fixes >= MOST_FIXES {
                break;
            }
            made.fixes += 1;
        }
        asked = kind;
        prompt = words;
    }
    made.seconds = started.elapsed().as_secs_f64();
    Ok(made)
}

/// Verifies a player-made character `.wasm` module (`plateau:character@0.2.0`): static sandbox
/// check, body/capability/ability bounds, and `character_nans_unseen`.
pub fn judge_character(module: &[u8]) -> Judged {
    let started = Instant::now();
    let mut judged = Judged::default();
    if let Err(why) = plateau_engine::character::check_character(module) {
        judged.broken.push(("the engine's character check".into(), why.join("; ")));
        judged.seconds = started.elapsed().as_secs_f64();
        return judged;
    }
    let compiled = match plateau_engine::character::CompiledCharacter::load("character.wasm", module, Limits::default()) {
        Ok(c) => c,
        Err(e) => {
            judged.broken.push(("loading the character".into(), format!("{e:#}")));
            judged.seconds = started.elapsed().as_secs_f64();
            return judged;
        }
    };
    match compiled.eval(SEED, &[]) {
        Ok(spec) => {
            judged.notes.push(format!(
                "{}: height {:.3} m, mass {:.3} kg, walk {:.3} m/s, run {:.3} m/s, carry {:.3} kg, {} abilities, {} tris",
                spec.body.name,
                spec.body.height,
                spec.body.mass,
                spec.capabilities.walk,
                spec.capabilities.run,
                spec.capabilities.strength,
                spec.abilities.len(),
                spec.body.parts.iter().map(|p| p.mesh.indices.len()).sum::<usize>() / 3
            ));
        }
        Err(e) => {
            judged.broken.push(("character bounds".into(), format!("{e:#}")));
            judged.seconds = started.elapsed().as_secs_f64();
            return judged;
        }
    }
    match laws::character_nans_unseen(module, SEED, &[]) {
        Ok(Ok(())) => {}
        Ok(Err(why)) => judged.broken.push(("NaNs unseen".into(), why)),
        Err(e) => judged.broken.push(("NaNs unseen".into(), format!("{e:#}"))),
    }
    judged.seconds = started.elapsed().as_secs_f64();
    judged
}

/// Makes a player-made `.wasm` character (`plateau:character@0.2.0`) from `words` into `dir`
/// (`dir/character.rs`, `dir/character.wasm`, `dir/rounds/...`), verifying it with `judge_character`.
pub fn make_character(
    writer: &mut dyn Writer,
    builder: &Builder,
    words: &str,
    dir: &Path,
    say: &mut dyn FnMut(&str),
) -> Result<Made, String> {
    let started = Instant::now();
    let rounds_dir = dir.join("rounds");
    std::fs::create_dir_all(&rounds_dir).map_err(|e| e.to_string())?;
    let mut made = Made { kept: None, rounds: Vec::new(), fixes: 0, looked: false, seconds: 0.0 };
    let mut prompt = format!(
        "Make this Plateau character (`plateau:character@0.2.0`): {words}\n\n\
         Answer with the whole of `character.rs` in one ```rust block."
    );
    let mut asked = "write";
    let mut pictures_for: Option<PathBuf> = None;
    loop {
        say(&format!("round {}: asking Claude ({asked})", made.rounds.len() + 1));
        let reply = match writer.write(&prompt, pictures_for.as_deref()) {
            Ok(reply) => reply,
            Err(e) if made.kept.is_some() => {
                say(&format!("round {}: stopped ({e}); keeping the last valid version", made.rounds.len() + 1));
                break;
            }
            Err(e) => return Err(e),
        };
        let n = made.rounds.len() + 1;
        std::fs::write(rounds_dir.join(format!("{n}-{asked}-asked.md")), &prompt).ok();
        std::fs::write(rounds_dir.join(format!("{n}-{asked}-answer.md")), &reply.text).ok();
        say(&format!("round {n}: answered in {:.0} s, reckoned at ${:.2}", reply.seconds, reply.cost));

        let (came, next): (String, Option<(&'static str, String)>) = match source_of(&reply.text) {
            None => (
                "no source".into(),
                Some(("compile", "There is no ```rust block in your answer. Answer with the whole of `character.rs` in one ```rust block.".into())),
            ),
            Some(source) => {
                std::fs::write(rounds_dir.join(format!("{n}.rs")), &source).ok();
                match builder.build_character(&source, &dir.join("build")) {
                    Err(words) => (
                        "does not build".into(),
                        Some((
                            "compile",
                            format!("It does not build. The compiler says:\n\n```\n{words}\n```\n\nAnswer with the whole of `character.rs` again, fixed, in one ```rust block."),
                        )),
                    ),
                    Ok(module) => {
                        let judged = judge_character(&module);
                        if judged.kept() {
                            std::fs::write(dir.join("character.rs"), &source).map_err(|e| e.to_string())?;
                            std::fs::write(dir.join("character.wasm"), &module).map_err(|e| e.to_string())?;
                            made.kept = Some(source);
                            let pics = dir.join("pictures");
                            let sheet = character_sheet(&module, &pics.join("look.png"), 220);
                            if sheet.is_ok() {
                                std::fs::copy(pics.join("look.png"), dir.join("look.png")).ok();
                            }
                            match sheet {
                                // Shown once, to make it better (as an area is shown its pictures).
                                Ok(caption) if !made.looked => {
                                    made.looked = true;
                                    pictures_for = Some(pics.clone());
                                    (
                                        "keeps every character law".into(),
                                        Some((
                                            "look",
                                            format!(
                                                "It builds and keeps every law. This is its sheet, as the engine poses it and the game draws it: \
                                                 `{}` (read it with your Read tool). {caption}\n\n\
                                                 Look at it as a player would: are its proportions right, does it read as what was asked from \
                                                 every side, has it a face (or the markings of its kind), do the joints overlap so no gap opens \
                                                 as they turn, do its feet stand on the ground and stay flat while planted, does it sit well? \
                                                 Make it better. Answer with the whole of `character.rs` again in one ```rust block.",
                                                pics.join("look.png").display()
                                            ),
                                        )),
                                    )
                                }
                                _ => ("keeps every character law".into(), None),
                            }
                        } else {
                            let names: Vec<_> = judged.broken.iter().map(|b| b.0.clone()).collect();
                            let list: String = judged.broken.iter().map(|(law, why)| format!("- **{law}**: {why}\n")).collect();
                            (
                                format!("breaks: {}", names.join(", ")),
                                Some((
                                    "laws",
                                    format!("It builds, but it breaks:\n\n{list}\nAnswer with the whole of `character.rs` again, fixed, in one ```rust block."),
                                )),
                            )
                        }
                    }
                }
            }
        };
        say(&format!("round {n}: {came}"));
        made.rounds.push(Round { asked, reply, came });
        let Some((kind, words)) = next else { break };
        if made.fixes >= MOST_FIXES {
            break;
        }
        made.fixes += 1;
        asked = kind;
        prompt = words;
    }
    made.seconds = started.elapsed().as_secs_f64();
    Ok(made)
}

/// A character's sheet (`plateau_engine::look::sheet`): it standing, walking, running, jumping and
/// sitting, from three sides, as `play` draws it, written to `out` as a PNG; what it shows, in words.
pub fn character_sheet(module: &[u8], out: &Path, cell: usize) -> Result<String, String> {
    let e = |e: plateau_engine::Error| format!("{e:#}");
    let compiled = plateau_engine::character::CompiledCharacter::load("character", module, Limits::default()).map_err(e)?;
    let spec = compiled.eval(SEED, &[]).map_err(e)?;
    let (pixels, w, h) = plateau_engine::look::sheet(&spec.body, cell);
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    write_png(out, &pixels, w, h)?;
    Ok(format!("{} ({:.2} m tall): {}", spec.body.name, spec.body.height, plateau_engine::look::sheet_caption()))
}

/// The making in words, for `dir/log.md`.
pub fn log(words: &str, made: &Made) -> String {
    let mut s = format!(
        "# {words}\n\n{} after {} rounds ({} fixes, {}), {:.0} s, reckoned at ${:.2}.\n\n| Round | Asked | Took | Reckoned | Came |\n|---|---|---|---|---|\n",
        if made.kept.is_some() { "Kept every law" } else { "Never kept every law" },
        made.rounds.len(),
        made.fixes,
        if made.looked { "one look" } else { "no look" },
        made.seconds,
        made.cost()
    );
    for (i, r) in made.rounds.iter().enumerate() {
        s += &format!("| {} | {} | {:.0} s | ${:.2} | {} |\n", i + 1, r.asked, r.reply.seconds, r.reply.cost, r.came);
    }
    s
}
