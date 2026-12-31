//! R3 (`WORLD_PLAN.md`): a sequencer, in one process. Three simulated clients, each with its own copy
//! of the world, ask a session at random delays and in each other's way: two grab one log, one carves
//! where another builds, one takes up again what they set down while another's came first. However
//! late each hears of the others, every copy ends hash-equal with the session's world, and every
//! refusal is the same on each (a replica compares every line's outcome with its own). A player joins
//! late from a checkpoint and the lines since, and a log of it all replays bit for bit.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use plateau_engine::body::{Body, Intent};
use plateau_engine::character::CapabilityCaps;
use plateau_engine::compose::euler_quat;
use plateau_engine::cut::placement_pos_for_aim;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Checkpoint, Gaze, LoggedPlayer, Outcome, SculptTarget, Told, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::session::{DivergedKind, Joining, Line, MOST_GUESSED, MOST_KEPT, Replica, Session, Submission};
use plateau_engine::{Inputs, Limits, Material, laws};

const PERSON: f32 = 1.7;
const NAMES: [&str; 3] = ["ann", "bea", "cal"];
const LOG: &str = "elements/modules/log.wasm";
const BRIDGE: &str = "elements/modules/bridge.wasm";
const LANTERN: &str = "elements/modules/lantern.wasm";
const COPTER: &str = "elements/modules/copter.wasm";
const OAK: &str = "elements/modules/tree.wasm";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The walled garden, ann's, bea and cal building in it.
fn garden() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = WorldMode::Workshop;
    save.rules.set_area(AreaPolicy::owned([0, 0], NAMES[0]).with_role("builder", plateau_engine::rules::RolePolicy::builder(), &NAMES[1..]));
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

/// A small generator, the same on every machine.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.roll(10_000) as f32 / 10_000.0
    }
}

fn carve(at: [f32; 3], radius: f32) -> Action {
    Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius }, at, 0.1, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
}

fn place(module: &str, pos: [f32; 3], yaw: f32) -> Action {
    Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() }
}

/// Where the ground is at `(x, z)`, and a body standing there.
fn standing(world: &mut World, x: f32, z: f32) -> Body {
    Body::standing(&mut world.combined(), [x as f64, 40.0, z as f64], PERSON).unwrap()
}

/// What `who` carries set down on the ground at `(x, z)`.
fn set_down(world: &mut World, who: &str, x: f32, z: f32) -> Option<Action> {
    let id = world.held_by(who)?.id;
    let phys = world.physics_of(id)?;
    let rot = euler_quat(0.0, 0.0, 0.0);
    let y = standing(world, x, z).feet[1] as f32;
    Some(Action::Drop { pos: placement_pos_for_aim(&phys, [x, y, z], rot, 1.0), rot })
}

/// Two worlds are the same, to the bit.
fn same(here: &World, there: &World, whose: &str) {
    if here.hash() != there.hash() {
        panic!("{whose}: {}", here.unlike(there).iter().map(|l| format!("{l:.700}")).collect::<Vec<_>>().join("\n"));
    }
}

struct Client {
    replica: Replica,
    body: Body,
    /// On their way, each with when it arrives: in the order sent, as a connection keeps them.
    up: VecDeque<(u64, Submission)>,
    down: VecDeque<(u64, Line)>,
    /// What each submission came to in the end, by its line, and what its guess was.
    answers: Vec<(u64, Outcome)>,
    guesses: Vec<(u64, Outcome)>,
    /// What scripts did to players, as its copy has it.
    told: Vec<Told>,
}

/// A session and its clients, with lines between them that take a while.
struct Net {
    session: Session,
    clients: Vec<Client>,
    dice: Dice,
    now: u64,
    /// The last line each has been sent.
    sent: u64,
    /// The longest a message takes, in steps.
    slowest: u64,
    /// Where the copies read their modules.
    root: PathBuf,
}

impl Net {
    fn new(world: World, seed: u64, slowest: u64) -> Net {
        let mut session = Session::new(world);
        // Often, so that a copy gone wrong is found near where it did.
        session.hash_every = 8;
        Net { session, clients: Vec::new(), dice: Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), now: 0, sent: 0, slowest, root: repo() }
    }

    fn join(&mut self, who: &str, x: f32, z: f32) -> usize {
        let joining = self.session.join(who).unwrap();
        let mut replica = Replica::join(who, &joining, &self.root, Limits::default()).unwrap();
        // Only the first looks at theirs.
        replica.world.runtime.leave_undrawn(!self.clients.is_empty());
        let body = standing(&mut replica.world, x, z);
        self.sent = self.session.seq();
        self.clients.push(Client { replica, body, up: VecDeque::new(), down: VecDeque::new(), answers: Vec::new(), guesses: Vec::new(), told: Vec::new() });
        let i = self.clients.len() - 1;
        self.act(i, Action::Join);
        i
    }

    fn arrives(&mut self, after: Option<u64>) -> u64 {
        (self.now + 1 + self.dice.roll(self.slowest)).max(after.unwrap_or(0))
    }

    /// Client `i` does `action` now: what it thinks came of it.
    fn act(&mut self, i: usize, action: Action) -> Option<Outcome> {
        let c = &mut self.clients[i];
        let (asked, guess) = c.replica.act(&mut c.body, action);
        if let Some(g) = &guess {
            c.guesses.push((asked.tag, g.clone()));
        }
        let at = self.arrives(self.clients[i].up.back().map(|(t, _)| *t));
        self.clients[i].up.push_back((at, asked));
        guess
    }

    fn walk(&mut self, i: usize, gaze: Gaze) {
        let c = &mut self.clients[i];
        let asked = c.replica.walk(&mut c.body, gaze);
        let at = self.arrives(self.clients[i].up.back().map(|(t, _)| *t));
        self.clients[i].up.push_back((at, asked));
    }

    /// Time goes on a step: what has arrived is taken, the clock runs if `ticks`.
    fn step(&mut self, ticks: u32) {
        self.now += 1;
        // Whose arrives first this step is chance.
        let first = self.dice.roll(self.clients.len().max(1) as u64) as usize;
        for k in 0..self.clients.len() {
            let i = (first + k) % self.clients.len();
            while self.clients[i].up.front().is_some_and(|(at, _)| *at <= self.now) {
                let (_, asked) = self.clients[i].up.pop_front().unwrap();
                self.session.submit(asked);
            }
        }
        if ticks > 0 {
            self.session.tick(ticks);
        }
        let lines = self.session.since(self.sent).unwrap();
        self.sent = self.session.seq();
        for line in lines {
            for i in 0..self.clients.len() {
                let at = self.arrives(self.clients[i].down.back().map(|(t, _)| *t));
                self.clients[i].down.push_back((at, line.clone()));
            }
        }
        for c in &mut self.clients {
            let come = c.down.iter().take_while(|(at, _)| *at <= self.now).count();
            let lines: Vec<Line> = c.down.drain(..come).map(|(_, l)| l).collect();
            c.answers.extend(lines.iter().filter(|l| l.player.id == c.replica.me()).filter_map(|l| Some((l.tag?, l.outcome.clone()))));
            if let Err(e) = c.replica.receive(&lines) {
                panic!("{} {e}", c.replica.me());
            }
            c.told.extend(c.replica.take_changes().told);
            c.replica.take_moved(&mut c.body);
        }
    }

    /// Until everything sent has arrived.
    fn quiet(&mut self) {
        while self.clients.iter().any(|c| !c.up.is_empty() || !c.down.is_empty() || !c.replica.is_settled()) {
            self.step(0);
        }
    }

    /// Every copy is the session's world, to the bit.
    fn all_same(&self) {
        for c in &self.clients {
            assert_eq!(c.replica.seq(), self.session.seq());
            same(&c.replica.world, self.session.world(), c.replica.me());
        }
    }

    /// What `i`'s submissions by `tag` came to.
    fn answer(&self, i: usize, tag: usize) -> &Outcome {
        &self.clients[i].answers.iter().find(|(t, _)| *t == tag as u64).expect("answered").1
    }

    fn tag(&self, i: usize) -> usize {
        self.clients[i].answers.len() + self.clients[i].up.len()
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("session");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// The log of a session, from the garden as it began, replays to the same world.
fn replays(log: &Path, session: &mut Session) {
    session.world_mut().set_log(None);
    let lines = ActionLog::read(log).unwrap();
    let mut again = open(garden());
    replay(&mut again, &lines).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.hash(), session.world().hash(), "replayed, it is the same world");
}

/// The plan's "done when": conflicting changes at random delays, every copy the same in the end.
#[test]
fn three_clients_in_each_others_way_end_as_the_session_has_it() {
    let (mut refused_grabs, mut put_back) = (0, 0);
    for seed in 1..=4 {
        let log = scratch(&format!("conflict-{seed}.jsonl"));
        let mut world = open(garden());
        world.set_log(Some(ActionLog::create(&log).unwrap()));
        let mut net = Net::new(world, seed, 9);
        let spots = [[38.0, 50.0], [44.0, 50.0], [40.0, 46.0]];
        let [ann, bea, cal] = [0, 1, 2].map(|i| net.join(NAMES[i], spots[i][0], spots[i][1]));

        // A log lies between them; once all know of it, two take it up in the same moment.
        net.act(ann, place(LOG, [41.0, 0.0, 49.0], 0.3));
        net.quiet();
        let id = net.session.world().placed[0].id;
        assert!(net.act(bea, Action::Grab { id }).unwrap().is_done(), "bea's own copy lets her");
        let a = net.tag(bea);
        assert!(net.act(cal, Action::Grab { id }).unwrap().is_done(), "and cal's, him");
        let b = net.tag(cal);
        net.quiet();
        let (bea_has, cal_has) = (net.answer(bea, a).is_done(), net.answer(cal, b).is_done());
        assert!(bea_has != cal_has, "one log, one carrier");
        refused_grabs += 1;
        let carrier = if bea_has { bea } else { cal };
        for c in &net.clients {
            assert_eq!(c.replica.world.held_by(NAMES[carrier]).map(|h| h.id), Some(id), "everyone sees who has it");
            assert_eq!(c.replica.world.held.len(), 1);
        }

        // Ann carves where cal sets a bridge and bea an oak, each unaware of the others; the one who
        // carries sets the log down there too. Nobody waits for anybody.
        net.act(ann, carve([47.0, 0.0, 44.0], 0.7));
        net.act(cal, place(BRIDGE, [47.0, 0.0, 44.0], 0.0));
        net.act(bea, place(OAK, [49.5, 0.0, 44.5], 0.0));
        net.step(2);
        net.act(ann, carve([47.8, -0.2, 44.0], 0.7));
        if let Some(down) = set_down(&mut net.clients[carrier].replica.world, NAMES[carrier], 47.0, 46.0) {
            net.act(carrier, down);
        }
        net.act(ann, carve([48.9, 0.4, 44.4], 0.6));
        net.step(2);
        // Each takes back their last, not knowing what was built on it since.
        for i in [ann, bea, cal] {
            net.act(i, Action::Undo);
            net.step(2);
        }
        net.act(ann, Action::Redo);
        net.act(bea, Action::Redo);
        net.quiet();
        net.all_same();
        if let Err(e) = laws::world_graph(net.session.world_mut()).unwrap() {
            panic!("{e}");
        }
        put_back += net.clients.iter().map(|c| c.replica.counts().put_back).sum::<u64>();
        replays(&log, &mut net.session);
    }
    assert_eq!(refused_grabs, 4);
    assert!(put_back > 8, "the copies were in each other's way ({put_back})");
}

/// What one sets down and takes up again before the session answers is one's own, though another's
/// took the number it was guessed.
#[test]
fn what_one_just_made_is_ones_own_whoever_came_first() {
    let mut net = Net::new(open(garden()), 3, 1);
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 38.0 + 6.0 * i as f32, 50.0));
    net.quiet();
    let guess = |o: Option<Outcome>| match o {
        Some(Outcome::Done(s)) => s.added[0],
        o => panic!("{o:?}"),
    };
    let anns = guess(net.act(ann, place(LOG, [38.0, 0.0, 47.0], 0.0)));
    let beas = guess(net.act(bea, place(LANTERN, [44.0, 0.0, 47.0], 0.0)));
    assert_eq!(anns, beas, "each thinks theirs is the first");
    // Ann takes hers up at once; bea's arrives first.
    assert!(net.act(ann, Action::Grab { id: anns }).unwrap().is_done());
    let grab = net.tag(ann);
    let [a0, a1] = [net.clients[ann].up.pop_front().unwrap(), net.clients[ann].up.pop_front().unwrap()];
    assert_eq!(a1.1.named.len(), 1, "it says whose submission made it");
    net.clients[ann].up.extend([(net.now + 3, a0.1), (net.now + 3, a1.1)]);
    net.quiet();
    assert!(net.answer(ann, grab).is_done());
    let held = net.session.world().held_by(NAMES[ann]).unwrap().id;
    assert_ne!(held, anns, "its number was bea's");
    assert_eq!(net.session.world().find(held).unwrap().module, LOG, "what she took up is her log");
    net.all_same();

    // Its line back and the rest not, what she does with it is guessed again of the true one.
    let anns = guess(net.act(ann, place(BRIDGE, [36.0, 0.0, 46.0], 0.0)));
    assert!(net.act(ann, Action::Remove { id: anns }).unwrap().is_done());
    let [made, gone] = [net.clients[ann].up.pop_front().unwrap().1, net.clients[ann].up.pop_front().unwrap().1];
    let other = {
        let c = &mut net.clients[bea];
        c.replica.act(&mut c.body, place(LANTERN, [44.0, 0.0, 49.0], 0.0)).0
    };
    let before = net.session.seq();
    net.session.submit(other);
    net.session.submit(made);
    let lines = net.session.since(before).unwrap();
    net.clients[ann].replica.receive(&lines).unwrap();
    let here = &net.clients[ann].replica.world;
    assert!(here.placed.iter().all(|p| p.module != BRIDGE), "it is gone, not bea's lantern");
    assert_eq!(here.placed.len(), net.session.world().placed.len() - 1);
    net.session.submit(gone);
    let lines = net.session.since(before).unwrap();
    for c in &mut net.clients {
        c.replica.receive(&lines).unwrap();
    }
    net.sent = net.session.seq();
    assert_eq!(net.clients[ann].replica.counts().lines, net.session.seq(), "told each once");
    net.all_same();

    // One whose making was refused is named by nothing: the session asks the world nothing.
    // Even with a NaN in the submission, the emitted lines serialize cleanly over JSON and apply
    // to every replica without diverging.
    let far = guess(net.act(bea, place(LANTERN, [45.0, 0.0, 48.0], 0.0)));
    net.act(bea, Action::Remove { id: far });
    let last = net.tag(bea);
    let mut up = std::mem::take(&mut net.clients[bea].up);
    up[0].1.player.feet[0] = f64::NAN;
    let refused = net.session.submit(up.pop_front().unwrap().1).unwrap();
    net.session.submit(up.pop_front().unwrap().1).unwrap();
    let lines = net.session.since(refused - 1).unwrap();
    let wire = serde_json::to_vec(&lines).unwrap();
    let lines: Vec<Line> = serde_json::from_slice(&wire).unwrap();
    assert!(matches!(&lines[0].outcome, Outcome::Denied(why) if why.contains("stand")) && lines[0].unasked);
    assert!(matches!(&lines[1].outcome, Outcome::Denied(why) if why.contains("not made")), "{:?} ({last})", lines[1].outcome);
    for c in &mut net.clients {
        c.replica.receive(&lines).unwrap();
    }
    net.sent = net.session.seq();
    net.all_same();
}

/// The clock, the door and the copter: scripts run on every copy, and come to the same.
#[test]
fn scripts_run_alike_on_every_copy_and_one_joins_late() {
    let log = scratch("scripts.jsonl");
    let mut world = open(garden());
    world.set_log(Some(ActionLog::create(&log).unwrap()));
    let mut net = Net::new(world, 11, 5);
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 34.0 + 10.0 * i as f32, 50.0));
    net.act(ann, place(LANTERN, [36.0, 0.0, 49.0], 0.0));
    net.act(bea, place(COPTER, [40.0, 0.5, 52.0], 0.0));
    net.act(ann, carve([39.0, 0.0, 47.0], 0.6));
    for _ in 0..12 {
        net.step(2);
    }
    net.quiet();
    let copter = net.session.world().placed.iter().find(|p| p.module == COPTER).unwrap().id;
    let seat = net.session.world().seat_place(copter, 0).unwrap().at;
    net.clients[bea].body = standing(&mut net.clients[bea].replica.world, seat[0], seat[2] + 0.6);
    net.clients[bea].body.feet[1] = seat[1] as f64;
    net.act(bea, Action::Sit { id: copter, seat: 0 });
    net.quiet();
    assert_eq!(net.session.world().seat_of(NAMES[bea]), Some((copter, 0)));

    // Bea flies, ann walks, uses her lantern and goes on building, each a while behind the other.
    let lantern = net.session.world().placed.iter().find(|p| p.module == LANTERN).unwrap().id;
    for k in 0..150u32 {
        if k % 3 == 0 {
            let inputs = Inputs { control: 0, axes: vec![1.0, if k > 110 { 0.4 } else { 0.0 }, 0.0], buttons: 0 };
            net.act(bea, Action::Work { id: copter, control: 0, inputs, dt: 0.05 });
        }
        if k % 4 == 0 {
            net.clients[ann].body.feet[0] -= 0.05;
            net.walk(ann, Gaze { look: [0.0, 0.0, -1.0], hit: (lantern, 0), ..Gaze::default() });
        }
        // Once: whoever joins must be told the lantern is out (a new one is lit).
        if k == 20 {
            net.act(ann, Action::Press { gaze: Gaze { look: [0.0, 0.0, -1.0], aim: [36.0, 0.5, 49.0], hit: (lantern, 1), using: true } });
        }
        if k % 11 == 5 {
            net.act(ann, carve([37.0 + 0.1 * k as f32 % 3.0, 0.0, 46.0], 0.5));
        }
        net.step(3);
    }
    let high = net.session.world().find(copter).unwrap().pos[1];
    assert!(high > 3.0, "it flew ({high})");
    assert!(net.clients[bea].body.feet[1] > 2.0, "and she in it");

    // Cal joins now, the copter in the air, from data alone: what he is given is told over a wire.
    net.session.checkpoint_every = 0;
    let there = net.session.join("cal").unwrap();
    assert!(there.lines.is_empty() && there.seq > 200, "a checkpoint of now: {}", there.seq);
    let wire = serde_json::to_vec(&there).unwrap();
    let joining: Joining = serde_json::from_slice(&wire).unwrap();
    assert_eq!(joining.seq, there.seq);
    let mut late = Replica::join("cal", &joining, &repo(), Limits::default()).unwrap();
    assert_eq!(late.world.hash(), net.session.world().hash(), "he begins where the session is");
    println!("a checkpoint: {} KB of scripts' memory", joining.checkpoint.script_bytes() / 1024);
    let since = net.session.seq();
    for k in 0..40u32 {
        if k % 5 == 0 {
            let inputs = Inputs { control: 0, axes: vec![-0.4, 0.0, 0.3], buttons: 0 };
            net.act(bea, Action::Work { id: copter, control: 0, inputs, dt: 0.05 });
        }
        if k == 10 {
            // What was done before he came can be undone after.
            net.act(ann, Action::Undo);
        }
        if k == 14 {
            net.act(ann, Action::Press { gaze: Gaze { look: [0.0, 0.0, -1.0], aim: [36.0, 0.5, 49.0], hit: (lantern, 1), using: true } });
        }
        net.step(3);
    }
    net.quiet();
    late.receive(&net.session.since(since).unwrap()).unwrap();
    let heard = late.take_changes().told;
    assert!(heard.iter().any(|t| t.player == NAMES[ann] && t.said.as_deref() == Some("Lantern lit.")), "{heard:?}");
    assert_eq!(late.world.hash(), net.session.world().hash(), "and goes on as the session does");
    net.all_same();
    // Another joins from the same checkpoint and the lines since.
    net.session.checkpoint_every = 1000;
    let dee = net.session.join("dee").unwrap();
    assert!(!dee.lines.is_empty() && dee.seq == joining.seq);
    assert_eq!(Replica::join("dee", &dee, &repo(), Limits::default()).unwrap().world.hash(), net.session.world().hash());
    replays(&log, &mut net.session);
}

/// Someone walking about on what another drives goes with it and goes on walking: what they say of
/// where they are is older than what the world has done to them since.
#[test]
fn a_walker_on_what_another_drives_goes_with_it() {
    for slowest in [1, 5] {
        let mut net = Net::new(open(garden()), 5, slowest);
        let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 34.0 + 6.0 * i as f32, 46.0));
        net.act(bea, place("elements/modules/cart.wasm", [32.0, 0.0, 42.0], 0.0));
        net.quiet();
        let cart = net.session.world().placed[0].id;
        let start = net.session.world().find(cart).unwrap().pos;
        // Where she is on the cart, which turns and tilts as it goes.
        let aboard = |w: &World| {
            let feet = w.body_of(NAMES[ann]).unwrap().feet.map(|c| c as f32);
            w.find(cart).unwrap().transform().world_to_local_point(feet)
        };
        let handle = net.session.world().control_place(cart, 0).unwrap().at;
        // Ann stands in its bed, bea at its handle.
        net.clients[ann].body = Body::standing(&mut net.clients[ann].replica.world.combined(), [start[0] as f64 - 0.15, start[1] as f64 + 2.5, start[2] as f64], PERSON).unwrap();
        net.walk(ann, Gaze::default());
        net.clients[bea].body = Body::standing(&mut net.clients[bea].replica.world.combined(), [handle[0] as f64, 5.0, handle[2] as f64 + 0.35], PERSON).unwrap();
        net.walk(bea, Gaze::default());
        net.quiet();
        let stood = aboard(net.session.world());
        // Bea pushes; ann goes from one side of the bed to the other, a centimetre a step.
        for k in 0..60 {
            net.act(bea, Action::Work { id: cart, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 60.0 });
            if k < 30 {
                net.clients[ann].body.feet[0] += 0.01;
                net.walk(ann, Gaze::default());
            }
            net.step(1);
        }
        net.quiet();
        let there = net.session.world();
        let (at, feet) = (there.find(cart).unwrap().pos, there.body_of(NAMES[ann]).unwrap().feet);
        assert!(at[2] - start[2] < -0.3, "the cart went ({start:?} to {at:?})");
        let now = aboard(there);
        let (across, along) = (now[0] - stood[0], now[2] - stood[2]);
        println!("late {slowest}: on the cart she walked {across} across, {along} along");
        assert!((across - 0.3).abs() < 0.04 && along.abs() < 0.04, "late {slowest}: on the cart she walked {across} across, {along} along");
        // Her own window has her where the session does.
        for a in 0..3 {
            assert!((net.clients[ann].body.feet[a] - feet[a]).abs() < 1e-6, "{:?}, not {feet:?}", net.clients[ann].body.feet);
        }
        net.all_same();
    }
}

/// Taken away in a guess that is refused, an element is put back with what its script knew: the
/// lantern ann put out is out, and is lit when next used (a new one is lit).
#[test]
fn what_a_refused_guess_took_away_comes_back_as_it_was() {
    let mut net = Net::new(open(garden()), 2, 1);
    let [ann, bea, cal] = [0, 1, 2].map(|i| net.join(NAMES[i], 36.0 + 2.0 * i as f32, 50.0));
    // Bea's: only its owner takes it away (V).
    net.act(bea, place(LANTERN, [38.0, 0.0, 48.0], 0.0));
    net.quiet();
    let id = net.session.world().placed[0].id;
    let gaze = Gaze { look: [0.0, 0.0, -1.0], aim: [38.0, 1.0, 48.0], hit: (id, 1), using: true };
    let press = |net: &mut Net, i: usize| {
        net.act(i, Action::Press { gaze });
        net.quiet();
        net.step(2);
        net.quiet();
        let said: Vec<Vec<String>> = net.clients.iter_mut().map(|c| c.told.drain(..).map(|t| format!("{}: {}", t.player, t.said.unwrap_or_default())).collect()).collect();
        assert!(said.iter().all(|s| *s == said[0]), "every copy's script says the same: {said:?}");
        said[0].clone()
    };
    // Whoever presses it, the others, standing near, hear it too.
    let heard = |said: &str| NAMES[..3].iter().map(|n| format!("{n}: {said}")).collect::<std::collections::BTreeSet<_>>();
    let by = |said: Vec<String>| said.into_iter().collect::<std::collections::BTreeSet<_>>();
    assert_eq!(by(press(&mut net, ann)), heard("Lantern extinguished."));
    // Cal takes it up; before he hears of it, bea takes it away, and then again what she undid.
    net.act(cal, Action::Grab { id });
    assert!(net.act(bea, Action::Remove { id }).unwrap().is_done());
    assert!(net.act(bea, Action::Undo).unwrap().is_done(), "put back, in her copy, lit as a new one is");
    assert!(net.act(bea, Action::Remove { id }).unwrap().is_done());
    for c in &mut net.clients {
        c.up.iter_mut().for_each(|(at, _)| *at += 3);
    }
    net.clients[cal].up.iter_mut().for_each(|(at, _)| *at -= 3);
    let last = net.tag(bea);
    net.quiet();
    assert!(matches!(net.answer(bea, last), Outcome::Denied(why) if why.contains("carried")), "{:?}", net.answer(bea, last));
    net.act(cal, Action::Return);
    net.quiet();
    net.all_same();
    assert_eq!(by(press(&mut net, bea)), heard("Lantern lit."));
    net.all_same();
}

/// What only a window shows (bobbing, a topple) changes nothing the world knows: a copy someone
/// looks at and one no one does stay the same world.
#[test]
fn a_world_looked_at_is_the_same_world() {
    let [mut seen, mut unseen] = [(); 2].map(|()| open(garden()));
    let mut ann = standing(&mut seen, 38.0, 50.0);
    let mut moved = 0;
    for a in [
        place(LOG, [22.0, -0.3, 36.0], 0.2),
        place(LOG, [22.5, 0.6, 36.0], 1.5),
        place(LANTERN, [22.0, 0.8, 36.1], 0.0),
        carve([22.0, -0.9, 35.0], 0.8),
        Action::Walk { velocity: [0.0; 3], on: None, gaze: Gaze::default() },
        Action::Tick { ticks: 4 },
        place(LOG, [22.2, 1.2, 36.2], 0.9),
        Action::Undo,
        Action::Tick { ticks: 2 },
    ] {
        let who = LoggedPlayer { id: "ann".into(), feet: [38.0, ann.feet[1], 50.0], size: PERSON, yaw: 0.0, carried: None };
        let name = a.name();
        let (here, there) = (seen.apply_as(&who, a.clone()), unseen.apply_as(&who, a));
        assert_eq!(here, there, "{name}");
        seen.take_changes();
        for _ in 0..17 {
            seen.animate(1.0 / 30.0, &mut ann);
            seen.tick_falling(1.0 / 30.0, &mut ann);
        }
        moved += seen.take_changes().layers.len();
        assert_eq!(seen.hash(), unseen.hash(), "after `{name}`");
    }
    assert!(moved > 20, "something bobbed ({moved})");
}

/// A session asks its world nothing a player may not ask, and answers nothing twice.
#[test]
fn a_session_keeps_its_clock_and_answers_once() {
    let mut net = Net::new(open(garden()), 1, 1);
    let ann = net.join(NAMES[0], 38.0, 50.0);
    net.quiet();
    assert!(net.session.tick(2).is_some());
    for a in [Action::BeginTick, Action::Tick { ticks: 4 }, Action::Drive { ticks: 4 }, Action::Move { moves: Vec::new() }, Action::Draw, Action::Works { ticks: 4 }, Action::Settle] {
        let name = a.name();
        net.act(ann, a);
        let tag = net.tag(ann);
        net.quiet();
        assert!(matches!(net.answer(ann, tag), Outcome::Denied(why) if why.contains("session's")), "{name}");
    }
    let (again, _) = {
        let c = &mut net.clients[ann];
        c.replica.act(&mut c.body, Action::Join)
    };
    assert!(net.session.submit(again.clone()).is_some());
    let seq = net.session.seq();
    assert!(net.session.submit(again).is_none(), "sent again, it is not done again");
    assert_eq!(net.session.seq(), seq);
    // A sequence gap is reported as a recoverable gap without mutating the replica, whereas a
    // hash mismatch is a true divergence.
    let next = net.session.since(seq - 1).unwrap().pop().unwrap();
    let mut gap = next.clone();
    gap.seq += 1;
    let gap_err = net.clients[ann].replica.receive(&[gap]).unwrap_err();
    assert!(gap_err.is_gap() && gap_err.kind == DivergedKind::MissingLine { expected: seq } && gap_err.why.contains("missing"));
    assert_eq!(net.clients[ann].replica.seq(), seq - 1, "gap leaves replica intact to catch up");
    net.session.hash_every = 1;
    net.session.tick(1).unwrap();
    let hashed = net.session.since(seq).unwrap().pop().unwrap();
    let c = &mut net.clients[ann];
    c.replica.receive(&[next]).unwrap();
    c.replica.world.next_id += 1;
    let hash_err = c.replica.receive(&[hashed]).unwrap_err();
    assert!(!hash_err.is_gap() && hash_err.kind == DivergedKind::HashMismatch && hash_err.why.contains("hash"));
}

/// Alone in an empty session, time stands still: no line, no clock.
#[test]
fn time_stands_still_for_no_one() {
    let mut session = Session::new(open(garden()));
    assert_eq!(session.tick(4), None);
    assert_eq!((session.seq(), session.world().clock), (0, 0));
}

/// Where a body stands is told and written down to the bit (`f64`s read back a bit off, now and
/// then, until `serde_json`'s `float_roundtrip`: this one did).
#[test]
fn where_one_stands_is_told_to_the_bit() {
    let mut dice = Dice(9);
    let odd = [37.978699907660484f64, 1.3022350477520377, 49.508240059018135];
    let others = (0..128).map(|_| f64::from_bits(0x4040_0000_0000_0000 | (dice.roll(1 << 50) << 2 | dice.roll(4))));
    for x in odd.into_iter().chain(others) {
        let told = serde_json::to_string(&x).unwrap();
        assert_eq!(serde_json::from_str::<f64>(&told).unwrap().to_bits(), x.to_bits(), "{told}");
    }
}

/// Reconnects, `Action::Depart` retransmissions, invalid player IDs, and out-of-order tag gaps:
/// stale packets from an old connection or duplicates after `Depart` never corrupt the session.
#[test]
fn reconnect_and_depart_reject_stale_and_replayed_submissions() {
    let mut net = Net::new(open(garden()), 17, 2);
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 38.0 + 4.0 * i as f32, 50.0));
    net.quiet();

    // Ann sends a placement that stays in flight while she disconnects and reconnects.
    let stale_sub = {
        let c = &mut net.clients[ann];
        c.replica.act(&mut c.body, place(LOG, [39.0, 0.0, 48.0], 0.0)).0
    };
    let old_epoch = net.clients[ann].replica.epoch();
    // She reconnects via `Session::join`, receiving a fresh epoch.
    let joining = net.session.join(NAMES[ann]).unwrap();
    assert!(joining.epoch > old_epoch);
    // The stale submission from the dead connection arrives after reconnect: ignored.
    assert!(net.session.submit(stale_sub).is_none(), "stale-epoch submission must be dropped");
    // Out-of-order tag gap on the new epoch is also rejected.
    let mut gapped = {
        let mut r = Replica::join(NAMES[ann], &joining, &repo(), Limits::default()).unwrap();
        let mut b = standing(&mut r.world, 38.0, 50.0);
        r.act(&mut b, Action::Join).0
    };
    gapped.tag = 2;
    assert!(net.session.submit(gapped).is_none(), "skipped tag must be rejected");

    // Reconnected client replaces `clients[ann]` and keeps playing from tag 1 cleanly.
    let mut new_replica = Replica::join(NAMES[ann], &joining, &repo(), Limits::default()).unwrap();
    let new_body = standing(&mut new_replica.world, 38.0, 50.0);
    net.clients[ann].replica = new_replica;
    net.clients[ann].body = new_body;
    net.clients[ann].up.clear();
    net.clients[ann].down.clear();
    net.act(ann, Action::Join);
    net.act(ann, place(LANTERN, [40.0, 0.0, 48.0], 0.0));
    net.act(bea, place(LOG, [43.0, 0.0, 48.0], 0.0));
    net.quiet();
    net.all_same();

    // Ann departs; retransmitting `Depart` or an earlier submission must NOT execute again.
    let depart_sub = {
        let c = &mut net.clients[ann];
        c.replica.act(&mut c.body, Action::Depart).0
    };
    let before = net.session.seq();
    assert!(net.session.submit(depart_sub.clone()).is_some());
    let after = net.session.seq();
    assert!(net.session.submit(depart_sub).is_none(), "retransmitted Depart must be ignored");
    assert_eq!(net.session.seq(), after);
    let lines = net.session.since(before).unwrap();
    for c in &mut net.clients {
        c.replica.receive(&lines).unwrap();
    }
    net.sent = net.session.seq();
    net.all_same();

    // Invalid player IDs are rejected without emitting broadcast lines or polluting `Session`.
    let seq_before = net.session.seq();
    for bad_id in ["", "ann bea", &"x".repeat(65)] {
        assert!(net.session.join(bad_id).is_err());
        let bad = Submission {
            epoch: 0,
            tag: 1,
            player: LoggedPlayer { id: bad_id.into(), feet: [38.0, 0.0, 50.0], size: PERSON, yaw: 0.0, carried: None },
            action: Action::Join,
            named: Vec::new(),
        };
        assert!(net.session.submit(bad).is_none(), "invalid player id {bad_id:?} must be ignored");
    }
    assert_eq!(net.session.seq(), seq_before);
}

/// Whoever comes in is let in after every change made, however long the world was played before
/// (docs/HAND_FINDINGS.md, G63: no one was, once a player had dug). The world they come into is
/// the session's, and stays it as both go on.
#[test]
fn one_can_come_in_after_every_change() {
    let mut world = open(WorldSave { mode: WorldMode::World, ..garden() });
    let mut ann = standing(&mut world, 33.9, 46.5);
    let change = |world: &mut World, body: &mut Body, a: Action| {
        let what = a.name();
        let o = world.apply_settled(Actor { id: "ann", body }, a);
        assert!(matches!(o, Outcome::Done(_)), "{what}: {o:?}");
        o
    };
    let comes_in = |world: &World, after: &str| {
        let wire = serde_json::to_vec(&world.checkpoint().unwrap()).unwrap();
        let there: Checkpoint = serde_json::from_slice(&wire).unwrap();
        let late = there.open(&repo(), Limits::default()).unwrap_or_else(|e| panic!("no one can come in after {after}: {e:#}"));
        same(&late, world, after);
        late
    };
    let dig = |at: [f32; 3], radius: f32, blend: f32| Action::Sculpt {
        edit: Edit::carve(Shape::Sphere { radius }, at, blend, None, PERSON),
        hit: at,
        tool: Tool::Shovel,
        target: SculptTarget::Terrain { aimed: None },
    };
    // What G63 was seen after, in its order: an oak, felled, and a hole in the lawn as wide as a
    // person digs; then things that keep scripts of their own.
    let oak = [36.745_45, -0.088_869_58, 45.258_087];
    change(&mut world, &mut ann, place(OAK, oak, 0.0));
    comes_in(&world, "an oak placed");
    let id = world.placed[0].id;
    let cut = Action::Cut { id, hit: [36.492_573, 0.928_782_05, 45.236_56], dir: [0.572_372_44, -0.797_113_4, 0.192_354], tool: Tool::Saw, material: Some(Material::Wood) };
    change(&mut world, &mut ann, cut);
    comes_in(&world, "the oak felled");
    for (i, at) in [[30.142_809, -0.072_569_69, 46.588_413], [32.250_63, -0.048_774_015, 51.202_27], [36.0, -0.05, 52.0]].into_iter().enumerate() {
        change(&mut world, &mut ann, dig(at, 1.275, 0.446_25));
        comes_in(&world, &format!("hole {i}"));
    }
    for (module, x) in [(LANTERN, 40.0), (COPTER, 44.0), (LOG, 48.0)] {
        change(&mut world, &mut ann, place(module, [x, 0.05, 50.0], 0.0));
        comes_in(&world, module);
    }
    let mut late = comes_in(&world, "all of it");
    let mut ann_there = ann.clone();
    for step in 0..5 {
        let at = [38.0 + step as f32, -0.05, 56.0];
        let a = dig(at, 0.6, 0.1);
        assert_eq!(change(&mut world, &mut ann, a.clone()), change(&mut late, &mut ann_there, a));
        for _ in 0..20 {
            let tick = Action::Advance { ticks: 3 };
            assert_eq!(world.apply(Actor { id: "ann", body: &mut ann }, tick.clone()), late.apply(Actor { id: "ann", body: &mut ann_there }, tick));
        }
        same(&late, &world, "going on");
    }
}

/// Falling past `MOST_KEPT` forces a checkpoint rejoin; joining from a cached checkpoint + tail
/// lines drains pre-join `Changes::told` and preserves held items and active characters.
#[test]
fn falling_past_most_kept_recovers_via_checkpoint_without_stale_changes() {
    let mut net = Net::new(open(garden()), 19, 1);
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 38.0 + 4.0 * i as f32, 50.0));
    net.act(ann, place(LANTERN, [39.0, 0.0, 48.0], 0.0));
    net.act(bea, place(LOG, [43.0, 0.0, 48.0], 0.0));
    net.act(ann, Action::Become { module: "characters/modules/nimble-tiny.wasm".into(), params: Vec::new(), seed: Some(1) });
    net.quiet();
    let log_id = net.session.world().placed.iter().find(|p| p.module == LOG).unwrap().id;
    let lantern_id = net.session.world().placed.iter().find(|p| p.module == LANTERN).unwrap().id;
    net.act(bea, Action::Grab { id: log_id });
    net.quiet();
    assert!(net.session.world().held_by(NAMES[bea]).is_some());

    // Advance past `MOST_KEPT` lines with ticks + a lantern press so `since(0)` is evicted.
    let early = net.session.seq();
    net.session.hash_every = 256;
    for _ in 0..=MOST_KEPT {
        net.session.tick(1).unwrap();
    }
    assert!(net.session.since(early).is_none(), "old seq must be evicted past MOST_KEPT");

    // Take a checkpoint while bea holds a log and ann is a character, then press the lantern so
    // tail lines produce `Told`.
    net.session.checkpoint_every = 1000;
    let first_join = net.session.join("cal").unwrap();
    assert!(first_join.lines.is_empty());
    let wire = serde_json::to_vec(&first_join).unwrap();
    let cal_join: Joining = serde_json::from_slice(&wire).unwrap();
    let cal = Replica::join("cal", &cal_join, &repo(), Limits::default()).unwrap();
    same(&cal.world, net.session.world(), "cal checkpoint with held item + character");
    assert_eq!(cal.world.held_by(NAMES[bea]).map(|h| h.id), Some(log_id));
    assert!(cal.world.characters.contains_key(NAMES[ann]));

    // Trigger a lantern `Press` after the cached checkpoint, then join "dee" from cached checkpoint + lines.
    let press_sub = {
        let c = &mut net.clients[ann];
        c.replica.act(&mut c.body, Action::Press { gaze: Gaze { look: [0.0, 0.0, -1.0], aim: [39.0, 0.5, 48.0], hit: (lantern_id, 1), using: true } }).0
    };
    net.session.submit(press_sub).unwrap();
    let dee_join = net.session.join("dee").unwrap();
    assert!(!dee_join.lines.is_empty());
    let mut dee = Replica::join("dee", &dee_join, &repo(), Limits::default()).unwrap();
    assert!(dee.take_changes().told.is_empty(), "historical pre-join Told must be drained on join");
    same(&dee.world, net.session.world(), "dee cached checkpoint + tail lines");
}

/// Malformed actions (non-finite floats, path traversal) serialize safely over JSON, and missing
/// relative modules refuse with identical OS/root-independent errors on replicas with different roots.
#[test]
fn malformed_submissions_and_missing_modules_never_diverge_across_roots() {
    let mut session = Session::new(open(garden()));
    session.hash_every = 1;
    let j_ann = session.join("ann").unwrap();
    let j_bea = session.join("bea").unwrap();

    // Open bea's replica against a symlinked directory with a different absolute path than `repo()`.
    let alt_root = scratch("alt-root");
    let _ = std::fs::remove_dir_all(&alt_root);
    let _ = std::fs::remove_file(&alt_root);
    #[cfg(unix)]
    std::os::unix::fs::symlink(repo(), &alt_root).unwrap();
    #[cfg(not(unix))]
    let alt_root = repo();

    let mut r_ann = Replica::join("ann", &j_ann, &repo(), Limits::default()).unwrap();
    let mut r_bea = Replica::join("bea", &j_bea, &alt_root, Limits::default()).unwrap();
    let mut b_ann = standing(&mut r_ann.world, 38.0, 50.0);
    let mut b_bea = standing(&mut r_bea.world, 42.0, 50.0);

    let send_all = |session: &mut Session, r_ann: &mut Replica, r_bea: &mut Replica, sub: Submission| {
        let before = session.seq();
        session.submit(sub).unwrap();
        let raw = session.since(before).unwrap();
        let wire = serde_json::to_vec(&raw).unwrap();
        let lines: Vec<Line> = serde_json::from_slice(&wire).unwrap();
        r_ann.receive(&lines).unwrap();
        r_bea.receive(&lines).unwrap();
        lines
    };

    let s1 = r_ann.act(&mut b_ann, Action::Join).0;
    send_all(&mut session, &mut r_ann, &mut r_bea, s1);
    let s2 = r_bea.act(&mut b_bea, Action::Join).0;
    send_all(&mut session, &mut r_ann, &mut r_bea, s2);

    // Non-finite float inside Action::Sculpt, absolute path, traversal, and missing relative module.
    let bad_actions = [
        Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: f32::NAN }, [38.0, 0.0, 48.0], 0.1, None, PERSON), hit: [38.0, 0.0, 48.0], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } },
        place("/etc/passwd", [38.0, 0.0, 48.0], 0.0),
        place("../outside.wasm", [38.0, 0.0, 48.0], 0.0),
        place("elements/modules/does-not-exist.wasm", [38.0, 0.0, 48.0], 0.0),
    ];
    for a in bad_actions {
        let sub = r_ann.act(&mut b_ann, a).0;
        let lines = send_all(&mut session, &mut r_ann, &mut r_bea, sub);
        assert!(matches!(lines[0].outcome, Outcome::Denied(_)), "{:?}", lines[0].outcome);
    }
    same(&r_ann.world, session.world(), "ann");
    same(&r_bea.world, session.world(), "bea (different root)");
}

/// Body position stays accurate after rolled-back `Action::Leave`, refused `Named` actions while
/// walking, gazing at a refused placement, and `Action::Depart` after riding a cart.
#[test]
fn rollback_and_depart_keep_body_position_accurate() {
    let mut net = Net::new(open(garden()), 23, 1);
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 36.0 + 4.0 * i as f32, 48.0));
    net.act(ann, place("elements/modules/bench.wasm", [36.0, 0.0, 46.0], 0.0));
    net.quiet();
    let bench = net.session.world().placed[0].id;
    let seat = net.session.world().seat_place(bench, 0).unwrap().at;
    net.clients[ann].body = standing(&mut net.clients[ann].replica.world, seat[0], seat[2] + 0.5);
    net.walk(ann, Gaze::default());
    net.quiet();
    net.act(ann, Action::Sit { id: bench, seat: 0 });
    net.quiet();
    assert_eq!(net.session.world().seat_of(NAMES[ann]), Some((bench, 0)));

    // Ann guesses Leave (standing up) while Bea simultaneously places a log that arrives FIRST,
    // forcing Ann's Leave through rollback + replay.
    let leave_sub = {
        let c = &mut net.clients[ann];
        c.replica.act(&mut c.body, Action::Leave).0
    };
    let bea_sub = {
        let c = &mut net.clients[bea];
        c.replica.act(&mut c.body, place(LOG, [42.0, 0.0, 46.0], 0.0)).0
    };
    let before = net.session.seq();
    net.session.submit(bea_sub).unwrap();
    net.session.submit(leave_sub).unwrap();
    let lines = net.session.since(before).unwrap();
    for c in &mut net.clients {
        c.replica.receive(&lines).unwrap();
        c.replica.take_moved(&mut c.body);
    }
    net.sent = net.session.seq();
    let expected_feet = net.session.world().body_of(NAMES[ann]).unwrap().feet;
    for a in 0..3 {
        assert!((net.clients[ann].body.feet[a] - expected_feet[a]).abs() < 1e-6, "Leave rollback double-offset: {:?} vs {expected_feet:?}", net.clients[ann].body.feet);
    }

    // Ann walks 3 m east and looks at a placement that gets refused: walking must NOT be refused
    // or teleported backwards.
    let placed = {
        let c = &mut net.clients[ann];
        c.replica.act(&mut c.body, place(LANTERN, [38.0, 0.0, 47.0], 0.0))
    };
    match placed {
        (mut bad_place, Some(Outcome::Done(s))) => {
            let (walked_x, walk_sub, remove_sub) = {
                let c = &mut net.clients[ann];
                c.body.feet[0] += 3.0;
                let walked_x = c.body.feet[0];
                let walk_sub = c.replica.walk(&mut c.body, Gaze { look: [0.0, 0.0, -1.0], hit: (s.added[0], 1), ..Gaze::default() });
                let remove_sub = c.replica.act(&mut c.body, Action::Remove { id: s.added[0] }).0;
                (walked_x, walk_sub, remove_sub)
            };
            // Make the placement fail on the session (`NaN` feet).
            bad_place.player.feet[0] = f64::NAN;
            let before = net.session.seq();
            net.session.submit(bad_place).unwrap();
            net.session.submit(walk_sub).unwrap();
            net.session.submit(remove_sub).unwrap();
            let lines = net.session.since(before).unwrap();
            assert!(!lines[1].unasked, "Walk looking at a refused placement must not be refused");
            assert!(lines[2].unasked, "Remove of unmade element is refused");
            for c in &mut net.clients {
                c.replica.receive(&lines).unwrap();
                c.replica.take_moved(&mut c.body);
            }
            assert!((net.clients[ann].body.feet[0] - walked_x).abs() < 1e-6, "refused Named action must not teleport walker backwards: {} vs {walked_x}", net.clients[ann].body.feet[0]);
        }
        other => panic!("{other:?}"),
    }
    net.all_same();
}

mod guest;
use guest::build_element;

/// What a script ties on the clock is asked as its element's owner, who stays where they are, and to
/// whoever is nearest; and it takes from no one what they might redo.
#[test]
fn what_the_clock_ties_moves_no_one_and_keeps_what_may_be_redone() {
    // A sled that gives its lead to whoever is near, by itself.
    let root = scratch("ties-on-the-clock");
    let sled = std::fs::read_to_string(repo().join("elements/sled/element.rs")).unwrap();
    let by_itself = "    fn tick(&mut self, _dt: f32, _now: &Now) -> Vec<Command> {
        if relations().iter().any(|r| r.is(\"lead\") && r.outgoing) { Vec::new() } else { vec![relate(\"lead\", \"@\", &[LEAD])] }
    }

    fn interact(";
    assert_eq!(sled.matches("    fn interact(").count(), 1);
    build_element(&root, "follower", &sled.replace("    fn interact(", by_itself));
    for module in ["areas/modules/garden.wasm", LANTERN] {
        std::fs::create_dir_all(root.join(module).parent().unwrap()).unwrap();
        std::fs::copy(repo().join(module), root.join(module)).unwrap();
    }
    let world = World::open(garden(), None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    let mut net = Net::new(world, 3, 1);
    net.root = root;
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 36.0 + 10.0 * i as f32, 50.0));
    net.act(ann, place(LANTERN, [35.0, 0.0, 46.0], 0.0));
    net.act(ann, Action::Undo);
    net.act(bea, place("elements/modules/follower.wasm", [44.0, 0.0, 49.0], 0.0));
    net.act(bea, place(LANTERN, [47.0, 0.0, 46.0], 0.0));
    net.act(bea, Action::Undo);
    net.quiet();
    let stood = |net: &Net| [ann, bea].map(|i| (net.session.world().body_of(NAMES[i]).unwrap().feet, net.clients[i].body.feet));
    let redoable = |net: &Net| [ann, bea].map(|i| net.session.world().history.redo.get(NAMES[i]).map_or(0, |r| r.len()));
    let (was, undone) = (stood(&net), redoable(&net));
    assert_eq!(undone, [1, 1]);
    net.step(2);
    net.quiet();
    let beas = plateau_engine::graph::Node::Player(NAMES[bea].into());
    assert!(net.session.world().graph.relations().any(|r| r.kind.name() == "follower/lead" && r.to == beas), "tied to who is nearest");
    assert_eq!(stood(&net), was, "no one was moved by it, in the world or their window");
    assert_eq!(redoable(&net), undone);
    for i in [ann, bea] {
        net.act(i, Action::Redo);
        let redone = net.tag(i);
        net.quiet();
        assert!(net.answer(i, redone).is_done(), "{:?}", net.answer(i, redone));
    }
    net.all_same();
}

/// A walk can change support. If a local prediction is rolled back, that
/// must not bring back the edge removed by the other player's step.
#[test]
fn walking_out_from_under_a_log_survives_another_players_rollback() {
    use plateau_engine::graph::Node;
    let mut net = Net::new(open(garden()), 31, 1);
    let ann = net.join("ann", 41.0, 51.0);
    let cal = net.join("cal", 45.0, 50.0);
    net.quiet();
    // Laid on Cal's head from above.
    net.act(ann, place(LOG, [45.0, 2.0, 50.0], 0.0));
    net.quiet();
    let on_cal = |w: &World| w.graph.supports_of(1).contains(&Node::Player("cal".into()));
    assert!(on_cal(net.session.world()));
    // Keep Ann's own walk in flight while Cal steps away. A hash on Cal's
    // line makes Ann restore the last confirmed state before predicting again.
    net.session.hash_every = 1;
    net.walk(ann, Gaze::default());
    net.clients[cal].body.feet[0] += 3.0;
    net.walk(cal, Gaze::default());
    let (_, asked) = net.clients[cal].up.pop_front().unwrap();
    net.session.submit(asked).unwrap();
    assert!(!on_cal(net.session.world()));
    net.quiet();
    net.all_same();
}

/// However many steps of one's walking are unanswered, the next change is still seen at once.
#[test]
fn a_change_after_much_walking_is_seen_at_once() {
    let mut net = Net::new(open(garden()), 31, 1);
    let ann = net.join(NAMES[0], 38.0, 50.0);
    net.quiet();
    for _ in 0..MOST_GUESSED + 8 {
        net.clients[ann].body.feet[0] += 0.05;
        net.walk(ann, Gaze::default());
    }
    let seen = net.act(ann, place(LANTERN, [40.0, 0.0, 48.0], 0.0));
    assert!(seen.as_ref().is_some_and(Outcome::is_done), "{seen:?}");
    net.quiet();
    net.all_same();
}

/// A character who is, by what has carried them since they said where they were, under another
/// area's caps is held to those on every copy, also one with guesses of its own (which applies
/// another's plain walking under them).
#[test]
fn a_character_carried_under_other_caps_is_the_same_on_every_copy() {
    let mut save = garden();
    save.rules.set_area(AreaPolicy::owned([1, 0], NAMES[0]));
    save.rules.set_caps([1, 0], CapabilityCaps { max_height: Some(1.0), ..CapabilityCaps::default() });
    let mut net = Net::new(open(save), 31, 1);
    let [ann, bea, cal] = [0, 1, 2].map(|i| net.join(NAMES[i], 38.0 + 4.0 * i as f32, 50.0));
    net.act(bea, Action::Become { module: "characters/modules/strong-person.wasm".into(), params: Vec::new(), seed: Some(1) });
    net.quiet();
    let height = |w: &World| w.characters[NAMES[bea]].spec.body.height;
    let tall = height(net.session.world());

    // Ann's change is on its way as bea walks: to x = 62 as she says, 66 with the 4 m it was not
    // told of. Then cal's comes before ann's, so her copy is put back.
    let anns = { let c = &mut net.clients[ann]; c.replica.act(&mut c.body, place(LANTERN, [40.0, 0.0, 48.0], 0.0)).0 };
    let mut beas = { let c = &mut net.clients[bea]; c.body.feet[0] = 62.0; c.replica.walk(&mut c.body, Gaze::default()) };
    beas.player.carried.as_mut().unwrap().by[0] -= 4.0;
    let cals = { let c = &mut net.clients[cal]; c.replica.act(&mut c.body, place(LOG, [44.0, 0.0, 47.0], 0.0)).0 };
    for asked in [beas, cals, anns] {
        let before = net.session.seq();
        net.session.submit(asked).unwrap();
        let lines = net.session.since(before).unwrap();
        for c in &mut net.clients {
            c.replica.receive(&lines).unwrap_or_else(|e| panic!("{} {e}", c.replica.me()));
        }
    }
    assert!(height(net.session.world()) < tall.min(1.01), "she is held to 1 m there");
    net.sent = net.session.seq();
    net.all_same();
}

/// What was lost with a connection is asked again once it is back, and done once, in the order it
/// was asked; until then the session takes nothing that came after it.
#[test]
fn what_was_lost_on_the_way_is_asked_again() {
    let mut net = Net::new(open(garden()), 3, 1);
    let ann = net.join(NAMES[0], 38.0, 50.0);
    net.quiet();
    net.act(ann, place(LANTERN, [40.0, 0.0, 48.0], 0.0));
    net.clients[ann].up.clear();
    for k in 0..3 {
        net.act(ann, place(LANTERN, [34.0 + 2.0 * k as f32, 0.0, 44.0], 0.0));
        net.step(1);
    }
    net.step(1);
    assert!(net.session.world().placed.is_empty() && !net.clients[ann].replica.is_settled());
    let again: Vec<Submission> = net.clients[ann].replica.unanswered().cloned().collect();
    assert_eq!(again.len(), 4);
    // Twice, as one does who cannot know what arrived.
    for asked in again.iter().chain(&again) {
        net.session.submit(asked.clone());
    }
    net.quiet();
    assert_eq!(net.session.world().placed.len(), 4);
    assert_eq!(net.clients[ann].replica.unanswered().count(), 0);
    net.all_same();
}

/// Ann's garden with logs heaped about (41, 42.5), `layers` deep, and what digs the ground from
/// under them.
fn heap(layers: usize) -> (World, Action) {
    let mut world = open(garden());
    let ann = LoggedPlayer { id: NAMES[0].into(), feet: [44.0, 0.0, 50.0], size: PERSON, yaw: 0.0, carried: None };
    for k in 0..80 * layers {
        let at = [38.0 + (k % 8) as f32 * 0.7, 0.5 * (k / 80) as f32, 40.0 + ((k / 8) % 10) as f32 * 0.5];
        // Laid into one another, as what is fitted may be.
        let mut lay = place(LOG, at, 0.4 * k as f32);
        if let Action::Place { fitted, .. } = &mut lay {
            *fitted = true;
        }
        world.apply_as(&ann, lay);
        while world.unsettled() {
            world.apply_as(&ann, Action::Settle);
        }
    }
    (world, carve([41.0, -0.8, 42.5], 4.0))
}

/// A change that takes many settlings has settled before anyone's next line, and undone, all that
/// fell is back.
#[test]
fn a_great_fall_settles_at_once_and_is_undone_whole() {
    let (world, dig) = heap(2);
    let mut session = Session::new(world);
    let lie = |s: &Session| s.world().placed.iter().map(|p| (p.id, p.pos)).collect::<Vec<_>>();
    let before = lie(&session);
    let epoch = session.join(NAMES[0]).unwrap().epoch;
    let ann = LoggedPlayer { id: NAMES[0].into(), feet: [44.0, 0.0, 50.0], size: PERSON, yaw: 0.0, carried: None };
    let ask = |session: &mut Session, tag, action| session.submit(Submission { epoch, tag, player: ann.clone(), action, named: Vec::new() }).unwrap();
    let dug = ask(&mut session, 1, dig);
    println!("{} logs, {} settlings", before.len(), session.seq() - dug);
    assert!(session.seq() - dug > 64, "a great fall ({} settlings)", session.seq() - dug);
    assert!(!session.world().unsettled());
    session.tick(2).unwrap();
    assert_ne!(lie(&session), before);
    ask(&mut session, 2, Action::Undo);
    assert_eq!(lie(&session), before);
}

/// Someone thrown from their seat is out of it in their own window too, though the lines that came
/// with it ended before what fell had settled.
#[test]
fn one_thrown_from_their_seat_mid_fall_is_out_of_it() {
    let (mut world, dig) = heap(1);
    let who = LoggedPlayer { id: NAMES[1].into(), feet: [36.0, 0.0, 48.0], size: PERSON, yaw: 0.0, carried: None };
    let made = world.apply_as(&who, place("elements/modules/bench.wasm", [34.0, 0.0, 48.0], 0.0));
    let Outcome::Done(made) = made else { panic!("{made:?}") };
    let bench = made.added[0];
    let mut net = Net::new(world, 23, 1);
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 33.0 + 4.0 * i as f32, 50.0));
    net.quiet();
    let seat = net.session.world().seat_place(bench, 0).unwrap().at;
    net.clients[ann].body = standing(&mut net.clients[ann].replica.world, seat[0], seat[2] + 0.5);
    net.walk(ann, Gaze::default());
    net.act(ann, Action::Sit { id: bench, seat: 0 });
    net.quiet();
    assert!(net.clients[ann].body.seat.is_some());
    let before = net.session.seq();
    let asked = [Action::Remove { id: bench }, dig].map(|a| { let c = &mut net.clients[bea]; c.replica.act(&mut c.body, a).0 });
    let [_, dug] = asked.map(|a| net.session.submit(a).unwrap());
    assert!(net.session.seq() > dug, "it did not settle at once");
    let lines = net.session.since(before).unwrap();
    let c = &mut net.clients[ann];
    for part in [&lines[..2], &lines[2..]] {
        c.replica.receive(part).unwrap();
        c.replica.take_moved(&mut c.body);
    }
    assert!(c.replica.world.body_of(NAMES[ann]).unwrap().seat.is_none());
    assert!(c.body.seat.is_none(), "her window has her sitting in what is gone");
}

/// What client `i` might do next, by chance: near the others, with what there is.
fn whatever(net: &mut Net, i: usize) -> Option<Action> {
    let me = NAMES[i];
    let dice = &mut net.dice;
    let (x, z) = (dice.between(36.0, 48.0), dice.between(43.0, 51.0));
    let (what, pick, yaw, y, r) = (dice.roll(24), dice.roll(1 << 20) as usize, dice.between(0.0, 6.2), dice.between(-0.3, 0.9), dice.between(0.3, 0.8));
    let world = &mut net.clients[i].replica.world;
    let any = |w: &World| (!w.placed.is_empty()).then(|| w.placed[pick % w.placed.len()].id);
    if world.held_by(me).is_some() && what < 9 {
        return if what == 0 { Some(Action::Return) } else { set_down(world, me, x, z) };
    }
    Some(match what {
        0..=3 => carve([x, y, z], r),
        4 => Action::Sculpt { edit: Edit::add(Shape::Sphere { radius: r }, [x, 0.0, z], 0.1, plateau_engine::Material::Soil, PERSON), hit: [x, 0.0, z], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } },
        5..=8 => place([LOG, BRIDGE, LANTERN, OAK, LOG, "elements/modules/cart.wasm"][pick % 6], [x, 0.0, z], yaw),
        9 | 10 => Action::Grab { id: any(world)? },
        11 => Action::Remove { id: any(world)? },
        12 | 13 => {
            let id = any(world)?;
            let at = world.find(id)?.pos;
            let hit = [at[0], at[1] + 0.8, at[2]];
            let material = Some(plateau_engine::Material::Wood);
            Action::Cut { id, hit, dir: [1.0, 0.0, 0.0], tool: Tool::All, material }
        }
        14 => {
            let id = any(world)?;
            let at = world.find(id)?.pos;
            let hit = [at[0], at[1] + 0.4, at[2]];
            Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.3 }, hit, 0.05, None, PERSON), hit, tool: Tool::All, target: SculptTarget::Element(id) }
        }
        15..=17 => Action::Undo,
        18 => Action::Redo,
        19 => Action::Stake { at: [x, 0.0, z], half: 2.0 + r },
        20 => Action::Unstake { whose: (pick % 3 == 0).then(|| NAMES[pick % 2].to_string()) },
        21 => Action::Welcome { who: NAMES[pick % 3].into(), may: pick % 2 == 0 },
        22 => {
            let at = if pick % 2 == 0 {
                any(world).and_then(|id| world.find(id)).map_or([x, y, z], |pl| pl.pos)
            } else {
                [x, y, z]
            };
            Action::TakeBack { at }
        }
        _ => {
            let id = any(world)?;
            Action::Press { gaze: Gaze { look: [0.0, 0.0, -1.0], aim: world.find(id)?.pos, hit: (id, 1), using: true } }
        }
    })
}

fn at_random(seed: u64, steps: u32) -> Net {
    let mut net = Net::new(open(garden()), seed, 8);
    for (i, who) in NAMES.iter().enumerate() {
        net.join(who, 38.0 + 4.0 * i as f32, 50.0);
    }
    // One joins halfway, from a checkpoint of whatever the world is then, told as data.
    let mut late: Option<Replica> = None;
    for k in 0..steps {
        if k == steps / 2 {
            net.session.checkpoint_every = 0;
            let wire = serde_json::to_vec(&net.session.join("dee").unwrap()).unwrap();
            let dee = Replica::join("dee", &serde_json::from_slice(&wire).unwrap(), &repo(), Limits::default()).unwrap();
            same(&dee.world, net.session.world(), &format!("seed {seed}: begun from a checkpoint"));
            late = Some(dee);
        }
        for i in 0..NAMES.len() {
            if net.dice.roll(4) == 0
                && let Some(a) = whatever(&mut net, i)
            {
                net.act(i, a);
            }
            if net.dice.roll(3) == 0 {
                let (dx, dz) = (net.dice.between(-0.3, 0.3) as f64, net.dice.between(-0.3, 0.3) as f64);
                let c = &mut net.clients[i];
                c.body.feet[0] += dx;
                c.body.feet[2] += dz;
                net.walk(i, Gaze::default());
            }
        }
        net.step(if k % 2 == 0 { 3 } else { 0 });
        if let Some(dee) = &mut late {
            dee.receive(&net.session.since(dee.seq()).unwrap()).unwrap_or_else(|e| panic!("seed {seed}, dee {e}"));
        }
    }
    net.quiet();
    net.all_same();
    net
}

/// Three clients doing whatever, near each other: the copies agree on every line of it.
#[test]
fn three_clients_at_random_agree_on_every_line() {
    for seed in 24..=26 {
        let net = at_random(seed, 60);
        for c in &net.clients {
            println!("seed {seed}, {}: {:?}", c.replica.me(), c.replica.counts());
            assert!(c.replica.counts().as_guessed > 0 && c.replica.counts().put_back > 0);
        }
    }
}

/// The same, looked at harder: `cargo test --release --test session -- --ignored`.
#[test]
#[ignore = "minutes"]
fn many_sessions_at_random_agree() {
    // Or from one seed on: `PLATEAU_SEED=121`.
    let first = std::env::var("PLATEAU_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(100);
    for seed in first..130 {
        let began = std::time::Instant::now();
        let net = at_random(seed, 200);
        println!("seed {seed}: {} lines in {:.0?}, {:?}", net.session.seq(), began.elapsed(), net.clients[0].replica.counts());
    }
}

/// What a copy's bookkeeping costs in a large, much-dug world, beside the change itself:
/// `cargo test --release --test session -- --ignored --nocapture costs`.
#[test]
#[ignore = "a measure, not a law"]
fn what_guessing_costs() {
    for (things, strokes) in [(50, 200), (400, 200), (400, 2000)] {
        let mut save = garden();
        let mut dice = Dice(77);
        save.edits = (0..strokes).map(|_| Edit::carve(Shape::Sphere { radius: 0.2 }, [dice.between(4.0, 60.0), dice.between(-0.2, 0.2), dice.between(4.0, 60.0)], 0.05, None, PERSON)).collect();
        let mut world = open(save);
        let who = LoggedPlayer { id: "ann".into(), feet: [38.0, 0.0, 50.0], size: PERSON, yaw: 0.0, carried: None };
        for k in 0..things {
            let at = [4.0 + (k % 28) as f32 * 2.0, 0.0, 4.0 + (k / 28) as f32 * 3.5];
            world.apply_as(&who, place(LANTERN, at, 0.0));
        }
        let mut took = [(); 5].map(|()| std::time::Duration::ZERO);
        let mut time = |i: usize, f: &mut dyn FnMut()| {
            let t = std::time::Instant::now();
            f();
            took[i] += t.elapsed();
        };
        const N: u32 = 20;
        for k in 0..N {
            let mut state = None;
            time(0, &mut || state = Some(world.state()));
            time(1, &mut || drop(world.apply_as(&who, carve([30.0 + 0.2 * k as f32, 0.0, 45.0], 0.5))));
            time(2, &mut || world.restore(state.as_ref().unwrap()).unwrap());
            time(3, &mut || assert_ne!(world.hash(), 0));
        }
        time(4, &mut || drop(world.checkpoint().unwrap()));
        let ms = |i: usize, n: u32| took[i].as_secs_f64() * 1e3 / n as f64;
        println!(
            "{things} things, {strokes} strokes: state {:.2} ms, a stroke {:.2} ms, put back {:.2} ms, hash {:.1} ms, checkpoint {:.0} ms",
            ms(0, N), ms(1, N), ms(2, N), ms(3, N), ms(4, 1)
        );
    }
}

/// One player's scripts spend no more of a tick than one player may (R5): past it, the rest of
/// theirs wait and go first in the next, so each of them still runs; another's, and what is no
/// one's, run every tick; and whose turn it is is the same on every copy, a late joiner's too.
#[test]
fn one_players_scripts_take_turns_and_no_one_elses_wait() {
    let root = scratch("heavy-scripts");
    // A lantern that reckons much each tick, for nothing.
    let lantern = std::fs::read_to_string(repo().join("elements/lantern/element.rs")).unwrap();
    assert_eq!(lantern.matches("    fn interact(").count(), 1);
    let at = lantern.find("    fn tick(").expect("a lantern ticks");
    let body = at + lantern[at..].find('{').unwrap() + 1;
    let heavy = format!("{}\n        for i in 0..60_000u64 {{ self.seed = core::hint::black_box(self.seed.wrapping_mul(31).wrapping_add(i)); }}{}", &lantern[..body], &lantern[body..]);
    build_element(&root, "heavy", &heavy);
    for module in ["areas/modules/garden.wasm", LANTERN] {
        std::fs::create_dir_all(root.join(module).parent().unwrap()).unwrap();
        std::fs::copy(repo().join(module), root.join(module)).unwrap();
    }
    const HEAVY: &str = "elements/modules/heavy.wasm";
    let world = World::open(garden(), None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    let mut net = Net::new(world, 5, 1);
    net.root = root;
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 36.0 + 10.0 * i as f32, 50.0));
    for k in 0..6 {
        net.act(ann, place(HEAVY, [34.0 + 1.5 * k as f32, 0.0, 46.0], 0.0));
    }
    net.act(bea, place(HEAVY, [46.0, 0.0, 47.0], 0.0));
    net.quiet();
    let owned = |net: &Net, who: &str| -> Vec<u32> { net.session.world().placed.iter().map(|p| p.id).filter(|id| net.session.world().owner_of(*id) == Some(who)).collect() };
    let (anns, beas) = (owned(&net, NAMES[ann]), owned(&net, NAMES[bea]));
    assert_eq!((anns.len(), beas.len()), (6, 1));
    // Whose scripts ran, by what they keep having changed.
    let mut ran = std::collections::BTreeMap::<u32, u32>::new();
    const TICKS: u32 = 24;
    for tick in 0..TICKS {
        let before = net.session.world().runtime.script_memories();
        net.step(1);
        let after = net.session.world().runtime.script_memories();
        let these: Vec<u32> = before.iter().zip(&after).filter(|(a, b)| a != b).map(|(a, _)| a.0).collect();
        assert!(these.iter().filter(|id| anns.contains(id)).count() < anns.len(), "not all of ann's in one tick: {these:?}");
        for id in these {
            *ran.entry(id).or_default() += 1;
        }
        if tick == TICKS / 2 {
            net.quiet();
            net.join(NAMES[2], 40.0, 52.0);
        }
    }
    assert_eq!(ran[&beas[0]], TICKS, "bea's runs every tick");
    let (least, most) = (anns.iter().map(|id| ran[id]).min().unwrap(), anns.iter().map(|id| ran[id]).max().unwrap());
    assert!(least > 0 && most - least <= 1, "ann's take turns: {ran:?}");
    net.quiet();
    net.all_same();
}

/// Where players say they are is held to how they can go (R5), and no one who only walks is ever held
/// back: people run, jump and turn about the garden at the pace of a window, told late of each other.
#[test]
fn who_only_walks_is_never_held_back() {
    let mut net = Net::new(open(garden()), 17, 6);
    net.session.watch();
    let spots = [[38.0, 50.0], [44.0, 50.0], [40.0, 46.0]];
    let all = [0, 1, 2].map(|i| net.join(NAMES[i], spots[i][0], spots[i][1]));
    let mut went = [0.0f64; 3];
    // Sixty frames a second, a word of where they are every fourth, the clock every second step.
    for frame in 0..1500u32 {
        for i in all {
            let way = Intent { forward: 1.0, right: net.dice.between(-0.3, 0.3), run: (frame / 200) % 3 != 2, jump: net.dice.roll(50) == 0 };
            let turn = net.dice.between(-0.08, 0.09);
            let c = &mut net.clients[i];
            let was = c.body.feet;
            c.body.yaw += turn;
            c.body.step(&mut c.replica.world.walking(NAMES[i]), way, 1.0 / 60.0).unwrap();
            went[i] += (0..3).map(|a| (c.body.feet[a] - was[a]).powi(2)).sum::<f64>().sqrt();
            if frame % 4 == 0 {
                net.walk(i, Gaze::default());
            }
        }
        if frame == 700 {
            net.act(all[0], carve([40.0, 0.0, 48.0], 1.2));
        }
        net.session.pass(1.0 / 60.0);
        net.step(frame % 2);
    }
    net.quiet();
    for i in all {
        assert!(went[i] > 30.0, "{} went {} m", NAMES[i], went[i]);
        assert_eq!(net.clients[i].replica.counts().held, 0, "{} was held back", NAMES[i]);
    }
    net.all_same();
}

/// Who says they are farther on than they can have come is as far as they can have; who says they are
/// behind a wall is before it. Their window has them there too, however much it asked meanwhile, and
/// every copy agrees.
#[test]
fn no_one_goes_faster_than_they_can_nor_through_a_wall() {
    let mut net = Net::new(open(garden()), 19, 5);
    net.session.watch();
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 36.0 + 8.0 * i as f32, 50.0));
    net.quiet();
    let stands = |net: &Net, i: usize| net.session.world().body_of(NAMES[i]).unwrap().feet;
    let same_place = |net: &Net, i: usize| {
        let (here, there) = (net.clients[i].body.feet, stands(net, i));
        assert!((0..3).all(|a| (here[a] - there[a]).abs() < 1e-6), "{here:?} in {}'s window, {there:?} in the world", NAMES[i]);
    };
    // Up and away at a hundred metres a second, saying so three times before the answer.
    let from = stands(&net, ann);
    for _ in 0..3 {
        net.clients[ann].body.feet[1] += 30.0;
        net.walk(ann, Gaze::default());
    }
    net.quiet();
    let up = stands(&net, ann)[1] - from[1];
    assert!(up > 1.0 && up < 20.0, "she rose {up} m");
    assert!(net.clients[ann].replica.counts().held > 0);
    same_place(&net, ann);

    // A wall before bea: she says she is behind it.
    let at = stands(&net, bea);
    let wall = Edit::add(Shape::Box { half: [2.0, 2.0, 0.2], round: 0.0 }, [at[0] as f32, at[1] as f32 + 1.0, at[2] as f32 - 1.5], 0.0, plateau_engine::Material::Stone, PERSON);
    net.act(ann, Action::Sculpt { edit: wall, hit: wall.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    net.quiet();
    net.clients[bea].body.feet[2] -= 3.0;
    net.walk(bea, Gaze::default());
    net.clients[bea].body.feet[2] -= 0.2;
    net.act(bea, place(LANTERN, [at[0] as f32 + 3.0, 0.0, at[2] as f32 - 3.0], 0.0));
    net.quiet();
    assert!(stands(&net, bea)[2] > at[2] - 1.3, "she stands before it: {:?} from {at:?}", stands(&net, bea));
    same_place(&net, bea);
    net.all_same();
}

/// Whose connection is gone leaves the world, whatever it still sends; whose comes back in time goes on
/// as if nothing had been; and only what everyone has may be placed.
#[test]
fn a_lost_connection_goes_on_or_is_gone_for_good() {
    let mut net = Net::new(open(garden()), 23, 1);
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 36.0 + 8.0 * i as f32, 50.0));
    net.quiet();
    net.session.modules = Some([LANTERN, LOG].map(String::from).into());
    // What ann asks while cut off, and the lines meanwhile, are lost on the way.
    net.act(ann, place(LANTERN, [36.0, 0.0, 47.0], 0.0));
    let (_, heard) = net.clients[ann].up.pop_front().unwrap();
    net.session.submit(heard).unwrap();
    net.act(ann, place(LOG, [38.0, 0.0, 47.0], 0.0));
    net.clients[ann].up.clear();
    net.act(bea, place(BRIDGE, [46.0, 0.0, 46.0], 0.0));
    net.session.submit(net.clients[bea].up.pop_front().unwrap().1).unwrap();
    net.session.tick(2);
    // Back, she hears what she missed and says again what is not answered.
    let (epoch, seq) = (net.clients[ann].replica.epoch(), net.clients[ann].replica.seq());
    assert!(net.session.resume(NAMES[ann], epoch + 7, seq).is_none());
    let again: Vec<Submission> = net.clients[ann].replica.unanswered().cloned().collect();
    assert_eq!(again.len(), 2);
    let missed = net.session.resume(NAMES[ann], epoch, seq).unwrap();
    net.clients[ann].replica.receive(&missed).unwrap();
    let answers: Vec<Option<u64>> = again.into_iter().map(|s| net.session.submit(s)).collect();
    assert!(answers[0].is_none() && answers[1].is_some(), "{answers:?}");
    let rest = net.session.resume(NAMES[ann], epoch, net.clients[ann].replica.seq()).unwrap();
    net.clients[ann].replica.receive(&rest).unwrap();
    assert!(net.clients[ann].replica.is_settled());
    let modules = |net: &Net| net.session.world().placed.iter().map(|p| p.module.clone()).collect::<Vec<_>>();
    assert_eq!(modules(&net), [LANTERN, LOG], "each once, and no bridge, which is not everyone's");
    net.clients[bea].replica.receive(&net.session.since(seq).unwrap()).unwrap();
    net.all_same();

    let late = { let c = &mut net.clients[ann]; c.replica.act(&mut c.body, place(LOG, [36.0, 0.0, 52.0], 0.0)).0 };
    assert!(net.session.depart(NAMES[ann]).is_some());
    assert!(net.session.world().body_of(NAMES[ann]).is_none());
    assert!(net.session.submit(late).is_none() && net.session.resume(NAMES[ann], epoch, seq).is_none() && net.session.depart(NAMES[ann]).is_none());
    assert_eq!(modules(&net), [LANTERN, LOG]);
}

/// Who is built around may lift straight out without being held back; a far-away claim is clamped to
/// what they can reach before casting, so a wall beyond their budget does not stop them at zero; and
/// who leaves a moving cart may go farther than they could run, for as long as it may carry them.
#[test]
fn who_is_pushed_or_boxed_in_is_not_held_back() {
    const CART: &str = "elements/modules/cart.wasm";
    let mut net = Net::new(open(garden()), 29, 3);
    net.session.watch();
    let [ann, bea] = [0, 1].map(|i| net.join(NAMES[i], 36.0 + 10.0 * i as f32, 50.0));
    net.quiet();
    let stands = |net: &Net, i: usize| net.session.world().body_of(NAMES[i]).unwrap().feet;
    let same_place = |net: &Net, i: usize| {
        let (here, there) = (net.clients[i].body.feet, stands(net, i));
        assert!((0..3).all(|a| (here[a] - there[a]).abs() < 1e-6), "{here:?} in {}'s window, {there:?} in the world", NAMES[i]);
    };

    // 1. Boxed in: while ann is away, bea builds a solid stone block where she stood (a stroke
    //    that would bury a player there is refused, I2), and ann comes back into it. She lifts
    //    straight up (+20 m, past her normal vertical budget) out of it without being held back.
    let at = stands(&net, ann);
    let box_edit = Edit::add(Shape::Box { half: [1.5, 1.5, 1.5], round: 0.0 }, [at[0] as f32, at[1] as f32 + 0.9, at[2] as f32], 0.0, plateau_engine::Material::Stone, PERSON);
    let box_in = Action::Sculpt { edit: box_edit, hit: box_edit.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };
    net.act(bea, box_in.clone());
    net.quiet();
    assert!(net.session.world().edits.is_empty(), "ann is not buried where she stands");
    net.act(ann, Action::Depart);
    net.quiet();
    net.act(bea, box_in);
    net.quiet();
    assert_eq!(net.session.world().edits.len(), 1);
    net.clients[ann].body.feet = at;
    net.act(ann, Action::Join);
    net.quiet();
    net.clients[ann].body.feet[1] = at[1] + 20.0;
    net.walk(ann, Gaze::default());
    net.quiet();
    assert_eq!(net.clients[ann].replica.counts().held, 0, "lifted out of a block is never held back");
    assert!((stands(&net, ann)[1] - (at[1] + 20.0)).abs() < 1e-3, "ann rose out: {:?} from {at:?}", stands(&net, ann));
    same_place(&net, ann);

    // 2. Far teleport with a distant wall: ann stands in the open (above the block) with full
    //    budget, bea builds a wall 32 m ahead, and ann claims +200 m straight through it. Clamping
    //    to budget first stops ann well before the wall (~15 m) instead of rejecting to 0 m; a
    //    second immediate claim with zero budget left does not move her at all.
    net.session.pass(5.0);
    let from = stands(&net, ann);
    let wall = Edit::add(Shape::Box { half: [2.0, 4.0, 0.4], round: 0.0 }, [from[0] as f32, from[1] as f32 + 1.0, from[2] as f32 - 32.0], 0.0, plateau_engine::Material::Stone, PERSON);
    net.act(bea, Action::Sculpt { edit: wall, hit: wall.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    net.quiet();
    net.clients[ann].body.feet[2] -= 200.0;
    net.walk(ann, Gaze::default());
    net.quiet();
    let after = stands(&net, ann);
    let moved = from[2] - after[2];
    assert!(moved > 5.0 && moved < 30.0, "clamped before the distant wall: moved {moved} m ({from:?} → {after:?})");
    assert!(net.clients[ann].replica.counts().held > 0);
    same_place(&net, ann);
    net.clients[ann].body.feet[2] -= 200.0;
    net.walk(ann, Gaze::default());
    net.quiet();
    assert!((stands(&net, ann)[2] - after[2]).abs() < 1e-6, "no budget left: stayed at {after:?}, got {:?}", stands(&net, ann));
    same_place(&net, ann);

    // 3. Carried on a moving cart: bea pushes while cal stands in its bed and walks across it.
    let cal = net.join(NAMES[2], 44.0, 50.0);
    net.quiet();
    let bat = stands(&net, bea);
    net.act(bea, place(CART, [bat[0] as f32, bat[1] as f32, bat[2] as f32 - 3.0], 0.0));
    net.quiet();
    let cart = net.session.world().placed.iter().map(|p| p.id).find(|id| net.session.world().owner_of(*id) == Some(NAMES[bea])).expect("the cart");
    let start = net.session.world().find(cart).unwrap().pos;
    let handle = net.session.world().control_place(cart, 0).unwrap().at;
    net.session.pass(5.0);
    net.clients[cal].body = Body::standing(&mut net.clients[cal].replica.world.combined(), [start[0] as f64 - 0.15, start[1] as f64 + 2.5, start[2] as f64], PERSON).unwrap();
    net.walk(cal, Gaze::default());
    net.clients[bea].body = Body::standing(&mut net.clients[bea].replica.world.combined(), [handle[0] as f64, 5.0, handle[2] as f64 + 0.35], PERSON).unwrap();
    net.walk(bea, Gaze::default());
    net.quiet();
    let held_before = net.clients[cal].replica.counts().held;
    for k in 0..45 {
        net.act(bea, Action::Work { id: cart, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 60.0 });
        if k < 25 {
            net.clients[cal].body.feet[0] += 0.01;
            net.walk(cal, Gaze::default());
        }
        net.session.pass(1.0 / 60.0);
        net.step(1);
    }
    net.quiet();
    assert!(net.session.world().find(cart).unwrap().pos[2] < start[2] - 0.2, "the cart moved");
    assert_eq!(net.clients[cal].replica.counts().held, held_before, "riding a moving cart is not held back");
    same_place(&net, cal);

    // Off it, cal goes a little farther than all the running saved up would take them (three seconds,
    // a quarter to spare): believed, since `Session::pass` noted how fast the cart went. Once that
    // has run out, the same again is not.
    let leap = net.clients[cal].body.run_speed() as f64 * 1.25 * 3.0 * 1.05;
    net.session.pass(0.5);
    net.clients[cal].body.feet[0] += leap;
    net.clients[cal].body.feet[1] += 6.0;
    net.walk(cal, Gaze::default());
    net.quiet();
    assert_eq!(net.clients[cal].replica.counts().held, held_before, "who leaves a moving cart goes on as fast as it went");
    same_place(&net, cal);
    net.session.pass(20.0);
    net.clients[cal].body.feet[0] -= leap;
    net.walk(cal, Gaze::default());
    net.quiet();
    assert!(net.clients[cal].replica.counts().held > held_before, "long after, they go no faster than they run");
    same_place(&net, cal);
    net.all_same();
}
