//! The files a world is made of, named by their hash: its areas' modules, those of everything placed
//! in it and everything that may be, its landscape. Whoever joins has the very same, whatever lies in
//! their own folders; and the server itself plays from a copy made as it starts, so that a module
//! built again meanwhile changes nothing under anyone's feet.

use std::path::{Component, Path, PathBuf};

use plateau_engine::edit::WorldSave;
use plateau_engine::gallery::{Gallery, Row};
use plateau_engine::modules::{ModuleCheck, exact_bytes, locate, sha256_hex};
use serde::{Deserialize, Serialize};

/// The most files a world is made of, the largest of them, and all of them together, in bytes.
const MOST_FILES: usize = 4096;
const LARGEST: u64 = 128 * 1024 * 1024;
const MOST_BYTES: u64 = 1024 * 1024 * 1024;
/// Where the modules lie that may be placed, and those that may be become.
const ELEMENTS: [Folder; 2] = [("elements/modules", None), ("made/elements", Some("element.wasm"))];
const CHARACTERS: [Folder; 2] = [("characters/modules", None), ("made/characters", Some("character.wasm"))];
/// A folder of modules, and what each is called in it.
type Folder = (&'static str, Option<&'static str>);

/// One file of a world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct File {
    /// Where it lies under the world's root, with `/` between its parts.
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    /// Whether it may be placed, or become.
    pub placed: bool,
}

/// Whether `path` is one under the root whatever system reads it: plain names, no way up or out.
fn is_plain(path: &str) -> bool {
    let plain = |part: &str| !part.is_empty() && !part.ends_with(['.', ' ']) && !part.chars().any(|c| c.is_control() || "\\:*?\"<>|".contains(c));
    path.len() <= 200
        && path.split('/').all(plain)
        && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

/// Whether the module at `path` is one to become, not to place, by the folder it lies in.
pub fn is_character(path: &str) -> bool {
    CHARACTERS.iter().any(|(folder, _)| Path::new(path).starts_with(folder))
}

/// Whether the files a server names can be what it says: each once, plainly named, not too much.
pub fn check(files: &[File]) -> Result<(), String> {
    let mut paths: Vec<String> = files.iter().map(|f| f.path.to_lowercase()).collect();
    paths.sort();
    if files.len() > MOST_FILES || paths.windows(2).any(|w| w[0] == w[1]) {
        return Err("it names too many files, or one twice".into());
    }
    if let Some(f) = files.iter().find(|f| !is_plain(&f.path) || f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))) {
        return Err(format!("it names a file no one may keep: {:?}", f.path));
    }
    if files.iter().any(|f| f.bytes > LARGEST) || files.iter().map(|f| f.bytes).sum::<u64>() > MOST_BYTES {
        return Err("its files are too large".into());
    }
    Ok(())
}

/// The files `save`'s world is made of and may be built with, as they lie under `root`, put into
/// `cache`. Its modules that lie elsewhere, or under names not everyone can have, are refused.
pub fn of_world(save: &WorldSave, root: &Path, cache: &Cache) -> Result<Vec<File>, String> {
    let mut files: Vec<File> = Vec::new();
    let mut add = |path: String, placed: bool| -> Result<(), String> {
        if files.iter().any(|f| f.path == path) {
            return Ok(());
        }
        if !is_plain(&path) {
            return Err(format!("{path}: a shared world's files must lie under its own folder ({})", root.display()));
        }
        // What the save recorded, from the Gallery if its folder was renamed (`modules::exact_bytes`).
        let bytes = exact_bytes(&path, locate(&path, root), root, save.recorded_hash(&path), ModuleCheck::Strict).map_err(|e| format!("{e:#}"))?.bytes;
        let sha256 = cache.keep(&bytes).map_err(|e| format!("{}: {e}", cache.0.display()))?;
        files.push(File { path, sha256, bytes: bytes.len() as u64, placed });
        Ok(())
    };
    for (folder, inner) in ELEMENTS.into_iter().chain(CHARACTERS) {
        let Ok(there) = std::fs::read_dir(root.join(folder)) else { continue };
        let mut names: Vec<String> = there.flatten().filter_map(|e| e.file_name().into_string().ok()).collect();
        names.sort();
        for name in names {
            let path = match inner {
                Some(inner) => format!("{folder}/{name}/{inner}"),
                None if name.ends_with(".wasm") => format!("{folder}/{name}"),
                None => continue,
            };
            if root.join(&path).is_file() {
                add(path, true)?;
            }
        }
    }
    let placed: Vec<&String> = save.elements.iter().map(|e| &e.module).chain(save.characters.iter().map(|c| &c.module)).collect();
    for module in save.named_modules() {
        let placed = placed.contains(&&module);
        add(module, placed)?;
    }
    if let Some(l) = &save.landscape {
        // Made again from its seed, if it is not there.
        save.read_landscape(root).map_err(|e| format!("{e:#}"))?;
        add(l.path.clone(), false)?;
    }
    check(&files)?;
    Ok(files)
}

/// What the Gallery at `root` says of those of `files` that may be placed or become: whoever joins
/// searches those, as they have no Gallery of this world's things.
pub fn rows_of(files: &[File], root: &Path) -> Vec<Row> {
    let index = Gallery::at(root).index().unwrap_or_default();
    index.rows.into_iter().filter(|r| files.iter().any(|f| f.placed && f.sha256 == r.sha256)).collect()
}

/// Files kept by their hash, and folders laid out of them.
#[derive(Clone, Debug)]
pub struct Cache(pub PathBuf);

impl Cache {
    /// Where this user's is: `PLATEAU_CACHE`, or the system's place for such.
    pub fn of_user() -> Cache {
        let at = |v: &str| std::env::var_os(v).filter(|v| !v.is_empty()).map(PathBuf::from);
        Cache(at("PLATEAU_CACHE").unwrap_or_else(|| {
            at("XDG_CACHE_HOME")
                .or_else(|| at("HOME").map(|h| h.join(if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" })))
                .or_else(|| at("LOCALAPPDATA"))
                .unwrap_or_else(std::env::temp_dir)
                .join("plateau")
        }))
    }

    fn file(&self, sha256: &str) -> PathBuf {
        self.0.join("files").join(sha256)
    }

    /// Whether it has the file with this hash, whole.
    pub fn has(&self, sha256: &str) -> bool {
        self.read(sha256).is_some()
    }

    pub fn read(&self, sha256: &str) -> Option<Vec<u8>> {
        std::fs::read(self.file(sha256)).ok().filter(|b| sha256_hex(b) == sha256)
    }

    /// Keeps `bytes`: their hash.
    pub fn keep(&self, bytes: &[u8]) -> std::io::Result<String> {
        let sha256 = sha256_hex(bytes);
        if !self.has(&sha256) {
            write_whole(&self.file(&sha256), bytes)?;
        }
        Ok(sha256)
    }

    /// A folder with `files`, all kept, each where it lies: a world's root. Nothing else is in it but what
    /// whoever plays made there (designs, `play/src/workshop.rs`).
    pub fn lay_out(&self, files: &[File]) -> std::io::Result<PathBuf> {
        let list: String = files.iter().map(|f| format!("{} {}\n", f.sha256, f.path)).collect();
        let root = self.0.join("worlds").join(&sha256_hex(list.as_bytes())[..32]);
        for f in files {
            let at = root.join(&f.path);
            if std::fs::read(&at).is_ok_and(|b| sha256_hex(&b) == f.sha256) {
                continue;
            }
            let bytes = self.read(&f.sha256).ok_or_else(|| std::io::Error::other(format!("{} was not kept", f.path)))?;
            write_whole(&at, &bytes)?;
        }
        Ok(root)
    }
}

/// Writes `bytes` to `path` so that no one ever finds half of them there.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = path.with_extension(format!("part{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_is_told_by_its_folder() {
        for character in ["characters/modules/strong-person.wasm", "made/characters/badger/character.wasm"] {
            assert!(is_character(character), "{character}");
        }
        for element in ["elements/modules/cart.wasm", "made/elements/characters/element.wasm", "made/characters-hall/element.wasm"] {
            assert!(!is_character(element), "{element}");
        }
    }

    #[test]
    fn a_file_is_only_ever_kept_under_the_root() {
        for good in ["areas/modules/garden.wasm", "target/saves/a b.landscape"] {
            assert!(is_plain(good), "{good}");
        }
        for bad in ["", "/etc/passwd", "../x", "a/../../x", "a//b", "./a", "a/.", "a\\b", "C:/x", "a/b.", "a\nb", "con:"] {
            assert!(!is_plain(bad), "{bad:?}");
        }
        let file = |path: &str, bytes| File { path: path.into(), sha256: "0".repeat(64), bytes, placed: false };
        assert!(check(&[file("a", 1), file("b", 1)]).is_ok());
        assert!(check(&[file("a", 1), file("A", 1)]).is_err(), "one file where names are the same in either case");
        assert!(check(&[file("a", LARGEST + 1)]).is_err());
        assert!(check(&[File { sha256: "../../x".into(), ..file("a", 1) }]).is_err());
    }
}
