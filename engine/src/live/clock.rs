//! The world's clock and its players as a session orders them (`WORLD_PLAN.md`, R3): the actions by
//! which every replica of a shared world runs its scripts itself, alike.
//!
//! Alone, a window logs each frame's clock and durable wakes (`Action::Advance`),
//! then the ordinary scripts' effects. In a session the authority orders the scripts:
//! - `Action::BeginTick`: advance the clock before the first switch press in a batch.
//! - `Action::Tick`: the clock run so many ticks, as the session says. The scripts run, told of
//!   every player as the world has them; what they ask of solids and ties is done, the bodies of
//!   parts are stepped, what is tied to a player is drawn after them. One line, however much it did.
//! - `Action::Walk`: where a player is and what they look at, as their own window moved them.
//! - `Action::Press`: `F`, told the scripts as part of the action.
//!
//! What a script does to a player (an impulse, something said) is no part of the world: each window
//! takes what is its own player's (`Changes::told`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::action::{Action, Actor, Outcome, Summary};
use super::moves::Ran;
use super::World;
use crate::body::Body;
use crate::scene::{Applied, is_area_owner};
use crate::{PlayerState, Seen};

/// The most ticks one `Action::Tick` runs: a session behind its time runs slower, as a window does.
pub const MOST_TICKS: u32 = super::TICKS_PER_FRAME;
/// How far off, in metres, others hear what a script tells a player.
pub const EARSHOT: f64 = 8.0;
/// How often a `Tick` settles further what its scripts' moves set falling, at most.
const MOST_SETTLES: usize = 8;

/// What a player looks at and does with their hands, as scripts are told of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gaze {
    /// Which way they look.
    pub look: [f32; 3],
    /// Where what they look at is.
    pub aim: [f32; 3],
    /// The instance they aim at, by its owner and id; `(0, 0)` for none.
    pub hit: (u32, u32),
    /// Whether they hold `F`.
    pub using: bool,
}

impl Gaze {
    pub fn is_finite(&self) -> bool {
        self.look.iter().chain(&self.aim).all(|c| c.is_finite())
    }
}

/// What a script did to a player: told to their window, which does it to their body.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    /// The player: who pressed, else who was nearest the script's element or tile.
    pub player: String,
    /// Whose script it was.
    pub owner: u32,
    pub impulse: [f32; 3],
    pub said: Option<String>,
}

impl World {
    /// `player` as the scripts are told of them, their body as `body`: what they look at as they last
    /// said (`Walk`, `Press`), or straight ahead.
    fn seen_as(&self, player: &str, body: &Body) -> Seen {
        let state = self.player_state_of(body);
        match self.gazes.get(player) {
            Some(g) => Seen { state: PlayerState { look: g.look, aim: g.aim, target: g.hit.1, holding_use: g.using, ..state }, hit: g.hit },
            None => Seen { state, hit: (0, 0) },
        }
    }

    /// Every player in the world but `except`, as the scripts are told of them, in order of id.
    pub(super) fn others_seen(&self, except: Option<&str>) -> Vec<Seen> {
        self.players.iter().filter(|(p, _)| Some(p.as_str()) != except).map(|(p, b)| self.seen_as(p, b)).collect()
    }

    /// `Action::Walk`: the actor is where they are, going as fast as `velocity`, on the ground if
    /// `on` something, looking at what `gaze` says.
    pub(super) fn walk(&mut self, actor: &mut Actor<'_>, velocity: [f32; 3], on: Option<crate::Material>, gaze: Gaze) -> Outcome {
        if !velocity.iter().all(|v| v.is_finite()) || !gaze.is_finite() {
            return Outcome::Denied("no one can be there".into());
        }
        actor.body.velocity = velocity;
        actor.body.on = on;
        self.gazes.insert(actor.id.to_string(), gaze);
        // Nothing of the world's but where they are.
        Outcome::Unchanged(String::new())
    }

    /// `Action::Press`: the actor used what they look at, if the rule book lets them; the scripts
    /// answer (`World::interact`), and what they ask is done as part of it.
    pub(super) fn press(&mut self, actor: &mut Actor<'_>, gaze: Gaze) -> Outcome {
        if !gaze.is_finite() {
            return Outcome::Denied("no one can look there".into());
        }
        self.bring_in(actor.id, actor.body);
        self.gazes.insert(actor.id.to_string(), gaze);
        let at = actor.body.feet.map(|c| c as f32);
        if self.has_switch(gaze.hit.0) {
            let may = self.may_interact(actor, at);
            return if may.is_done() { self.press_switch(actor, gaze.hit) } else { may };
        }
        let (outcome, rest) = self.together(|world| {
            let may = world.apply(Actor { id: actor.id, body: &mut *actor.body }, Action::Interact { at });
            if may.is_done() {
                let seen = world.seen_as(actor.id, actor.body);
                let effects = world.interact(Actor { id: actor.id, body: &mut *actor.body }, &seen.state, seen.hit.0, seen.hit.1);
                let who = actor.id.to_string();
                world.tell(effects, &|_| Some(who.clone()));
            }
            may
        });
        match outcome {
            Outcome::Done(_) => self.summed(rest),
            refused => refused,
        }
    }

    /// `Action::Tick`: the clock run `ticks` ticks for everyone in the world. What the scripts ask
    /// is the world's, not any player's: none of it is theirs to undo. In a world no one is in,
    /// time stands still.
    pub(super) fn run_clock(&mut self, ticks: u32) -> Outcome {
        if ticks == 0 || ticks > MOST_TICKS {
            return Outcome::Denied(format!("the clock runs 1 to {MOST_TICKS} ticks at a time"));
        }
        // Something is always asked as someone, who what it moves may carry: the first of them.
        let Some((id, body)) = self.players.first_key_value() else {
            // The last player could have departed during the input phase.
            if self.tick_open {
                self.advance_lives(None);
            }
            return Outcome::Unchanged("no one is in the world".into());
        };
        let (id, mut body) = (id.clone(), body.clone());
        self.finish_all_falls(None);
        let before: BTreeMap<String, ([f64; 3], f32)> = self.players.iter().map(|(p, b)| (p.clone(), (b.feet, b.yaw))).collect();
        let changes = self.history.undo.len();
        // Moved by an earlier line and not yet told, they are told of both.
        let untold = self.moved_bodies.clone();
        let seen = self.others_seen(None);
        self.in_clock = true;
        let ((), done) = self.together(|world| {
            let mut ran = Ran::default();
            world.run_scripts(ticks, &seen, &mut ran, None);
            let mut effects = world.after_scripts(Actor { id: &id, body: &mut body }, ran);
            let near = |owner: u32| world.nearest_player(owner);
            effects.retain(|a| a.impulse != [0.0; 3] || a.said.is_some());
            let whom: BTreeMap<u32, Option<String>> = effects.iter().map(|a| (a.owner, near(a.owner))).collect();
            world.tell(effects, &|owner| whom.get(&owner).cloned().flatten());
            for _ in 0..MOST_SETTLES {
                if !world.unsettled() {
                    break;
                }
                world.apply(Actor { id: &id, body: &mut body }, Action::Settle);
            }
        });
        self.in_clock = false;
        self.lapse_stakes();
        self.lapse_tiles();
        self.count_played(u64::from(ticks));
        self.history.undo.truncate(changes);
        if self.players.contains_key(&id) {
            self.players.insert(id, body);
        }
        // Whom it moved is given their body back when they next act.
        let moved: Vec<String> = self.players.iter().filter(|(p, b)| before.get(*p) != Some(&(b.feet, b.yaw))).map(|(p, _)| p.clone()).collect();
        self.moved_bodies.extend(untold.into_iter().chain(moved));
        self.summed(done)
    }

    /// Runs `what` as one action: the actions it applies are not logged, and bring no one into the
    /// world. What it came to, and what came of each.
    fn together<T>(&mut self, what: impl FnOnce(&mut World) -> T) -> (T, Vec<Outcome>) {
        let outer = self.within.replace(Vec::new());
        let out = what(self);
        (out, std::mem::replace(&mut self.within, outer).unwrap_or_default())
    }

    /// One outcome of `done`'s: nothing, if none did anything.
    fn summed(&self, done: Vec<Outcome>) -> Outcome {
        let mut sum: Option<Summary> = None;
        for o in done {
            if let Outcome::Done(s) = o {
                match &mut sum {
                    Some(sum) => sum.add(s),
                    None => sum = Some(s),
                }
            }
        }
        match sum {
            Some(s) => Outcome::Done(Summary { edits: self.edits.len(), elements: self.placed.len(), ..s }),
            None => Outcome::Unchanged(String::new()),
        }
    }

    /// The player nearest the element or tile `owner`, as its script is told of them (`nearest`).
    pub(super) fn nearest_player(&self, owner: u32) -> Option<String> {
        let flat = is_area_owner(owner);
        let at = if flat { self.region.region.middle_of(owner)? } else { self.find(owner)?.pos };
        let far = |b: &Body| (0..3).filter(|a| !(flat && *a == 1)).map(|a| (b.feet[a] as f32 - at[a]).powi(2)).sum::<f32>();
        self.players.iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|(p, _)| p.clone())
    }

    /// What scripts did to players, kept for their windows. What one is told, those near them hear
    /// (R6).
    fn tell(&mut self, effects: Vec<Applied>, whom: &dyn Fn(u32) -> Option<String>) {
        for a in effects {
            if (a.impulse != [0.0; 3] || a.said.is_some())
                && let Some(player) = whom(a.owner)
            {
                if let (Some(said), Some(at)) = (&a.said, self.players.get(&player).map(|b| b.feet)) {
                    let near = self.players.iter().filter(|(p, b)| **p != player && (0..3).map(|k| (b.feet[k] - at[k]).powi(2)).sum::<f64>() <= EARSHOT * EARSHOT);
                    let heard = near.map(|(p, _)| Told { player: p.clone(), owner: a.owner, impulse: [0.0; 3], said: Some(said.clone()) });
                    self.changes.told.extend(heard);
                }
                self.changes.told.push(Told { player, owner: a.owner, impulse: a.impulse, said: a.said });
            }
        }
    }
}
