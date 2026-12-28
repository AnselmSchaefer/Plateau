//! Where designs are drawn up and built from in a shared world (`F2`). Its modules are the server's own,
//! laid out in a folder of their own (`plateau_net::files`), and a design is only of use there if every
//! module it sets down is one of those. So that folder is made a workshop too: one's own designs are
//! brought there, and what comes of them there is brought back, to be found alone as well.
//!
//! Nothing a server says of its modules is brought to whoever draws up: only what is written of them here,
//! where the bytes are the same.

use std::io::Result;
use std::path::{Path, PathBuf};

use plateau_engine::asked::FOLDER;
use plateau_engine::blueprint::{Designs, Work};
use plateau_engine::gallery::{Gallery, Kind};
use plateau_engine::live::World;
use plateau_engine::modules::{ModuleCheck, exact_bytes, locate};
use plateau_engine::revision::GROUND;

/// This repository: where one's own Gallery and designs are.
pub fn here() -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    here.canonicalize().unwrap_or(here)
}

/// Copies what is in the folder `from` to `to`, but what is as new there.
fn copy_newer(from: &Path, to: &Path) -> Result<()> {
    for e in std::fs::read_dir(from)?.flatten() {
        let (from, to) = (e.path(), to.join(e.file_name()));
        if from.is_dir() {
            copy_newer(&from, &to)?;
            continue;
        }
        let when = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
        if when(&to).is_none_or(|t| when(&from) > Some(t)) {
            let bytes = std::fs::read(&from)?;
            // The same bytes written again would be the newer ones there, and so on to and fro.
            if !std::fs::read(&to).is_ok_and(|b| b == bytes) {
                plateau_net::files::write_whole(&to, &bytes)?;
            }
        }
    }
    Ok(())
}

/// One's designs in `from`, drawn up and in the Gallery, brought to `to`.
pub(crate) fn bring_designs(from: &Path, to: &Path) -> Result<()> {
    let (mine, theirs) = (Gallery::at(from), Gallery::at(to));
    for m in mine.entries().0.iter().filter(|m| m.kind == Kind::Blueprint && !theirs.has(&m.sha256)) {
        copy_newer(&mine.entry_dir(&m.sha256), &theirs.entry_dir(&m.sha256))?;
    }
    if from.join(FOLDER).is_dir() { copy_newer(&from.join(FOLDER), &to.join(FOLDER)) } else { Ok(()) }
}

/// Makes the folder `root` of a shared world a workshop.
pub fn set_up(root: &Path) -> Result<()> {
    set_up_from(&here(), root)
}

pub(crate) fn set_up_from(here: &Path, root: &Path) -> Result<()> {
    bring_designs(here, root)?;
    let same = |path: &Path| std::fs::read(here.join(path)).is_ok_and(|b| std::fs::read(root.join(path)).is_ok_and(|t| t == b));
    let beside = |module: PathBuf, own: PathBuf| -> Result<()> {
        if same(&module) {
            for file in ["element.rs", "brief.json"].map(|f| own.join(f)).iter().filter(|f| here.join(f).is_file() && !same(f)) {
                plateau_net::files::write_whole(&root.join(file), &std::fs::read(here.join(file))?)?;
            }
        }
        Ok(())
    };
    let names = |folder: &str| std::fs::read_dir(root.join(folder)).into_iter().flatten().flatten().map(|e| PathBuf::from(e.file_name()));
    for file in names("elements/modules") {
        beside(Path::new("elements/modules").join(&file), Path::new("elements").join(file.with_extension("")))?;
    }
    for name in names("made/elements") {
        let own = Path::new("made/elements").join(name);
        beside(own.join("element.wasm"), own)?;
    }
    // What a lamp is tried on, to know how long it lasts.
    if !root.join(GROUND).exists() && here.join(GROUND).exists() {
        plateau_net::files::write_whole(&root.join(GROUND), &std::fs::read(here.join(GROUND))?)?;
    }
    Ok(())
}

/// What came of it there is brought here.
pub fn bring_back(root: &Path) -> Result<()> {
    bring_designs(root, &here())
}

/// Why the design `sha256` cannot be built in `world`, if something it sets down is not among what may
/// be set down there.
pub fn lacks(world: &World, designs: &Designs, sha256: &str) -> Option<String> {
    let steps = designs.steps(sha256).ok()?;
    let gone = steps.into_iter().find_map(|s| match s.work {
        Work::Place { module, sha256, .. } | Work::Fit { module, sha256, .. } => {
            exact_bytes(&module, locate(&module, &world.root), &world.root, Some(&sha256), ModuleCheck::Strict).is_err().then_some((s.id, module))
        }
        _ => None,
    });
    gone.map(|(step, module)| format!("the step {step:?} sets down {module}, and this server has no such thing: leave that out, or say what is to be there instead"))
}
