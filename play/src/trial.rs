//! A thing just made, walked about before it is placed anywhere or published (`--trial PATH`;
//! ISLAND_PLAN.md, I4): `PATH` is its made folder, or a module.
//!
//! It is set out in a world of its own, which no other knows of (`plateau_engine::trial::stands`):
//! dry, in a puddle and, if it grows, under a stone, with every tool at hand (workshop mode) and both
//! sizes to come to it at. A character is tried by being it. The world is kept in
//! `target/trials/`: `F9` sets everything out again, as long as `F5` has not saved over it.
//!
//! - **`,`** and **`.`**: the world's clock slower, to a stop, and faster, up to 64 times. Who walks
//!   there goes at their own pace. What grows is set out with the clock stopped: `.` begins it.
//! - A box about each that grows shows how far it may ever reach (`bounds`). `Shift+0` holds the one
//!   aimed at as it is, and lets it go on.
//! - What each of them is now, what keeps it from going on, and what became of anything there since
//!   are told in the corner, with when. `Shift+I` says more of the one aimed at.
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use plateau_engine::gallery::{Gallery, Kind, is_sha256};
use plateau_engine::live::World;
use plateau_engine::modules::{relative_to_root, sha256_hex};
use plateau_engine::revision::GROUND;
use plateau_engine::trial::{Stand, Tests, stands};

use crate::Live;

/// How many times as fast as it goes the clock can be run.
const SPEEDS: [u32; 5] = [0, 1, 4, 16, 64];
/// The most of what happened that is told.
const MOST_TOLD: usize = 8;
/// How often what they are is asked: a wake is tried for it.
const EVERY: Duration = Duration::from_millis(250);
/// The world's clock, ticks a second.
const HZ: f32 = plateau_engine::live::TICK_HZ;

/// What is tried, if anything is.
#[derive(Resource)]
pub struct Trial {
    name: String,
    stands: Vec<Stand>,
    speed: usize,
    /// The speed it was set out with, and is again when it begins again.
    first: usize,
    /// The clock when it was set out.
    began: Option<u64>,
    /// How far each may grow, in words, if they do.
    bounds: Option<String>,
    /// What each living thing was when last asked, once they were.
    was: Option<BTreeMap<u32, String>>,
    now: Vec<String>,
    happened: VecDeque<String>,
    asked: Option<Instant>,
}

/// What `--trial` was given, set out: the save it was written to, and whether it is a character.
pub fn set_out(here: &Path, path: &Path, who: &str) -> Result<(Trial, PathBuf, Option<PathBuf>), String> {
    let path = if path.is_dir() {
        ["element.wasm", "character.wasm"].iter().map(|f| path.join(f)).find(|p| p.is_file()).ok_or_else(|| format!("{}: nothing that keeps its laws is there to be tried", path.display()))?
    } else {
        path.to_path_buf()
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let kind = if plateau_engine::character::check_character(&bytes).is_ok() { Kind::Character } else { Kind::Element };
    // Placed as its first test places it: a thing may only fit where it grows at a size of its own.
    let tests = match Tests::beside(path.parent().unwrap_or(here))? {
        Some(tests) => tests,
        None => Gallery::at(here).manifest(&sha256_hex(&bytes)).map(|m| m.authored.tests).unwrap_or_default(),
    };
    let whole = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    let module = relative_to_root(&whole.to_string_lossy(), here);
    let (mut save, stands) = stands(here, GROUND, &module, kind, tests.cases.first(), who)?;
    let name = whole.parent().and_then(|p| p.file_name()).filter(|n| *n != "modules" && !is_sha256(&n.to_string_lossy())).or(whole.file_stem()).map_or_else(|| "it".into(), |n| n.to_string_lossy().into_owned());
    let file = here.join("target/trials").join(format!("{name}.plateau"));
    std::fs::create_dir_all(here.join("target/trials")).map_err(|e| format!("target/trials: {e}"))?;
    save.save_sealed(&file, here).map_err(|e| format!("{}: {e:#}", file.display()))?;
    // What grows waits to be watched.
    let speed = usize::from(!stands.iter().any(|s| s.set == "under a stone"));
    let trial = Trial { name, stands, speed, first: speed, began: None, bounds: None, was: None, now: Vec::new(), happened: VecDeque::new(), asked: None };
    Ok((trial, file, (kind == Kind::Character).then_some(whole)))
}

impl Trial {
    /// What is set out.
    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.stands.iter().map(|s| s.id)
    }

    /// How many times the clock runs on in a frame.
    pub fn times(&self) -> u32 {
        SPEEDS[self.speed]
    }

    fn turn(&mut self, faster: bool) {
        self.speed = if faster { (self.speed + 1).min(SPEEDS.len() - 1) } else { self.speed.saturating_sub(1) };
    }

    /// Set out again (`F9`): nothing has happened yet, and the clock goes as it did when it was first set
    /// out, so nothing is missed (hand test, G28: it ran on at 64 times).
    pub fn again(&mut self) {
        self.speed = self.first;
        (self.began, self.was, self.asked) = (None, None, None);
        self.happened.clear();
    }

    /// Asks every living thing what it is, and takes down what is otherwise than it was.
    fn ask(&mut self, world: &mut World) {
        let began = *self.began.get_or_insert(world.clock);
        let at = (world.clock - began) as f32 / HZ;
        let living: Vec<u32> = world.placed.iter().map(|p| p.id).filter(|&id| world.life(id).is_some()).collect();
        let mut is = BTreeMap::new();
        for id in living {
            let Some(r) = world.reading(id, None) else { continue };
            is.insert(id, r.held().map_or_else(|| r.stage.clone(), |why| format!("{}, {why}", r.stage)));
        }
        let called = |id: u32| match self.stands.iter().find(|s| s.id == id) {
            Some(s) => s.set.to_string(),
            None => format!("{} #{id}", world.element_name(id)),
        };
        if let Some(was) = &self.was {
            for (&id, now) in is.iter().filter(|(id, now)| was.get(id) != Some(now)) {
                self.happened.push_back(format!("{at:.1} s  {}: {now}", called(id)));
            }
            for (&id, then) in was.iter().filter(|(id, _)| !is.contains_key(id)) {
                self.happened.push_back(format!("{at:.1} s  {}: lives no more, it was {then}", called(id)));
            }
            while self.happened.len() > MOST_TOLD {
                self.happened.pop_front();
            }
        }
        self.bounds = self.stands.iter().find_map(|s| world.bounds(s.id)).map(|b| b.told());
        self.now = self
            .stands
            .iter()
            .map(|s| match (world.find(s.id), is.get(&s.id)) {
                (None, _) => format!("{}: gone", s.set),
                (_, Some(now)) => format!("{}: {now}", s.set),
                (_, None) => format!("{}: as it was placed", s.set),
            })
            .collect();
        self.was = Some(is);
    }

    /// The trial, for the corner of the window.
    pub fn lines(&self, clock: u64) -> String {
        let pace = match self.times() {
            0 => "stopped".to_string(),
            n => format!("{n}x"),
        };
        let gone = clock.saturating_sub(self.began.unwrap_or(clock)) as f32 / HZ;
        let mut out = format!("TRIAL of {}: {gone:.1} s, the clock {pace}  (, slower  . faster  Q and E tiny and person  F9 begins again)", self.name);
        if let Some(bounds) = &self.bounds {
            out += &format!("\n  each {bounds}: the box about it\n  aim at one: Shift+0 pauses it and lets it go on; P, then X takes it away");
        }
        for l in self.now.iter().chain(&self.happened) {
            out += &format!("\n  {l}");
        }
        out
    }
}

/// `,` and `.`, and what the things tried are by now.
pub fn watch(keys: Res<ButtonInput<KeyCode>>, trial: Option<ResMut<Trial>>, mut world: NonSendMut<Live>) {
    let Some(mut trial) = trial else { return };
    if keys.just_pressed(KeyCode::Comma) {
        trial.turn(false);
    }
    if keys.just_pressed(KeyCode::Period) {
        trial.turn(true);
    }
    if trial.asked.is_none_or(|t| t.elapsed() >= EVERY) {
        trial.asked = Some(Instant::now());
        trial.ask(&mut world.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plateau_engine::body::Body;
    use plateau_engine::live::{Action, Actor};
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::{Limits, PlayerState, SIZES};

    #[test]
    fn a_thing_is_set_out_and_what_becomes_of_it_is_told() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().canonicalize().unwrap();
        let (mut trial, save, character) = set_out(&here, &here.join("elements/modules/growing-oak.wasm"), "ann").unwrap();
        assert!(character.is_none() && save.ends_with("target/trials/growing-oak.plateau"));
        let save = plateau_engine::edit::WorldSave::load(&save).unwrap();
        assert!(save.elements.iter().all(|e| e.module == "elements/modules/growing-oak.wasm"));
        let mut world = World::open(save, None, &here, Limits::default(), ModuleCheck::Strict, SIZES[1].1).unwrap().0;
        let mut body = Body::standing(&mut world.combined(), [32.0, 60.0, 55.0], SIZES[1].1).unwrap();
        trial.ask(&mut world);
        assert_eq!(trial.now, ["in dry ground: acorn, waits: it grows with its foot in water, and that is dry", "in a puddle: acorn", "under a stone: acorn"]);
        assert!(trial.happened.is_empty());
        let run = |world: &mut World, body: &mut Body, frames: usize| {
            for _ in 0..frames {
                world.tick(4.0 / 60.0, Actor { id: "ann", body }, &PlayerState::default(), 0, 0);
            }
        };
        run(&mut world, &mut body, 60);
        trial.ask(&mut world);
        assert_eq!(&trial.now[..2], ["in dry ground: acorn, waits: it grows with its foot in water, and that is dry", "in a puddle: mature oak"]);
        assert!(trial.now[2].starts_with("under a stone: sapling, stopped: "), "{:?}", trial.now);
        assert!(trial.happened.iter().any(|h| h == "4.0 s  in a puddle: mature oak"), "{:?}", trial.happened);
        // Sawn through, what is left of it goes on under its own name.
        let wet = trial.stands[1].id;
        let hit = world.find(wet).unwrap().transform().local_to_world_point([0.0, 0.55, 0.0]);
        let tool = world.default_tool();
        assert!(world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Cut { id: wet, hit, dir: [1.0, 0.0, 0.0], tool, material: None }).is_done());
        trial.ask(&mut world);
        let lines = trial.lines(world.clock);
        for said in ["TRIAL of growing-oak: 4.0 s, the clock stopped", "each may grow to 3.7 m tall, 1.56 m out and 0.2 m deep, the size its author gave it", "in a puddle: gone", ": oak stump", "in a puddle: lives no more, it was mature oak"] {
            assert!(lines.contains(said), "no {said:?} in\n{lines}");
        }
        // Set out again, nothing has happened yet, and it waits as when it was first set out.
        (0..9).for_each(|_| trial.turn(true));
        assert_eq!(trial.times(), 64);
        let save = plateau_engine::edit::WorldSave::load(&here.join("target/trials/growing-oak.plateau")).unwrap();
        let mut world = World::open(save, None, &here, Limits::default(), ModuleCheck::Strict, SIZES[1].1).unwrap().0;
        trial.again();
        assert_eq!(trial.times(), 0);
        trial.ask(&mut world);
        assert!(trial.happened.is_empty() && trial.lines(world.clock).contains(": 0.0 s") && trial.now[1] == "in a puddle: acorn");
    }

    #[test]
    fn the_clock_is_slowed_to_a_stop_and_hurried() {
        let mut trial = Trial { name: String::new(), stands: vec![], speed: 1, first: 1, began: None, bounds: None, was: None, now: vec![], happened: VecDeque::new(), asked: None };
        let mut turned = |faster: bool, n: usize| {
            (0..n).for_each(|_| trial.turn(faster));
            trial.times()
        };
        assert_eq!((turned(true, 1), turned(true, 9), turned(false, 2), turned(false, 9), turned(true, 1)), (4, 64, 4, 0, 1));
    }

    #[test]
    fn a_character_is_tried_by_being_it() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().canonicalize().unwrap();
        let (trial, _, character) = set_out(&here, &here.join("characters/modules/nimble-tiny.wasm"), "ann").unwrap();
        assert!(trial.stands.is_empty() && character.unwrap().ends_with("characters/modules/nimble-tiny.wasm"));
        assert!(set_out(&here, &here.join("elements/tree"), "ann").err().unwrap().contains("nothing that keeps its laws"));
    }
}
