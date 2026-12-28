//! The local Gallery (ISLAND_PLAN.md, I4; WORLD_PLAN.md, phase X): what was made, kept by the hash
//! of its executable bytes so that it can be found, inspected, placed and remixed again.
//!
//! An entry is a folder `catalog/<sha256>/` under a world's root:
//!
//! - `<stem>.wasm`: the module. Its SHA-256 is the folder's name, and is checked on every read. Its
//!   file keeps the stem it was made under, so the relations it declares keep their names
//!   (`compose::namespace_of`). A blueprint (`blueprint`) is data and no module: `<stem>.json`.
//! - `manifest.json` (`Manifest`): what its author says of it (`Authored`, with the tests it is
//!   held to: `trial`) apart from what was observed of its bytes (`Observed`), its lineage, contract
//!   and visibility. Only the authored part is revised (`Gallery::revise`); each earlier revision is
//!   kept under `revisions/`. The bytes never change: a changed module is a new entry, and what was
//!   placed keeps the old one.
//! - `source.rs` when it is known, for building it again and for remixes; `pictures/`; and
//!   `private/`, the prompt it was made from, which is never indexed.
//!
//! `index.json` beside the entries is made from them alone (`Gallery::rebuild_index`): it may be
//! deleted at any time and nothing is lost. A folder whose bytes are not what it is named is left
//! where it is and reported as broken, never indexed and never loaded.
//!
//! A save names each module by a path and a hash (`modules`); when the path has gone or holds other
//! bytes, the entry with that hash is used (`modules::exact_bytes`), so a renamed folder does not
//! break a world, and the Gallery never offers a later revision in an entry's place.
//!
//! Entries are experimental (`Manifest::experimental`): one engine runs one contract, so an entry
//! built for another is refused with a rebuild message until a pinned engine can run it
//! (ISLAND_PLAN.md, "Contract and save changes").

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use wasmtime::{bail, format_err};

use crate::modules::sha256_hex;
use crate::trial::Tests;
use crate::{Limits, Region, Result, SIZES, Size};

/// The Gallery's folder under a world's root.
pub const DIR: &str = "catalog";
const MANIFEST: &str = "manifest.json";
const INDEX: &str = "index.json";
/// The manifest's and the index's format.
pub const FORMAT: u32 = 1;
/// The fewest hex digits a hash may be shortened to when an entry is named by it.
pub const SHORTEST_PREFIX: usize = 6;
/// The seed an entry is observed with, as it is judged (`plateau_make::SEED`).
const SEED: u64 = 1;

/// What an entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A standalone element (`plateau:region`), placed in a world.
    Element,
    /// A character (`plateau:character`), become.
    Character,
    /// An area (`plateau:region`), a tile of a world.
    Area,
    /// How something is built, step by step (`blueprint`).
    Blueprint,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Element => "element",
            Kind::Character => "character",
            Kind::Area => "area",
            Kind::Blueprint => "blueprint",
        }
    }

    /// What the file an entry of this kind is ends in.
    fn ending(self) -> &'static str {
        if self == Kind::Blueprint { ".json" } else { ".wasm" }
    }

    pub fn from_name(s: &str) -> Option<Kind> {
        [Kind::Element, Kind::Character, Kind::Area, Kind::Blueprint].into_iter().find(|k| k.name() == s)
    }
}

/// What others may do with an entry, besides using it as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reuse {
    /// Its source may be taken into a new entry (`Relation::Remix`).
    Remix,
    /// It may be placed and configured, not remixed.
    Use,
}

impl Reuse {
    pub fn name(self) -> &'static str {
        match self {
            Reuse::Remix => "remix",
            Reuse::Use => "use",
        }
    }

    pub fn from_name(s: &str) -> Option<Reuse> {
        [Reuse::Remix, Reuse::Use].into_iter().find(|r| r.name() == s)
    }
}

/// How an entry came from another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Relation {
    /// Made from nothing that is in the Gallery.
    New,
    /// Made from another's source, changed.
    Remix,
    /// A fix of another: offered to those who use it, never forced on them.
    Fix,
}

impl Relation {
    pub fn name(self) -> &'static str {
        match self {
            Relation::New => "new",
            Relation::Remix => "remix",
            Relation::Fix => "fix",
        }
    }

    pub fn from_name(s: &str) -> Option<Relation> {
        [Relation::New, Relation::Remix, Relation::Fix].into_iter().find(|r| r.name() == s)
    }
}

/// Where an entry came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lineage {
    pub relation: Relation,
    /// The entry it came from (its hash), for a remix or a fix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

impl Lineage {
    pub const NEW: Lineage = Lineage { relation: Relation::New, parent: None };
}

/// Who may find an entry. Only this machine's Gallery exists yet; a shared one comes with I7.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    /// Published to this machine's Gallery only.
    Private,
}

/// What an entry's author says of it. It may be revised; it grants nothing: a capability is what
/// was observed of the bytes (`Observed`), whatever a tag says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Authored {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub author: String,
    pub license: String,
    pub reuse: Reuse,
    /// The tests it is held to, those of what it was made from among them (`revision::inherit`).
    #[serde(default, skip_serializing_if = "Tests::is_empty")]
    pub tests: Tests,
}

/// A parameter a placement may be given: its name, range and initial value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    pub low: f32,
    pub high: f32,
    pub initial: f32,
}

/// What a character module is, as it says at its default params.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterFacts {
    pub height: f32,
    pub mass: f32,
    pub walk: f32,
    pub run: f32,
    pub strength: f32,
    pub abilities: Vec<String>,
}

/// What was observed of an entry's bytes by this engine, with the seed it is judged with and its
/// default params: made again from the module alone (`observe`), so a manifest edited by hand is
/// found out (`Gallery::verify`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Observed {
    /// What the module calls itself.
    pub name: String,
    /// What it offers or does, each a plain word: `seat`, `control`, `climb`, `light`, `grows`,
    /// `lifecycle`, `use`, `carvable`, `opens`, `solid`, `moves`, `relations`, and a character's
    /// abilities.
    pub capabilities: Vec<String>,
    /// The sizes it is for (`Size::name`).
    pub fits: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Param>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<String>,
    /// Its bounds in its own metres, at scale one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[[f32; 3]; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_kg: Option<f32>,
    /// The kinds of relation it declares (`rope/tether`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<String>,
    /// What a blueprint cannot be built without: the hashes of the modules it sets down and of the
    /// blueprints it builds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<CharacterFacts>,
}

/// An entry's manifest (`catalog/<sha256>/manifest.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub sha256: String,
    pub kind: Kind,
    /// The module's file in the entry's folder.
    pub module: String,
    /// The contract it was checked against (`check::HOST`, `character::HOST`).
    pub contract: String,
    /// The compiler the engine and modules are built with when it entered (`rust-toolchain.toml`).
    pub toolchain: String,
    /// Kept until a pinned engine can run it under a later contract (ISLAND_PLAN.md).
    pub experimental: bool,
    pub visibility: Visibility,
    /// Which revision of its authored metadata this is, from 1.
    pub revision: u32,
    pub authored: Authored,
    pub observed: Observed,
    pub lineage: Lineage,
    /// Its source's file in the entry's folder, if it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    /// Where it was taken from, as it was then named under the root: a note, never looked up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_from: Option<String>,
    /// Why this engine cannot run its bytes, whatever contract it names: looked at whenever the
    /// manifest is read, never kept.
    #[serde(skip)]
    pub unfit: Option<String>,
}

impl Manifest {
    /// The path a world names it by, under its root: `catalog/<sha256>/<stem>.wasm`.
    pub fn placed_path(&self) -> String {
        format!("{DIR}/{}/{}", self.sha256, self.module)
    }

    /// The name its module's file was made under.
    pub fn stem(&self) -> &str {
        self.module.trim_end_matches(self.kind.ending())
    }

    /// The contract this engine runs for its kind.
    pub fn current_contract(kind: Kind) -> &'static str {
        match kind {
            Kind::Character => crate::character::HOST,
            Kind::Element | Kind::Area => crate::check::HOST,
            Kind::Blueprint => crate::blueprint::CONTRACT,
        }
    }

    /// Why this engine cannot run it, if it cannot: built for another contract, or with one of the
    /// same number that was another then.
    pub fn refusal(&self) -> Option<String> {
        let now = Manifest::current_contract(self.kind);
        let why = if self.contract != now {
            format!("was built for {}, and this engine runs {now}", self.contract)
        } else {
            format!("is not a module this engine runs ({})", self.unfit.as_ref()?)
        };
        Some(format!("{} ({}) {why}: build it again from its source and publish the new entry", self.authored.name, &self.sha256[..12]))
    }
}

/// What a new entry is given besides its bytes.
#[derive(Clone, Debug)]
pub struct Intake {
    pub kind: Kind,
    /// The module's file stem, kept (`rope` for `rope.wasm`).
    pub stem: String,
    pub authored: Authored,
    pub lineage: Lineage,
    pub source: Option<String>,
    /// Pictures, each its file name and bytes.
    pub pictures: Vec<(String, Vec<u8>)>,
    /// The prompt it was made from: kept private.
    pub prompt: Option<String>,
    pub imported_from: Option<String>,
    pub toolchain: String,
}

/// One entry as the index has it: what is searched and shown in a list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub sha256: String,
    pub kind: Kind,
    pub name: String,
    /// What the thing calls itself, which is what a window shows (`Observed::name`).
    pub shown: String,
    pub description: String,
    pub tags: Vec<String>,
    pub capabilities: Vec<String>,
    pub fits: Vec<String>,
    pub params: Vec<String>,
    pub materials: Vec<String>,
    pub license: String,
    pub reuse: Reuse,
    pub relation: Relation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub revision: u32,
    pub experimental: bool,
    /// Why this engine cannot run it (`Manifest::refusal`), if it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// The path a world names it by (`Manifest::placed_path`).
    pub module: String,
    pub has_source: bool,
}

impl Row {
    fn of(m: &Manifest) -> Row {
        Row {
            sha256: m.sha256.clone(),
            kind: m.kind,
            name: m.authored.name.clone(),
            shown: m.observed.name.clone(),
            description: m.authored.description.clone(),
            tags: m.authored.tags.clone(),
            capabilities: m.observed.capabilities.clone(),
            fits: m.observed.fits.clone(),
            params: m.observed.params.iter().map(|p| p.name.clone()).collect(),
            materials: m.observed.materials.clone(),
            license: m.authored.license.clone(),
            reuse: m.authored.reuse,
            relation: m.lineage.relation,
            parent: m.lineage.parent.clone(),
            revision: m.revision,
            experimental: m.experimental,
            refused: m.refusal(),
            module: m.placed_path(),
            has_source: m.source.is_some(),
        }
    }
}

/// A folder in the Gallery that is not a usable entry, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Broken {
    pub folder: String,
    pub why: String,
}

/// The index (`catalog/index.json`), made from the entries alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub format: u32,
    pub rows: Vec<Row>,
    #[serde(default)]
    pub broken: Vec<Broken>,
}

/// A search of the Gallery: words, and what an entry must be.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub words: String,
    pub kind: Option<Kind>,
    /// An observed capability it must have (`Observed::capabilities`).
    pub capability: Option<String>,
    /// A size it must be for (`Size::name`).
    pub size: Option<String>,
    pub license: Option<String>,
}

/// An entry found, how well it matched, and which of the words it matched.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub row: Row,
    pub score: u32,
    pub matched: Vec<String>,
}

/// Words that say nothing of what is wanted.
const STOP: [&str; 20] =
    ["a", "an", "the", "of", "for", "with", "that", "and", "to", "in", "on", "it", "its", "is", "be", "can", "which", "by", "at", "or"];

/// The words of `text`, lower-cased, without the empty ones.
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

/// The words of `text` a search looks for: those that say what is wanted.
pub fn terms(text: &str) -> Vec<String> {
    words(text).into_iter().filter(|w| !STOP.contains(&w.as_str())).collect()
}

/// Whether `term` names `word`: its beginning, or (both four letters or more) the word with an
/// ending added (`lights` for `light`, `wooden` for `wood`).
pub fn names(term: &str, word: &str) -> bool {
    word.starts_with(term) || (term.len() >= 4 && word.len() >= 4 && term.starts_with(word) && term.len() - word.len() <= 3)
}

impl Query {
    pub fn words(words: &str) -> Query {
        Query { words: words.to_string(), ..Query::default() }
    }

    /// How well `row` answers it: `None` if it is not what is asked for.
    pub fn score(&self, row: &Row) -> Option<Hit> {
        if self.kind.is_some_and(|k| k != row.kind)
            || self.capability.as_ref().is_some_and(|c| !row.capabilities.iter().any(|have| have == c))
            || self.size.as_ref().is_some_and(|s| !row.fits.iter().any(|f| f == s))
            || self.license.as_ref().is_some_and(|l| !row.license.eq_ignore_ascii_case(l))
        {
            return None;
        }
        let terms = terms(&self.words);
        if terms.is_empty() {
            return Some(Hit { row: row.clone(), score: 0, matched: Vec::new() });
        }
        let fields: [(u32, Vec<String>); 6] = [
            (8, words(&row.name).into_iter().chain(words(&row.shown)).collect()),
            (6, row.tags.iter().flat_map(|t| words(t)).collect()),
            (5, row.capabilities.iter().flat_map(|c| words(c)).chain([row.kind.name().to_string()]).collect()),
            (2, row.description.split_whitespace().flat_map(words).collect()),
            (2, row.params.iter().flat_map(|p| words(p)).collect()),
            (1, row.materials.clone()),
        ];
        let mut score = 0;
        let mut matched = Vec::new();
        for term in &terms {
            let best = fields.iter().filter(|(_, ws)| ws.iter().any(|w| names(term, w))).map(|(weight, _)| *weight).max();
            if let Some(weight) = best {
                score += weight;
                matched.push(term.clone());
            }
        }
        (!matched.is_empty()).then(|| Hit { row: row.clone(), score, matched })
    }

    /// Those of `rows` that answer it, best first: what answers every word comes before what
    /// answers only some of them, however well, and what this engine refuses after all it runs.
    pub fn rank(&self, rows: &[Row]) -> Vec<Hit> {
        let asked = terms(&self.words).len();
        let mut hits: Vec<Hit> = rows.iter().filter_map(|r| self.score(r)).collect();
        let lacks = |h: &Hit| h.matched.len() < asked;
        // Of two that answer it as well, the one called that and nothing else.
        let called = |h: &Hit| words(&h.row.name).len();
        hits.sort_by(|a, b| {
            (a.row.refused.is_some().cmp(&b.row.refused.is_some()))
                .then(lacks(a).cmp(&lacks(b)))
                .then(b.score.cmp(&a.score))
                .then(b.matched.len().cmp(&a.matched.len()))
                .then(called(a).cmp(&called(b)))
                .then(a.row.name.cmp(&b.row.name))
        });
        hits
    }
}

/// The Gallery of a world's root, or of any folder.
#[derive(Clone, Debug)]
pub struct Gallery {
    dir: PathBuf,
}

/// Whether `s` is a whole SHA-256 in lowercase hex.
pub fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text = std::fs::read_to_string(path).map_err(|e| format_err!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format_err!("{}: {e}", path.display()))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| format_err!("{e}"))?;
    // Written whole beside it, then moved over it: a reader sees the old or the new, never half.
    let part = path.with_extension("json.part");
    std::fs::write(&part, text + "\n").map_err(|e| format_err!("{}: {e}", part.display()))?;
    std::fs::rename(&part, path).map_err(|e| format_err!("{}: {e}", path.display()))
}

/// A plain file name for something kept in an entry: no folders, nothing hidden.
fn plain_file(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && name.len() <= 100 && name.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c))
}

impl Gallery {
    /// The Gallery under a world's `root` (`root/catalog`).
    pub fn at(root: &Path) -> Gallery {
        Gallery { dir: root.join(DIR) }
    }

    /// The Gallery in `dir` itself.
    pub fn in_dir(dir: impl Into<PathBuf>) -> Gallery {
        Gallery { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// An entry's folder.
    pub fn entry_dir(&self, sha256: &str) -> PathBuf {
        self.dir.join(sha256)
    }

    /// An entry's manifest.
    pub fn manifest(&self, sha256: &str) -> Result<Manifest> {
        if !is_sha256(sha256) {
            bail!("{sha256:?} is not a SHA-256");
        }
        let mut m: Manifest = read_json(&self.entry_dir(sha256).join(MANIFEST))?;
        if m.format != FORMAT {
            bail!("entry {sha256}: manifest format {} (this engine reads {FORMAT})", m.format);
        }
        if m.sha256 != sha256 {
            bail!("entry {sha256}: its manifest names {}", m.sha256);
        }
        if !plain_file(&m.module) || !m.module.ends_with(m.kind.ending()) {
            bail!("entry {sha256}: its module is named {:?}", m.module);
        }
        // Bytes that are missing or not its own are told by `read_module`.
        m.unfit = self.read_module(&m).and_then(|(_, bytes)| unfit(m.kind, &bytes));
        Ok(m)
    }

    /// The bytes of the entry with this hash and where they lie, if it has them, whole. They are
    /// hashed again on every read: what lies there under another hash is not used.
    pub fn fetch(&self, sha256: &str) -> Option<(PathBuf, Vec<u8>)> {
        let m = self.manifest(sha256).ok()?;
        self.read_module(&m)
    }

    fn read_module(&self, m: &Manifest) -> Option<(PathBuf, Vec<u8>)> {
        let path = self.entry_dir(&m.sha256).join(&m.module);
        let bytes = std::fs::read(&path).ok()?;
        (sha256_hex(&bytes) == m.sha256).then_some((path, bytes))
    }

    pub fn has(&self, sha256: &str) -> bool {
        self.fetch(sha256).is_some()
    }

    /// Keeps the design `text` (`Blueprint::to_json`) by `author`, read from `from`, made from the entry
    /// `parent`, if that is given and its author lets it be. If it is there already, it is as it was.
    pub fn add_design(&self, text: &str, author: &str, from: Option<String>, parent: Option<&str>) -> std::result::Result<Manifest, String> {
        let design = crate::blueprint::Blueprint::parse(text.as_bytes())?;
        if let Some(m) = parent.and_then(|p| self.manifest(p).ok())
            && m.authored.reuse != Reuse::Remix
        {
            return Err(format!("{}'s author allows it to be used, not changed", m.authored.name));
        }
        let lineage = parent.map_or(Lineage::NEW, |p| Lineage { relation: Relation::Remix, parent: Some(p.to_string()) });
        let authored = Authored { name: design.name, description: design.does, tags: vec![], author: author.into(), license: "unspecified".into(), reuse: Reuse::Remix, tests: Tests::default() };
        let intake = Intake { kind: Kind::Blueprint, stem: "blueprint".into(), authored, lineage, source: None, pictures: vec![], prompt: None, imported_from: from, toolchain: "none".into() };
        self.add(text.as_bytes(), intake).map(|(m, _)| m).map_err(|e| format!("{e:#}"))
    }

    /// Keeps `bytes` as an entry, observed (`observe`) and checked against this engine's contract.
    /// If the entry is there already it is kept as it is, and `false` says so.
    pub fn add(&self, bytes: &[u8], intake: Intake) -> Result<(Manifest, bool)> {
        let sha256 = sha256_hex(bytes);
        if let Ok(m) = self.manifest(&sha256)
            && self.fetch(&sha256).is_some()
        {
            return Ok((m, false));
        }
        if !plain_file(&intake.stem) || intake.stem.contains('.') {
            bail!("a module's stem must be a plain name, not {:?}", intake.stem);
        }
        check_authored(&intake.authored, intake.kind)?;
        if let Some(parent) = &intake.lineage.parent {
            if !is_sha256(parent) {
                bail!("its parent must be named by its whole hash, not {parent:?}");
            }
            if parent == &sha256 {
                bail!("an entry cannot come from itself");
            }
        }
        if intake.lineage.relation != Relation::New && intake.lineage.parent.is_none() {
            bail!("a {} names the entry it came from", intake.lineage.relation.name());
        }
        let observed = observe(bytes, intake.kind, &intake.stem)?;
        let dir = self.entry_dir(&sha256);
        // Laid out beside it and moved into place whole.
        let part = self.dir.join(format!(".{sha256}.part"));
        std::fs::remove_dir_all(&part).ok();
        std::fs::create_dir_all(part.join("pictures")).map_err(|e| format_err!("{}: {e}", part.display()))?;
        let module = format!("{}{}", intake.stem, intake.kind.ending());
        let write = |name: &Path, data: &[u8]| std::fs::write(part.join(name), data).map_err(|e| format_err!("{}: {e}", name.display()));
        write(Path::new(&module), bytes)?;
        let source = match &intake.source {
            Some(text) => {
                write(Path::new("source.rs"), text.as_bytes())?;
                Some("source.rs".to_string())
            }
            None => None,
        };
        let mut pictures = Vec::new();
        for (name, data) in &intake.pictures {
            if !plain_file(name) || !name.ends_with(".png") {
                bail!("a picture must be a plain `.png` name, not {name:?}");
            }
            write(&Path::new("pictures").join(name), data)?;
            pictures.push(format!("pictures/{name}"));
        }
        if let Some(prompt) = &intake.prompt {
            std::fs::create_dir_all(part.join("private")).map_err(|e| format_err!("{e}"))?;
            write(Path::new("private/prompt.md"), prompt.as_bytes())?;
        }
        let manifest = Manifest {
            format: FORMAT,
            sha256: sha256.clone(),
            kind: intake.kind,
            module,
            contract: Manifest::current_contract(intake.kind).to_string(),
            toolchain: intake.toolchain,
            experimental: true,
            visibility: Visibility::Private,
            revision: 1,
            authored: intake.authored,
            observed,
            lineage: intake.lineage,
            source,
            pictures,
            imported_from: intake.imported_from,
            unfit: None,
        };
        write_json(&part.join(MANIFEST), &manifest)?;
        if dir.exists() {
            // A folder by this name that is not a whole entry (its bytes gone or others): kept aside.
            let aside = self.dir.join(format!(".{sha256}.broken-{}", std::process::id()));
            std::fs::rename(&dir, &aside).map_err(|e| format_err!("{}: {e}", dir.display()))?;
        }
        std::fs::rename(&part, &dir).map_err(|e| format_err!("{}: {e}", dir.display()))?;
        self.rebuild_index()?;
        Ok((manifest, true))
    }

    /// A new revision of an entry's authored metadata; the one before is kept in `revisions/`.
    /// What was observed, its lineage and its bytes are not changed.
    pub fn revise(&self, sha256: &str, change: impl FnOnce(&mut Authored)) -> Result<Manifest> {
        let mut m = self.manifest(sha256)?;
        if self.fetch(sha256).is_none() {
            bail!("entry {sha256}: its module is not whole");
        }
        let mut authored = m.authored.clone();
        change(&mut authored);
        check_authored(&authored, m.kind)?;
        if authored == m.authored {
            return Ok(m);
        }
        let dir = self.entry_dir(sha256);
        let kept = dir.join("revisions");
        std::fs::create_dir_all(&kept).map_err(|e| format_err!("{}: {e}", kept.display()))?;
        write_json(&kept.join(format!("{}.json", m.revision)), &m)?;
        m.authored = authored;
        m.revision += 1;
        write_json(&dir.join(MANIFEST), &m)?;
        self.rebuild_index()?;
        Ok(m)
    }

    /// Keeps `pictures` (each its `.png` name and bytes) with an entry, in place of those it had.
    /// Pictures are made from its bytes and say nothing its author claims, so its metadata's
    /// revision stays.
    pub fn set_pictures(&self, sha256: &str, pictures: &[(String, Vec<u8>)]) -> Result<Manifest> {
        let mut m = self.manifest(sha256)?;
        let dir = self.entry_dir(sha256).join("pictures");
        if let Some((name, _)) = pictures.iter().find(|(n, _)| !plain_file(n) || !n.ends_with(".png")) {
            bail!("a picture must be a plain `.png` name, not {name:?}");
        }
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).map_err(|e| format_err!("{}: {e}", dir.display()))?;
        for (name, data) in pictures {
            std::fs::write(dir.join(name), data).map_err(|e| format_err!("{name}: {e}"))?;
        }
        m.pictures = pictures.iter().map(|(n, _)| format!("pictures/{n}")).collect();
        write_json(&self.entry_dir(sha256).join(MANIFEST), &m)?;
        Ok(m)
    }

    /// The earlier revisions of an entry's manifest, oldest first.
    pub fn revisions(&self, sha256: &str) -> Vec<Manifest> {
        let mut found: Vec<Manifest> = (1..)
            .map_while(|n| read_json::<Manifest>(&self.entry_dir(sha256).join("revisions").join(format!("{n}.json"))).ok())
            .collect();
        found.retain(|m| m.sha256 == sha256);
        found
    }

    /// Every entry, and every folder that is not one, in the order of their hashes.
    pub fn entries(&self) -> (Vec<Manifest>, Vec<Broken>) {
        let mut entries = Vec::new();
        let mut broken = Vec::new();
        let Ok(read) = std::fs::read_dir(&self.dir) else { return (entries, broken) };
        let mut names: Vec<String> = read.flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).collect();
        names.sort();
        for name in names {
            if name.starts_with('.') {
                continue;
            }
            let why = if !is_sha256(&name) {
                Some("its name is not a SHA-256".to_string())
            } else {
                match self.manifest(&name) {
                    Err(e) => Some(format!("{e:#}")),
                    Ok(m) if self.read_module(&m).is_none() => Some(format!("its module {} is missing or is not the bytes it is named by", m.module)),
                    Ok(m) => {
                        entries.push(m);
                        None
                    }
                }
            };
            if let Some(why) = why {
                broken.push(Broken { folder: name, why });
            }
        }
        (entries, broken)
    }

    fn current_index(&self) -> Index {
        let (entries, broken) = self.entries();
        let mut rows: Vec<Row> = entries.iter().map(Row::of).collect();
        rows.sort_by(|a, b| (a.kind, &a.name, &a.sha256).cmp(&(b.kind, &b.name, &b.sha256)));
        Index { format: FORMAT, rows, broken }
    }

    fn write_index(&self, index: Index) -> Result<Index> {
        if self.dir.exists() {
            write_json(&self.dir.join(INDEX), &index)?;
        }
        Ok(index)
    }

    /// Makes the index again from the entries alone, and writes it.
    pub fn rebuild_index(&self) -> Result<Index> {
        self.write_index(self.current_index())
    }

    /// Checking the bytes already requires each manifest. Compare the entire row too,
    /// including metadata, the current contract and any previously broken entries.
    pub fn index(&self) -> Result<Index> {
        let current = self.current_index();
        if read_json::<Index>(&self.dir.join(INDEX)).is_ok_and(|saved| saved == current) {
            return Ok(current);
        }
        self.write_index(current)
    }

    /// The entry `reference` names: its whole hash, at least `SHORTEST_PREFIX` digits of it, or
    /// its name, if only one entry has it. A name means the one this engine can run: an entry it
    /// refuses goes by its name only while no other has it, and by its hash always.
    pub fn resolve(&self, reference: &str) -> Result<Manifest> {
        if is_sha256(reference) {
            return self.manifest(reference).map_err(|e| format_err!("no Gallery entry {reference} in {}: {e:#}", self.dir.display()));
        }
        let index = self.index()?;
        let lower = reference.to_lowercase();
        let by_hash = lower.len() >= SHORTEST_PREFIX && lower.bytes().all(|b| b.is_ascii_hexdigit());
        let found: Vec<&Row> = index
            .rows
            .iter()
            .filter(|r| if by_hash { r.sha256.starts_with(&lower) } else { r.name.to_lowercase() == lower })
            .collect();
        let usable: Vec<&Row> = found.iter().copied().filter(|r| r.refused.is_none()).collect();
        let found = if by_hash || usable.is_empty() { found } else { usable };
        match found.as_slice() {
            [one] => self.manifest(&one.sha256),
            [] => bail!("no Gallery entry is named {reference:?} in {}", self.dir.display()),
            many => bail!(
                "{} Gallery entries answer to {reference:?}: name one by its hash ({})",
                many.len(),
                many.iter().map(|r| format!("{}{}", &r.sha256[..12], if r.refused.is_some() { ", needs rebuilding" } else { "" })).collect::<Vec<_>>().join("; ")
            ),
        }
    }

    /// The entries that answer `query`, best first.
    pub fn search(&self, query: &Query) -> Result<Vec<Hit>> {
        Ok(query.rank(&self.index()?.rows))
    }

    /// The entries made from the entry `sha256`, or from one made from it, and which this engine
    /// runs: nearest first, then by name. What a thing made of it may be upgraded to.
    pub fn descendants(&self, sha256: &str) -> Vec<Manifest> {
        let (mut rest, _) = self.entries();
        let mut found: Vec<Manifest> = Vec::new();
        let mut from = vec![sha256.to_string()];
        while !from.is_empty() {
            let (mut next, others): (Vec<_>, Vec<_>) =
                rest.into_iter().partition(|m| m.sha256 != sha256 && m.lineage.parent.as_ref().is_some_and(|p| from.contains(p)));
            rest = others;
            next.sort_by(|a, b| (&a.authored.name, &a.sha256).cmp(&(&b.authored.name, &b.sha256)));
            from = next.iter().map(|m| m.sha256.clone()).collect();
            found.extend(next);
        }
        found.retain(|m| m.refusal().is_none());
        found
    }

    /// What is wrong with an entry, if anything: bytes not the hash, a manifest not its own, what
    /// it claims to have observed not what its bytes show, or a contract this engine does not run.
    pub fn verify(&self, sha256: &str) -> Vec<String> {
        let mut wrong = Vec::new();
        let m = match self.manifest(sha256) {
            Ok(m) => m,
            Err(e) => return vec![format!("{e:#}")],
        };
        let Some((_, bytes)) = self.fetch(sha256) else {
            return vec![format!("its module {} is missing or is not the bytes it is named by", m.module)];
        };
        if let Some(why) = m.refusal() {
            wrong.push(why);
            return wrong;
        }
        match observe(&bytes, m.kind, m.stem()) {
            Ok(seen) if seen != m.observed => wrong.push(format!(
                "its manifest claims what its bytes do not show (observed {}, claimed {})",
                serde_json::to_string(&seen).unwrap_or_default(),
                serde_json::to_string(&m.observed).unwrap_or_default()
            )),
            Ok(_) => {}
            Err(e) => wrong.push(format!("its bytes cannot be run as a {}: {e:#}", m.kind.name())),
        }
        if m.kind == Kind::Blueprint
            && let Err(why) = crate::blueprint::Designs::of(self.dir.parent().unwrap_or(&self.dir), &bytes)
        {
            wrong.push(why);
        }
        if let Some(parent) = &m.lineage.parent
            && !self.entry_dir(parent).is_dir()
        {
            wrong.push(format!("its parent {} is not in this Gallery", &parent[..parent.len().min(12)]));
        }
        wrong
    }
}

/// Why this engine does not run `bytes` as a `kind`, if it does not.
fn unfit(kind: Kind, bytes: &[u8]) -> Option<String> {
    match kind {
        Kind::Character => crate::character::check_character(bytes),
        Kind::Element | Kind::Area => crate::check::check(bytes),
        Kind::Blueprint => Ok(()),
    }
    .err()
    .map(|why| why.join("; "))
}

fn check_authored(a: &Authored, kind: Kind) -> Result<()> {
    a.tests.check(kind).map_err(|why| format_err!("{why}"))?;
    if a.name.trim().is_empty() || a.name.len() > 80 {
        bail!("an entry's name must be 1 to 80 bytes, not {:?}", a.name);
    }
    if a.description.len() > 2000 {
        bail!("an entry's description must be at most 2000 bytes");
    }
    if a.tags.len() > 32 || a.tags.iter().any(|t| t.trim().is_empty() || t.len() > 32) {
        bail!("an entry has at most 32 tags, each 1 to 32 bytes");
    }
    if a.author.trim().is_empty() || a.license.trim().is_empty() {
        bail!("an entry names its author and its license");
    }
    Ok(())
}

/// The sizes of `SIZES` a run of heights `shortest..=tallest` takes in.
fn sizes_between(shortest: f32, tallest: f32) -> Vec<Size> {
    SIZES.iter().filter(|(_, h)| (shortest..=tallest).contains(h)).map(|(s, _)| *s).collect()
}

/// All an element may be observed to offer or do (`observe`).
pub const ELEMENT_CAPABILITIES: [&str; 12] =
    ["carvable", "climb", "control", "grows", "lifecycle", "light", "moves", "opens", "relations", "seat", "solid", "use"];

/// What `bytes` are as a `kind`, made from them alone with this engine (`Observed`).
pub fn observe(bytes: &[u8], kind: Kind, stem: &str) -> Result<Observed> {
    let limits = Limits::default();
    match kind {
        Kind::Character => {
            let compiled = crate::character::CompiledCharacter::load(format!("{stem}.wasm"), bytes, limits)?;
            let spec = compiled.eval(SEED, &[])?;
            let mut capabilities: Vec<String> = vec!["walk".into()];
            for (have, name) in [(spec.capabilities.swim, "swim"), (spec.capabilities.jump, "jump"), (spec.capabilities.grip, "climb")] {
                if have > 0.0 {
                    capabilities.push(name.into());
                }
            }
            let abilities: Vec<String> = spec.abilities.iter().map(|a| a.name.to_lowercase()).collect();
            capabilities.extend(abilities.iter().flat_map(|a| words(a)));
            capabilities.sort();
            capabilities.dedup();
            // The size it is nearest to.
            let h = spec.body.height;
            let apart = |size: f32| if size > h { size / h } else { h / size };
            let fits = SIZES
                .iter()
                .min_by(|a, b| apart(a.1).total_cmp(&apart(b.1)))
                .map(|(s, _)| vec![s.name().to_string()])
                .unwrap_or_default();
            Ok(Observed {
                name: spec.body.name.clone(),
                capabilities,
                fits,
                character: Some(CharacterFacts {
                    height: spec.body.height,
                    mass: spec.body.mass,
                    walk: spec.capabilities.walk,
                    run: spec.capabilities.run,
                    strength: spec.capabilities.strength,
                    abilities,
                }),
                mass_kg: Some(spec.body.mass),
                ..Observed::default()
            })
        }
        Kind::Area => {
            let mut area = crate::Wasm::new(bytes, SEED, limits)?;
            let d = area.describe()?;
            let mut fits: Vec<String> = d.places.iter().map(|p| p.size.name().to_string()).collect();
            fits.sort();
            fits.dedup();
            Ok(Observed { name: d.name, capabilities: vec!["area".into()], fits, ..Observed::default() })
        }
        Kind::Element => {
            let el = crate::compose::CompiledElement::load(format!("{stem}.wasm"), bytes, limits)?;
            let mut probe = el.compiled.instantiate(SEED)?;
            let offers = probe.affordances()?;
            let parts = probe.parts()?;
            let scene = &el.preview_scene;
            let mut capabilities: BTreeSet<&str> = BTreeSet::new();
            let mut heights: Vec<(f32, f32)> = Vec::new();
            if !offers.seats.is_empty() {
                capabilities.insert("seat");
                heights.extend(offers.seats.iter().map(|s| (s.shortest, s.tallest)));
            }
            if !offers.controls.is_empty() {
                capabilities.insert("control");
                heights.extend(offers.controls.iter().map(|c| (c.shortest, c.tallest)));
            }
            if !offers.climbs.is_empty() {
                capabilities.insert("climb");
                heights.extend(offers.climbs.iter().map(|c| (c.shortest, c.tallest)));
            }
            if !scene.lights.is_empty() {
                capabilities.insert("light");
            }
            if !el.definition.forms.is_empty() {
                capabilities.insert("lifecycle");
            }
            if el.definition.staged {
                capabilities.insert("grows");
            }
            if el.definition.forms.iter().any(|f| f.use_item) {
                capabilities.insert("use");
            }
            if el.is_sdf() {
                capabilities.insert("carvable");
            }
            if el.compiled.opens() {
                capabilities.insert("opens");
            }
            if scene.instances.iter().any(|i| i.solid) {
                capabilities.insert("solid");
            }
            if !parts.parts.is_empty() || scene.instances.iter().any(|i| i.id > 0) {
                capabilities.insert("moves");
            }
            if !el.kinds.is_empty() {
                capabilities.insert("relations");
            }
            let mut fits: Vec<String> = if heights.is_empty() {
                Size::ALL.iter().map(|s| s.name().to_string()).collect()
            } else {
                heights.iter().flat_map(|(lo, hi)| sizes_between(*lo, *hi)).map(|s| s.name().to_string()).collect()
            };
            fits.sort();
            fits.dedup();
            let mut materials: Vec<&str> = scene.meshes.iter().flat_map(|m| m.vertices.iter().map(|v| v.material.name())).collect();
            materials.sort();
            materials.dedup();
            let (bounds, mass_kg) = match el.sdf_bounds {
                Some(b) => (Some([b.lo, b.hi]), None),
                None if scene.instances.is_empty() => (None, None),
                None => {
                    let physics = crate::cut::ObjectPhysics::compute(scene, 1.0);
                    (Some([physics.local_lo, physics.local_hi]), Some(physics.world_mass_kg))
                }
            };
            let mut relations: Vec<String> = el.kinds.iter().map(|k| k.name.to_string()).collect();
            relations.sort();
            Ok(Observed {
                name: el.name.clone(),
                capabilities: capabilities.into_iter().map(String::from).collect(),
                fits,
                params: el
                    .definition
                    .declared_parameters()
                    .into_iter()
                    .map(|(name, low, high, initial)| Param { name, low, high, initial })
                    .collect(),
                forms: el.definition.forms.iter().map(|f| f.name.clone()).collect(),
                materials: materials.into_iter().map(String::from).collect(),
                bounds,
                mass_kg,
                relations,
                needs: Vec::new(),
                character: None,
            })
        }
        Kind::Blueprint => {
            use crate::blueprint::{Blueprint, Work};
            let design = Blueprint::parse(bytes).map_err(|why| format_err!("{why}"))?;
            let (mut capabilities, mut materials, mut needs) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
            for step in &design.steps {
                match &step.work {
                    Work::Survey(_) => {}
                    Work::Dig(_) => drop(capabilities.insert("digs")),
                    Work::Add { of, .. } => {
                        capabilities.insert("fills");
                        materials.insert(of.clone());
                    }
                    Work::Place { sha256, .. } => {
                        capabilities.insert("places");
                        needs.insert(sha256.clone());
                    }
                    Work::Fit { sha256, .. } => {
                        capabilities.insert("fits");
                        needs.insert(sha256.clone());
                    }
                    Work::Take { .. } => drop(capabilities.insert("takes")),
                    Work::Build { blueprint, .. } => {
                        capabilities.insert("nests");
                        needs.insert(blueprint.clone());
                    }
                }
            }
            let h = design.builder as f32 / 1000.0;
            let apart = |size: f32| if size > h { size / h } else { h / size };
            let fits = SIZES.iter().min_by(|a, b| apart(a.1).total_cmp(&apart(b.1))).map(|(s, _)| vec![s.name().to_string()]).unwrap_or_default();
            Ok(Observed {
                name: design.name,
                capabilities: capabilities.into_iter().map(String::from).collect(),
                fits,
                materials: materials.into_iter().collect(),
                needs: needs.into_iter().collect(),
                ..Observed::default()
            })
        }
    }
}

/// Params for a placement of `m`, from `name=value` settings over its declared initial values:
/// refused if a name is not one of its parameters or a value is outside its range.
pub fn configure(m: &Manifest, settings: &[(String, f32)]) -> Result<Vec<f32>> {
    let declared = &m.observed.params;
    if declared.is_empty() {
        if let Some((name, _)) = settings.first() {
            bail!("{} declares no parameters, so `{name}` cannot be set", m.authored.name);
        }
        return Ok(Vec::new());
    }
    let mut values: Vec<f32> = declared.iter().map(|p| p.initial).collect();
    for (name, value) in settings {
        let Some(i) = declared.iter().position(|p| p.name.eq_ignore_ascii_case(name)) else {
            bail!(
                "{} has no parameter `{name}` (it has {})",
                m.authored.name,
                declared.iter().map(|p| format!("`{}`", p.name)).collect::<Vec<_>>().join(", ")
            );
        };
        let p = &declared[i];
        if !value.is_finite() || !(p.low..=p.high).contains(value) {
            bail!("`{}` of {} must be from {} to {}, not {value}", p.name, m.authored.name, p.low, p.high);
        }
        values[i] = *value;
    }
    Ok(values)
}
