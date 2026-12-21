//! Which modules a saved world was made of (`WORLD_PLAN.md`, phase D).
//!
//! A save's edits, water and placed elements are only meaningful against the very modules they were
//! made on: an area rebuilt with a changed `sample` gives the same carves a different hill to cut.
//! So a save (`plateau-world 12`) names each module it uses by a path relative to the world's root
//! (the folder its modules are looked for under, as `OpenWorld::open` and `ElementCatalog` have it)
//! and by the SHA-256 of the module's bytes:
//!
//! ```text
//! module areas/modules/garden.wasm sha256 6f1c…
//! ```
//!
//! On loading, a module whose bytes no longer match is refused, naming it, unless the player asks
//! to go on anyway (`ModuleCheck::AcceptChanged`), in which case it is reported as changed. A module a
//! save has no `module` record of (a save not yet sealed, as tests write them) is taken as it is.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};
use wasmtime::{bail, format_err};

use crate::Result;
use crate::edit::WorldSave;
use crate::gallery::Gallery;

/// One module a save was made of: where it is, relative to the world's root, and its bytes' hash.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SavedModule {
    pub path: String,
    /// SHA-256 of the module's bytes, 64 lowercase hex digits.
    pub sha256: String,
}

/// What to do with a module whose bytes are not those the save was made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModuleCheck {
    /// Refuse it, naming the module (the default).
    #[default]
    Strict,
    /// Load it anyway, and say it changed.
    AcceptChanged,
}

/// A module's bytes as read for a save, and whether they are the ones it was saved with.
#[derive(Clone, Debug)]
pub struct ModuleRead {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    /// True when the save recorded a different hash and `ModuleCheck::AcceptChanged` let it through.
    pub changed: bool,
}

/// A platform-independent description of an I/O error kind, so refused actions in a shared session
/// report the exact same `Outcome::Denied` across machines and operating systems.
pub fn io_reason(kind: std::io::ErrorKind) -> &'static str {
    use std::io::ErrorKind::*;
    match kind {
        NotFound => "not found",
        PermissionDenied => "permission denied",
        IsADirectory => "is a directory",
        InvalidInput => "invalid path",
        _ => "could not be read",
    }
}

/// SHA-256 of `bytes` as 64 lowercase hex digits.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(64);
    for b in digest {
        s.push(char::from_digit((b >> 4) as u32, 16).unwrap());
        s.push(char::from_digit((b & 0xf) as u32, 16).unwrap());
    }
    s
}

/// Where a module a save names is: under `root`, or else as it is named. (The root first: what is
/// there is what the world was made of, whatever lies by the same name where the program was started.)
pub fn locate(module: &str, root: &Path) -> Result<PathBuf> {
    [root.join(module), PathBuf::from(module)]
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| format_err!("{module}: not found (nor under {})", root.display()))
}

/// `module` as a path relative to `root`, with `/` between its parts, if it lies under `root`;
/// otherwise as it is. Paths are compared as written (made absolute and with `.` and `..` folded
/// away), and, failing that, as the file system resolves them.
pub fn relative_to_root(module: &str, root: &Path) -> String {
    let path = Path::new(module);
    if path.is_relative() && !module.split(['/', '\\']).any(|part| part == "..") {
        return module.replace('\\', "/");
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let absolute = |p: &Path| if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) };
    let candidates = [
        (lexical(&absolute(path)), lexical(&absolute(root))),
        (
            std::fs::canonicalize(path).unwrap_or_else(|_| absolute(path)),
            std::fs::canonicalize(root).unwrap_or_else(|_| absolute(root)),
        ),
    ];
    for (p, r) in candidates {
        if let Ok(rel) = p.strip_prefix(&r) {
            let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            if !parts.is_empty() {
                return parts.join("/");
            }
        }
    }
    module.to_string()
}

/// `p` with `.` dropped and each `..` taking away the part before it, without asking the disk.
fn lexical(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

impl WorldSave {
    /// The modules of tiles, placed or returned elements, characters and wilderness, each once, in order.
    pub fn named_modules(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .tiles
            .iter()
            .map(|t| t.module.clone())
            .chain(self.all_elements().map(|e| e.module.clone()))
            .chain(self.characters.iter().map(|c| c.module.clone()))
            .chain(self.landscape.iter().map(|l| l.wild.clone()))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The hash the save recorded for `module`, if any.
    pub fn recorded_hash(&self, module: &str) -> Option<&str> {
        self.modules.iter().find(|m| m.path == module).map(|m| m.sha256.as_str())
    }

    /// Makes the save stand on its own before it is written: every module its tiles, elements,
    /// and characters name is renamed relative to `root` where it lies under it, and its bytes'
    /// hash recorded.
    ///
    /// A module that cannot be read keeps the hash the save already had for it (loaded from an
    /// earlier save); one with neither is an error, naming it.
    pub fn seal(&mut self, root: &Path) -> Result<()> {
        self.seal_with(root, &BTreeMap::new())
    }

    /// Like `seal`, but prefers already-loaded in-memory hashes from `known` over reading from
    /// disk: used by `World::checkpoint` so a checkpoint never hits disk or picks up a file that
    /// changed while the session was running.
    pub fn seal_with(&mut self, root: &Path, known: &BTreeMap<String, String>) -> Result<()> {
        for t in &mut self.tiles {
            t.module = relative_to_root(&t.module, root);
        }
        for e in self.elements.iter_mut().chain(self.returned.iter_mut().map(|(_, pl)| pl)) {
            e.module = relative_to_root(&e.module, root);
        }
        for c in &mut self.characters {
            c.module = relative_to_root(&c.module, root);
        }
        if let Some(l) = &mut self.landscape {
            l.path = relative_to_root(&l.path, root);
            l.wild = relative_to_root(&l.wild, root);
        }
        for r in &mut self.relations {
            if let crate::graph::Node::Character(m) = &mut r.to {
                *m = relative_to_root(m, root);
            }
        }
        let mut before: BTreeMap<String, String> =
            self.modules.iter().map(|m| (relative_to_root(&m.path, root), m.sha256.clone())).collect();
        for c in &self.characters {
            if let Some(h) = &c.sha256 {
                before.entry(c.module.clone()).or_insert_with(|| h.clone());
            }
        }
        let mut modules = Vec::new();
        for name in self.named_modules() {
            let sha256 = if let Some(h) = known.get(&name) {
                h.clone()
            } else {
                match locate(&name, root).and_then(|p| std::fs::read(&p).map_err(|e| format_err!("{}: {e}", p.display()))) {
                    Ok(bytes) => sha256_hex(&bytes),
                    Err(e) => match before.get(&name) {
                        Some(h) => h.clone(),
                        None => bail!("cannot record module {name} in the save: {e:#}"),
                    },
                }
            };
            modules.push(SavedModule { path: name, sha256 });
        }
        for c in &mut self.characters {
            if let Some(m) = modules.iter().find(|m| m.path == c.module) {
                c.sha256 = Some(m.sha256.clone());
            }
        }
        self.modules = modules;
        Ok(())
    }

    /// Seals the save against `root` (`seal`) and writes it to `path`.
    pub fn save_sealed(&mut self, path: &Path, root: &Path) -> Result<()> {
        self.seal(root)?;
        self.save(path)
    }

    /// The landscape the save lies on (phase T), read as it names it (or under `root`) and refused
    /// unless its bytes are those it recorded. If its file is not there, it is made again from its
    /// seed and reach, refused unless it comes out the same, and written where it was named.
    pub fn read_landscape(&self, root: &Path) -> Result<Option<crate::landscape::Landscape>> {
        let Some(l) = &self.landscape else { return Ok(None) };
        if let Ok(path) = locate(&l.path, root) {
            return crate::landscape::Landscape::read(&path, &l.sha256).map(Some);
        }
        let made = crate::landscape::Landscape::make(l.spec);
        let found = made.hash();
        if found != l.sha256 {
            bail!("the landscape {} is not there, and made again from seed {} reach {} it is not the same (its hash is {found}, not {})", l.path, l.spec.seed, l.spec.reach, l.sha256);
        }
        let path = if Path::new(&l.path).is_absolute() { std::path::PathBuf::from(&l.path) } else { root.join(&l.path) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).ok();
        }
        std::fs::write(&path, made.encode()).ok();
        Ok(Some(made))
    }

    /// Reads `module` as the save names it (as named, or under `root`), and checks its bytes against
    /// the hash the save recorded for it, if it recorded one.
    pub fn read_module(&self, module: &str, root: &Path, check: ModuleCheck) -> Result<ModuleRead> {
        exact_bytes(module, locate(module, root), root, self.recorded_hash(module), check)
    }

    /// The modules the save names whose bytes, under `root`, are no longer those it recorded.
    /// Modules that cannot be found are left to whoever loads them to report.
    pub fn changed_modules(&self, root: &Path) -> Vec<String> {
        self.named_modules()
            .into_iter()
            .filter(|name| {
                let Some(recorded) = self.recorded_hash(name) else { return false };
                !Gallery::at(root).has(recorded)
                    && locate(name, root).ok().and_then(|p| std::fs::read(p).ok()).is_some_and(|bytes| sha256_hex(&bytes) != recorded)
            })
            .collect()
    }
}

/// The bytes of `module`, read at `path` (where it was found, or why it was not), and checked against
/// the hash a save `recorded` for it. Where they are not those (the folder was renamed, or the
/// module built again), the Gallery under `root` is asked for the entry with that very hash
/// (`gallery`), never another; only failing that is a changed module refused or let through
/// as `check` says, and a missing one refused, naming the entry it needs.
pub fn exact_bytes(module: &str, path: Result<PathBuf>, root: &Path, recorded: Option<&str>, check: ModuleCheck) -> Result<ModuleRead> {
    // A Gallery path pins the bytes even on the first placement, before a save has
    // recorded them. AcceptChanged only applies to ordinary, mutable paths.
    let relative = Path::new(module).strip_prefix(root).unwrap_or_else(|_| Path::new(module));
    let pin = relative.parent().and_then(|dir| dir.strip_prefix(crate::gallery::DIR).ok())
        .and_then(Path::to_str).filter(|s| crate::gallery::is_sha256(s));
    if let (Some(pin), Some(saved)) = (pin, recorded)
        && pin != saved
    {
        bail!("{module}: its Gallery hash differs from the saved hash {saved}");
    }
    let recorded = pin.or(recorded);
    let read = path.and_then(|p| match std::fs::read(&p) {
        Ok(bytes) => Ok((p, bytes)),
        Err(e) => Err(format_err!("{module}: {}", io_reason(e.kind()))),
    });
    if let Ok((_, bytes)) = &read
        && recorded.is_none_or(|r| sha256_hex(bytes) == r)
    {
        return read.map(|(path, bytes)| ModuleRead { path, bytes, changed: false });
    }
    if let Some(recorded) = recorded
        && let Some((path, bytes)) = Gallery::at(root).fetch(recorded)
    {
        return Ok(ModuleRead { path, bytes, changed: false });
    }
    match (read, recorded) {
        (Ok((path, bytes)), _) => {
            if let Some(pin) = pin {
                bail!("{module}: Gallery entry {pin} has different bytes. Restore the original module before using it");
            }
            let changed = check_bytes(recorded, module, &bytes, check)?;
            Ok(ModuleRead { path, bytes, changed })
        }
        (Err(e), Some(recorded)) => Err(format_err!(
            "{e:#}; the world needs the module with sha256 {recorded}, and the Gallery has no such entry ({}/{recorded}/): \
             put the folder back, import the module it was made with (`plateau gallery import`), or build it again from the same source",
            Gallery::at(root).dir().display()
        )),
        (Err(e), None) => Err(e),
    }
}

/// Checks `bytes` of `module` against `recorded` (if any): `Ok(false)` if they match or nothing
/// was recorded, `Ok(true)` if they differ and `check` lets it through, an error naming the module
/// otherwise.
pub fn check_bytes(recorded: Option<&str>, module: &str, bytes: &[u8], check: ModuleCheck) -> Result<bool> {
    let Some(recorded) = recorded else { return Ok(false) };
    let now = sha256_hex(bytes);
    if now == recorded {
        return Ok(false);
    }
    match check {
        ModuleCheck::AcceptChanged => Ok(true),
        ModuleCheck::Strict => bail!(
            "module {module} has changed since this world was saved (saved sha256 {}…, now {}…): \
             its edits and elements were made on the old one. Rebuild it from the same source, or \
             open the world with --accept-changed-modules to load it anyway",
            &recorded[..recorded.len().min(12)],
            &now[..12]
        ),
    }
}

/// Parses a `module <path> sha256 <hex>` record.
pub(crate) fn parse_module_line(line: &str, line_no: usize) -> Result<SavedModule> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    if tok.len() != 4 || tok[0] != "module" || tok[2] != "sha256" {
        bail!("line {line_no}: expected `module <path> sha256 <hex>`, got `{line}`");
    }
    let sha256 = tok[3].to_string();
    if sha256.len() != 64 || !sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        bail!("line {line_no}: module sha256 must be 64 lowercase hex digits, got `{sha256}`");
    }
    Ok(SavedModule { path: tok[1].to_string(), sha256 })
}

/// Writes the save's `module` records, one a line.
pub(crate) fn write_module_records(modules: &[SavedModule], out: &mut String) {
    for m in modules {
        out.push_str(&format!("module {} sha256 {}\n", m.path, m.sha256));
    }
}
