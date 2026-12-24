//! A thing one made, or the character one is, given another version of itself (`L`; ISLAND_PLAN.md,
//! I4): the versions the Gallery has that were made from the one it is, looked at one after another,
//! and one of them taken or none.
//!
//! - **`L`**: the first version made from what is aimed at, one's own; **`L`** again, the next;
//!   after the last, none. **`Shift+L`**: of the character one is.
//! - **`Enter`**: it becomes that version. **`Esc`**: it stays as it is.
//!
//! What the version changes, how it does in its tests and what comes of it on a copy of the world
//! (`plateau_engine::revision::propose`) is worked out beside the window, which goes on meanwhile;
//! until it is there, and where a test broke or the copy refused it, `Enter` does nothing. The ghost
//! is the thing as it stood in that copy after its clock had run.
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bevy::prelude::*;
use plateau_engine::Scene;
use plateau_engine::body::Body;
use plateau_engine::compose::PlacementTransform;
use plateau_engine::gallery::{Gallery, Manifest};
use plateau_engine::live::{Action, World};
use plateau_engine::revision::{Change, Proposal, propose};

use crate::scene::build_merged_mesh;
use crate::{Asking, EditCtx, Player, aimed_element};

/// The most changes told at once.
const MOST_TOLD: usize = 8;

type Answer = (Result<Proposal, String>, Option<(Scene, PlacementTransform)>);

/// What is being looked at (`L`), if anything.
#[derive(Resource, Default)]
pub struct Refine(Option<Shown>);

/// One thing, the versions made from it, and the one shown.
struct Shown {
    /// The element, or `None` for the character one is.
    id: Option<u32>,
    name: String,
    /// The bytes it is made of, by their hash.
    from: String,
    offers: Vec<Manifest>,
    at: usize,
    coming: Mutex<Receiver<Answer>>,
    answer: Option<Result<Proposal, String>>,
    /// What it became in the copy, and where it stood there.
    ghost: Option<(Scene, PlacementTransform)>,
    mesh: Option<Handle<Mesh>>,
}

/// Works out, beside the window, what `to` would make of `id` in the world as it is.
fn ask(world: &World, who: &str, body: &Body, id: Option<u32>, from: &str, to: &Manifest) -> Mutex<Receiver<Answer>> {
    let (send, coming) = channel();
    let (root, save, who, body, from, to) = (world.root.clone(), world.to_save(), who.to_string(), body.clone(), from.to_string(), to.clone());
    std::thread::spawn(move || {
        let mut seen = None;
        let mut look = |copy: &mut World, after: bool| {
            if let (true, Some(id)) = (after, id) {
                seen = copy.runtime.drawn_scene_of(id).cloned().zip(copy.find(id).map(|pl| pl.transform()));
            }
        };
        let answer = propose(&root, save, &who, body, id, &from, &to, &[], &mut look);
        // No one listens once another is looked at.
        let _ = send.send((answer, seen));
    });
    Mutex::new(coming)
}

impl Refine {
    pub fn is_showing(&self) -> bool {
        self.0.is_some()
    }

    /// `L` on `id` (`None`: the character `who` is): its first version, or the next one if it is
    /// looked at already. What to say.
    fn turn(&mut self, world: &World, who: &str, body: &Body, id: Option<u32>) -> Option<String> {
        let (name, sha) = match id {
            Some(id) => {
                let name = world.element_name(id);
                if world.owner_of(id) != Some(who) {
                    return Some(format!("only its owner can give {name} another version (L)"));
                }
                (name, world.find(id).and_then(|pl| world.catalog.sha256_of(&pl.module))?.to_string())
            }
            None => match world.active_character(who) {
                Some(c) => (c.spec.body.name.clone(), c.sha256.clone()),
                None => return Some("you are no character: J becomes one (Plain Person moves as you do), which can then be given another version (Shift+L)".into()),
            },
        };
        let (offers, at) = match self.0.take() {
            Some(was) if was.id == id && was.from == sha => {
                if was.at + 1 == was.offers.len() {
                    return Some(format!("{name} stays as it is"));
                }
                (was.offers, was.at + 1)
            }
            _ => (Gallery::at(&world.root).descendants(&sha), 0),
        };
        let Some(to) = offers.get(at) else {
            return Some(format!("no version made from {name} ({}) is in the Gallery: `plateau gallery remix {}` begins one", &sha[..12], &sha[..12]));
        };
        let coming = ask(world, who, body, id, &sha, to);
        self.0 = Some(Shown { id, name, from: sha, offers, at, coming, answer: None, ghost: None, mesh: None });
        None
    }

    /// Takes what was worked out, once it is there. Whether it came just now.
    fn poll(&mut self) -> bool {
        let Some(shown) = self.0.as_mut().filter(|s| s.answer.is_none()) else { return false };
        let came = shown.coming.get_mut().map_or(Err(TryRecvError::Disconnected), |c| c.try_recv());
        match came {
            Ok((answer, ghost)) => {
                shown.answer = Some(answer);
                shown.ghost = ghost;
            }
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => shown.answer = Some(Err("it could not be tried".into())),
        }
        true
    }

    /// `Enter`: the action that makes it so, or why there is none yet.
    fn take(&mut self) -> Result<Action, String> {
        let shown = self.0.as_ref().ok_or("nothing is looked at")?;
        let proposal = match &shown.answer {
            None => return Err("it is still being tried".into()),
            Some(Err(why)) => return Err(why.clone()),
            Some(Ok(p)) => p,
        };
        if let Some(why) = proposal.refusal() {
            return Err(why);
        }
        let up = proposal.outlook.as_ref().map_err(String::clone)?.upgrade.clone();
        let module = shown.offers[shown.at].placed_path();
        let action = Action::Upgrade { id: shown.id, module, from: up.from, to: up.to, params: up.params, parted: Vec::new() };
        self.0 = None;
        Ok(action)
    }

    /// What is looked at, for the corner of the window.
    pub fn lines(&self) -> Option<String> {
        let shown = self.0.as_ref()?;
        let to = &shown.offers[shown.at];
        let mut out = format!("VERSION {} of {}: {} to {} by {}  (", shown.at + 1, shown.offers.len(), shown.name, to.authored.name, to.authored.author);
        let next = if shown.at + 1 < shown.offers.len() { "L next, " } else { "" };
        match &shown.answer {
            None => out += &format!("being tried on a copy..., {next}Esc leaves it)"),
            Some(Err(why)) => out += &format!("{next}Esc leaves it)\n  refused: {why}"),
            Some(Ok(p)) => {
                let refusal = p.refusal();
                out += &format!("{}{next}Esc leaves it)", if refusal.is_none() { "Enter makes it so, " } else { "" });
                for c in p.changes.iter().take(MOST_TOLD).map(Change::to_string) {
                    out += &format!("\n  {c}");
                }
                if p.changes.len() > MOST_TOLD {
                    out += &format!("\n  and {} more: `plateau gallery review {}`", p.changes.len() - MOST_TOLD, &to.sha256[..12]);
                }
                match refusal {
                    Some(why) => out += &format!("\n  refused: {why}"),
                    None => {
                        out += &match p.tried.len() {
                            0 => "\n  it has no tests".to_string(),
                            1 => "\n  it kept its test".to_string(),
                            n => format!("\n  it kept all {n} of its tests"),
                        };
                        if let Ok(o) = &p.outlook {
                            for l in o.upgrade.notes.iter().chain(&o.seen) {
                                out += &format!("\n  on a copy: {l}");
                            }
                        }
                    }
                }
            }
        }
        Some(out)
    }

    /// The ghost of it: its mesh and where it stands in the world.
    pub fn ghost(&self) -> Option<(Handle<Mesh>, PlacementTransform)> {
        let shown = self.0.as_ref()?;
        Some((shown.mesh.clone()?, shown.ghost.as_ref()?.1))
    }
}

/// `L`, `Enter` and `Esc`, and what was worked out since.
pub fn refine_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    if ctx.refine.is_showing() && ctx.refine.poll() && let Some(shown) = &mut ctx.refine.0 {
        shown.mesh = shown.ghost.as_ref().and_then(|(scene, _)| build_merged_mesh(scene, false)).map(|(mesh, _)| ctx.meshes.add(mesh));
    }
    // Gone, or another version by now: there is nothing to decide.
    let me = ctx.sculpt.player_id.clone();
    let world = &ctx.world.0;
    let stale = ctx.refine.0.as_ref().is_some_and(|s| match s.id {
        Some(id) => world.find(id).and_then(|pl| world.catalog.sha256_of(&pl.module)) != Some(s.from.as_str()),
        None => world.active_character(&me).map(|c| c.sha256.as_str()) != Some(s.from.as_str()),
    });
    if stale {
        ctx.refine.0 = None;
    }
    if ctx.refine.is_showing() && a.keys.just_pressed(KeyCode::Escape) {
        ctx.refine.0 = None;
        return player.say("it stays as it is");
    }
    if ctx.refine.is_showing() && a.keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
        match ctx.refine.take() {
            Ok(action) => drop(ctx.apply(player, action)),
            Err(why) => player.say(why),
        }
        return;
    }
    if a.ctrl || !a.keys.just_pressed(KeyCode::KeyL) {
        return;
    }
    if ctx.carry.is_carrying() {
        return player.say("put down what you carry first (G)");
    }
    let id = if a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        None
    } else {
        // The one looked at goes on being it wherever one looks since.
        match aimed_element(ctx, a, a.reach * 10.0).map(|(id, _)| id).or(ctx.refine.0.as_ref().and_then(|s| s.id)) {
            Some(id) => Some(id),
            None => return player.say("aim at a thing of yours to see the versions made from it (L), or Shift+L for the character you are"),
        }
    };
    if let Some(said) = ctx.refine.turn(&ctx.world.0, &me, &player.body, id) {
        player.say(said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plateau_engine::edit::{SavedTile, WorldSave};
    use plateau_engine::gallery::{Authored, Intake, Kind, Lineage, Relation, Reuse};
    use plateau_engine::live::Actor;
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::revision::GROUND;
    use plateau_engine::trial::{Case, Expect, Step, Tests};
    use plateau_engine::{Limits, SIZES};
    use std::path::PathBuf;

    fn entry(gallery: &Gallery, repo: &std::path::Path, name: &str, parent: Option<&str>, can: &str) -> Manifest {
        let bytes = std::fs::read(repo.join(format!("elements/modules/{name}.wasm"))).unwrap();
        let expect = Expect { can: vec![can.into()], ..Expect::default() };
        let case = Case { name: format!("it can {can}"), wet: false, size: 1.7, scale: 0.5, params: Default::default(), steps: vec![Step::Expect(expect)] };
        let authored = Authored {
            name: name.into(), description: String::new(), tags: vec![], author: "test".into(), license: "test".into(), reuse: Reuse::Remix,
            tests: Tests { cases: vec![case], changed: vec![] },
        };
        let lineage = parent.map_or(Lineage::NEW, |p| Lineage { relation: Relation::Remix, parent: Some(p.into()) });
        let intake = Intake { kind: Kind::Element, stem: name.into(), authored, lineage, source: None, pictures: vec![], prompt: None, imported_from: None, toolchain: "test".into() };
        gallery.add(&bytes, intake).unwrap().0
    }

    /// `L`, `L`, `Enter`: the versions made from a thing one after another, each tried first; one
    /// that breaks its test is not taken, one that keeps them is, and the world is as it was till then.
    #[test]
    fn a_version_is_looked_at_and_then_taken_or_left() {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let root = std::env::temp_dir().join(format!("plateau-refine-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("areas/modules")).unwrap();
        std::fs::copy(repo.join(GROUND), root.join(GROUND)).unwrap();
        let gallery = Gallery::at(&root);
        let tree = entry(&gallery, &repo, "tree", None, "solid");
        let bad = entry(&gallery, &repo, "growing-oak", Some(&tree.sha256), "seat");
        let good = entry(&gallery, &repo, "spreading-oak", Some(&tree.sha256), "grows");

        let mut save = WorldSave::new("Refined", 1, vec![]);
        save.tiles.push(SavedTile { at: [0, 0], module: GROUND.into(), seed: 1 });
        let mut world = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, SIZES[1].1).unwrap().0;
        let mut body = Body::standing(&mut world.combined(), [32.0, 60.0, 38.0], SIZES[1].1).unwrap();
        let ground = Body::standing(&mut world.combined(), [32.0, 60.0, 32.0], SIZES[1].1).unwrap().feet.map(|c| c as f32);
        let place = Action::Place { module: tree.placed_path(), pos: ground, yaw: 0.0, rot: None, scale: 0.5, fitted: false, opening: None, seed: None, params: vec![] };
        assert!(world.apply_settled(Actor { id: "ann", body: &mut body }, place).is_done());
        let before = world.to_save();

        let mut refine = Refine::default();
        let answered = |refine: &mut Refine| {
            assert!(refine.lines().unwrap().contains("being tried"), "{:?}", refine.lines());
            assert_eq!(refine.take().unwrap_err(), "it is still being tried");
            let began = std::time::Instant::now();
            while !refine.poll() {
                assert!(began.elapsed().as_secs() < 120, "no answer");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        assert!(refine.turn(&world, "bea", &body, Some(1)).unwrap().contains("only its owner"));
        assert!(refine.turn(&world, "ann", &body, None).unwrap().contains("no character"));
        assert_eq!(refine.turn(&world, "ann", &body, Some(1)), None);
        assert_eq!(refine.0.as_ref().unwrap().offers.iter().map(|m| &m.sha256).collect::<Vec<_>>(), [&bad.sha256, &good.sha256]);
        answered(&mut refine);
        assert!(refine.take().unwrap_err().contains("it broke the test \"it can seat\""));
        assert!(!refine.lines().unwrap().contains("Enter"), "{:?}", refine.lines());

        assert_eq!(refine.turn(&world, "ann", &body, Some(1)), None);
        answered(&mut refine);
        let lines = refine.lines().unwrap();
        for said in ["VERSION 2 of 2: Oak Tree to spreading-oak", "Enter makes it so", "it kept its test", "on a copy: it begins as an old oak"] {
            assert!(lines.contains(said), "no {said:?} in\n{lines}");
        }
        assert!(refine.0.as_ref().unwrap().ghost.is_some());
        assert_eq!(world.to_save(), before, "looked at, nothing is changed");
        // Once more, and it is left; again from the first, and it is taken.
        assert_eq!(refine.turn(&world, "ann", &body, Some(1)).unwrap(), "Oak Tree stays as it is");
        assert!(!refine.is_showing());
        for _ in 0..2 {
            assert_eq!(refine.turn(&world, "ann", &body, Some(1)), None);
        }
        answered(&mut refine);
        let action = refine.take().unwrap();
        assert!(world.apply_settled(Actor { id: "ann", body: &mut body }, action).is_done());
        assert_eq!(world.find(1).unwrap().module, good.placed_path());
        assert!(refine.turn(&world, "ann", &body, Some(1)).unwrap().contains("no version made from Spreading oak"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
