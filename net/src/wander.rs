//! A player no one plays: walks about a world, builds in it, presses what is there, sits down at
//! what can be driven and drives it. For seeing that a server and its players hold together, on as many
//! machines as there are.

use plateau_engine::body::{Body, Intent};
use plateau_engine::compose::euler_quat;
use plateau_engine::edit::{Edit, Shape};
use plateau_engine::live::{Action, Gaze, SculptTarget, TICK_HZ};
use plateau_engine::physics::Tool;
use plateau_engine::{Inputs, Material};

use crate::client::Online;
use crate::shows::{Doing as Shown, Showing};

/// The most things of its own one leaves standing: past it, it takes one back for each it sets down.
const MOST_STANDING: usize = 12;

/// How long it shows what it is about to do before it does it, in seconds.
const SHOWS_FOR: f32 = 0.8;
/// How long it carries something about.
const CARRIES_FOR: f32 = 3.0;

/// What one is up to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Doing {
    Walks,
    /// Drives the element it sits in, by its control, for so many seconds more.
    Drives { id: u32, control: u32, left: f32 },
}

pub struct Wanderer {
    dice: u64,
    doing: Doing,
    turn: f32,
    /// Seconds until it does something, and until it says where it is.
    next: f32,
    word: f32,
    /// What it is about to do, and in how many seconds.
    about_to: Option<(Action, f32)>,
    /// Whether it changes the world at all, or only walks.
    builds: bool,
    /// How much it has done.
    pub done: u32,
    pub refused: u32,
}

impl Wanderer {
    pub fn new(seed: u64, builds: bool) -> Wanderer {
        Wanderer { dice: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1, doing: Doing::Walks, turn: 0.0, next: 2.0, word: 0.0, about_to: None, builds, done: 0, refused: 0 }
    }

    fn roll(&mut self, n: u64) -> u64 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        (self.dice >> 11) % n.max(1)
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.roll(10_000) as f32 / 10_000.0
    }

    /// `dt` seconds of it, about `home`, in `online`'s world.
    pub fn step(&mut self, online: &mut Online, body: &mut Body, home: [f64; 2], dt: f32) {
        let me = online.replica.me().to_string();
        online.replica.take_moved(body);
        self.next -= dt;
        self.word -= dt;
        if body.seat.is_none() {
            if self.roll(40) == 0 {
                self.turn = self.between(-1.5, 1.5);
            }
            // Never far from home.
            let away = [home[0] - body.feet[0], home[1] - body.feet[2]];
            if away[0].hypot(away[1]) > 9.0 {
                body.yaw = (-away[0]).atan2(-away[1]) as f32;
                self.turn = 0.0;
            }
            body.yaw += self.turn * dt;
            let way = Intent { forward: 1.0, right: 0.0, run: self.roll(200) < 60, jump: self.roll(150) == 0 };
            let _ = body.step(&mut online.replica.world.walking(&me), way, dt);
        }
        if self.word <= 0.0 {
            self.word += 1.0 / 15.0;
            match self.doing {
                Doing::Drives { id, control, left } if body.seat.is_some() && left > 0.0 => {
                    let axes = online.replica.world.runtime.affordances_of(id).and_then(|a| a.controls.get(control as usize)).map_or(0, |c| c.axes.len());
                    let axes = (0..axes).map(|k| if k == 0 { 1.0 } else { self.turn.clamp(-1.0, 1.0) }).collect();
                    let inputs = Inputs { axes, ..Inputs::default() };
                    online.act(body, Action::Work { id, control, inputs, dt: 4.0 / TICK_HZ });
                    self.doing = Doing::Drives { id, control, left: left - 1.0 / 15.0 };
                }
                Doing::Drives { .. } if body.seat.is_some() => {
                    online.act(body, Action::Leave);
                    self.doing = Doing::Walks;
                }
                _ => {
                    self.doing = Doing::Walks;
                    let [fx, fz] = body.forward();
                    online.walk(body, Gaze { look: [fx, 0.0, fz], aim: body.feet.map(|c| c as f32), ..Gaze::default() });
                }
            }
        }
        if let Some((mut action, left)) = self.about_to.take() {
            if let Action::Drop { pos, rot } = &mut action {
                // It walks on with it.
                (*pos, *rot) = (before(body), euler_quat(body.yaw, 0.0, 0.0));
            }
            if left > dt {
                online.show(&Showing { tool: Tool::All, doing: shown(&action) });
                self.about_to = Some((action, left - dt));
            } else {
                online.show(&Showing::default());
                self.does(online, body, action);
            }
        } else if self.builds && self.next <= 0.0 && self.doing == Doing::Walks {
            self.next = self.between(0.8, 2.4);
            match self.something(online, body) {
                Some(action) if shown(&action) != Shown::Nothing => {
                    let left = if matches!(action, Action::Drop { .. }) { CARRIES_FOR } else { SHOWS_FOR };
                    self.about_to = Some((action, left));
                }
                Some(action) => self.does(online, body, action),
                None => {}
            }
        }
    }

    fn does(&mut self, online: &mut Online, body: &mut Body, action: Action) {
        match online.act(body, action) {
            Some(o) if o.is_done() => self.done += 1,
            Some(_) => self.refused += 1,
            None => {}
        }
    }

    /// Something to do where one stands.
    fn something(&mut self, online: &mut Online, body: &Body) -> Option<Action> {
        let me = online.replica.me().to_string();
        let world = &online.replica.world;
        let [fx, fz] = body.forward();
        let before = before(body);
        if world.held_by(&me).is_some() {
            return Some(Action::Drop { pos: before, rot: euler_quat(body.yaw, 0.0, 0.0) });
        }
        let mine: Vec<u32> = world.placed.iter().map(|p| p.id).filter(|id| world.owner_of(*id) == Some(&me)).collect();
        if mine.len() > MOST_STANDING {
            return Some(Action::Remove { id: mine[self.roll(mine.len() as u64) as usize] });
        }
        if let Some((id, seat, _)) = world.seats_near(body.feet, 2.0).first().copied()
            && world.sitter_of(id, seat).is_none()
        {
            if let Some(control) = world.runtime.affordances_of(id).and_then(|a| a.controls.iter().position(|c| c.seat == Some(seat))) {
                self.doing = Doing::Drives { id, control: control as u32, left: self.between(3.0, 8.0) };
            }
            return Some(Action::Sit { id, seat });
        }
        match self.roll(10) {
            0..4 => {
                let placed: Vec<&String> = online.placed.iter().filter(|m| !m.contains("characters")).collect();
                let module = placed.get(self.roll(placed.len() as u64) as usize)?.to_string();
                Some(Action::Place { module, pos: before, yaw: body.yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(self.roll(1000)), params: Vec::new() })
            }
            4 | 5 => {
                let shape = Shape::Sphere { radius: self.between(0.2, 0.7) };
                let edit = if self.roll(2) == 0 { Edit::carve(shape, before, 0.1, None, body.size) } else { Edit::add(shape, before, 0.1, Material::Soil, body.size) };
                Some(Action::Sculpt { edit, hit: before, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } })
            }
            6 => Some(Action::Undo),
            7 | 8 => Some(Action::Grab { id: *mine.last()? }),
            _ => Some(Action::Press { gaze: Gaze { look: [fx, 0.0, fz], aim: before, hit: (*mine.first()?, 1), using: false } }),
        }
    }
}

/// Where it sets things down: a step or two before it.
fn before(body: &Body) -> [f32; 3] {
    let [fx, fz] = body.forward();
    [body.feet[0] as f32 + 2.5 * fx, body.feet[1] as f32, body.feet[2] as f32 + 2.5 * fz]
}

/// What the others are shown of `action` before it is done.
fn shown(action: &Action) -> Shown {
    match action {
        Action::Sculpt { edit, .. } => Shown::Sculpts { shape: edit.shape, at: edit.center, material: edit.material },
        Action::Place { module, pos, yaw, scale, params, .. } => Shown::Places { module: module.clone(), pos: *pos, rot: euler_quat(*yaw, 0.0, 0.0), scale: *scale, params: params.clone() },
        Action::Drop { pos, rot } => Shown::Carries { pos: *pos, rot: *rot },
        _ => Shown::Nothing,
    }
}
