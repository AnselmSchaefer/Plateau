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

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::bail;

use crate::body::Body;
use crate::live::{Action, Carried, Changes, Checkpoint, Gaze, LoggedPlayer, Outcome, State, World};
use crate::math::Exact;
use crate::pace::Pace;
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
/// The most guesses used by plain `Action::Walk` so walking bursts leave headroom for real edits.
const MOST_WALK_GUESSED: usize = MOST_GUESSED / 2;
/// The most `Action::Settle` lines issued for one submission or tick, so one heavy cascade cannot
/// overflow `MOST_KEPT` and evict the submission's own line.
pub const MOST_SETTLE_LINES: usize = MOST_KEPT / 2;
/// How many of a player's answered submissions a session remembers the new elements of.
const MOST_REMEMBERED: usize = 2 * MOST_GUESSED;
/// The longest a player's id may be.
const LONGEST_ID: usize = 64;

/// What a player asks of the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Submission {
    /// Which connection of `player` sent this (`Joining::epoch`): stale submissions from an earlier
    /// connection after a reconnect are ignored.
    #[serde(default)]
    pub epoch: u64,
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
    /// Which connection of `player` this answers (`Joining::epoch`), or 0 for session lines.
    #[serde(default)]
    pub epoch: u64,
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
    /// The connection epoch assigned to this joiner (`Submission::epoch`).
    #[serde(default)]
    pub epoch: u64,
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

/// Whether `id` is a valid player identifier.
pub(crate) fn valid_player_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= LONGEST_ID && !id.chars().any(char::is_whitespace)
}

/// Whether `module` is a safe relative path under the world root (no absolute path or `..`).
fn safe_module_path(module: &str) -> bool {
    let p = Path::new(module);
    !module.is_empty() && !p.is_absolute() && !module.split(['/', '\\']).any(|part| part == "..")
}

/// Replaces any non-finite floats in `player` so a refused `Line` can always round-trip over JSON.
fn sanitize_player(p: &mut LoggedPlayer) {
    for c in &mut p.feet {
        if !c.is_finite() {
            *c = 0.0;
        }
    }
    if !p.size.is_finite() {
        p.size = crate::SIZES[1].1;
    }
    if !p.yaw.is_finite() {
        p.yaw = 0.0;
    }
    if let Some(c) = &mut p.carried {
        for v in &mut c.by {
            if !v.is_finite() {
                *v = 0.0;
            }
        }
        if !c.turned.is_finite() {
            c.turned = 0.0;
        }
    }
}

/// What a session remembers of a player: their current connection epoch, the last submission it
/// answered, and what they made.
#[derive(Default)]
struct Answered {
    epoch: u64,
    last: u64,
    made: Made,
}

/// The authority of a shared world: its world, the lines in order, the clock.
pub struct Session {
    world: World,
    seq: u64,
    next_epoch: u64,
    /// The last lines, the newest at the end.
    lines: VecDeque<Line>,
    /// The last checkpoint made, and the line it was made after.
    checkpoint: Option<(u64, Arc<Checkpoint>)>,
    answered: BTreeMap<String, Answered>,
    /// How often a line carries the world's hash (`HASH_EVERY`).
    pub hash_every: u64,
    /// The most lines a joiner is given after an earlier checkpoint (`CHECKPOINT_EVERY`).
    pub checkpoint_every: u64,
    /// The only modules anyone may place or become, if it says: those every player has been given.
    pub modules: Option<BTreeSet<String>>,
    /// How each player has gone, if it is watched (`watch`), and where the world had carried them.
    paces: Option<BTreeMap<String, (Pace, Carried)>>,
}

impl Session {
    /// A session of `world`, which no one is playing yet, and no one looks at.
    pub fn new(mut world: World) -> Session {
        world.runtime.leave_undrawn(true);
        Session {
            world,
            seq: 0,
            next_epoch: 0,
            lines: VecDeque::new(),
            checkpoint: None,
            answered: BTreeMap::new(),
            hash_every: HASH_EVERY,
            checkpoint_every: CHECKPOINT_EVERY,
            modules: None,
            paces: None,
        }
    }

    /// From now on, where players say they are is held to how they can go (`pace`): whoever runs the
    /// session says how time passes (`pass`).
    pub fn watch(&mut self) {
        self.paces.get_or_insert_default();
    }

    /// `dt` seconds have passed.
    pub fn pass(&mut self, dt: f32) {
        let Some(paces) = &mut self.paces else { return };
        paces.retain(|p, _| self.world.players.contains_key(p));
        for (p, (pace, carried)) in paces {
            pace.pass(dt);
            // Off what carries them, they go on as fast as it went.
            let now = self.world.carried(p);
            let by = [0, 1, 2].map(|a| now.by[a] - carried.by[a]);
            *carried = now;
            let speed = by.iter().map(|c| c * c).sum::<f64>().sqrt() as f32 / dt.most(1e-3);
            let size = self.world.players[p].size;
            if speed > 0.1 * size {
                pace.push(speed, size);
            }
        }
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
    /// What it leaves falling settles in the lines after it (up to `MOST_SETTLE_LINES`). `None` if
    /// the player id is invalid, the submission is from an old epoch, was answered before (sent
    /// again), or skips ahead of the next expected tag.
    pub fn submit(&mut self, asked: Submission) -> Option<u64> {
        self.submit_input(asked, false)
    }

    fn submit_input(&mut self, mut asked: Submission, at_tick: bool) -> Option<u64> {
        let who = asked.player.id.clone();
        if !valid_player_id(&who) || asked.tag == 0 {
            return None;
        }
        let expected = match self.answered.get(&who) {
            Some(a) => (a.epoch, a.last + 1),
            None => (0, 1),
        };
        if asked.epoch != expected.0 || asked.tag != expected.1 {
            return None;
        }
        let refused = self.refused(&mut asked);
        if refused.is_some() {
            sanitize_player(&mut asked.player);
            asked.action.sanitize_non_finite();
        } else {
            self.hold(&mut asked.player);
            if at_tick && !self.world.tick_open && matches!(asked.action, Action::Press { gaze } if self.world.has_switch(gaze.hit.0)) {
                self.issue(0, None, no_one(), Action::BeginTick, None);
            }
        }
        let (epoch, tag) = (asked.epoch, asked.tag);
        let entry = self.answered.entry(who.clone()).or_insert_with(|| Answered { epoch, last: 0, made: Made::default() });
        entry.last = tag;
        let seq = self.issue(epoch, Some(tag), asked.player.clone(), asked.action, refused);
        self.note_made(&who, tag);
        for _ in 0..MOST_SETTLE_LINES {
            if !self.world.unsettled() {
                break;
            }
            self.issue(epoch, None, asked.player.clone(), Action::Settle, None);
            self.note_made(&who, tag);
        }
        Some(seq)
    }

    /// Remembers what the line just issued made for `who`'s submission `tag`.
    fn note_made(&mut self, who: &str, tag: u64) {
        if let (Some(line), Some(answered)) = (self.lines.back(), self.answered.get_mut(who)) {
            answered.made.note(tag, made_by(&line.outcome));
        }
    }

    /// Serve inputs in order on the first tick of this batch. The first
    /// switch press opens the tick, subsequent presses share its timestamp.
    /// Keep the usual submission checks, replies and individual line hashes.
    pub fn tick_with_inputs(&mut self, ticks: u32, inputs: impl FnOnce(&mut dyn FnMut(Submission) -> Option<u64>)) -> Option<u64> {
        if (1..=crate::live::MOST_TICKS).contains(&ticks) {
            inputs(&mut |asked| self.submit_input(asked, true));
        }
        self.tick(ticks)
    }

    /// Runs the world's clock `ticks` ticks, for everyone: the line's number, if anyone is in the
    /// world (time stands still for no one). Any falls left unsettled after `Tick` settle as lines
    /// of the session's own so they do not attach to the next player's action.
    pub fn tick(&mut self, ticks: u32) -> Option<u64> {
        if self.world.players.is_empty() && !self.world.tick_open {
            return None;
        }
        let seq = self.issue(0, None, no_one(), Action::Tick { ticks }, None);
        self.settle();
        Some(seq)
    }

    /// `player`, who says where they are, held to how they can have gone there, if that is watched.
    fn hold(&mut self, player: &mut LoggedPlayer) {
        let Some(paces) = &mut self.paces else { return };
        // Coming in, they may be anywhere; sitting in something, they are where it is.
        let Some(was) = self.world.players.get(&player.id).cloned() else { return };
        if self.world.seat_of(&player.id).is_some() {
            return;
        }
        let now = self.world.carried(&player.id);
        let since = player.carried.map_or([0.0; 3], |said| [0, 1, 2].map(|a| now.by[a] - said.by[a]));
        let to = [0, 1, 2].map(|a| player.feet[a] + since[a]);
        let (pace, _) = paces.entry(player.id.clone()).or_insert((Pace::default(), now));
        // What cannot be asked is not held against them.
        if let Ok(Some(held)) = pace.held(&mut self.world.combined(), &was, to, player.size) {
            tracing::info!(player = player.id, ?to, ?held, "held back");
            player.feet = [0, 1, 2].map(|a| held[a] - since[a]);
        }
    }

    /// `player`'s connection is gone for good: they leave the world, as if they had asked to
    /// (`Action::Depart`), and whatever that connection may still send is no longer heard. The
    /// line's number, if they were in it.
    pub fn depart(&mut self, player: &str) -> Option<u64> {
        if let Some(answered) = self.answered.get_mut(player) {
            self.next_epoch += 1;
            answered.epoch = self.next_epoch;
        }
        let body = self.world.players.get(player)?;
        let who = LoggedPlayer { id: player.to_string(), feet: body.feet, size: body.size, yaw: body.yaw, carried: None };
        let seq = self.issue(0, None, who, Action::Depart, None);
        self.settle();
        Some(seq)
    }

    /// The lines `player`'s replica lacks, whose connection (`epoch`) was lost and is back, having
    /// last applied line `seq`: none if it must join again. It then sends again what is
    /// `unanswered`; what was answered before the connection was lost is passed over.
    pub fn resume(&self, player: &str, epoch: u64, seq: u64) -> Option<Vec<Line>> {
        self.answered.get(player).filter(|a| a.epoch == epoch)?;
        self.since(seq)
    }

    /// What was left falling settled, as lines of the session's own.
    fn settle(&mut self) {
        for _ in 0..MOST_SETTLE_LINES {
            if !self.world.unsettled() {
                break;
            }
            self.issue(0, None, no_one(), Action::Settle, None);
        }
    }

    /// Why the session does not ask the world what `asked` asks, if it does not; its elements given
    /// their true ids, if it does.
    fn refused(&self, asked: &mut Submission) -> Option<String> {
        let p = &asked.player;
        if !valid_player_id(&p.id) {
            return Some("no one goes by that name".into());
        }
        let carried = p.carried.unwrap_or_default();
        if !p.feet.iter().chain(&carried.by).all(|c| c.is_finite()) || !p.yaw.is_finite() || !carried.turned.is_finite() || !(SMALLEST..=LARGEST).contains(&p.size) {
            return Some("no one can stand so".into());
        }
        if !asked.action.is_finite() {
            return Some("the action carries a number that is not finite".into());
        }
        // A step of a project names what its plan does.
        let planned = match &asked.action {
            Action::BuildStep { project, step, .. } => self.world.step_named(*project, step).and_then(|at| self.world.planned(*project, at)),
            _ => None,
        };
        for module in planned.as_ref().unwrap_or(&asked.action).module_paths() {
            if !safe_module_path(module) {
                return Some("the module path must lie under the world root".into());
            }
            if self.modules.as_ref().is_some_and(|m| !m.contains(module)) {
                return Some(format!("{module} is not among this world's modules"));
            }
        }
        if asked.action.is_the_clocks() {
            return Some(format!("`{}` is the session's to ask", asked.action.name()));
        }
        let made = self.answered.get(&p.id).map(|a| &a.made);
        name_truly(&mut asked.action, &asked.named, |n| made.and_then(|m| m.find(n))).err()
    }

    fn issue(&mut self, epoch: u64, tag: Option<u64>, player: LoggedPlayer, action: Action, refused: Option<String>) -> u64 {
        self.seq += 1;
        let _span = tracing::info_span!("line", seq = self.seq, action = action.name()).entered();
        let refused = refused.map(Outcome::Denied);
        let walk = matches!(action, Action::Walk { .. });
        let went: Vec<(String, [f32; 3])> = match &self.paces {
            Some(_) if !walk => self.world.players.iter().map(|(p, b)| (p.clone(), b.velocity)).collect(),
            _ => Vec::new(),
        };
        let outcome = step(&mut self.world, &player, &action, refused.as_ref());
        let hash = self.seq.is_multiple_of(self.hash_every.max(1)).then(|| self.world.hash());
        self.lines.push_back(Line { seq: self.seq, epoch, tag, player, action, unasked: refused.is_some(), outcome, hash });
        if self.lines.len() > MOST_KEPT {
            self.lines.pop_front();
        }
        // No one looks at the session's own world.
        let changes = self.world.take_changes();
        if let Some(paces) = &mut self.paces {
            let fast = |v: [f32; 3]| v.iter().map(|c| c * c).sum::<f32>().sqrt();
            let told = changes.told.iter().map(|t| (&t.player, fast(t.impulse)));
            let thrown = went.iter().filter_map(|(p, was)| self.world.players.get(p).filter(|b| b.velocity != *was).map(|b| (p, fast(b.velocity))));
            for (p, speed) in told.chain(thrown) {
                if speed > 0.0
                    && let Some(body) = self.world.players.get(p)
                {
                    paces.entry(p.clone()).or_default().0.push(speed, body.size);
                }
            }
        }
        self.seq
    }

    /// The lines after `seq`, if they are still kept: else whoever asks must join again.
    pub fn since(&self, seq: u64) -> Option<Vec<Line>> {
        let first = self.seq - self.lines.len() as u64;
        (seq >= first && seq <= self.seq).then(|| self.lines.iter().skip((seq - first) as usize).cloned().collect())
    }

    /// What `player` needs to join (again): the last checkpoint and the lines since, or a new
    /// checkpoint if those are many. Assigns a fresh connection epoch so stale submissions from an
    /// earlier connection are ignored; their submissions count from 1.
    pub fn join(&mut self, player: &str) -> Result<Joining> {
        if !valid_player_id(player) {
            bail!("no one goes by that name");
        }
        self.next_epoch += 1;
        let epoch = self.next_epoch;
        self.answered.insert(player.to_string(), Answered { epoch, last: 0, made: Made::default() });
        if let Some((seq, checkpoint)) = &self.checkpoint
            && self.seq - seq <= self.checkpoint_every
            && let Some(lines) = self.since(*seq)
        {
            return Ok(Joining { checkpoint: checkpoint.clone(), seq: *seq, lines, epoch });
        }
        let checkpoint = Arc::new(self.world.checkpoint()?);
        self.checkpoint = Some((self.seq, checkpoint.clone()));
        Ok(Joining { checkpoint, seq: self.seq, lines: Vec::new(), epoch })
    }
}

/// Gives `action`'s elements named by guessed ids (`named`) the ids `find` says they have. `Err` if
/// one was never made (except for `Action::Walk`'s gaze target, which simply clears to `(0, 0)` so
/// looking at a refused placement never blocks walking).
fn name_truly(action: &mut Action, named: &[Named], find: impl Fn(&Named) -> Option<u32>) -> std::result::Result<(), String> {
    if named.is_empty() {
        return Ok(());
    }
    if let Action::Walk { gaze, .. } = action {
        if !crate::scene::is_area_owner(gaze.hit.0)
            && let Some(n) = named.iter().find(|n| n.id == gaze.hit.0)
        {
            match find(n) {
                Some(real) => gaze.hit.0 = real,
                None => gaze.hit = (0, 0),
            }
        }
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

/// Why `Replica::receive` failed: separates recoverable transport gaps (`MissingLine`, where the
/// replica's world is still intact and can catch up via `Session::since`) from true divergence
/// (where the replica must rejoin from a `Checkpoint`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DivergedKind {
    MissingLine { expected: u64 },
    UnexpectedTag,
    OutcomeMismatch,
    HashMismatch,
    RestoreFailed,
}

/// A replica's world came out otherwise than the session's, or missed a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Diverged {
    pub seq: u64,
    pub kind: DivergedKind,
    pub why: String,
}

impl Diverged {
    /// True if this was only a sequence gap (the replica's world is still valid and can ask the
    /// session for `since(replica.seq())` instead of downloading a full checkpoint).
    pub fn is_gap(&self) -> bool {
        matches!(self.kind, DivergedKind::MissingLine { .. })
    }
}

impl std::fmt::Display for Diverged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "at line {}: {}", self.seq, self.why)
    }
}

impl std::error::Error for Diverged {}

/// A line a replica expects: what it guessed, the world before it, and how much it moved the
/// player's body beyond `player.feet + carried_delta`.
struct Guess {
    epoch: u64,
    tag: Option<u64>,
    player: LoggedPlayer,
    action: Action,
    unasked: bool,
    outcome: Outcome,
    before: State,
    nudge: [f64; 3],
}

impl Guess {
    fn is(&self, line: &Line) -> bool {
        self.epoch == line.epoch && self.tag == line.tag && self.action == line.action && self.player == line.player && self.unasked == line.unasked && self.outcome == line.outcome
    }
}

/// A submission not yet answered, what its guess made, and any body nudge `act` already applied to
/// the caller's `Body`.
struct Waiting {
    asked: Submission,
    made: Vec<u32>,
    applied_nudge: [f64; 3],
    /// `Replica::held` when it was asked.
    held: [f64; 3],
}

/// A change of the player's own that the session made: what one does over where the session's world was
/// kept as it was before it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Did {
    pub tag: u64,
    /// The world's clock as it was made.
    pub clock: u64,
    pub player: LoggedPlayer,
    /// Its elements by their true ids.
    pub action: Action,
    /// The elements it made, by theirs.
    pub made: Vec<u32>,
}

/// How long the player's own changes are remembered, in ticks of the world's clock, and how many.
const DID_FOR: u64 = 5 * 60 * crate::live::TICK_HZ as u64;
const MOST_DID: usize = 512;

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
    /// Times the session had the player stand elsewhere than they said (`Session::watch`).
    pub held: u64,
}

/// One player's copy of a shared world.
pub struct Replica {
    /// The world as the player sees it: the session's lines so far, and their own changes it has not
    /// answered for yet on top. To be changed only by `act` and `receive`; a window may animate it.
    pub world: World,
    me: String,
    epoch: u64,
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
    /// How far the session has held them back, in all, from where their window had them
    /// (`Session::watch`).
    held: [f64; 3],
    /// What waits is not (all) guessed: lines were applied since.
    behind: bool,
    /// The player's body before the lines that left it `behind`: kept until those have settled.
    stood: Option<Option<Body>>,
    counts: Counts,
    /// The player's own changes of late, the newest at the end.
    did: VecDeque<Did>,
}

impl Replica {
    /// `me`'s copy of the world `joining` tells of, its modules read from `root`.
    pub fn join(me: &str, joining: &Joining, root: &Path, limits: Limits) -> Result<Replica> {
        let world = joining.checkpoint.open(root, limits)?;
        let mut replica = Replica {
            world,
            me: me.to_string(),
            epoch: joining.epoch,
            seq: joining.seq,
            tag: 0,
            waiting: VecDeque::new(),
            answered: 0,
            made: Made::default(),
            guesses: VecDeque::new(),
            carried: Carried::default(),
            nudged: [0.0; 3],
            put: None,
            held: [0.0; 3],
            behind: false,
            stood: None,
            counts: Counts::default(),
            did: VecDeque::new(),
        };
        for line in &joining.lines {
            // What they asked in an earlier life is answered to no one.
            if let Err(e) = replica.take(line, false) {
                bail!("joining: {e}");
            }
        }
        // Historical changes from before the player joined are already reflected in `replica.world`.
        let _ = replica.world.take_changes();
        replica.carried = replica.world.carried(me);
        Ok(replica)
    }

    pub fn me(&self) -> &str {
        &self.me
    }

    /// The connection epoch assigned by `Session::join`.
    pub fn epoch(&self) -> u64 {
        self.epoch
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

    /// What was asked and not yet answered, in order: to send again once a connection is back.
    pub fn unanswered(&self) -> impl Iterator<Item = &Submission> {
        self.waiting.iter().map(|w| &w.asked)
    }

    /// What was asked and not yet answered, for another session to be asked it: what of it was made by
    /// something answered since goes by its true id.
    pub fn left(&self) -> Vec<Submission> {
        self.unanswered().map(|asked| {
            let mut asked = asked.clone();
            let known: BTreeMap<u32, u32> = asked.named.iter().filter_map(|n| Some((n.id, self.made.find(n)?))).collect();
            asked.action.rename_elements(&mut |id| *id = *known.get(id).unwrap_or(id));
            asked.named.retain(|n| !known.contains_key(&n.id));
            asked
        }).collect()
    }

    /// The player's own changes that the session made since the world's clock stood at `clock`, of those
    /// remembered (`DID_FOR`).
    pub fn did_since(&self, clock: u64) -> impl Iterator<Item = &Did> {
        self.did.iter().filter(move |d| d.clock > clock)
    }

    /// The elements the player's change `tag` made, if the session has answered for it lately.
    pub fn made_by(&self, tag: u64) -> Vec<u32> {
        self.made.0.iter().find(|(t, _)| *t == tag).map(|(_, ids)| ids.clone()).unwrap_or_default()
    }

    /// What changed for a window to show (`World::take_changes`).
    pub fn take_changes(&mut self) -> Changes {
        self.world.take_changes()
    }

    /// `body`'s player does `action`: what to send the session, and what came of it here, if it was
    /// guessed (`body` then as it left them).
    pub fn act(&mut self, body: &mut Body, action: Action) -> (Submission, Option<Outcome>) {
        self.take_moved(body);
        let was = body.clone();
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
        let asked = Submission { epoch: self.epoch, tag: self.tag, player, action, named };
        self.waiting.push_back(Waiting { asked: asked.clone(), made: Vec::new(), applied_nudge: [0.0; 3], held: self.held });
        let idx = self.waiting.len() - 1;
        let outcome = self.guess(idx);
        if outcome.as_ref().is_some_and(Outcome::is_done)
            && let Some(left) = self.world.body_of(&self.me)
        {
            *body = left.clone();
            // How they go is their window's to say (the world has it as of their last `Walk`), unless
            // this sat them down, got them up, or made them another.
            if body.size == was.size && body.seat.map(|s| s.element) == was.seat.map(|s| s.element) {
                (body.velocity, body.on, body.change, body.blocked) = (was.velocity, was.on, was.change, was.blocked);
            }
            self.carried = self.world.carried(&self.me);
            if body.seat.is_none() {
                self.waiting[idx].applied_nudge = [0, 1, 2].map(|a| body.feet[a] - was.feet[a]);
            }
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
        let _span = tracing::info_span!("guess").entered();
        let Waiting { asked, .. } = &self.waiting[i];
        // One not guessed may change what those after it come to: they are guessed as if it were not
        // asked, and made again when its line comes.
        let cap = if matches!(asked.action, Action::Walk { .. }) { MOST_WALK_GUESSED } else { MOST_GUESSED };
        if !asked.action.is_guessed() || self.guesses.len() >= cap {
            return None;
        }
        let Submission { epoch, tag, mut player, mut action, named } = asked.clone();
        let (waiting, made) = (&self.waiting, &self.made);
        let find = |n: &Named| waiting.iter().find(|w| w.asked.tag == n.tag).and_then(|w| w.made.get(n.nth)).copied().or_else(|| made.find(n));
        let refused = if !action.is_finite() {
            Some(Outcome::Denied("the action carries a number that is not finite".into()))
        } else if action.module_paths().into_iter().any(|module| !safe_module_path(module)) {
            Some(Outcome::Denied("the module path must lie under the world root".into()))
        } else {
            name_truly(&mut action, &named, find).err().map(Outcome::Denied)
        };
        if refused.is_some() {
            sanitize_player(&mut player);
            action.sanitize_non_finite();
        }
        self.world.runtime.keep_scripts(true);
        let outcome = self.expect(epoch, Some(tag), player.clone(), action, refused);
        let mut made = made_by(&outcome).to_vec();
        for _ in 0..MOST_SETTLE_LINES {
            if !self.world.unsettled() {
                break;
            }
            let settled = self.expect(epoch, None, player.clone(), Action::Settle, None);
            made.extend_from_slice(made_by(&settled));
        }
        self.waiting[i].made = made;
        self.counts.guessed += 1;
        Some(outcome)
    }

    /// Applies an action the session should answer with a line of just this.
    fn expect(&mut self, epoch: u64, tag: Option<u64>, player: LoggedPlayer, action: Action, refused: Option<Outcome>) -> Outcome {
        let before = self.world.state();
        let unasked = refused.is_some();
        let outcome = step(&mut self.world, &player, &action, refused.as_ref());
        let nudge = if tag.is_some() && !unasked { self.body_nudge(&player) } else { [0.0; 3] };
        self.guesses.push_back(Guess { epoch, tag, player, action, unasked, outcome: outcome.clone(), before, nudge });
        outcome
    }

    /// How much applying a line for `player` moved `self.me`'s unseated body beyond
    /// `player.feet + carried_delta`.
    fn body_nudge(&self, player: &LoggedPlayer) -> [f64; 3] {
        let Some(is) = self.world.body_of(&self.me).filter(|b| b.seat.is_none()) else {
            return [0.0; 3];
        };
        let (now, said) = (self.world.carried(&self.me), player.carried.unwrap_or_default());
        [0, 1, 2].map(|a| is.feet[a] - (player.feet[a] + now.by[a] - said.by[a]))
    }

    /// Applies the session's next lines, in order: all that have come since it was last given any, at
    /// once, so that what is guessed is made again at most once, however many came first. A line
    /// already applied is passed over. Returns `Err(Diverged)` with `is_gap() == true` without
    /// mutating the world if `lines` skips over an unreceived sequence number.
    pub fn receive(&mut self, lines: &[Line]) -> std::result::Result<(), Diverged> {
        let _span = tracing::info_span!("receive").entered();
        // Validate sequence contiguity before mutating world state so a transport gap leaves the
        // replica intact and ready to catch up via `Session::since`.
        let mut expected = self.seq;
        for line in lines {
            if line.seq <= expected {
                continue;
            }
            if line.seq != expected + 1 {
                return Err(Diverged {
                    seq: line.seq,
                    kind: DivergedKind::MissingLine { expected: expected + 1 },
                    why: format!("the line before it ({}) is missing", expected + 1),
                });
            }
            expected = line.seq;
        }
        if self.stood.is_none() {
            self.stood = Some(self.world.body_of(&self.me).cloned());
        }
        for line in lines {
            self.take(line, line.tag.is_some() && line.player.id == self.me && line.epoch == self.epoch)?;
        }
        // If a batch ended mid-settle (between an action and its trailing `Action::Settle` lines),
        // defer re-guessing until the settle lines arrive so guesses do not run on an unsettled world.
        if self.behind && !self.world.unsettled() {
            self.behind = false;
            for i in 0..self.waiting.len() {
                self.guess(i);
            }
            let seat = |b: &Body| b.seat.map(|s| (s.element, s.at));
            if let Some(is) = self.world.body_of(&self.me)
                && self.stood.take().flatten().is_some_and(|was| seat(&was) != seat(is) || was.size != is.size)
            {
                self.put = Some(is.clone());
            }
        }
        if !self.behind {
            self.stood = None;
        }
        // The scripts of what any pending guess took away are kept while any guess may be put back.
        if self.guesses.is_empty() {
            self.world.runtime.keep_scripts(false);
        } else {
            let guesses = &self.guesses;
            self.world.runtime.let_go_scripts(&|s| guesses.iter().any(|g| g.before.runs(s)));
        }
        Ok(())
    }

    /// Applies one line; `mine` if it answers what this replica asked. What was guessed may be left
    /// undone (`behind`).
    fn take(&mut self, line: &Line, mine: bool) -> std::result::Result<(), Diverged> {
        if line.seq <= self.seq {
            return Ok(());
        }
        let diverged = |kind: DivergedKind, why: String| Err(Diverged { seq: line.seq, kind, why });
        if line.seq != self.seq + 1 {
            return diverged(DivergedKind::MissingLine { expected: self.seq + 1 }, format!("the line before it ({}) is missing", self.seq + 1));
        }
        if mine && self.waiting.front().map(|w| w.asked.tag) != line.tag {
            return diverged(DivergedKind::UnexpectedTag, format!("it answers {:?}, which was not asked next", line.tag));
        }
        self.seq = line.seq;
        self.counts.lines += 1;
        let actual_nudge = if self.guesses.front().is_some_and(|g| g.is(line)) {
            self.counts.as_guessed += 1;
            let g = self.guesses.pop_front().unwrap();
            Some(g.nudge)
        } else if !self.walks_under(line, mine) {
            self.put_back()?;
            let outcome = step(&mut self.world, &line.player, &line.action, line.unasked.then_some(&line.outcome));
            if outcome != line.outcome {
                return diverged(
                    DivergedKind::OutcomeMismatch,
                    format!("`{}` by {} came to {outcome:?} here, {:?} there", line.action.name(), line.player.id, line.outcome),
                );
            }
            self.behind = true;
            if mine {
                Some(if line.unasked { [0.0; 3] } else { self.body_nudge(&line.player) })
            } else {
                None
            }
        } else {
            None
        };
        if mine {
            let w = self.waiting.pop_front().unwrap();
            // Held back, so is their window, less what it has been told of since it asked this.
            if !line.unasked {
                self.counts.held += u64::from(line.player.feet != w.asked.player.feet);
                for a in 0..3 {
                    let by = line.player.feet[a] - w.asked.player.feet[a] - (self.held[a] - w.held[a]);
                    self.held[a] += by;
                    self.nudged[a] += by;
                }
            }
            if let Some(actual) = actual_nudge {
                for (n, (a, applied)) in self.nudged.iter_mut().zip(actual.iter().zip(w.applied_nudge)) {
                    *n += a - applied;
                }
            }
            self.answered = line.tag.unwrap_or(self.answered);
            if line.outcome.is_done() && !matches!(line.action, Action::Walk { .. } | Action::Work { .. } | Action::Steer { .. }) {
                let clock = self.world.clock;
                self.did.push_back(Did { tag: self.answered, clock, player: line.player.clone(), action: line.action.clone(), made: Vec::new() });
                while self.did.len() > MOST_DID || self.did.front().is_some_and(|d| d.clock + DID_FOR < clock) {
                    self.did.pop_front();
                }
            }
        }
        // Its own, and what settled after it.
        if mine || (self.answered > 0 && line.tag.is_none() && line.player.id == self.me && line.epoch == self.epoch) {
            self.made.note(self.answered, made_by(&line.outcome));
            if let Some(did) = self.did.back_mut().filter(|d| d.tag == self.answered) {
                did.made.extend_from_slice(made_by(&line.outcome));
            }
        }
        if let Some(hash) = line.hash {
            // The session's world has none of what is still guessed.
            self.put_back()?;
            let own = self.world.hash();
            if own != hash {
                return diverged(DivergedKind::HashMismatch, format!("the world's hash is {own:016x} here, {hash:016x} there"));
            }
        }
        Ok(())
    }

    /// Applies `line` under what is guessed, if it is another player walking and changes nothing a
    /// guess asked about: most lines are, and none of them has anything made again. Whether it was.
    fn walks_under(&mut self, line: &Line, mine: bool) -> bool {
        let Some(first) = self.guesses.front() else { return false };
        // State::walked patches only the walker. A step that removed a
        // support or settled a fall must update the confirmed graph too,
        // otherwise the next rollback resurrects the old support.
        let walk = matches!(line.action, Action::Walk { .. }) && matches!(line.outcome, Outcome::Unchanged(_)) && !line.unasked && !mine;
        // A shove is stopped by whoever stands in its way.
        if !walk || self.guesses.iter().any(|g| matches!(g.action, Action::Shove { .. })) {
            return false;
        }
        let who = &line.player.id;
        if !first.before.walks_plainly(&self.world, &line.player) {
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
        self.world
            .restore(&first.before)
            .map_err(|e| Diverged { seq: self.seq, kind: DivergedKind::RestoreFailed, why: format!("what was guessed could not be taken back: {e:#}") })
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
        // If we are not currently in the world (e.g. after `Action::Depart` cleared `carried`),
        // do not subtract our prior cumulative carried offset from `body.feet`.
        let in_world = self.world.body_of(&self.me).is_some();
        let by = [0, 1, 2].map(|a| if in_world { now.by[a] - was.by[a] } else { 0.0 } + nudged[a]);
        let turned = if in_world { now.turned - was.turned } else { 0.0 };
        for (feet, by) in body.feet.iter_mut().zip(by) {
            *feet += by;
        }
        body.yaw += turned;
        by != [0.0; 3] || turned != 0.0
    }
}
