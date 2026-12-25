//! What I5's tests stand on: a world opened from the walled garden or the bare ground, its players kept
//! by the world, and the few things every one of them does.
#![allow(dead_code)]

use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, Actor, Outcome, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::WorldMode;
use plateau_engine::{Limits, laws};

pub const DIGGER: &str = "characters/modules/digger.wasm";
pub const LOG: &str = "elements/modules/log.wasm";

pub fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

pub fn garden() -> WorldSave {
    let mut save = WorldSave::new("I5", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 1 });
    save
}

/// The same in world mode, where material counts and tools are what they are.
pub fn survival() -> WorldSave {
    let mut save = garden();
    save.mode = WorldMode::World;
    save.rules.economy = true;
    save
}

pub fn open(save: WorldSave) -> World {
    World::open(save, None, repo(), Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
}

pub fn reopened(w: &World) -> World {
    open(WorldSave::from_text(&w.sealed_save().unwrap().to_text()).unwrap())
}

/// A body `size` tall standing at `(x, z)`.
pub fn stand(w: &mut World, x: f32, z: f32, size: f32) -> Body {
    Body::standing(&mut w.combined(), [x as f64, 3.0, z as f64], size).unwrap()
}

/// `who` comes into the world where `body` is.
pub fn join(w: &mut World, who: &str, mut body: Body) {
    let out = w.apply(Actor { id: who, body: &mut body }, Action::Join);
    assert!(out.is_done(), "{out:?}");
}

pub fn act(w: &mut World, who: &str, action: Action) -> Outcome {
    let mut body = w.body_of(who).cloned().unwrap_or_else(|| panic!("{who} is in the world"));
    w.apply_settled(Actor { id: who, body: &mut body }, action)
}

pub fn done(w: &mut World, who: &str, action: Action) -> String {
    let out = act(w, who, action);
    assert!(out.is_done(), "{out:?}");
    out.said().unwrap_or_default().to_string()
}

/// Asks for what is refused: why, the world as it was to the bit.
pub fn refused(w: &mut World, who: &str, action: Action) -> String {
    let before = w.hash();
    let told = format!("{action:?}");
    match act(w, who, action) {
        Outcome::Denied(why) => {
            assert_eq!(w.hash(), before, "refused, and the world changed: {why}");
            why
        }
        other => panic!("{told} was to be refused: {other:?}"),
    }
}

pub fn become_as(w: &mut World, who: &str, module: &str, height: f32) {
    done(w, who, Action::Become { module: module.into(), params: vec![height], seed: Some(1) });
}

pub fn element(name: &str) -> String {
    format!("elements/modules/{name}.wasm")
}

pub fn place(w: &mut World, who: &str, name: &str, pos: [f32; 3], scale: f32) -> u32 {
    place_with(w, who, name, pos, 0.0, scale, vec![])
}

pub fn place_with(w: &mut World, who: &str, name: &str, pos: [f32; 3], yaw: f32, scale: f32, params: Vec<f32>) -> u32 {
    let module = if name.contains('/') { name.to_string() } else { element(name) };
    let out = act(w, who, Action::Place { module, pos, yaw, rot: None, scale, fitted: false, opening: None, seed: Some(5), params });
    match out {
        Outcome::Done(s) => s.added[0],
        other => panic!("{name}: {other:?}"),
    }
}

/// The clock run on `ticks` ticks, as the window runs it, by `who`.
pub fn wait(w: &mut World, who: &str, ticks: u32) {
    let mut body = w.body_of(who).cloned().unwrap();
    let ps = plateau_engine::PlayerState { feet: body.feet.map(|c| c as f32), size: body.size, ..Default::default() };
    for _ in 0..ticks {
        w.tick(1.0 / 60.0, Actor { id: who, body: &mut body }, &ps, 0, 0);
        while w.unsettled() {
            w.apply(Actor { id: who, body: &mut body }, Action::Settle);
        }
    }
}

pub fn laws_hold(w: &mut World) {
    laws::world_graph(w).unwrap().unwrap();
}

/// The way from `who`'s eyes to `at`.
pub fn toward(w: &World, who: &str, at: [f32; 3]) -> [f32; 3] {
    let eye = w.body_of(who).unwrap().eye();
    [0, 1, 2].map(|a| at[a] - eye[a] as f32)
}

/// `who` stands at `(x, z)` now, as they walked there.
pub fn walk_to(w: &mut World, who: &str, x: f32, z: f32) {
    let old = w.body_of(who).cloned().unwrap();
    let from = [x as f64, old.feet[1] + old.size as f64, z as f64];
    let feet = Body::standing(&mut w.combined(), from, old.size).unwrap().feet;
    let mut body = Body { feet, ..old };
    let out = w.apply(Actor { id: who, body: &mut body }, Action::Walk { velocity: [0.0; 3], on: None, gaze: Default::default() });
    assert!(!matches!(out, Outcome::Denied(_)), "{out:?}");
}

/// `save`, its tile some third person's who lets everyone do anything: so two may work side by side.
pub fn free_for_all(mut save: WorldSave) -> WorldSave {
    use plateau_engine::rules::{AreaPolicy, RolePolicy};
    save.rules.set_area(AreaPolicy { visitor_policy: RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, ..AreaPolicy::owned([0, 0], "cal") });
    save
}
