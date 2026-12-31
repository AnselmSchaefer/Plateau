//! What a player had done that the server's world has not, as they come in to it again: what it never
//! answered (its window went on by itself while the server was gone), and what it had answered and lost
//! as it broke down before it saved. Whoever comes in again as that player asks it all once more, in
//! order, each from where they stood, and is told what could not be done now.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use plateau_engine::body::Body;
use plateau_engine::edit::Op;
use plateau_engine::live::{Action, LoggedPlayer, Outcome, SculptTarget, Stood, World};
use plateau_engine::session::{Did, Submission};
use serde::{Deserialize, Serialize};

use crate::client::{Online, Standing};

/// How long all of it may take, and how long one answer is waited for.
const ALL_WITHIN: Duration = Duration::from_secs(60);
const ANSWERED_WITHIN: Duration = Duration::from_secs(15);
/// How far from where they last were what they do next is done as if they had come in there, in their
/// heights: a server lets no one go so far at once.
const FAR: f64 = 0.5;

/// What things are, by module and seed: another may go by the same id in the world one comes back to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Things(BTreeMap<u32, (String, u64)>);

/// The most of them remembered.
const MOST_THINGS: usize = 1024;

impl Things {
    /// Remembers those `action` names, as they are in `world`.
    pub(crate) fn note(&mut self, world: &World, action: &Action) {
        if change(action).is_none() {
            return;
        }
        action.clone().rename_elements(&mut |id| {
            if let Some(pl) = world.find(*id) {
                self.0.insert(*id, (pl.module.clone(), pl.seed));
            }
        });
        // An old one has a low id.
        while self.0.len() > MOST_THINGS {
            self.0.pop_first();
        }
    }

    /// Whether `id` is the same in `world`.
    fn is_there(&self, world: &World, id: u32) -> bool {
        self.0.get(&id).is_some_and(|of| world.find(id).is_some_and(|pl| (&pl.module, pl.seed) == (&of.0, of.1)))
    }
}

/// What a window hands to the one that comes in after it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Left {
    /// Which start of the server the window was in.
    life: String,
    /// Changes the server made, lately.
    did: Vec<Did>,
    /// Those it had not answered.
    asked: Vec<Submission>,
    /// What the things they name are.
    things: Things,
    /// Where the player was in the end.
    stood: Stood,
}

/// What `action` is, as one is told of it, if it changes the world. What only goes on while it is done
/// (walking, rowing, a handle held) is over.
fn change(action: &Action) -> Option<[&'static str; 2]> {
    Some(match action {
        Action::Sculpt { edit, .. } if edit.op == Op::Add => ["stroke put down", "strokes put down"],
        Action::Sculpt { .. } => ["stroke dug", "strokes dug"],
        Action::Place { .. } => ["thing set down", "things set down"],
        Action::Remove { .. } => ["thing taken away", "things taken away"],
        Action::Cut { .. } => ["cut", "cuts"],
        Action::Grab { .. } | Action::Drop { .. } | Action::Return | Action::Shove { .. } | Action::Fit { .. } | Action::Unfit { .. } => ["thing moved", "things moved"],
        Action::Fuel { .. } => ["engine fuelled", "engines fuelled"],
        Action::Stow { .. } => ["thing put by", "things put by"],
        Action::Use { .. } => ["stroke with a tool", "strokes with a tool"],
        Action::StartProject { .. } => ["building begun", "buildings begun"],
        Action::BuildStep { .. } => ["step built", "steps built"],
        Action::Undo | Action::Redo | Action::TakeBack { .. } => ["thing undone or redone", "things undone or redone"],
        Action::Stake { .. } | Action::Fence | Action::Unstake { .. } | Action::Welcome { .. } => ["change of a plot", "changes of a plot"],
        Action::Walk { .. } | Action::Work { .. } | Action::Steer { .. } | Action::Pilot { .. } | Action::Press { .. } | Action::Interact { .. } | Action::Sit { .. } | Action::Leave | Action::Join | Action::Depart | Action::Settle => return None,
        _ => ["other change", "other changes"],
    })
}

/// So many of each, in words.
fn counted(of: &[[&'static str; 2]]) -> String {
    let mut each: Vec<([&str; 2], usize)> = Vec::new();
    for what in of {
        match each.iter_mut().find(|(w, _)| w == what) {
            Some((_, n)) => *n += 1,
            None => each.push((*what, 1)),
        }
    }
    each.iter().map(|([one, many], n)| format!("{n} {}", if *n == 1 { one } else { many })).collect::<Vec<_>>().join(", ")
}

impl Left {
    /// What `online`'s player leaves, who is as `body` is.
    pub fn of(online: &Online, body: &Body) -> Left {
        Left {
            life: online.life.clone(),
            did: online.replica.did_since(0).filter(|d| change(&d.action).is_some()).cloned().collect(),
            asked: online.replica.left().into_iter().filter(|a| change(&a.action).is_some()).collect(),
            things: online.things.clone(),
            stood: Stood::of(body),
        }
    }

    /// Written down for another window to read.
    pub fn keep_at(&self, path: &Path) -> std::io::Result<()> {
        std::fs::write(path, serde_json::to_string(self).expect("what was done is written as JSON"))
    }

    /// Read where another window wrote it, once: it is gone from there then.
    pub fn take_from(path: &Path) -> Result<Left, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let _ = std::fs::remove_file(path);
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// What is asked once more: who stood where, what they did, the elements it made by the ids they had,
/// and those it names that another of these made.
struct Again {
    tag: u64,
    player: LoggedPlayer,
    action: Action,
    made: Vec<u32>,
    named: Vec<plateau_engine::session::Named>,
}

impl Online {
    /// Asks once more for what `left` says the server's world lacks, the player being `body` by now, and
    /// waits until all of it is answered. Where they are then, and what came of it, in words, if there
    /// was anything.
    pub fn take_up(&mut self, left: Left, body: &mut Body) -> Option<String> {
        // Of what this server has made nothing is lost while it runs; of what one before it had, all
        // since it last saved.
        let lost = if left.life == self.life { u64::MAX } else { self.began };
        let did = left.did.into_iter().filter(|d| d.clock > lost).map(|d| Again { tag: d.tag, player: d.player, action: d.action, made: d.made, named: Vec::new() });
        let asked = left.asked.into_iter().map(|a| Again { tag: a.tag, player: a.player, action: a.action, made: Vec::new(), named: a.named });
        let all: Vec<Again> = did.chain(asked).collect();
        let until = Instant::now() + ALL_WITHIN;
        let (mut kept, mut not) = (Vec::new(), Vec::new());
        let mut why: Option<String> = None;
        let mut now: BTreeMap<u32, u32> = BTreeMap::new();
        let mut made: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
        for again in all {
            let what = change(&again.action).expect("only changes are left");
            let done = if Instant::now() > until { Err("there was no time for it".into()) } else { self.do_again(&again, &left.things, &now, &made, body) };
            match done {
                Ok(ids) => {
                    now.extend(again.made.iter().copied().zip(ids.iter().copied()));
                    made.insert(again.tag, ids);
                    kept.push(what);
                }
                Err(w) => {
                    not.push(what);
                    why.get_or_insert(w);
                }
            }
        }
        // In the end they are where their window had them.
        if self.replica.world.body_of(self.replica.me()).is_some() {
            self.act(body, Action::Depart);
            self.answered();
        }
        let me = self.replica.me().to_string();
        if let Some(there) = self.replica.world.as_near_as(&me, left.stood) {
            *body = there;
        }
        let lost = why.map(|why| format!("LOST of what you did while the server was gone: {} ({why})", counted(&not)));
        let kept = (!kept.is_empty()).then(|| format!("kept of what you did while the server was gone: {}", counted(&kept)));
        match (lost, kept) {
            (Some(lost), Some(kept)) => Some(format!("{lost}; {kept}")),
            (lost, kept) => lost.or(kept),
        }
    }

    /// Asks one of them: the elements it made, or why it is not done.
    fn do_again(&mut self, again: &Again, things: &Things, now: &BTreeMap<u32, u32>, made: &BTreeMap<u64, Vec<u32>>, body: &mut Body) -> Result<Vec<u32>, String> {
        let world = &self.replica.world;
        let mut action = again.action.clone();
        let mut gone = false;
        action.rename_elements(&mut |id| {
            let by_name = again.named.iter().find(|n| n.id == *id).map(|n| made.get(&n.tag).and_then(|ids| ids.get(n.nth)).copied());
            let is = match by_name {
                Some(is) => is,
                None => now.get(id).copied().or_else(|| things.is_there(world, *id).then_some(*id)),
            };
            match is {
                Some(is) => *id = is,
                None => gone = true,
            }
        });
        if gone {
            // The ground is dug all the same, whatever stood where it was aimed.
            match &mut action {
                Action::Sculpt { target: SculptTarget::Terrain { aimed }, .. } => *aimed = None,
                _ => return Err("what it was done to is not there".into()),
            }
        }
        let me = self.replica.me().to_string();
        let was = world.body_of(&me).cloned();
        let there = again.player.feet;
        let far = was.as_ref().is_some_and(|b| (0..3).map(|k| (b.feet[k] - there[k]).powi(2)).sum::<f64>().sqrt() > FAR * f64::from(b.size));
        if far && self.replica.world.held_by(&me).is_none() {
            self.act(body, Action::Depart);
            self.answered();
        }
        *body = Body { feet: there, yaw: again.player.yaw, ..if body.size == again.player.size { body.clone() } else { Body::of_size(again.player.size) } };
        (body.velocity, body.seat) = ([0.0; 3], None);
        self.act(body, action);
        match self.answered() {
            Some((tag, Outcome::Done(_))) => Ok(self.replica.made_by(tag)),
            Some((_, other)) => Err(other.said().unwrap_or("it changes nothing now").to_string()),
            None => Err("the server did not answer".into()),
        }
    }

    /// Waits until all that was asked is answered: what the last of it came to.
    fn answered(&mut self) -> Option<(u64, Outcome)> {
        let until = Instant::now() + ANSWERED_WITHIN;
        while !self.replica.is_settled() || self.is_behind() {
            if *self.poll() != Standing::Here || Instant::now() > until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        // Its answers are told as one, not each.
        self.take_answers();
        self.came_to.clone()
    }
}
