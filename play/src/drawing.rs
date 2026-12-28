//! A design being drawn up while one plays (`F2`; docs/BUILD_BY_DESIGN.md): `plateau design`, run beside
//! the window as a program of its own, because whoever asked said so in words. The window asks no model:
//! it says what is wanted, tells how far that is, and reads what came of it from `made/blueprints/`,
//! where it is also found by the next window if this one is closed meanwhile.
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use plateau_engine::edit::WorldSave;

/// How often it is looked at how far it is, in seconds.
const LOOKED_AT: f32 = 0.5;

/// What is asked for, and whoever is at it.
pub struct Drawing {
    /// What it is called while it is not there.
    pub what: String,
    child: Child,
    /// What it says as it goes, a line each, and what of the world was given to it.
    log: PathBuf,
    save: Option<PathBuf>,
    began: Instant,
    looked: f32,
    last: String,
}

/// The program that draws up: beside this one, or as it was last built.
fn maker() -> Result<PathBuf, String> {
    // It asks a model, which costs whoever plays: no test ever begins it.
    if cfg!(test) {
        return Err("there is no one to draw it up in a test".into());
    }
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("plateau")));
    [beside, Some(crate::workshop::here().join("target/release/plateau"))].into_iter().flatten().find(|p| p.is_file())
        .ok_or_else(|| "there is no one to draw it up: build `plateau` first (cargo build --release -p plateau-make)".into())
}

/// What it says last of how it goes: the last line, without whose it is.
fn last_of(log: &str) -> String {
    let line = log.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
    line.split_once(": ").map_or(line, |(_, said)| said).trim().to_string()
}

impl Drawing {
    /// Begins `plateau design` with `args` (its words first, if there are any), in the world `save` as it
    /// is now, if it needs one.
    pub fn begin(root: &Path, what: &str, args: Vec<String>, save: Option<WorldSave>) -> Result<Drawing, String> {
        let maker = maker()?;
        let dir = root.join("target/plateau-make/window");
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let own = |ending: &str| (1..).map(|n| dir.join(format!("{}-{n}.{ending}", std::process::id()))).find(|p| !p.exists());
        let log = own("log").ok_or("no name is left")?;
        let to = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
        let mut command = Command::new(maker);
        command.arg("design").args(args).arg("--root").arg(root).current_dir(root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(to);
        let save = match save {
            Some(mut world) => {
                let path = own("plateau").ok_or("no name is left")?;
                world.save_sealed(&path, root).map_err(|e| format!("{e:#}"))?;
                command.arg("--save").arg(&path);
                Some(path)
            }
            None => None,
        };
        let child = command.spawn().map_err(|e| format!("it could not be begun: {e}"))?;
        Ok(Drawing { what: what.into(), child, log, save, began: Instant::now(), looked: 0.0, last: "begun".into() })
    }

    /// Looks, `dt` later, how far it is. Once it is over: whether something came of it, or why nothing.
    pub fn poll(&mut self, dt: f32) -> Option<Result<(), String>> {
        self.looked -= dt;
        if self.looked > 0.0 {
            return None;
        }
        self.looked = LOOKED_AT;
        let over = self.child.try_wait().transpose();
        let said = std::fs::read_to_string(&self.log).map(|s| last_of(&s)).unwrap_or_default();
        if !said.is_empty() {
            self.last = said;
        }
        let over = match over? {
            Ok(status) if status.success() => Ok(()),
            Ok(_) => Err(self.last.clone()),
            Err(e) => Err(e.to_string()),
        };
        for left in [Some(&self.log), self.save.as_ref()].into_iter().flatten() {
            std::fs::remove_file(left).ok();
        }
        Some(over)
    }

    /// How far it is, in a line.
    pub fn told(&self) -> String {
        let s = self.began.elapsed().as_secs();
        format!("{} is being drawn up, {}:{:02} so far: {}", self.what, s / 60, s % 60, self.last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_told_how_far_it_is_and_what_came_of_it() {
        assert_eq!(last_of("store: round 1: asking (write)\nstore: round 1: answered in 61 s\n\n"), "round 1: answered in 61 s");
        assert_eq!(last_of("plateau: no one is there"), "no one is there");
        assert_eq!(last_of(""), "");
        let dir = std::env::temp_dir().join(format!("plateau-drawing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        std::fs::write(&log, "store: round 1: asking (write)\n").unwrap();
        let run = |code: &str| Drawing { what: "a store".into(), child: Command::new("sh").args(["-c", code]).spawn().unwrap(), log: log.clone(), save: None, began: Instant::now(), looked: 0.0, last: "begun".into() };
        let end = |mut d: Drawing| {
            let began = Instant::now();
            loop {
                if let Some(over) = d.poll(1.0) {
                    return (over, d.told());
                }
                assert!(began.elapsed().as_secs() < 20);
                std::thread::yield_now();
            }
        };
        assert!(run("sleep 30").poll(1.0).is_none());
        let (over, told) = end(run("exit 0"));
        assert!(over.is_ok() && told.starts_with("a store is being drawn up, 0:0") && told.ends_with("so far: round 1: asking (write)"), "{told}");
        std::fs::write(&log, "plateau: no subscription\n").unwrap();
        assert_eq!(end(run("exit 1")).0, Err("no subscription".into()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
