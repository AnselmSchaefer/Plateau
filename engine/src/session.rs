//! A shared world in one process (`WORLD_PLAN.md`, R3): one `Session` puts what every player asks in
//! one order, and every `Replica` applies the same lines in that order and so holds the same world.
//! No network here: what goes between them (`Submission`, `Line`, `Joining`) is data, to be sent by
//! whatever carries it (R5).
//!
//! ```text
//!  a player's window ── act ──► Replica ── Submission ──► Session   checks, numbers, applies
//!        ▲                        ▲                          │
//!        └── the world it shows ──┴─────────── Line ◄────────┘      to every replica, in order
//! ```
//!
//! - **The session decides.** It applies each submission to its own world and answers with a line:
//!   its number, who asked, what, and what came of it, refused or done. It also runs the clock
//!   (`Session::tick`) and settles what a change leaves falling, as lines of its own: no player's
//!   submission may ask those.
//! - **A replica applies every line**, and checks that it came to the same. Every so many lines the
//!   session sends its world's hash with one, and the replica compares its own (`Diverged`).
//! - **One's own changes at once**: what can be taken back (`Action::is_guessed`) a replica makes in
//!   its own world as it is asked. If the next line is what it guessed, nothing is done again. If
//!   something else came first, or it came out otherwise, the world is put back to where the session's
//!   lines had it (`World::restore`), the line applied, and what is still unanswered guessed again.
//! - **An element just made has no certain id** until its line is back: another's may have taken the
//!   number. A submission that names one says whose submission made it (`Named`), and the session puts
//!   its true id in: what one sets down and takes up again at once is one's own, whoever came first.
//! - **Joining late**: a checkpoint of the session's world (`live::Checkpoint`) and the lines since.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::bail;

use crate::body::Body;
use crate::live::{Action, Carried, Changes, Checkpoint, Gaze, LoggedPlayer, Outcome, State, World};
use crate::{LARGEST, Limits, Result, SMALLEST};

/// How often a line carries the world's hash, in lines: at a busy session's twenty lines a second,
/// every few seconds.
pub const HASH_EVERY: u64 = 64;
/// The most lines a session keeps to send again.
pub const MOST_KEPT: usize = 1024;
/// The most lines a joiner is given after a checkpoint made for another: past it, a new one is made.
pub const CHECKPOINT_EVERY: u64 = 256;
/// The most of its own changes a replica guesses ahead of the session: past it, it waits for lines.
pub const MOST_GUESSED: usize = 32;
/// How many of a player's answered submissions a session remembers the new elements of.
const MOST_REMEMBERED: usize = 2 * MOST_GUESSED;
/// The longest a player's id may be.
const LONGEST_ID: usize = 64;

/// What a player asks of the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Submission {
    /// The player's own count of what they asked, from 1: its line answers with it.
    pub tag: u64,
    pub player: LoggedPlayer,
    pub action: Action,
    /// The elements it names that the player made and the session had not yet answered for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<Named>,
}

/// An element a submission names by the id its maker guessed for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    /// The id it goes by in the submission.
    pub id: u32,
    /// The submission that made it, and which of those it made.
    pub tag: u64,
    pub nth: usize,
}

/// One action of a shared world, in its place: what the session sends every replica.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub seq: u64,
    /// Which of the player's submissions it answers; none for what the session itself asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<u64>,
    pub player: LoggedPlayer,
    pub action: Action,
    /// Refused by the session itself: the world was not asked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unasked: bool,
    pub outcome: Outcome,
    /// The world's hash after it (`World::hash`), every `HASH_EVERY` lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<u64>,
}

/// What a player joining needs: the world as it was at a line, and the lines since.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Joining {
    pub checkpoint: Arc<Checkpoint>,
    /// The line the checkpoint was taken after.
    pub seq: u64,
    pub lines: Vec<Line>,
}

/// Applies a line's action to `world`, as the session did: what it came to.
fn step(world: &mut World, player: &LoggedPlayer, action: &Action, unasked: Option<&Outcome>) -> Outcome {
    match unasked {
        Some(refused) => refused.clone(),
        None => world.apply_as(player, action.clone()),
    }
}

/// Who the session's own lines are by: no one.
fn no_one() -> LoggedPlayer {
    LoggedPlayer { id: String::new(), feet: [0.0; 3], size: crate::SIZES[1].1, yaw: 0.0, carried: None }
}

/// The elements a line made, for what names them by their guessed ids.
fn made_by(outcome: &Outcome) -> &[u32] {
    match outcome {
        Outcome::Done(s) => &s.added,
        _ => &[],
    }
}

/// What a player's last few submissions that made anything made, by tag: what names an element by the
/// submission that made it is looked up here (`Named`).
#[derive(Default)]
struct Made(VecDeque<(u64, Vec<u32>)>);

impl Made {
    fn note(&mut self, tag: u64, made: &[u32]) {
        if made.is_empty() {
            return;
        }
        match self.0.back_mut().filter(|(t, _)| *t == tag) {
            Some((_, ids)) => ids.extend_from_slice(made),
            None => self.0.push_back((tag, made.to_vec())),
        }
        if self.0.len() > MOST_REMEMBERED {
            self.0.pop_front();
        }
    }

    fn find(&self, n: &Named) -> Option<u32> {
        self.0.iter().find(|(tag, _)| *tag == n.tag).and_then(|(_, ids)| ids.get(n.nth)).copied()
    }
}

/// What a session remembers of a player: the last submission it answered, and what they made.
#[derive(Default)]
struct Answered {
    last: u64,
    made: Made,
}

/// The authority of a shared world: its world, the lines in order, the clock.
pub struct Session {
    world: World,
    seq: u64,
    /// The last lines, the newest at the end.
    lines: VecDeque<Line>,
    /// The last checkpoint made, and the line it was made after.
    checkpoint: Option<(u64, Arc<Checkpoint>)>,
    answered: BTreeMap<String, Answered>,
    /// How often a line carries the world's hash (`HASH_EVERY`).
    pub hash_every: u64,
    /// The most lines a joiner is given after an earlier checkpoint (`CHECKPOINT_EVERY`).
    pub checkpoint_every: u64,
}

impl Session {
    /// A session of `world`, which no one is playing yet, and no one looks at.
    pub fn new(mut world: World) -> Session {
        world.runtime.leave_undrawn(true);
        Session { world, seq: 0, lines: VecDeque::new(), checkpoint: None, answered: BTreeMap::new(), hash_every: HASH_EVERY, checkpoint_every: CHECKPOINT_EVERY }
    }

    /// The world as the session has it.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The session's world, to ask of it what needs it changed (a ray's caches, its log): an action
    /// applied to it but by `submit` and `tick` is in no line.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// The number of the last line.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    /// Puts `asked` in its place: checked, applied, and answered with a line, whose number this is.
    /// What it leaves falling settles in the lines after it. `None` if it was answered before (sent
    /// again): its line is among those kept.
    pub fn submit(&mut self, mut asked: Submission) -> Option<u64> {
        let who = asked.player.id.clone();
        if asked.tag <= self.answered.get(&who).map_or(0, |a| a.last) {
            return None;
        }
        let refused = self.refused(&mut asked);
        let departs = matches!(asked.action, Action::Depart);
        let tag = asked.tag;
        self.answered.entry(who.clone()).or_default().last = tag;
        let seq = self.issue(Some(tag), asked.player.clone(), asked.action, refused);
        self.note_made(&who, tag);
        while self.world.unsettled() {
            self.issue(None, asked.player.clone(), Action::Settle, None);
            self.note_made(&who, tag);
        }
        if departs {
            self.answered.remove(&who);
        }
        Some(seq)
    }

    /// Remembers what the line just issued made for `who`'s submission `tag`.
    fn note_made(&mut self, who: &str, tag: u64) {
        if let (Some(line), Some(answered)) = (self.lines.back(), self.answered.get_mut(who)) {
            answered.made.note(tag, made_by(&line.outcome));
        }
    }

    /// Runs the world's clock `ticks` ticks, for everyone: the line's number, if anyone is in the
    /// world (time stands still for no one).
    pub fn tick(&mut self, ticks: u32) -> Option<u64> {
        (!self.world.players.is_empty()).then(|| self.issue(None, no_one(), Action::Tick { ticks }, None))
    }

    /// Why the session does not ask the world what `asked` asks, if it does not; its elements given
    /// their true ids, if it does.
    fn refused(&self, asked: &mut Submission) -> Option<String> {
        let p = &asked.player;
        if p.id.is_empty() || p.id.len() > LONGEST_ID || p.id.chars().any(char::is_whitespace) {
            return Some("no one goes by that name".into());
        }
        let carried = p.carried.unwrap_or_default();
        if !p.feet.iter().chain(&carried.by).all(|c| c.is_finite()) || !p.yaw.is_finite() || !carried.turned.is_finite() || !(SMALLEST..=LARGEST).contains(&p.size) {
            return Some("no one can stand so".into());
        }
        if asked.action.is_the_clocks() {
            return Some(format!("`{}` is the session's to ask", asked.action.name()));
        }
        let made = self.answered.get(&p.id).map(|a| &a.made);
        name_truly(&mut asked.action, &asked.named, |n| made.and_then(|m| m.find(n))).err()
    }

    fn issue(&mut self, tag: Option<u64>, player: LoggedPlayer, action: Action, refused: Option<String>) -> u64 {
        self.seq += 1;
        let _span = tracing::info_span!("line", seq = self.seq, action = action.name()).entered();
        let refused = refused.map(Outcome::Denied);
        let outcome = step(&mut self.world, &player, &action, refused.as_ref());
        let hash = self.seq.is_multiple_of(self.hash_every.max(1)).then(|| self.world.hash());
        self.lines.push_back(Line { seq: self.seq, tag, player, action, unasked: refused.is_some(), outcome, hash });
        if self.lines.len() > MOST_KEPT {
            self.lines.pop_front();
        }
        // No one looks at the session's own world.
        let _ = self.world.take_changes();
        self.seq
    }

    /// The lines after `seq`, if they are still kept: else whoever asks must join again.
    pub fn since(&self, seq: u64) -> Option<Vec<Line>> {
        let first = self.seq - self.lines.len() as u64;
        (seq >= first && seq <= self.seq).then(|| self.lines.iter().skip((seq - first) as usize).cloned().collect())
    }

    /// What `player` needs to join (again): the last checkpoint and the lines since, or a new
    /// checkpoint if those are many. Their submissions count from 1.
    pub fn join(&mut self, player: &str) -> Result<Joining> {
        self.answered.remove(player);
        if let Some((seq, checkpoint)) = &self.checkpoint
            && self.seq - seq <= self.checkpoint_every
            && let Some(lines) = self.since(*seq)
        {
            return Ok(Joining { checkpoint: checkpoint.clone(), seq: *seq, lines });
        }
        let checkpoint = Arc::new(self.world.checkpoint()?);
        self.checkpoint = Some((self.seq, checkpoint.clone()));
        Ok(Joining { checkpoint, seq: self.seq, lines: Vec::new() })
    }
}

/// Gives `action`'s elements named by guessed ids (`named`) the ids `find` says they have. `Err` if
/// one was never made.
fn name_truly(action: &mut Action, named: &[Named], find: impl Fn(&Named) -> Option<u32>) -> std::result::Result<(), String> {
    if named.is_empty() {
        return Ok(());
    }
    let mut missing = false;
    action.rename_elements(&mut |id| {
        if let Some(n) = named.iter().find(|n| n.id == *id) {
            match find(n) {
                Some(real) => *id = real,
                None => missing = true,
            }
        }
    });
    if missing { Err("what it was for was not made".into()) } else { Ok(()) }
}

/// A replica's world came out otherwise than the session's: it is no longer the same world, and must
/// be joined again.
#[derive(Clone, Debug, PartialEq)]
pub struct Diverged {
    pub seq: u64,
    pub why: String,
}

impl std::fmt::Display for Diverged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "at line {}: {}", self.seq, self.why)
    }
}

impl std::error::Error for Diverged {}

/// A line a replica expects: what it guessed, and the world before it.
struct Guess {
    tag: Option<u64>,
    player: LoggedPlayer,
    action: Action,
    unasked: bool,
    outcome: Outcome,
    before: State,
}

impl Guess {
    fn is(&self, line: &Line) -> bool {
        self.tag == line.tag && self.action == line.action && self.player == line.player && self.unasked == line.unasked && self.outcome == line.outcome
    }
}

/// A submission not yet answered, and what its guess made, by id (nothing, if it was not guessed).
struct Waiting {
    asked: Submission,
    made: Vec<u32>,
}

/// What a replica has done, in counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Lines applied; of them, those that were as guessed, so nothing was done again.
    pub lines: u64,
    pub as_guessed: u64,
    /// Changes made before the session answered, those made again included.
    pub guessed: u64,
    /// Times the world was put back.
    pub put_back: u64,
}

/// One player's copy of a shared world.
pub struct Replica {
    /// The world as the player sees it: the session's lines so far, and their own changes it has not
    /// answered for yet on top. To be changed only by `act` and `receive`; a window may animate it.
    pub world: World,
    me: String,
    /// The last line applied.
    seq: u64,
    tag: u64,
    waiting: VecDeque<Waiting>,
    /// The last of the player's submissions answered, and what those made.
    answered: u64,
    made: Made,
    guesses: VecDeque<Guess>,
    /// How far the world had carried the player where their window last had their body, what else it
    /// moved them since, and their body, if it was put somewhere altogether (seated, stood up,
    /// refused a seat they had guessed).
    carried: Carried,
    nudged: [f64; 3],
    put: Option<Body>,
    /// What waits is not (all) guessed: lines were applied since.
    behind: bool,
    counts: Counts,
}

impl Replica {
    /// `me`'s copy of the world `joining` tells of, its modules read from `root`.
    pub fn join(me: &str, joining: &Joining, root: &Path, limits: Limits) -> Result<Replica> {
        let world = joining.checkpoint.open(root, limits)?;
        let mut replica = Replica {
            world,
            me: me.to_string(),
            seq: joining.seq,
            tag: 0,
            waiting: VecDeque::new(),
            answered: 0,
            made: Made::default(),
            guesses: VecDeque::new(),
            carried: Carried::default(),
            nudged: [0.0; 3],
            put: None,
            behind: false,
            counts: Counts::default(),
        };
        for line in &joining.lines {
            // What they asked in an earlier life is answered to no one.
            if let Err(e) = replica.take(line, false) {
                bail!("joining: {e}");
            }
        }
        replica.carried = replica.world.carried(me);
        Ok(replica)
    }

    pub fn me(&self) -> &str {
        &self.me
    }

    /// The number of the last line applied.
    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Whether everything asked has been answered.
    pub fn is_settled(&self) -> bool {
        self.waiting.is_empty()
    }

    /// What changed for a window to show (`World::take_changes`).
    pub fn take_changes(&mut self) -> Changes {
        self.world.take_changes()
    }

    /// `body`'s player does `action`: what to send the session, and what came of it here, if it was
    /// guessed (`body` then as it left them).
    pub fn act(&mut self, body: &mut Body, action: Action) -> (Submission, Option<Outcome>) {
        self.take_moved(body);
        self.tag += 1;
        // What it names that the session has not answered for is named by whose guess made it.
        let mut named: Vec<Named> = Vec::new();
        let mut action = action;
        let waiting = &self.waiting;
        action.rename_elements(&mut |id| {
            let found = waiting.iter().find_map(|w| Some((w.asked.tag, w.made.iter().position(|m| m == id)?)));
            if let Some((tag, nth)) = found
                && !named.iter().any(|n| n.id == *id)
            {
                named.push(Named { id: *id, tag, nth });
            }
        });
        let player = LoggedPlayer { id: self.me.clone(), feet: body.feet, size: body.size, yaw: body.yaw, carried: Some(self.carried) };
        let asked = Submission { tag: self.tag, player, action, named };
        self.waiting.push_back(Waiting { asked: asked.clone(), made: Vec::new() });
        let outcome = self.guess(self.waiting.len() - 1);
        if outcome.as_ref().is_some_and(Outcome::is_done)
            && let Some(left) = self.world.body_of(&self.me)
        {
            *body = left.clone();
            self.carried = self.world.carried(&self.me);
        }
        (asked, outcome)
    }

    /// `body`'s player has walked to where it is, looking at what `gaze` says: what to send the
    /// session. How often is the window's to say.
    pub fn walk(&mut self, body: &mut Body, gaze: Gaze) -> Submission {
        let (velocity, on) = (body.velocity, body.on);
        self.act(body, Action::Walk { velocity, on, gaze }).0
    }

    /// Makes the change the `i`th submission waiting asks, if it may be guessed: what came of it.
    fn guess(&mut self, i: usize) -> Option<Outcome> {
        let Waiting { asked, .. } = &self.waiting[i];
        // One not guessed may change what those after it come to: they are guessed as if it were not
        // asked, and made again when its line comes.
        if !asked.action.is_guessed() || self.guesses.len() >= MOST_GUESSED {
            return None;
        }
        let Submission { tag, player, mut action, named } = asked.clone();
        let (waiting, made) = (&self.waiting, &self.made);
        let find = |n: &Named| waiting.iter().find(|w| w.asked.tag == n.tag).and_then(|w| w.made.get(n.nth)).copied().or_else(|| made.find(n));
        let refused = name_truly(&mut action, &named, find).err().map(Outcome::Denied);
        self.world.runtime.keep_scripts(true);
        let outcome = self.expect(Some(tag), player.clone(), action, refused);
        let mut made = made_by(&outcome).to_vec();
        while self.world.unsettled() {
            let settled = self.expect(None, player.clone(), Action::Settle, None);
            made.extend_from_slice(made_by(&settled));
        }
        self.waiting[i].made = made;
        self.counts.guessed += 1;
        Some(outcome)
    }

    /// Applies an action the session should answer with a line of just this.
    fn expect(&mut self, tag: Option<u64>, player: LoggedPlayer, action: Action, refused: Option<Outcome>) -> Outcome {
        let before = self.world.state();
        let outcome = step(&mut self.world, &player, &action, refused.as_ref());
        self.guesses.push_back(Guess { tag, player, action, unasked: refused.is_some(), outcome: outcome.clone(), before });
        outcome
    }

    /// Applies the session's next lines, in order: all that have come since it was last given any, at
    /// once, so that what is guessed is made again at most once, however many came first. A line
    /// already applied is passed over.
    pub fn receive(&mut self, lines: &[Line]) -> std::result::Result<(), Diverged> {
        let stood = self.world.body_of(&self.me).cloned();
        for line in lines {
            self.take(line, line.tag.is_some() && line.player.id == self.me)?;
        }
        if self.behind {
            self.behind = false;
            for i in 0..self.waiting.len() {
                self.guess(i);
            }
            let seat = |b: &Body| b.seat.map(|s| (s.element, s.at));
            if let Some(is) = self.world.body_of(&self.me)
                && stood.is_some_and(|was| seat(&was) != seat(is) || was.size != is.size)
            {
                self.put = Some(is.clone());
            }
        }
        // The scripts of what a guess took away are kept while it may be put back.
        match self.guesses.front() {
            Some(g) => self.world.runtime.let_go_scripts(&|s| g.before.runs(s)),
            None => self.world.runtime.keep_scripts(false),
        }
        Ok(())
    }

    /// Applies one line; `mine` if it answers what this replica asked. What was guessed may be left
    /// undone (`behind`).
    fn take(&mut self, line: &Line, mine: bool) -> std::result::Result<(), Diverged> {
        if line.seq <= self.seq {
            return Ok(());
        }
        let diverged = |why: String| Err(Diverged { seq: line.seq, why });
        if line.seq != self.seq + 1 {
            return diverged(format!("the line before it ({}) is missing", self.seq + 1));
        }
        if mine && self.waiting.front().map(|w| w.asked.tag) != line.tag {
            return diverged(format!("it answers {:?}, which was not asked next", line.tag));
        }
        self.seq = line.seq;
        self.counts.lines += 1;
        if self.guesses.front().is_some_and(|g| g.is(line)) {
            self.counts.as_guessed += 1;
            self.guesses.pop_front();
        } else if !self.walks_under(line, mine) {
            self.put_back()?;
            let outcome = step(&mut self.world, &line.player, &line.action, line.unasked.then_some(&line.outcome));
            if outcome != line.outcome {
                return diverged(format!("`{}` by {} came to {outcome:?} here, {:?} there", line.action.name(), line.player.id, line.outcome));
            }
            // Where it left the player, but for what is guessed of them after it.
            if mine && let Some(is) = self.world.body_of(&self.me).filter(|b| b.seat.is_none()) {
                let (now, said) = (self.world.carried(&self.me), line.player.carried.unwrap_or_default());
                for a in 0..3 {
                    self.nudged[a] += is.feet[a] - (line.player.feet[a] + now.by[a] - said.by[a]);
                }
            }
            self.behind = true;
        }
        if mine {
            self.waiting.pop_front();
            self.answered = line.tag.unwrap_or(self.answered);
        }
        // Its own, and what settled after it.
        if mine || (line.tag.is_none() && line.player.id == self.me) {
            self.made.note(self.answered, made_by(&line.outcome));
        }
        if let Some(hash) = line.hash {
            // The session's world has none of what is still guessed.
            self.put_back()?;
            let own = self.world.hash();
            if own != hash {
                return diverged(format!("the world's hash is {own:016x} here, {hash:016x} there"));
            }
        }
        Ok(())
    }

    /// Applies `line` under what is guessed, if it is another player walking and changes nothing a
    /// guess asked about: most lines are, and none of them has anything made again. Whether it was.
    fn walks_under(&mut self, line: &Line, mine: bool) -> bool {
        let Some(first) = self.guesses.front() else { return false };
        let walk = matches!(line.action, Action::Walk { .. }) && !line.unasked && !mine;
        // A shove is stopped by whoever stands in its way.
        if !walk || self.guesses.iter().any(|g| matches!(g.action, Action::Shove { .. })) {
            return false;
        }
        let who = &line.player.id;
        if !first.before.walks_plainly(&self.world, who, line.player.feet) {
            return false;
        }
        if self.world.apply_as(&line.player, line.action.clone()) != line.outcome {
            return false;
        }
        for g in &mut self.guesses {
            g.before.walked(&self.world, who);
        }
        true
    }

    /// The world put back to where the session's lines have it: what was guessed on top undone, to be
    /// made again once the lines that have come are applied.
    fn put_back(&mut self) -> std::result::Result<(), Diverged> {
        let Some(first) = self.guesses.pop_front() else { return Ok(()) };
        self.guesses.clear();
        for w in &mut self.waiting {
            w.made.clear();
        }
        self.counts.put_back += 1;
        self.behind = true;
        self.world.restore(&first.before).map_err(|e| Diverged { seq: self.seq, why: format!("what was guessed could not be taken back: {e:#}") })
    }

    /// Does to `body`, the replica's own player as their window walks them, what the world did to them
    /// since this was last asked (carried by what they stand on, seated, thrown out). Whether it did
    /// anything.
    pub fn take_moved(&mut self, body: &mut Body) -> bool {
        let now = self.world.carried(&self.me);
        let (was, nudged, put) = (self.carried, std::mem::take(&mut self.nudged), self.put.take());
        self.carried = now;
        if let Some(put) = put {
            *body = put;
            return true;
        }
        let by = [0, 1, 2].map(|a| now.by[a] - was.by[a] + nudged[a]);
        let turned = now.turned - was.turned;
        for (feet, by) in body.feet.iter_mut().zip(by) {
            *feet += by;
        }
        body.yaw += turned;
        by != [0.0; 3] || turned != 0.0
    }
}
