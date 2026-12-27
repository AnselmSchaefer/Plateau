//! `plateau gallery …`: the local Gallery (ISLAND_PLAN.md, I4) from the command line. The entries
//! themselves, their index and search are the engine's (`plateau_engine::gallery`); here is how
//! a made or carried module is taken in, judged, tested, pictured, configured, placed, remixed and
//! given to what is placed already.
//!
//! - `import PATH… | --all`: modules as they lie in this repository (`elements/modules/X.wasm`,
//!   `made/elements/X/`, `characters/modules/X.wasm`, `made/characters/X/`, `areas/modules/X.wasm`,
//!   `made/X/area.wasm`), with their source, pictures and (kept private) prompt. And blueprints
//!   (`made/blueprints/X/blueprint.json`), which are built by `plateau blueprint` (`blueprint`).
//! - `publish PATH [--name N] [--description D] [--tag T …] [--license L] [--reuse remix|use] [--author A]`:
//!   one module, judged first and held to its tests; a failing one is not published. A
//!   `lineage.json` beside its source (left by `remix`) says what it came from, whose tests it is
//!   held to as well; `tests.json` has its own (`plateau_engine::trial`).
//!   Duplicate imports keep the entry's tests. Use `publish PATH --update-tests` with
//!   the same lineage and an explicit `tests.json` to replace them.
//! - `search [WORDS] [--kind K] [--capability C] [--size tiny|person] [--license L]`.
//! - `inspect REF`: what its author says, apart from what was observed of its bytes, its lineage,
//!   parameters, pictures, and anything wrong with it. REF is a hash, six or more of its first
//!   digits, or a name only one entry has.
//! - `preview REF [--area AREA]`: pictures of it whole and at both sizes, and grown if it grows, kept
//!   with it.
//! - `configure REF [NAME=VALUE …]`: the params a placement is given.
//! - `place REF --save WORLD.plateau --at X,Y,Z [--yaw DEGREES] [--scale S] [NAME=VALUE …]`: and, of
//!   what grows, how far it may, and what limits it there.
//! - `leave REF|PATH [--minutes N]`: copies of it left alone where they want for nothing, for ten
//!   minutes of the world's clock or as many as asked: what they come to, and which limit stops them.
//! - `remix REF --name NEW`: its source into `made/elements/NEW/` (or `made/characters/NEW/`) to be
//!   changed, checked (`plateau check-element NEW`) and published as a new entry naming it.
//! - `review REF|PATH`: what an entry, or a made folder not published yet, changes of what it was
//!   made from, and how it does in its tests.
//! - `upgrade REF --save WORLD.plateau --element ID | --character [--player P] [NAME=VALUE …]
//!   [--pictures DIR] [--commit]`: one placed thing, or the character a player is, given a version
//!   made from the one it is. Shows the change, runs its tests and tries it on a copy of the world;
//!   the save is changed only with `--commit`.
//! - `describe REF [--name …] [--description …] [--tag …] [--license …] [--reuse …] [--author …]`:
//!   a new revision of what its author says; its bytes and what was observed stay.
//! - `index`: the index made again from the entries; `verify [REF]`.

use std::path::{Path, PathBuf};

use plateau_engine::blueprint::{Blueprint, Designs};
use plateau_engine::gallery::{Authored, Gallery, Intake, Kind, Lineage, Manifest, Query, Relation, Reuse, configure, is_sha256};
use plateau_engine::live::{Action, Actor, Outcome, World};
use plateau_engine::body::Body;
use plateau_engine::edit::WorldSave;
use plateau_engine::modules::{ModuleCheck, SavedModule, sha256_hex};
use plateau_engine::revision;
use plateau_engine::trial::{TESTS, Tests};
use plateau_engine::world::OpenWorld;

use plateau_engine::compose::{CompiledElement, PlacedElement, PlacementTransform};
use plateau_engine::live::room::Bounds;
use plateau_engine::picture::{Camera, picture};
use plateau_engine::sketch::Sketch;
use plateau_engine::{Limits, SIZES, Size};

use crate::brief::Brief;
use crate::workshop::LEFT_ALONE;
use crate::{SEED, Settings, judge_character, judge_element};

/// Who a module carried in this repository is by.
const CARRIED_AUTHOR: &str = "plateau";
/// Who a module made on this machine is by, unless told.
const LOCAL_AUTHOR: &str = "local";
const UNSPECIFIED: &str = "unspecified";
/// Where a remix's lineage is left for `publish`: its parent by hash, or, for a carried module
/// made from another, by that one's path under the root.
pub const LINEAGE: &str = "lineage.json";
/// A made folder's design, if it is one.
pub const BLUEPRINT: &str = "blueprint.json";

/// A module as it lies in the repository: its bytes and what it enters the Gallery with.
pub struct Found {
    pub bytes: Vec<u8>,
    pub intake: Intake,
    /// A made area keeps its sketch, neighbours and landscape next to area.wasm.
    area_dir: Option<PathBuf>,
    has_test_file: bool,
}

/// The compiler this repository builds with (`rust-toolchain.toml`'s channel).
pub fn toolchain(root: &Path) -> String {
    std::fs::read_to_string(root.join("rust-toolchain.toml"))
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix("channel").map(|v| v.trim_start_matches([' ', '=']).trim().trim_matches('"').to_string())))
        .unwrap_or_else(|| "unknown".into())
}

/// The first paragraph of `source`'s `//!` comment, on one line.
pub fn doc_summary(source: &str) -> String {
    let mut lines = Vec::new();
    for line in source.lines() {
        let Some(text) = line.trim_start().strip_prefix("//!") else { break };
        let text = text.trim();
        if text.is_empty() {
            if lines.is_empty() {
                continue;
            }
            break;
        }
        lines.push(text);
    }
    lines.join(" ")
}

/// The prompt a made folder's `log.md` begins with (`# words`).
fn prompt_of(log: &str) -> Option<String> {
    log.lines().next().and_then(|l| l.strip_prefix("# ")).map(|w| w.trim().to_string()).filter(|w| !w.is_empty())
}

/// The words of a folder's or file's name, as tags (`oak-hollow-door` → oak, hollow, door).
fn name_tags(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(str::to_lowercase).collect()
}

fn read_pictures(paths: &[PathBuf]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for p in paths {
        if let (Some(name), Ok(bytes)) = (p.file_name().and_then(|n| n.to_str()), std::fs::read(p)) {
            out.push((name.to_string(), bytes));
        }
    }
    out
}

fn pngs_in(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "png")).collect())
        .unwrap_or_default();
    found.sort();
    found
}

/// What the JSON file `path` beside a source says, if it is there.
pub(crate) fn read_beside<T>(path: &Path, parse: impl Fn(&str) -> serde_json::Result<T>) -> Result<Option<T>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text).map(Some).map_err(|e| format!("{}: {e}", path.display())),
        Err(_) => Ok(None),
    }
}

/// What the source in `dir` was made from (`lineage.json`), by its hash.
pub fn lineage_in(root: &Path, dir: &Path) -> Result<Lineage, String> {
    let mut lineage: Lineage = read_beside(&dir.join(LINEAGE), |t| serde_json::from_str(t))?.unwrap_or(Lineage::NEW);
    if let Some(parent) = &mut lineage.parent
        && !is_sha256(parent)
    {
        let bytes = std::fs::read(root.join(&*parent)).map_err(|e| format!("{}: its parent {parent}: {e}", dir.join(LINEAGE).display()))?;
        *parent = sha256_hex(&bytes);
    }
    Ok(lineage)
}

/// What `path` (a module, or a made folder holding one) is, by where it lies, with its source,
/// pictures, prompt, lineage and tests beside it.
pub fn find(root: &Path, path: &Path) -> Result<Found, String> {
    let path = if path.is_relative() && !path.exists() { root.join(path) } else { path.to_path_buf() };
    // A made folder: its module inside.
    let (module, folder) = if path.is_dir() {
        let inside = ["element.wasm", "character.wasm", "area.wasm", BLUEPRINT].into_iter().map(|f| path.join(f)).find(|p| p.is_file());
        (inside.ok_or_else(|| format!("{}: no element.wasm, character.wasm, area.wasm or {BLUEPRINT} in it", path.display()))?, Some(path.clone()))
    } else {
        (path.clone(), None)
    };
    let bytes = std::fs::read(&module).map_err(|e| format!("{}: {e}", module.display()))?;
    let file = module.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let stem = file.trim_end_matches(".wasm").trim_end_matches(".json").to_string();
    let dir = module.parent().unwrap_or(Path::new(".")).to_path_buf();
    let dir_name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let parent_name = dir.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or_default().to_string();
    let made = folder.is_some() || ["element", "character", "area", "blueprint"].contains(&stem.as_str());
    let design = if file.ends_with(".json") { Some(Blueprint::parse(&bytes).map_err(|why| format!("{}: {why}", module.display()))?) } else { None };
    // Carried modules lie in `<kind>s/modules/<name>.wasm`, their source in `<kind>s/<name>/`.
    let (kind, name, source, pictures, prompt_dir) = if let Some(d) = &design {
        (Kind::Blueprint, d.name.clone(), dir.join(BLUEPRINT), pngs_in(&dir.join("pictures")), made.then(|| dir.clone()))
    } else if made {
        let kind = match stem.as_str() {
            "character" => Kind::Character,
            "area" => Kind::Area,
            _ => Kind::Element,
        };
        let source = dir.join(format!("{stem}.rs"));
        let mut pictures = pngs_in(&dir.join("pictures"));
        pictures.extend(pngs_in(&dir).into_iter().filter(|p| p.file_name().is_some_and(|n| n != "sketch.png")));
        (kind, dir_name.clone(), source, pictures, Some(dir.clone()))
    } else if dir_name == "modules" {
        let kind = match parent_name.as_str() {
            "characters" => Kind::Character,
            "areas" => Kind::Area,
            _ => Kind::Element,
        };
        let own = dir.parent().unwrap_or(Path::new(".")).join(&stem);
        let source = own.join(match kind {
            Kind::Character => "character.rs",
            Kind::Area => "area.rs",
            _ => "element.rs",
        });
        (kind, stem.clone(), source, pngs_in(&own), None)
    } else if plateau_engine::character::check_character(&bytes).is_ok() {
        (Kind::Character, stem.clone(), module.with_extension("rs"), Vec::new(), None)
    } else {
        (Kind::Element, stem.clone(), module.with_extension("rs"), Vec::new(), None)
    };
    let beside = source.parent().unwrap_or(Path::new(".")).to_path_buf();
    // A design is its own source.
    let source = if design.is_some() { None } else { std::fs::read_to_string(&source).ok() };
    let prompt = prompt_dir.as_ref().and_then(|d| std::fs::read_to_string(d.join("log.md")).ok()).and_then(|l| prompt_of(&l));
    let lineage = lineage_in(root, &beside)?;
    let tests = Tests::beside(&beside)?;
    // What was agreed that it does, before what its source says of itself.
    let agreed = Brief::load(&beside)?.map(|b| b.does);
    let said = design.map(|d| d.does).or(agreed).or_else(|| source.as_deref().map(doc_summary));
    let description = said.filter(|d| !d.is_empty()).unwrap_or_else(|| format!("{} {}", kind.name(), name));
    let carried = !made && dir_name == "modules";
    let imported_from = plateau_engine::modules::relative_to_root(&module.to_string_lossy(), root);
    Ok(Found {
        bytes,
        has_test_file: tests.is_some(),
        area_dir: (made && kind == Kind::Area).then_some(dir),
        intake: Intake {
            kind,
            stem,
            authored: Authored {
                name: name.clone(),
                description,
                tags: name_tags(&name),
                author: if carried { CARRIED_AUTHOR } else { LOCAL_AUTHOR }.to_string(),
                license: UNSPECIFIED.into(),
                reuse: Reuse::Remix,
                tests: tests.unwrap_or_default(),
            },
            lineage,
            source,
            pictures: read_pictures(&pictures),
            prompt,
            imported_from: Some(imported_from),
            toolchain: toolchain(root),
        },
    })
}

/// Judge the executable itself, with the same area inputs as `plateau check`. A design is counted out
/// and everything it builds with is looked for.
fn judge(root: &Path, found: &Found) -> Result<String, String> {
    let kind = found.intake.kind;
    let bytes = &found.bytes;
    let judged = match kind {
        Kind::Element => judge_element(bytes, Settings::default()),
        Kind::Character => judge_character(bytes),
        Kind::Area => {
            let dir = found.area_dir.as_deref();
            let sketch = dir.map(|d| d.join("sketch.png")).filter(|p| p.exists()).map(|p| Sketch::open(&p)).transpose()?;
            let neighbors = dir.map(crate::load_neighbors).transpose()?.unwrap_or_default();
            let land = dir.map(crate::load_land).transpose()?.flatten();
            crate::judge_on(bytes, sketch.as_ref(), &neighbors, land.as_ref(), Settings::default())
        }
        Kind::Blueprint => return crate::blueprint::whole(root, bytes).map(|(sha, designs)| designs.lines(&sha).unwrap_or_default().iter().map(|l| format!("{l}\n")).collect()),
    };
    let mut report = String::new();
    for (law, why) in &judged.broken {
        report += &format!("broke {law}: {why}\n");
    }
    for note in &judged.notes {
        report += &format!("note: {note}\n");
    }
    if judged.kept() {
        report.insert_str(0, &format!("kept every {} law ({:.1} s)\n", kind.name(), judged.seconds));
        Ok(report)
    } else {
        Err(report)
    }
}

/// The tests a thing made from the entry `parent` is held to: its `own`, and those of that.
pub(crate) fn held_by(gallery: &Gallery, parent: Option<&str>, own: Tests) -> Result<Tests, String> {
    match parent {
        Some(p) => {
            let parent = gallery.manifest(p).map_err(|_| format!("what it was made from ({}) is not in this Gallery: take that in first, for its tests", &p[..12]))?;
            revision::inherit(&parent.authored.name, &parent.authored.tests, own)
        }
        None => revision::inherit("nothing", &Tests::default(), own),
    }
}

fn held_to(gallery: &Gallery, found: &Found) -> Result<Tests, String> {
    held_by(gallery, found.intake.lineage.parent.as_deref(), found.intake.authored.tests.clone())
}

/// Runs the tests of `bytes` on `root`'s open ground: how they went, or, if one broke, `Err`.
fn tested(root: &Path, bytes: &[u8], kind: Kind, stem: &str, tests: &Tests) -> Result<String, String> {
    let tried = revision::try_tests(root, bytes, kind, stem, tests)?;
    let report = revision::told(&tried).iter().map(|l| format!("{l}\n")).collect();
    if tried.iter().any(|t| t.broke.is_some()) { Err(report) } else { Ok(report) }
}

/// Takes `found` into `gallery` if it keeps the laws it is judged by and its tests, those of what
/// it was made from among them. An existing entry keeps its tests on import.
pub fn take_in(root: &Path, gallery: &Gallery, found: Found) -> Result<(Manifest, bool), String> {
    publish(root, gallery, found, false)
}

fn publish(root: &Path, gallery: &Gallery, mut found: Found, update_tests: bool) -> Result<(Manifest, bool), String> {
    if update_tests && !found.has_test_file {
        return Err(format!("--update-tests needs an explicit {TESTS} beside the source"));
    }
    let name = found.intake.authored.name.clone();
    let refused = |what: &str, why: String| format!("{name} was not published: {what}\n{why}");
    judge(root, &found).map_err(|why| refused("it broke a law", why))?;
    let tests = held_to(gallery, &found)?;
    tested(root, &found.bytes, found.intake.kind, &found.intake.stem, &tests).map_err(|why| refused("it broke a test", why))?;
    found.intake.authored.tests = tests.clone();
    let lineage = found.intake.lineage.clone();
    let (m, new) = gallery.add(&found.bytes, found.intake).map_err(|e| format!("{e:#}"))?;
    if !update_tests || m.authored.tests == tests {
        return Ok((m, new));
    }
    if m.lineage != lineage {
        return Err("to update tests, use the same lineage as the published entry".into());
    }
    gallery.revise(&m.sha256, |a| a.tests = tests).map(|m| (m, new)).map_err(|e| format!("{e:#}"))
}

/// What `reference` (an entry, or a module or made folder not published yet) changes of what it was
/// made from, and how it does in its tests.
pub fn review(root: &Path, gallery: &Gallery, reference: &str) -> Result<String, String> {
    let words = |e: plateau_engine::Error| format!("{e:#}");
    let on_disk = [PathBuf::from(reference), root.join(reference)].into_iter().find(|p| p.exists());
    let (name, kind, stem, bytes, parent, tests) = match on_disk {
        Some(path) => {
            let found = find(root, &path)?;
            let tests = held_to(gallery, &found)?;
            let i = found.intake;
            (i.authored.name, i.kind, i.stem, found.bytes, i.lineage.parent, tests)
        }
        None => {
            let m = gallery.resolve(reference).map_err(words)?;
            let (_, bytes) = gallery.fetch(&m.sha256).ok_or_else(|| format!("entry {} is not whole", m.sha256))?;
            (m.authored.name.clone(), m.kind, m.stem().to_string(), bytes, m.lineage.parent, m.authored.tests)
        }
    };
    let mut out = match parent {
        None => format!("{name} was made from nothing in the Gallery\n"),
        Some(p) => {
            let was = gallery.manifest(&p).map_err(words)?;
            let (_, old) = gallery.fetch(&p).ok_or_else(|| format!("entry {p} is not whole"))?;
            let from = revision::facts(&old, was.kind, was.stem(), &was.authored.tests).map_err(words)?;
            let to = revision::facts(&bytes, kind, &stem, &tests).map_err(words)?;
            let changes = revision::changes(&from, &to, &tests);
            changes.iter().fold(format!("{name}, made from {} ({})\n", was.authored.name, &p[..12]), |out, c| out + &format!("{c}\n"))
        }
    };
    match tested(root, &bytes, kind, &stem, &tests) {
        Ok(report) => {
            out += &report;
            if tests.cases.is_empty() {
                out += &format!("it has no tests: put them in {TESTS} beside its source\n");
            }
            Ok(out)
        }
        Err(report) => Err(out + &report),
    }
}

/// Every module carried in or made in this repository.
pub fn everything(root: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for folder in ["elements/modules", "characters/modules", "areas/modules"] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(root.join(folder))
            .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "wasm")).collect())
            .unwrap_or_default();
        found.sort();
        paths.extend(found);
    }
    for (folder, file) in [("made/elements", "element.wasm"), ("made/characters", "character.wasm"), ("made", "area.wasm"), ("made/blueprints", BLUEPRINT)] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(root.join(folder))
            .map(|r| r.flatten().map(|e| e.path()).filter(|p| p.join(file).is_file()).collect())
            .unwrap_or_default();
        found.sort();
        paths.extend(found);
    }
    paths
}

/// `--flag VALUE`.
pub(crate) fn flag(args: &[String], name: &str) -> Result<Option<String>, String> {
    match args.iter().position(|a| a == name) {
        Some(i) => args.get(i + 1).cloned().map(Some).ok_or_else(|| format!("{name} needs a value")),
        None => Ok(None),
    }
}

/// The arguments that are neither flags nor their values.
pub(crate) fn plain(args: &[String], valued: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if valued.contains(&args[i].as_str()) {
            i += 2;
        } else if args[i].starts_with("--") {
            i += 1;
        } else {
            out.push(args[i].clone());
            i += 1;
        }
    }
    out
}

/// `NAME=VALUE` settings among `args`.
fn settings(args: &[String]) -> Result<Vec<(String, f32)>, String> {
    args.iter()
        .filter(|a| a.contains('=') && !a.starts_with("--"))
        .map(|a| {
            let (name, value) = a.split_once('=').unwrap_or_default();
            value.trim().parse::<f32>().map(|v| (name.trim().to_string(), v)).map_err(|e| format!("{a}: {e}"))
        })
        .collect()
}

pub(crate) fn point(s: &str) -> Result<[f32; 3], String> {
    let v: Vec<f32> = s.split(',').map(|c| c.trim().parse::<f32>().map_err(|e| format!("{s}: {e}"))).collect::<Result<_, _>>()?;
    <[f32; 3]>::try_from(v).map_err(|_| format!("{s}: expected X,Y,Z"))
}

/// Authored changes the flags ask for, over `a`.
fn authored_from<'a>(mut args: impl Iterator<Item = &'a String>, a: &mut Authored) -> Result<(), String> {
    let mut tags = Vec::new();
    while let Some(key) = args.next() {
        if !key.starts_with("--") {
            continue;
        }
        let value = args.next().filter(|v| !v.starts_with("--")).ok_or_else(|| format!("{key} needs a value"))?;
        match key.as_str() {
            "--name" => a.name = value.clone(),
            "--description" => a.description = value.clone(),
            "--tag" => tags.push(value.to_lowercase()),
            "--license" => a.license = value.clone(),
            "--reuse" => a.reuse = Reuse::from_name(value).ok_or_else(|| format!("--reuse {value}: expected remix or use"))?,
            "--author" => a.author = value.clone(),
            _ => return Err(format!("unknown metadata option {key}")),
        }
    }
    if !tags.is_empty() {
        a.tags = tags;
    }
    Ok(())
}

/// What an entry is, in words: its authored claims apart from what was observed.
pub fn describe(root: &Path, gallery: &Gallery, m: &Manifest) -> String {
    let a = &m.authored;
    let o = &m.observed;
    let mut s = format!("{} — {} {}{}\n", a.name, m.kind.name(), m.sha256, if m.experimental { " (experimental)" } else { "" });
    s += &format!("module     {} (revision {} of its metadata, {:?})\n", m.placed_path(), m.revision, m.visibility);
    s += &format!("contract   {}  toolchain {}\n", m.contract, m.toolchain);
    s += "\nThe author says\n";
    s += &format!("  {}\n  tags {}\n  by {}, license {}, reuse: {}\n", a.description, a.tags.join(", "), a.author, a.license, a.reuse.name());
    for c in &a.tests.cases {
        s += &format!("  test {:?}\n", c.name);
    }
    for c in &a.tests.changed {
        s += &format!("  changed the test {:?} it inherited: {}\n", c.name, c.why);
    }
    s += "\nObserved of its bytes\n";
    s += &format!("  calls itself {:?}\n  capabilities {}\n  fits {}\n", o.name, o.capabilities.join(", "), o.fits.join(", "));
    for p in &o.params {
        s += &format!("  param {:?}: {} to {}, initially {}\n", p.name, p.low, p.high, p.initial);
    }
    if !o.forms.is_empty() {
        s += &format!("  forms {}\n", o.forms.join(", "));
    }
    if !o.materials.is_empty() {
        s += &format!("  materials {}\n", o.materials.join(", "));
    }
    if let Some([lo, hi]) = o.bounds {
        s += &format!("  bounds {:.3?} to {:.3?} m\n", lo, hi);
    }
    if let Some(kg) = o.mass_kg {
        s += &format!("  mass {kg:.3} kg\n");
    }
    if o.capabilities.iter().any(|c| c == "grows")
        && let Some((_, bytes)) = gallery.fetch(&m.sha256)
        && let Ok(el) = CompiledElement::load(m.module.as_str(), &bytes, Limits::default())
        && let Some(b) = Bounds::if_planted(&el, PlacementTransform::new([0.0; 3], 0.0, 1.0), None)
    {
        s += &format!("  {} at scale one\n", b.told());
    }
    if !o.relations.is_empty() {
        s += &format!("  declares {}\n", o.relations.join(", "));
    }
    if m.kind == Kind::Blueprint {
        match Designs::of(root, &gallery.fetch(&m.sha256).map(|(_, b)| b).unwrap_or_default()) {
            Ok((sha, designs)) => {
                designs.lines(&sha).unwrap_or_default().iter().skip(1).for_each(|l| s += &format!("  {l}\n"));
                let modules = designs.modules();
                let called = |sha: &String| match designs.get(sha) {
                    Some(d) => d.name.clone(),
                    None => modules.iter().find(|(_, s)| s == sha).map_or(String::new(), |(m, _)| plateau_engine::compose::namespace_of(m).to_string()),
                };
                if !o.needs.is_empty() {
                    s += &format!("  needs {}\n", o.needs.iter().map(|n| format!("{} ({})", called(n), &n[..12])).collect::<Vec<_>>().join(", "));
                }
            }
            Err(why) => s += &format!("  it cannot be built: {why}\n"),
        }
    }
    if let Some(c) = &o.character {
        s += &format!(
            "  {:.3} m tall, {:.2} kg, walks {:.2} m/s, runs {:.2} m/s, carries {:.2} kg; abilities {}\n",
            c.height,
            c.mass,
            c.walk,
            c.run,
            c.strength,
            c.abilities.join(", ")
        );
    }
    s += "\nLineage\n";
    match &m.lineage.parent {
        Some(p) => {
            let parent = gallery.manifest(p).map(|pm| pm.authored.name).unwrap_or_else(|_| "not in this Gallery".into());
            s += &format!("  {} of {parent} ({p})\n", m.lineage.relation.name());
        }
        None => s += "  new\n",
    }
    if let Some(from) = &m.imported_from {
        s += &format!("  taken in from {from}\n");
    }
    s += &format!("  source {}\n", if m.source.is_some() { "kept (source.rs)" } else if m.kind == Kind::Blueprint { "itself" } else { "not kept: it cannot be remixed" });
    if !m.pictures.is_empty() {
        s += &format!("\nPictures\n  {}\n", m.pictures.iter().map(|p| gallery.entry_dir(&m.sha256).join(p).display().to_string()).collect::<Vec<_>>().join("\n  "));
    }
    let wrong = gallery.verify(&m.sha256);
    if !wrong.is_empty() {
        s += &format!("\nWrong with it\n  {}\n", wrong.join("\n  "));
    }
    let revisions = gallery.revisions(&m.sha256);
    if !revisions.is_empty() {
        s += &format!("\n{} earlier revision(s) of its metadata kept in revisions/\n", revisions.len());
    }
    s
}

/// Picture a disposable placement through the same two layers as a saved world.
/// The Gallery directory is the module root, including for a standalone Gallery.
fn preview_world(gallery: &Gallery, m: &Manifest, area: &Path, ground: [f32; 3], size: f32, params: Vec<f32>) -> plateau_engine::Result<OpenWorld> {
    let module = format!("{}/{}", m.sha256, m.module);
    let placed = PlacedElement {
        id: 1, module: module.clone(), seed: SEED, pos: ground, yaw: 0.0, rot: None, scale: 1.0,
        stamp_size: size, after_edits: 0, promoted: None, clips: Vec::new(), clip_limits: Vec::new(),
        local_edits: Vec::new(), part_edits: Vec::new(), author: None, params, locked: false,
    };
    let mut save = WorldSave::with_elements("", SEED, Vec::new(), vec![placed]);
    save.modules.push(SavedModule { path: module, sha256: m.sha256.clone() });
    OpenWorld::open(save, gallery.dir(), Some(area), size, Limits::default())
}

/// How wide a picture of a thing sees, in degrees. It is nine sixteenths as high.
const SEES: f32 = 50.0;

/// Someone `size` tall who looks along `-along` (a unit long) at the box from `lo` to `hi`, from so
/// far off that all of it is in the picture.
fn seen_whole((lo, hi): ([f32; 3], [f32; 3]), along: [f32; 3], size: f32) -> Camera {
    let at = [0, 1, 2].map(|k| 0.5 * (lo[k] + hi[k]));
    let radius = (0.5 * (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt()).max(1e-3);
    let far = 1.04 * radius / ((0.5 * SEES.to_radians()).tan() * 9.0 / 16.0).atan().sin();
    Camera { eye: [0, 1, 2].map(|k| at[k] + far * along[k]), at, fov: SEES, size }
}

/// Pictures of an element or a character at both sizes, kept with its entry. An element stands on
/// `area`'s ground at its middle, as it was made (at scale one): seen whole (`whole.png`), then from
/// a tiny's and a person's eyes (`tiny.png`, `person.png`), as each would come upon it. What grows
/// is seen whole once more, as it is after it was left alone in a puddle on `root`'s open ground
/// (`grown.png`).
pub fn preview(root: &Path, gallery: &Gallery, m: &Manifest, area: &Path) -> Result<Vec<String>, String> {
    if let Some(why) = m.refusal() {
        return Err(why);
    }
    let work = std::env::temp_dir().join(format!("plateau-preview-{}-{}", &m.sha256[..12], std::process::id()));
    std::fs::remove_dir_all(&work).ok();
    let mut pictures = Vec::new();
    match m.kind {
        Kind::Character => {
            let (_, bytes) = gallery.fetch(&m.sha256).ok_or_else(|| format!("entry {} is not whole", m.sha256))?;
            let out = work.join("look.png");
            crate::character_sheet(&bytes, &out, 160)?;
            pictures.push(("look.png".to_string(), std::fs::read(&out).map_err(|e| e.to_string())?));
        }
        Kind::Area => return Err("an area is pictured by `plateau check`, not here".into()),
        Kind::Blueprint => return Err("a blueprint is pictured where it is to be built: plateau blueprint preview REF --save WORLD.plateau --at X,Y,Z --pictures DIR".into()),
        Kind::Element => {
            let e = |e: plateau_engine::Error| format!("{e:#}");
            let area = &area.canonicalize().map_err(|e| format!("{}: {e}", area.display()))?;
            let [lo, hi] = m.observed.bounds.unwrap_or([[-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]]);
            let middle = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[1] + hi[1]), 0.5 * (lo[2] + hi[2])];
            let radius = 0.5 * ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
            let radius = if radius > 1e-3 { radius } else { 0.5 };
            // Seen whole by the size nearer its own, then from each size's own eyes, as it was made:
            // at scale one, standing at the area's middle.
            let overview = if radius < 0.2 { Size::Tiny } else { Size::Person };
            let (w, h) = (Settings::default().view_width, Settings::default().view_width * 9 / 16);
            let world = OpenWorld::bare(area, SEED, overview.height(), Limits::default()).map_err(e)?;
            let ground = {
                let mut region = world.solid().map_err(e)?;
                plateau_engine::body::look(&mut region, [0.0, 200.0, 0.0], [0.0, -1.0, 0.0], overview.height(), 400.0)
                    .map_err(e)?
                    .ok_or_else(|| format!("{}: no ground under its middle", area.display()))?
                    .map(|c| c as f32)
            };
            let at = |p: [f32; 3]| [ground[0] + p[0], ground[1] + p[1], ground[2] + p[2]];
            // All that is seen of it, or, of a landform, what it says it takes up.
            let whole = |world: &OpenWorld, size: Size| seen_whole(world.scene.seen_box(1).unwrap_or((at(lo), at(hi))), [0.55, 0.42, 0.72], size.height());
            let mut take = |file: &str, world: &OpenWorld, camera: &Camera| -> Result<(), String> {
                let pixels = picture(&|| world.solid(), camera, w, h).map_err(e)?;
                std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
                crate::write_png(&work.join(file), &pixels, w, h)?;
                pictures.push((file.to_string(), std::fs::read(work.join(file)).map_err(|e| e.to_string())?));
                Ok(())
            };
            let placed = preview_world(gallery, m, area, ground, overview.height(), Vec::new()).map_err(e)?;
            take("whole.png", &placed, &whole(&placed, overview))?;
            if m.observed.capabilities.iter().any(|c| c == "grows") {
                let (_, bytes) = gallery.fetch(&m.sha256).ok_or_else(|| format!("entry {} is not whole", m.sha256))?;
                let left = revision::leave(root, &bytes, m.stem(), &m.authored.tests, LEFT_ALONE)?;
                let grown = preview_world(gallery, m, area, ground, Size::Person.height(), left.grown.into_iter().collect()).map_err(e)?;
                take("grown.png", &grown, &whole(&grown, Size::Person))?;
            }
            for size in Size::ALL {
                let s = size.height();
                // A tiny viewer's usual distance can put the eye inside a hill.
                // Stand beyond its near edge, on the ground at that point.
                let far = (2.5 * radius).clamp(4.0 * s, 60.0 * s).max(hi[2] - middle[2] + 4.0 * s);
                let [x, y, z] = at([middle[0], 0.0, middle[2] + far]);
                let floor = plateau_engine::body::look(&mut world.solid().map_err(e)?, [x as f64, 200.0, z as f64], [0.0, -1.0, 0.0], s, 400.0)
                    .map_err(e)?.map_or(y, |p| p[1] as f32);
                let looks_at = at([middle[0], (0.5 * hi[1]).clamp(0.5 * s, far * 0.5), middle[2]]);
                take(&format!("{}.png", size.name()), &placed, &Camera { eye: [x, floor + 0.94 * s, z], at: looks_at, fov: SEES, size: s })?;
            }
        }
    }
    std::fs::remove_dir_all(&work).ok();
    let names = pictures.iter().map(|(n, _)| n.clone()).collect();
    gallery.set_pictures(&m.sha256, &pictures).map_err(|e| format!("{e:#}"))?;
    Ok(names)
}

/// Places `m` into the world saved at `save_path`, through the world's own `apply` (so it is
/// owned, checked against the rules and kept in its log), and saves it: the new element's ID, and how
/// far it may grow there, if it does.
pub fn place(root: &Path, m: &Manifest, save_path: &Path, tf: PlacementTransform, params: Vec<f32>, player: &str) -> Result<(u32, Option<String>), String> {
    if m.kind != Kind::Element {
        return Err(format!("{} is a {}: only an element is placed", m.authored.name, m.kind.name()));
    }
    if let Some(why) = m.refusal() {
        return Err(why);
    }
    let save = WorldSave::load(save_path).map_err(|e| format!("{}: {e:#}", save_path.display()))?;
    let size = SIZES[1].1;
    let (mut world, _) = World::open(save, None, root, Limits::default(), ModuleCheck::Strict, size).map_err(|e| format!("{}: {e:#}", save_path.display()))?;
    let mut body = Body::of_size(size);
    body.feet = tf.pos.map(f64::from);
    let action = Action::Place { module: m.placed_path(), pos: tf.pos, yaw: 0.0, rot: Some(tf.rot), scale: tf.scale, fitted: false, opening: None, seed: None, params };
    let id = match world.apply(Actor { id: player, body: &mut body }, action) {
        Outcome::Done(s) => s.added.first().copied().ok_or("placed, but nothing was added")?,
        other => return Err(format!("not placed: {other:?}")),
    };
    world.save(save_path).map_err(|e| format!("{}: {e:#}", save_path.display()))?;
    Ok((id, world.bounds(id).map(|b| b.told())))
}

/// `leave`: what comes of `reference` (an entry, or a module or made folder) left alone for `minutes`.
fn leave(root: &Path, gallery: &Gallery, reference: &str, minutes: f32) -> Result<String, String> {
    let on_disk = [PathBuf::from(reference), root.join(reference)].into_iter().find(|p| p.exists());
    let (name, kind, stem, bytes, tests) = match on_disk {
        Some(path) => {
            let i = find(root, &path)?;
            (i.intake.authored.name, i.intake.kind, i.intake.stem, i.bytes, i.intake.authored.tests)
        }
        None => {
            let m = gallery.resolve(reference).map_err(|e| format!("{e:#}"))?;
            let (_, bytes) = gallery.fetch(&m.sha256).ok_or_else(|| format!("entry {} is not whole", m.sha256))?;
            (m.authored.name.clone(), m.kind, m.stem().to_string(), bytes, m.authored.tests)
        }
    };
    if kind != Kind::Element {
        return Err(format!("{name} is a {}: only an element is left alone", kind.name()));
    }
    if !(0.0..=1440.0).contains(&minutes) {
        return Err("--minutes: from 0 to 1440, a day of the world's clock".into());
    }
    let left = revision::leave(root, &bytes, &stem, &tests, 60.0 * minutes)?;
    Ok(left.lines().iter().fold(format!("{name}\n"), |out, l| out + &format!("  {l}\n")))
}

/// What `upgrade` is asked to do.
pub struct Asked<'a> {
    pub save: &'a Path,
    /// Whose thing it is.
    pub player: &'a str,
    /// Their element, or `None` for the character they are.
    pub id: Option<u32>,
    /// What the new version is given; nothing: what the old one had, by name.
    pub params: Vec<f32>,
    /// Where to put pictures of the copy, as it is and as it was after its clock had run.
    pub pictures: Option<&'a Path>,
    /// Whether to make it, once shown.
    pub commit: bool,
}

/// Shows what upgrading one thing in a saved world to `m` would do: what the version changes, its
/// tests run, and what came of it on a copy of the world. Made and saved only if asked, and only if
/// nothing spoke against it: the save is otherwise not touched.
pub fn upgrade(root: &Path, m: &Manifest, asked: &Asked<'_>) -> Result<String, String> {
    if let Some(why) = m.refusal() {
        return Err(why);
    }
    let path = asked.save;
    let words = |e: plateau_engine::Error| format!("{}: {e:#}", path.display());
    let save = WorldSave::load(path).map_err(words)?;
    let person = SIZES[1].1;
    let (mut world, _) = World::open(save.clone(), None, root, Limits::default(), ModuleCheck::Strict, person).map_err(words)?;
    let (from, what, mut body) = match asked.id {
        Some(id) => {
            let pl = world.find(id).cloned().ok_or_else(|| format!("{} has no element {id}", path.display()))?;
            let from = world.catalog.sha256_of(&pl.module).ok_or_else(|| format!("{} is not loaded", pl.module))?.to_string();
            let mut body = Body::of_size(person);
            body.feet = pl.pos.map(f64::from);
            // Beside it, not in it.
            body.feet[2] += 3.0 * (pl.scale.max(1.0) + 1.0) as f64;
            (from, format!("{} (element {id})", world.element_name(id)), body)
        }
        None => {
            let c = world.active_character(asked.player).cloned().ok_or_else(|| format!("{} is no character in {}", asked.player, path.display()))?;
            let [x, z] = save.tiles.first().map_or([0.0; 2], |t| t.at.map(|g| 64.0 * g as f64 + 32.0));
            let mut body = Body::standing(&mut world.combined(), [x, 150.0, z], c.spec.body.height).map_err(words)?;
            body.apply_character(&c.spec);
            (c.sha256.clone(), c.spec.body.name.clone(), body)
        }
    };
    let mut pictures = Vec::new();
    let mut look = |copy: &mut World, after: bool| {
        if let (Some(dir), Some(id)) = (asked.pictures, asked.id) {
            pictures.push(picture_of(copy, id, dir, if after { "after.png" } else { "before.png" }));
        }
    };
    let shown = revision::propose(root, save, asked.player, body.clone(), asked.id, &from, m, &asked.params, &mut look)?;
    let mut out = format!("{what} to {} ({})\n", m.authored.name, &m.sha256[..12]);
    for line in shown.lines() {
        out += &format!("  {line}\n");
    }
    for p in pictures {
        out += &format!("  picture {}\n", p?);
    }
    if let Some(why) = shown.refusal() {
        return Err(format!("{out}{} was not changed: {why}", path.display()));
    }
    if !asked.commit {
        return Ok(format!("{out}nothing was changed: --commit makes it so\n"));
    }
    let up = shown.outlook?.upgrade;
    let action = Action::Upgrade { id: asked.id, module: m.placed_path(), from: up.from, to: up.to, params: up.params };
    match world.apply_settled(Actor { id: asked.player, body: &mut body }, action) {
        Outcome::Done(s) => out += &format!("{}\n", s.said.unwrap_or_default()),
        other => return Err(format!("{out}not upgraded: {other:?}")),
    }
    world.save(path).map_err(words)?;
    Ok(format!("{out}saved to {}\n", path.display()))
}

/// A picture of the element `id` as it stands in `world`, in `dir`: where it is.
fn picture_of(world: &mut World, id: u32, dir: &Path, file: &str) -> Result<String, String> {
    let e = |e: plateau_engine::Error| format!("{e:#}");
    let pl = world.find(id).cloned().ok_or("it is gone")?;
    let (w, h) = (Settings::default().view_width, Settings::default().view_width * 9 / 16);
    let copy = OpenWorld::open(world.to_save(), &world.root, None, SIZES[1].1, Limits::default()).map_err(e)?;
    let about = copy.scene.seen_box(id).unwrap_or((pl.pos.map(|c| c - 0.5 * pl.scale), pl.pos.map(|c| c + 0.5 * pl.scale)));
    let camera = seen_whole(about, [0.55, 0.25, 0.8], SIZES[1].1);
    let pixels = picture(&|| copy.solid(), &camera, w, h).map_err(e)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(file);
    crate::write_png(&path, &pixels, w, h)?;
    Ok(path.display().to_string())
}

/// Whether `name` can be a made folder's: nothing in it leads elsewhere.
pub(crate) fn named(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("a name is letters, digits, `-` and `_`, not {name:?}"));
    }
    Ok(())
}

/// The folder a remix of `m` called `name` is made in.
pub fn remix_dir(root: &Path, kind: Kind, name: &str) -> PathBuf {
    match kind {
        Kind::Character => root.join("made/characters").join(name),
        Kind::Element => root.join("made/elements").join(name),
        Kind::Area => root.join("made").join(name),
        Kind::Blueprint => root.join("made/blueprints").join(name),
    }
}

/// Starts a remix of `m` called `name`: its source in a new made folder, with a `lineage.json` that
/// `publish` reads. Refused if its author does not allow it, or its source was not kept.
pub fn remix(root: &Path, gallery: &Gallery, m: &Manifest, name: &str) -> Result<PathBuf, String> {
    if m.authored.reuse != Reuse::Remix {
        return Err(format!("{}'s author allows it to be used, not remixed (reuse: {})", m.authored.name, m.authored.reuse.name()));
    }
    let source = match (&m.source, m.kind) {
        (_, Kind::Blueprint) => &m.module,
        (Some(source), _) => source,
        (None, _) => return Err(format!("{} kept no source: it can be configured and placed, not remixed", m.authored.name)),
    };
    named(name)?;
    let dir = remix_dir(root, m.kind, name);
    if dir.exists() {
        return Err(format!("{} is there already", dir.display()));
    }
    let text = std::fs::read_to_string(gallery.entry_dir(&m.sha256).join(source)).map_err(|e| format!("{source}: {e}"))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let file = match m.kind {
        Kind::Character => "character.rs",
        Kind::Element => "element.rs",
        Kind::Area => "area.rs",
        Kind::Blueprint => BLUEPRINT,
    };
    std::fs::write(dir.join(file), text).map_err(|e| e.to_string())?;
    let lineage = Lineage { relation: Relation::Remix, parent: Some(m.sha256.clone()) };
    std::fs::write(dir.join(LINEAGE), serde_json::to_string_pretty(&lineage).unwrap_or_default() + "\n").map_err(|e| e.to_string())?;
    Ok(dir)
}

/// The entry of `kind` in `root`'s Gallery that answers `words` well enough to be offered in place
/// of making a new one, in words: it matches at least half of what is asked, and its name or tags
/// at least one word of it. `None` if nothing does.
pub fn best_offer(gallery: &Gallery, words: &str, kind: Kind) -> Option<plateau_engine::gallery::Hit> {
    let asked = plateau_engine::gallery::terms(words).len();
    let query = Query { words: words.to_string(), kind: Some(kind), ..Query::default() };
    gallery.search(&query).ok()?.into_iter().find(|hit| {
        let own = plateau_engine::gallery::words(&format!("{} {} {}", hit.row.name, hit.row.shown, hit.row.tags.join(" ")));
        hit.row.refused.is_none() && 2 * hit.matched.len() >= asked && hit.matched.iter().any(|m| own.iter().any(|w| plateau_engine::gallery::names(m, w)))
    })
}

/// `best_offer` in words, for `plateau make-element` and `make-character`.
pub fn offer(root: &Path, words: &str, kind: Kind) -> Option<String> {
    let gallery = Gallery::at(root);
    let hit = best_offer(&gallery, words, kind)?;
    let m = gallery.manifest(&hit.row.sha256).ok()?;
    let params = if m.observed.params.is_empty() {
        String::new()
    } else {
        format!("\n  its params: {}", m.observed.params.iter().map(|p| format!("{} {}..{} (now {})", p.name, p.low, p.high, p.initial)).collect::<Vec<_>>().join(", "))
    };
    let short = &m.sha256[..12];
    let use_it = match m.kind {
        Kind::Element => format!("plateau gallery place {short} --save WORLD.plateau --at X,Y,Z [NAME=VALUE …]"),
        Kind::Character => format!("cargo run --release -p plateau-play -- --character {}", m.placed_path()),
        Kind::Area => format!("cargo run --release -p plateau-play -- {}", m.placed_path()),
        Kind::Blueprint => format!("plateau blueprint preview {short} --save WORLD.plateau --at X,Y,Z"),
    };
    let mut out = format!(
        "The Gallery has {} ({short}, {}): {}{params}\n\
         use it as it is:  {use_it}\n\
         look first:       plateau gallery inspect {short}\n",
        m.authored.name, m.kind.name(), m.authored.description
    );
    if matches!(m.kind, Kind::Element | Kind::Character) {
        out += &format!("pictures:         plateau gallery preview {short}\n");
    }
    if m.authored.reuse == Reuse::Remix && (m.source.is_some() || m.kind == Kind::Blueprint) {
        out += &format!("change it:        plateau gallery remix {short} --name NEW\n");
        if matches!(m.kind, Kind::Element | Kind::Character) {
            out += &format!("have it changed:  plateau make-{} \"<what to change>\" --from {short} --name NEW\n", m.kind.name());
        }
    }
    out += "or make a new one anyway with --new\n";
    Some(out)
}

/// `plateau gallery ARGS…` under `root`: what to print.
pub fn run(root: &Path, args: &[String]) -> Result<String, String> {
    let gallery = Gallery::at(root);
    let e = |e: plateau_engine::Error| format!("{e:#}");
    let rest = args.get(1..).unwrap_or_default();
    let entry = |rest: &[String], valued: &[&str]| -> Result<Manifest, String> {
        let named = plain(rest, valued);
        let reference = named.first().ok_or("name the entry: its hash, its first six or more digits, or its name")?;
        gallery.resolve(reference).map_err(e)
    };
    match args.first().map(String::as_str) {
        Some("import") => {
            let paths: Vec<PathBuf> = if rest.iter().any(|a| a == "--all") { everything(root) } else { plain(rest, &[]).iter().map(PathBuf::from).collect() };
            if paths.is_empty() {
                return Err("import what? name modules or made folders, or --all".into());
            }
            let mut out = String::new();
            let mut waiting = Vec::new();
            for path in paths {
                match find(root, &path) {
                    Ok(found) => waiting.push((path, sha256_hex(&found.bytes), found)),
                    Err(why) => out += &format!("refused {}: {why}\n", path.display()),
                }
            }
            // What others here were made from first, so that its tests are known.
            while !waiting.is_empty() {
                let shas: Vec<String> = waiting.iter().map(|(_, sha, _)| sha.clone()).collect();
                let ready = waiting.iter().position(|(_, _, f)| f.intake.lineage.parent.as_ref().is_none_or(|p| !shas.contains(p)));
                let (path, _, found) = waiting.remove(ready.unwrap_or(0));
                match take_in(root, &gallery, found) {
                    Ok((m, new)) => out += &format!("{} {} {} ({})\n", if new { "added" } else { "had  " }, &m.sha256[..12], m.authored.name, m.kind.name()),
                    Err(why) => out += &format!("refused {}: {why}\n", path.display()),
                }
            }
            Ok(out)
        }
        Some("publish") => {
            let valued = ["--name", "--description", "--tag", "--license", "--reuse", "--author"];
            let path = plain(rest, &valued).first().cloned().ok_or("publish what? name a module or a made folder")?;
            let mut found = find(root, Path::new(&path))?;
            if found.intake.authored.author == CARRIED_AUTHOR {
                found.intake.authored.author = LOCAL_AUTHOR.into();
            }
            authored_from(rest.iter().filter(|a| *a != "--update-tests"), &mut found.intake.authored)?;
            let update_tests = rest.iter().any(|a| a == "--update-tests");
            let (m, new) = publish(root, &gallery, found, update_tests)?;
            Ok(format!("{} {} as {} (private to this machine)\n{}", if new { "published" } else if update_tests { "published tests for" } else { "already published" }, m.authored.name, m.sha256, m.placed_path()))
        }
        Some("search") => {
            let valued = ["--kind", "--capability", "--size", "--license"];
            let query = Query {
                words: plain(rest, &valued).join(" "),
                kind: flag(rest, "--kind")?.map(|k| Kind::from_name(&k).ok_or(format!("--kind {k}: expected element, character, area or blueprint"))).transpose()?,
                capability: flag(rest, "--capability")?,
                size: flag(rest, "--size")?,
                license: flag(rest, "--license")?,
            };
            let hits = gallery.search(&query).map_err(e)?;
            if hits.is_empty() {
                return Ok("nothing in the Gallery answers that\n".into());
            }
            Ok(hits
                .iter()
                .map(|h| {
                    format!(
                        "{}  {:<9} {:<20} {}{}\n",
                        &h.row.sha256[..12],
                        h.row.kind.name(),
                        h.row.name,
                        h.row.capabilities.join(","),
                        h.row.refused.as_ref().map_or(String::new(), |_| "  (needs rebuilding)".into())
                    )
                })
                .collect())
        }
        Some("inspect") => Ok(describe(root, &gallery, &entry(rest, &[])?)),
        Some("preview") => {
            let m = entry(rest, &["--area"])?;
            let area = flag(rest, "--area")?.map(PathBuf::from).unwrap_or_else(|| root.join("areas/modules/ground.wasm"));
            let names = preview(root, &gallery, &m, &area)?;
            Ok(format!("{} pictures of {} in {}\n  {}\n", names.len(), m.authored.name, gallery.entry_dir(&m.sha256).join("pictures").display(), names.join("\n  ")))
        }
        Some("configure") => {
            let m = entry(rest, &[])?;
            let params = configure(&m, &settings(rest)?).map_err(e)?;
            Ok(format!("{} given {:?}\n", m.authored.name, params))
        }
        Some("place") => {
            let valued = ["--save", "--at", "--yaw", "--scale", "--player"];
            let m = entry(rest, &valued)?;
            let save = flag(rest, "--save")?.ok_or("place it where? --save WORLD.plateau")?;
            let at = point(&flag(rest, "--at")?.ok_or("place it where? --at X,Y,Z")?)?;
            let yaw = flag(rest, "--yaw")?.map(|y| y.parse::<f32>().map_err(|e| format!("--yaw {y}: {e}"))).transpose()?.unwrap_or(0.0).to_radians();
            let scale = flag(rest, "--scale")?.map(|s| s.parse::<f32>().map_err(|e| format!("--scale {s}: {e}"))).transpose()?.unwrap_or(1.0);
            let player = flag(rest, "--player")?.unwrap_or_else(|| "local".into());
            let params = configure(&m, &settings(rest)?).map_err(e)?;
            let (id, bounds) = place(root, &m, Path::new(&save), PlacementTransform::new(at, yaw, scale), params, &player)?;
            let bounds = bounds.map_or(String::new(), |b| format!("  it {b}\n"));
            Ok(format!("placed {} ({}) as element {id} in {save}\n{bounds}", m.authored.name, &m.sha256[..12]))
        }
        Some("leave") => {
            let named = plain(rest, &["--minutes"]);
            let minutes = flag(rest, "--minutes")?.map(|m| m.parse::<f32>().map_err(|e| format!("--minutes {m}: {e}"))).transpose()?.unwrap_or(10.0);
            leave(root, &gallery, named.first().ok_or("leave what alone? name an entry, a module or a made folder")?, minutes)
        }
        Some("review") => {
            let named = plain(rest, &[]);
            review(root, &gallery, named.first().ok_or("review what? name an entry, a module or a made folder")?)
        }
        Some("upgrade") => {
            let valued = ["--save", "--element", "--player", "--pictures"];
            let m = entry(rest, &valued)?;
            let save = flag(rest, "--save")?.ok_or("upgrade it where? --save WORLD.plateau")?;
            let id = flag(rest, "--element")?.map(|i| i.trim_start_matches('#').parse::<u32>().map_err(|e| format!("--element {i}: {e}"))).transpose()?;
            if id.is_some() == rest.iter().any(|a| a == "--character") {
                return Err("upgrade what? --element ID, or --character for the character the player is".into());
            }
            let given = settings(rest)?;
            let params = if given.is_empty() { Vec::new() } else { configure(&m, &given).map_err(e)? };
            let player = flag(rest, "--player")?.unwrap_or_else(|| "local".into());
            let pictures = flag(rest, "--pictures")?.map(PathBuf::from);
            let commit = rest.iter().any(|a| a == "--commit");
            upgrade(root, &m, &Asked { save: Path::new(&save), player: &player, id, params, pictures: pictures.as_deref(), commit })
        }
        Some("remix") => {
            let m = entry(rest, &["--name"])?;
            let name = flag(rest, "--name")?.ok_or("--name NEW: what the remix is called")?;
            let dir = remix(root, &gallery, &m, &name)?;
            let check = match m.kind {
                Kind::Character => format!("plateau check-character {name}"),
                Kind::Element => format!("plateau check-element {name}"),
                Kind::Area => format!("plateau check {name}"),
                Kind::Blueprint => format!("plateau blueprint check {}", dir.display()),
            };
            let kept = match m.authored.tests.cases.len() {
                0 => String::new(),
                n => format!("it is held to the {n} tests of {}: another of the same name, or one left out, is named in {TESTS} with a reason\n", m.authored.name),
            };
            let dir = dir.display();
            Ok(format!("{} is ready to change in {dir}\nthen `{check}`, `plateau gallery review {dir}` and `plateau gallery publish {dir}`\n{kept}", m.authored.name))
        }
        Some("describe") => {
            let valued = ["--name", "--description", "--tag", "--license", "--reuse", "--author"];
            let m = entry(rest, &valued)?;
            let mut authored = m.authored;
            authored_from(rest.iter(), &mut authored)?;
            let revised = gallery.revise(&m.sha256, |a| *a = authored).map_err(e)?;
            Ok(format!("{} is at revision {} of its metadata; its module is still {}\n", revised.authored.name, revised.revision, revised.placed_path()))
        }
        Some("index") => {
            let index = gallery.rebuild_index().map_err(e)?;
            let mut out = format!("{} entries in {}\n", index.rows.len(), gallery.dir().display());
            for b in &index.broken {
                out += &format!("broken {}: {}\n", b.folder, b.why);
            }
            Ok(out)
        }
        Some("verify") => {
            let shas: Vec<String> = match plain(rest, &[]).first() {
                Some(r) => vec![gallery.resolve(r).map_err(e)?.sha256],
                None => gallery.entries().0.into_iter().map(|m| m.sha256).collect(),
            };
            let mut out = String::new();
            let mut bad = 0;
            for sha in &shas {
                let wrong = gallery.verify(sha);
                if !wrong.is_empty() {
                    bad += 1;
                    out += &format!("{}: {}\n", &sha[..12], wrong.join("; "));
                }
            }
            for b in gallery.entries().1 {
                bad += 1;
                out += &format!("broken {}: {}\n", b.folder, b.why);
            }
            out += &format!("{} entries checked, {bad} wrong\n", shas.len());
            if bad > 0 { Err(out) } else { Ok(out) }
        }
        _ => Err(USAGE.into()),
    }
}

pub const USAGE: &str = "plateau gallery import PATH… | --all\n\
     plateau gallery publish PATH [--update-tests] [--name N] [--description D] [--tag T …] [--license L] [--reuse remix|use] [--author A]\n\
     plateau gallery search [WORDS] [--kind element|character|area|blueprint] [--capability C] [--size tiny|person] [--license L]\n\
     plateau gallery inspect REF | preview REF [--area AREA] | configure REF [NAME=VALUE …]\n\
     plateau gallery place REF --save WORLD.plateau --at X,Y,Z [--yaw DEGREES] [--scale S] [NAME=VALUE …]\n\
     plateau gallery leave REF|PATH [--minutes N]: what it comes to left alone, and which limit stops it\n\
     plateau gallery review REF|PATH: what it changes of what it was made from, and its tests run\n\
     plateau gallery upgrade REF --save WORLD.plateau --element ID | --character [--player P] [NAME=VALUE …] [--pictures DIR] [--commit]\n\
     plateau gallery remix REF --name NEW | describe REF [--name …] [--tag …] … | index | verify [REF]\n\
     REF: an entry's hash, six or more of its first digits, or a name only one entry has";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hill_in_the_preview_has_a_surface_above_the_ground_at_both_sizes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let dir = std::env::temp_dir().join(format!("plateau-hill-preview-{}", std::process::id()));
        let gallery = Gallery::in_dir(&dir);
        let hill = find(root, &root.join("elements/modules/hill.wasm")).unwrap();
        let (m, _) = take_in(root, &gallery, hill).unwrap();
        let area = root.join("areas/modules/ground.wasm");
        let surface = |world: &OpenWorld, size| {
            plateau_engine::body::look(&mut world.solid().unwrap(), [0.0, 40.0, 0.0], [0.0, -1.0, 0.0], size, 80.0)
                .unwrap().unwrap()[1] as f32
        };
        let size = Size::Person.height();
        let ground = surface(&OpenWorld::bare(&area, SEED, size, Limits::default()).unwrap(), size);
        let preview = preview_world(&gallery, &m, &area, [0.0, ground, 0.0], size, Vec::new()).unwrap();
        for viewer in Size::ALL {
            assert!(surface(&preview, viewer.height()) > ground + 1.5, "{viewer:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn all_of_a_thing_is_in_its_picture() {
        let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
        for (lo, hi) in [([-0.1, 0.0, -0.1], [0.1, 7.0, 0.1]), ([-3.0, 0.0, -3.0], [3.0, 0.2, 3.0]), ([4.0, 5.0, 6.0], [5.0, 6.0, 7.0])] {
            for along in [[0.55, 0.42, 0.72], [0.55, 0.25, 0.8]] {
                let c = seen_whole((lo, hi), along, 1.7);
                let long = dot(along, along).sqrt();
                let ahead = along.map(|a| -a / long);
                let flat = (ahead[0] * ahead[0] + ahead[2] * ahead[2]).sqrt();
                let right = [-ahead[2] / flat, 0.0, ahead[0] / flat];
                let up = [right[1] * ahead[2] - right[2] * ahead[1], right[2] * ahead[0] - right[0] * ahead[2], right[0] * ahead[1] - right[1] * ahead[0]];
                let half = (0.5 * SEES.to_radians()).tan();
                for corner in 0..8 {
                    let p = [0, 1, 2].map(|k| if corner >> k & 1 == 0 { lo[k] } else { hi[k] } - c.eye[k]);
                    let deep = dot(p, ahead);
                    assert!(dot(p, right).abs() < deep * half && dot(p, up).abs() < deep * half * 9.0 / 16.0, "{lo:?} to {hi:?}, corner {corner}");
                }
            }
        }
    }

    /// An oak planted as an acorn is seen as the acorn it is, and as the tree it comes to.
    #[test]
    fn what_grows_is_pictured_as_it_is_once_it_has_grown() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let dir = std::env::temp_dir().join(format!("plateau-oak-preview-{}", std::process::id()));
        let gallery = Gallery::in_dir(&dir);
        let ground = root.join("areas/modules/ground.wasm");
        let seen = |name: &str| {
            let (m, _) = take_in(root, &gallery, find(root, &root.join(format!("elements/modules/{name}.wasm"))).unwrap()).unwrap();
            let names = preview(root, &gallery, &m, &ground).unwrap();
            assert!(names.iter().all(|n| gallery.entry_dir(&m.sha256).join("pictures").join(n).exists()), "{names:?}");
            names
        };
        assert_eq!(seen("growing-oak"), ["whole.png", "grown.png", "tiny.png", "person.png"]);
        assert_eq!(seen("pillar"), ["whole.png", "tiny.png", "person.png"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
