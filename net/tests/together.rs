//! R5 (`WORLD_PLAN.md`): a world over a network, as it is: a server on a real socket, players who come
//! in, build and drive in each other's way, one who comes late, one whose connection breaks, some who
//! should not be let in or ask too much. Whatever happens, each copy is the server's world to the bit.

use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, Gaze, LoggedPlayer, Outcome, stake_at};
use plateau_engine::modules::sha256_hex;
use plateau_engine::session::Submission;
use plateau_engine::Inputs;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::{AreaPolicy, RolePolicy};
use plateau_net::client::{self, Online, Standing, stand};
use plateau_net::files::{Cache, File};
use plateau_net::server::{self, Server};
use plateau_net::shows::{Doing, Showing};
use plateau_net::talk::{self, Asked, Ear, Heard, Told, written};
use plateau_net::wander::Wanderer;

const LANTERN: &str = "elements/modules/lantern.wasm";
const FRAME: f32 = 1.0 / 30.0;

fn repo() -> PathBuf {
    std::fs::canonicalize(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap()
}

/// A new folder of the test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("together").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.mode = WorldMode::Workshop;
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save
}

fn options(dir: &std::path::Path) -> server::Options {
    server::Options { listen: "127.0.0.1:0".into(), cache: Cache(dir.join("server")), ..server::Options::new(garden(), repo(), dir.join("world.plateau")) }
}

/// Someone at a server: their own cache and key.
fn who(at: SocketAddr, dir: &std::path::Path, name: &str) -> client::Options {
    client::Options { server: at.to_string(), name: name.into(), password: String::new(), secret: format!("{name}'s own"), cache: Cache(dir.join("players")) }
}

struct Playing {
    online: Online,
    body: Body,
    home: [f64; 2],
    wanderer: Wanderer,
}

impl Playing {
    fn join(options: client::Options, home: [f64; 2], seed: u64, builds: bool) -> Playing {
        let mut online = Online::join(options, &mut |_| {}).unwrap();
        online.replica.world.runtime.leave_undrawn(true);
        let mut body = stand(&mut online.replica, home[0], home[1]);
        online.act(&mut body, Action::Join);
        Playing { online, body, home, wanderer: Wanderer::new(seed, builds) }
    }

    fn frame(&mut self, wanders: bool) {
        self.online.poll();
        if wanders {
            self.wanderer.step(&mut self.online, &mut self.body, self.home, FRAME);
        }
        let _ = self.online.replica.take_changes();
        assert!(!matches!(self.online.standing(), Standing::Over { .. }), "{}: {:?}", self.online.replica.me(), self.online.standing());
    }
}

/// Everyone plays for `seconds`, then stops until every copy has answered for all it asked.
fn play(all: &mut [&mut Playing], seconds: f32) {
    let frames = (seconds / FRAME) as u32;
    let mut next = Instant::now();
    for _ in 0..frames {
        next += Duration::from_secs_f32(FRAME);
        for p in all.iter_mut() {
            p.frame(true);
        }
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    settle(all);
}

/// Everyone waits where they are until all they asked is answered.
fn settle(all: &mut [&mut Playing]) {
    let until = Instant::now() + Duration::from_secs(60);
    while all.iter().any(|p| !p.online.replica.is_settled() || p.online.is_behind() || *p.online.standing() != Standing::Here) {
        assert!(Instant::now() < until, "not everything was answered");
        for p in all.iter_mut() {
            p.frame(false);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Every copy is the server's world, to the bit: each compared as it passes the line the server had it
/// at (the clock goes on while they are asked).
fn all_same(server: &Server, all: &mut [&mut Playing]) {
    for p in all.iter_mut() {
        let name = p.online.replica.me().to_string();
        let mut tries = 0;
        loop {
            let there = server.standing().expect("the server runs");
            let until = Instant::now() + Duration::from_secs(20);
            while p.online.replica.seq() < there.seq {
                assert!(Instant::now() < until, "{name} does not hear of line {}", there.seq);
                p.frame(false);
                std::thread::sleep(Duration::from_millis(1));
            }
            if p.online.replica.seq() == there.seq {
                assert_eq!(p.online.replica.world.hash(), there.hash, "{name}'s world at line {}", there.seq);
                break;
            }
            tries += 1;
            assert!(tries < 200, "{name} never stands where the server was asked");
        }
    }
}

/// A press is the first action in the world. The server clock is stopped
/// until it arrives, so network latency cannot move it off the deadline.
#[test]
fn a_switch_press_on_the_first_server_tick_precedes_its_wake() {
    use plateau_engine::Limits;
    use plateau_engine::live::{Actor, World};
    use plateau_engine::modules::ModuleCheck;

    let dir = scratch("switch");
    let mut body = Body::of_size(1.7);
    body.feet = [27.2, 0.0, 49.0];
    let press = Action::Press { gaze: Gaze { hit: (1, 1), using: true, ..Gaze::default() } };
    let saved = WorldSave::load(&repo().join("engine/tests/corpus/smart/lamp-off.plateau")).unwrap();
    let (mut world, _) = World::open(saved, None, &repo(), Limits::default(), ModuleCheck::Strict, body.size).unwrap();
    assert!(world.apply(Actor { id: "ann", body: &mut body }, press.clone()).is_done());
    while world.clock < 149 {
        let ticks = (149 - world.clock).min(4) as u32;
        assert!(world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks }).is_done());
    }
    let before = world.life(1).unwrap();
    assert_eq!(before.value.wake_at, Some(150));
    let server = Server::start(server::Options { save: world.to_save(), ..options(&dir) }).unwrap();
    let mut online = Online::join(who(server.at, &dir, "ann"), &mut |_| {}).unwrap();
    online.act(&mut body, press);
    let mut ann = Playing { online, body, home: [27.2, 49.0], wanderer: Wanderer::new(1, false) };
    settle(&mut [&mut ann]);
    all_same(&server, &mut [&mut ann]);
    let lamp = ann.online.replica.world.life(1).unwrap();
    assert_eq!(lamp.generation, before.generation + 1);
    assert_eq!((lamp.value.last, lamp.value.stock, lamp.value.wake_at), (150, 150, None));
    server.stop().unwrap();
}

/// The plan's "done when", in one process but over real sockets: two build and drive in one world, a
/// third comes late and sees the same; stopped and started again, the world is still there.
#[test]
fn players_build_and_drive_in_one_world_and_one_comes_late() {
    let dir = scratch("build");
    let server = Server::start(options(&dir)).unwrap();
    let mut ann = Playing::join(who(server.at, &dir, "ann"), [38.0, 50.0], 11, true);
    let mut bea = Playing::join(who(server.at, &dir, "bea"), [43.0, 49.0], 23, true);
    play(&mut [&mut ann, &mut bea], 12.0);
    let mut cal = Playing::join(who(server.at, &dir, "cal"), [40.0, 46.0], 35, true);
    play(&mut [&mut ann, &mut bea, &mut cal], 8.0);
    all_same(&server, &mut [&mut ann, &mut bea, &mut cal]);
    let done = [&ann, &bea, &cal].map(|p| p.wanderer.done);
    eprintln!("done {done:?}, counts {:?}", [&ann, &bea, &cal].map(|p| p.online.replica.counts()));
    assert!(done.iter().all(|d| *d >= 1) && done.iter().sum::<u32>() >= 6, "each did something: {done:?}");
    for p in [&ann, &bea, &cal] {
        assert_eq!(p.online.replica.counts().held, 0, "{} only walked", p.online.replica.me());
    }
    let standing = server.standing().unwrap();
    assert_eq!(standing.players, ["ann", "bea", "cal"].map(|n| (n.to_string(), true)));
    let elements = ann.online.replica.world.placed.len();
    for p in [ann, bea, cal] {
        let Playing { mut online, mut body, .. } = p;
        online.leave(&mut body);
    }
    std::thread::sleep(Duration::from_millis(300));
    server.stop().unwrap();
    let kept = WorldSave::load(&dir.join("world.plateau")).unwrap();
    assert_eq!(kept.elements.len(), elements, "what was built is kept");
    // Started again, it goes on from there, and knows whose names are whose.
    let again = Server::start(server::Options { save: kept, ..options(&dir) }).unwrap();
    let thief = client::Options { secret: "another's".into(), ..who(again.at, &dir, "bea") };
    assert!(Online::join(thief, &mut |_| {}).err().unwrap().contains("someone else's"));
    let mut bea = Playing::join(who(again.at, &dir, "bea"), [43.0, 49.0], 23, false);
    play(&mut [&mut bea], 0.5);
    assert_eq!(bea.online.replica.world.placed.len(), elements);
    all_same(&again, &mut [&mut bea]);
    again.stop().unwrap();
}

/// Two drive past each other, each seeing the other's car where it is, and a third who comes as they do
/// sees them both.
#[test]
fn two_drive_past_each_other_and_a_third_comes_late() {
    const CAR: &str = "elements/modules/car.wasm";
    let dir = scratch("drive");
    let server = Server::start(options(&dir)).unwrap();
    let mut ann = Playing::join(who(server.at, &dir, "ann"), [34.0, 51.0], 11, false);
    let mut bea = Playing::join(who(server.at, &dir, "bea"), [47.0, 46.5], 23, false);
    let half = std::f32::consts::FRAC_PI_2;
    let mut cars = Vec::new();
    for (p, yaw) in [(&mut ann, -half), (&mut bea, half)] {
        let feet = p.body.feet.map(|c| c as f32);
        let set = Action::Place { module: CAR.into(), pos: [feet[0], feet[1], feet[2] - 1.2], yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() };
        p.online.act(&mut p.body, set);
    }
    settle(&mut [&mut ann, &mut bea]);
    for p in [&mut ann, &mut bea] {
        let me = p.online.replica.me().to_string();
        let world = &p.online.replica.world;
        let id = world.placed.iter().map(|e| e.id).find(|id| world.owner_of(*id) == Some(&me)).expect("their car stands");
        let seat = world.runtime.affordances_of(id).unwrap().controls[0].seat.unwrap();
        let sat = p.online.act(&mut p.body, Action::Sit { id, seat });
        assert!(matches!(&sat, Some(Outcome::Done(_))), "{sat:?}");
        cars.push(id);
    }
    settle(&mut [&mut ann, &mut bea]);
    let at = |p: &Playing, id: u32| p.online.replica.world.find(id).unwrap().pos;
    let from = cars.iter().map(|id| at(&ann, *id)[0]).collect::<Vec<_>>();
    // Until each is well past the other: how far they come in a given time is the machine's (90
    // frames left them 2 cm short of it on CI, half a metre past it here).
    let past = |p: &Playing, by: f32| {
        let to = cars.iter().map(|id| at(p, *id)[0]).collect::<Vec<_>>();
        to[0] > from[0] + 5.0 && to[1] < from[1] - 5.0 && to[0] > to[1] + by
    };
    let mut cal = None;
    let until = Instant::now() + Duration::from_secs(30);
    for frame in 0.. {
        if cal.is_some() && past(&ann, 1.0) {
            break;
        }
        assert!(Instant::now() < until, "not past each other in 30 s: {from:?} → {:?}", cars.iter().map(|id| at(&ann, *id)[0]).collect::<Vec<_>>());
        for (p, id) in [(&mut ann, cars[0]), (&mut bea, cars[1])] {
            if frame % 2 == 0 {
                let inputs = Inputs { axes: vec![1.0, 0.0], ..Inputs::default() };
                p.online.act(&mut p.body, Action::Work { id, control: 0, inputs, dt: 4.0 / 60.0 });
            }
            p.frame(false);
            p.online.replica.take_moved(&mut p.body);
        }
        if frame == 40 {
            cal = Some(Playing::join(who(server.at, &dir, "cal"), [40.0, 44.0], 35, false));
        }
        std::thread::sleep(Duration::from_secs_f32(FRAME));
    }
    let mut cal = cal.unwrap();
    settle(&mut [&mut ann, &mut bea, &mut cal]);
    let to = cars.iter().map(|id| at(&cal, *id)[0]).collect::<Vec<_>>();
    eprintln!("the cars went {from:?} → {to:?}; {:?}", [&ann, &bea, &cal].map(|p| p.online.replica.counts()));
    assert!(from[0] < from[1] && past(&cal, 0.0), "past each other: {from:?} → {to:?}");
    all_same(&server, &mut [&mut ann, &mut bea, &mut cal]);
    server.stop().unwrap();
}

/// R6's "done when", over real sockets: two players each build a hut a few metres apart, neither can
/// spoil the other's without leave, and each sees the other work and hears them; one who comes late
/// finds the plots as they are.
#[test]
fn two_build_huts_side_by_side_and_see_each_other_work() {
    let dir = scratch("huts");
    let mut save = garden();
    // Land where everyone may dig: whose it is does not matter.
    save.rules.set_area(AreaPolicy { visitor_policy: RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, ..AreaPolicy::owned([0, 0], "cal") });
    let server = Server::start(server::Options { save, ..options(&dir) }).unwrap();
    let mut ann = Playing::join(who(server.at, &dir, "ann"), [37.0, 48.0], 11, false);
    let mut bea = Playing::join(who(server.at, &dir, "bea"), [47.0, 48.0], 23, false);
    for p in [&mut ann, &mut bea] {
        let stake = stake_at(&p.body, None);
        let held = p.online.act(&mut p.body, stake);
        assert!(matches!(&held, Some(Outcome::Done(_))), "{held:?}");
    }
    settle(&mut [&mut ann, &mut bea]);
    let set = |p: &Playing, x: f32, z: f32| {
        let feet = p.body.feet.map(|c| c as f32);
        Action::Place { module: LANTERN.into(), pos: [feet[0] + x, feet[1], feet[2] + z], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() }
    };
    for x in [-1.5, 0.0, 1.5] {
        for p in [&mut ann, &mut bea] {
            let action = set(p, x, -2.0);
            p.online.act(&mut p.body, action);
        }
        settle(&mut [&mut ann, &mut bea]);
    }
    assert_eq!(bea.online.replica.world.placed.len(), 6, "each built in their own");
    // Bea reaches into ann's: refused as she asks, and by the server too.
    let into = set(&bea, -8.0, 0.0);
    let spoilt = bea.online.act(&mut bea.body, into);
    assert!(matches!(&spoilt, Some(Outcome::Denied(why)) if why.contains("ann")), "{spoilt:?}");
    settle(&mut [&mut ann, &mut bea]);
    assert_eq!(ann.online.replica.world.placed.len(), 6);

    // Ann aims the next; bea sees what, and where.
    let at = ann.body.feet.map(|c| c as f32);
    let aims = Showing { tool: Tool::Saw, doing: Doing::Places { module: LANTERN.into(), pos: at, rot: [0.0, 0.0, 0.0, 1.0], scale: 1.0, params: Vec::new() } };
    let until = Instant::now() + Duration::from_secs(5);
    while bea.online.shown("ann") != Some(&aims) {
        assert!(Instant::now() < until, "bea sees {:?}", bea.online.shown("ann"));
        ann.online.show(&aims);
        ann.frame(false);
        bea.frame(false);
        std::thread::sleep(Duration::from_millis(5));
    }
    // What cannot be is shown to no one.
    ann.online.show(&Showing { tool: Tool::Saw, doing: Doing::Carries { pos: [9e9; 3], rot: [0.0; 4] } });

    let mut cal = Playing::join(who(server.at, &dir, "cal"), [32.0, 59.0], 35, false);
    play(&mut [&mut ann, &mut bea, &mut cal], 0.3);
    assert_eq!((cal.online.shown("ann"), bea.online.shown("ann")), (Some(&aims), Some(&aims)), "who comes late sees it too");
    assert_eq!(cal.online.replica.world.stakes().map(|(p, _)| p.to_string()).collect::<Vec<_>>(), ["ann", "bea"]);
    assert_eq!(ann.online.say(" good\nwalls "), Ok(vec!["bea".into(), "cal".into()]));
    let until = Instant::now() + Duration::from_secs(5);
    let mut heard = Vec::new();
    while heard.len() < 2 {
        assert!(Instant::now() < until, "heard {heard:?}");
        for p in [&mut bea, &mut cal] {
            p.frame(false);
            heard.extend(p.online.take_heard());
        }
        ann.frame(false);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(heard.iter().all(|(who, text)| (who.as_str(), text.as_str()) == ("ann", "good walls")), "{heard:?}");
    assert!((0..20).any(|_| ann.online.say("la").is_err()), "no one talks without end");
    all_same(&server, &mut [&mut ann, &mut bea, &mut cal]);
    server.stop().unwrap();
}

/// A wire that can be cut, and mended.
struct Wire {
    at: SocketAddr,
    whole: Arc<AtomicBool>,
    through: Arc<Mutex<Vec<TcpStream>>>,
}

impl Wire {
    fn to(server: SocketAddr) -> Wire {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let wire = Wire { at: listener.local_addr().unwrap(), whole: Arc::new(AtomicBool::new(true)), through: Arc::default() };
        let (whole, through) = (wire.whole.clone(), wire.through.clone());
        std::thread::spawn(move || {
            for near in listener.incoming().flatten() {
                if !whole.load(Ordering::Relaxed) {
                    continue;
                }
                let far = TcpStream::connect(server).unwrap();
                for (mut from, mut to) in [(near.try_clone().unwrap(), far.try_clone().unwrap()), (far.try_clone().unwrap(), near.try_clone().unwrap())] {
                    std::thread::spawn(move || {
                        let mut bytes = [0u8; 4096];
                        while let Ok(n @ 1..) = from.read(&mut bytes) {
                            if to.write_all(&bytes[..n]).is_err() {
                                break;
                            }
                        }
                        let _ = to.shutdown(Shutdown::Write);
                    });
                }
                through.lock().unwrap().extend([near, far]);
            }
        });
        wire
    }

    fn cut(&self) {
        self.whole.store(false, Ordering::Relaxed);
        for s in self.through.lock().unwrap().drain(..) {
            let _ = s.shutdown(Shutdown::Both);
        }
    }

    fn mend(&self) {
        self.whole.store(true, Ordering::Relaxed);
    }
}

/// A connection that breaks is taken up again where it was, with what was asked meanwhile; broken for
/// too long, its player leaves the world, and may come in afresh.
#[test]
fn a_broken_connection_is_taken_up_again() {
    let dir = scratch("broken");
    let server = Server::start(server::Options { kept_for: Duration::from_secs(6), ..options(&dir) }).unwrap();
    let wire = Wire::to(server.at);
    let mut ann = Playing::join(who(wire.at, &dir, "ann"), [38.0, 50.0], 11, false);
    let mut bea = Playing::join(who(server.at, &dir, "bea"), [43.0, 49.0], 23, true);
    play(&mut [&mut ann, &mut bea], 1.0);

    wire.cut();
    let until = Instant::now() + Duration::from_secs(5);
    while *ann.online.standing() == Standing::Here {
        assert!(Instant::now() < until, "she does not notice");
        ann.frame(false);
    }
    let feet = ann.body.feet.map(|c| c as f32);
    let set = |x: f32| Action::Place { module: LANTERN.into(), pos: [feet[0] + x, feet[1], feet[2] - 2.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() };
    for x in [-1.0, 1.0] {
        let seen = ann.online.act(&mut ann.body, set(x));
        assert!(matches!(&seen, Some(Outcome::Done(_))), "she sees it at once: {seen:?}");
    }
    // Bea builds on meanwhile.
    for _ in 0..45 {
        bea.frame(true);
        ann.frame(false);
        std::thread::sleep(Duration::from_secs_f32(FRAME));
    }
    wire.mend();
    play(&mut [&mut ann, &mut bea], 0.5);
    all_same(&server, &mut [&mut ann, &mut bea]);
    let anns = |p: &Playing| p.online.replica.world.placed.iter().filter(|e| p.online.replica.world.owner_of(e.id) == Some("ann")).count();
    assert_eq!((anns(&ann), anns(&bea)), (2, 2), "what she built while cut off is everyone's");

    // Cut for longer than she is kept.
    wire.cut();
    let until = Instant::now() + Duration::from_secs(20);
    while server.standing().unwrap().players.iter().any(|(n, _)| n == "ann") {
        assert!(Instant::now() < until, "she is never let go");
        ann.online.poll();
        bea.frame(false);
        std::thread::sleep(Duration::from_millis(50));
    }
    wire.mend();
    let until = Instant::now() + Duration::from_secs(20);
    while !matches!(ann.online.poll(), Standing::Over { again: true, .. }) {
        assert!(Instant::now() < until, "{:?}", ann.online.standing());
        bea.frame(false);
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut ann = Playing::join(who(wire.at, &dir, "ann"), [38.0, 50.0], 11, false);
    play(&mut [&mut ann, &mut bea], 0.5);
    all_same(&server, &mut [&mut ann, &mut bea]);
    server.stop().unwrap();
}

/// Who asks far more than anyone plays waits for themselves, and the others do not notice: their
/// answers come as fast.
#[test]
fn one_who_asks_too_much_waits_alone() {
    let dir = scratch("greedy");
    let server = Server::start(options(&dir)).unwrap();
    let mut ann = Playing::join(who(server.at, &dir, "ann"), [38.0, 50.0], 11, false);
    let mut bea = Playing::join(who(server.at, &dir, "bea"), [43.0, 49.0], 23, false);
    play(&mut [&mut ann, &mut bea], 0.5);
    // Six hundred steps at once: at forty a second, some thirteen seconds' worth.
    for _ in 0..600 {
        ann.online.walk(&mut ann.body, Gaze::default());
    }
    let mut slowest = Duration::ZERO;
    for _ in 0..20 {
        let asked = Instant::now();
        bea.online.walk(&mut bea.body, Gaze::default());
        while !bea.online.replica.is_settled() {
            bea.frame(false);
            std::thread::sleep(Duration::from_millis(1));
        }
        slowest = slowest.max(asked.elapsed());
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(slowest < Duration::from_millis(400), "bea waited {slowest:?}");
    ann.frame(false);
    assert!(!ann.online.replica.is_settled(), "ann's are taken at the pace of a player's");
    server.stop().unwrap();
}

/// Who does not know the password, comes by another name's key, or is a page in a browser, stays out.
#[test]
fn who_may_not_come_in_is_told_why() {
    let dir = scratch("door");
    let server = Server::start(server::Options { password: Some("heather".into()), most_players: 1, ..options(&dir) }).unwrap();
    let no = |options: client::Options| Online::join(options, &mut |_| {}).err().expect("stays out");
    let why = no(who(server.at, &dir, "ann"));
    assert!(why.contains("password"), "{why}");
    let knows = |name: &str| client::Options { password: "heather".into(), ..who(server.at, &dir, name) };
    let why = no(knows("ann of the hill"));
    assert!(why.contains("a name is"), "{why}");
    let _ann = Playing::join(knows("ann"), [38.0, 50.0], 1, false);
    let why = no(client::Options { secret: "not hers".into(), ..knows("ann") });
    assert!(why.contains("someone else's"), "{why}");
    let why = no(knows("bea"));
    assert!(why.contains("full"), "{why}");
    let mut page = TcpStream::connect(server.at).unwrap();
    page.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(page, "GET / HTTP/1.1\r\nHost: {}\r\nOrigin: http://example.com\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n", server.at).unwrap();
    let mut answer = [0u8; 64];
    let n = page.read(&mut answer).unwrap();
    assert!(String::from_utf8_lossy(&answer[..n]).contains("403"), "{}", String::from_utf8_lossy(&answer[..n]));
    server.stop().unwrap();
}

/// Raw WebSocket handshake up to `Told::Files`, for testing malformed or disallowed requests.
fn raw_hello(at: SocketAddr, name: &str) -> (Ear, Vec<File>) {
    let stream = TcpStream::connect(at).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let (socket, _) = tungstenite::client::client_with_config(format!("ws://{at}/"), stream, Some(talk::config(talk::MOST_TOLD))).unwrap();
    let mut ear = Ear(socket);
    let salt = match ear.word::<Told>().unwrap() {
        Told::Server { salt, .. } => salt,
        other => panic!("expected Server, got {other:?}"),
    };
    ear.0
        .send(written(&Asked::Hello {
            version: talk::VERSION,
            engine: talk::ENGINE.into(),
            name: name.into(),
            key: sha256_hex(format!("{name}-raw-key").as_bytes()),
            password: talk::mixed("", &salt),
            back: None,
        }))
        .unwrap();
    let files = match ear.word::<Told>().unwrap() {
        Told::Files { files, .. } => files,
        other => panic!("expected Files, got {other:?}"),
    };
    (ear, files)
}

/// Asking for an unknown or duplicate file, spoofing another player's name, or flooding past
/// `MOST_QUEUED` ends that connection without disturbing the others.
#[test]
fn bad_requests_and_floods_end_the_connection() {
    let dir = scratch("bad");
    let server = Server::start(options(&dir)).unwrap();

    // 1. Unknown / path-traversal hash in `Asked::Give`.
    let (mut ear, files) = raw_hello(server.at, "probe");
    ear.0.send(written(&Asked::Give { sha256: "../../../etc/passwd".into() })).unwrap();
    match ear.word::<Told>().unwrap() {
        Told::Over { why, again } => assert!(!again && why.contains("no such file"), "{why}"),
        other => panic!("expected Over, got {other:?}"),
    }

    // 2. Requesting the same valid file twice.
    let (mut ear, _) = raw_hello(server.at, "dup");
    let sha = files[0].sha256.clone();
    ear.0.send(written(&Asked::Give { sha256: sha.clone() })).unwrap();
    match ear.hear::<Told>().unwrap() {
        Heard::Bytes(bytes) => assert_eq!(sha256_hex(&bytes), sha),
        Heard::Word(w) => panic!("expected file bytes, got {w:?}"),
    }
    ear.0.send(written(&Asked::Give { sha256: sha })).unwrap();
    match ear.word::<Told>().unwrap() {
        Told::Over { why, again } => assert!(!again && why.contains("no such file"), "{why}"),
        other => panic!("expected Over, got {other:?}"),
    }

    // 3. Spoofed `player.id` in `Asked::Do`.
    let (mut ear, _) = raw_hello(server.at, "spoof");
    ear.0.send(written(&Asked::Ready)).unwrap();
    let joining = match ear.word::<Told>().unwrap() {
        Told::Joined(j) => j,
        other => panic!("expected Joined, got {other:?}"),
    };
    let fake = Submission {
        epoch: joining.epoch,
        tag: 1,
        player: LoggedPlayer { id: "bea".into(), feet: [38.0, 0.0, 50.0], size: 1.7, yaw: 0.0, carried: None },
        action: Action::Join,
        named: Vec::new(),
    };
    ear.0.send(written(&Asked::Do(Box::new(fake)))).unwrap();
    loop {
        match ear.word::<Told>().unwrap() {
            Told::Lines(_) | Told::Shown(_) | Told::Here => continue,
            Told::Over { why, again } => {
                assert!(!again && why.contains("not to be said now"), "{why}");
                break;
            }
            other => panic!("expected Over, got {other:?}"),
        }
    }

    // 4. Flooding past `MOST_QUEUED` disconnects the flooder while another player stays in.
    let mut bea = Playing::join(who(server.at, &dir, "bea"), [43.0, 49.0], 23, false);
    let mut cal = Playing::join(who(server.at, &dir, "cal"), [38.0, 50.0], 35, false);
    play(&mut [&mut bea, &mut cal], 0.3);
    for _ in 0..2500 {
        cal.online.walk(&mut cal.body, Gaze::default());
    }
    let until = Instant::now() + Duration::from_secs(10);
    let kicked = loop {
        assert!(Instant::now() < until, "flooder was not disconnected: {:?}", cal.online.standing());
        bea.frame(false);
        if let Standing::Over { again, why } = cal.online.poll() {
            break (*again, why.clone());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(!kicked.0 && kicked.1.contains("more than the server can do"), "{kicked:?}");
    bea.online.walk(&mut bea.body, Gaze::default());
    settle(&mut [&mut bea]);
    assert_eq!(*bea.online.standing(), Standing::Here);
    all_same(&server, &mut [&mut bea]);
    server.stop().unwrap();
}

/// G65 to G67: a server started again. Fences stand, everyone is where they were, and what the server
/// never answered, or had answered and lost as it broke down, is done once more; what cannot be is
/// said.
#[test]
fn a_server_started_again_has_the_plots_the_players_and_what_was_done_meanwhile() {
    use plateau_engine::edit::{Edit, Shape};
    use plateau_engine::live::SculptTarget;
    use plateau_net::left::Left;
    let dir = scratch("again");
    let kept = dir.join("world.plateau");
    let mut save = garden();
    save.rules.set_area(AreaPolicy { visitor_policy: RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, ..AreaPolicy::owned([0, 0], "cal") });
    let mut server = Server::start(server::Options { save, ..options(&dir) }).unwrap();
    let at = server.at;
    let again = |dir: &std::path::Path| {
        let save = WorldSave::load(&dir.join("world.plateau")).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            match Server::start(server::Options { listen: at.to_string(), save: save.clone(), ..options(dir) }) {
                Ok(server) => return server,
                Err(why) => assert!(Instant::now() < until, "{why}"),
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let mut ann = Playing::join(who(at, &dir, "ann"), [37.0, 48.0], 11, false);
    let mut bea = Playing::join(who(at, &dir, "bea"), [47.0, 48.0], 23, false);
    let set = |feet: [f64; 3], x: f32| Action::Place { module: LANTERN.into(), pos: [feet[0] as f32 + x, feet[1] as f32, feet[2] as f32 - 2.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() };
    let dig = |feet: [f64; 3], x: f32| {
        let hit = [feet[0] as f32 + x, feet[1] as f32, feet[2] as f32 + 1.0];
        Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.3 }, hit, 0.05, None, 1.7), hit, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
    };
    let stake = stake_at(&ann.body, None);
    ann.online.act(&mut ann.body, stake);
    ann.online.act(&mut ann.body, Action::Fence);
    let first = set(ann.body.feet, -1.0);
    ann.online.act(&mut ann.body, first);
    settle(&mut [&mut ann, &mut bea]);
    let gone = |all: &mut [&mut Playing]| {
        let until = Instant::now() + Duration::from_secs(20);
        while all.iter().any(|p| *p.online.standing() == Standing::Here) {
            assert!(Instant::now() < until, "they do not notice");
            all.iter_mut().for_each(|p| p.frame(false));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    // What a window does then: it hands on what it has, and another comes in as the same player.
    let come_in_again = |mut p: Playing, dir: &std::path::Path| -> (Playing, Option<String>) {
        let until = Instant::now() + Duration::from_secs(30);
        while !matches!(p.online.poll(), Standing::Over { again: true, .. }) {
            assert!(Instant::now() < until, "{:?}", p.online.standing());
            std::thread::sleep(Duration::from_millis(10));
        }
        let note = dir.join("left.json");
        Left::of(&p.online, &p.body).keep_at(&note).unwrap();
        let left = Left::take_from(&note).unwrap();
        let name = p.online.replica.me().to_string();
        let mut online = Online::join(who(at, dir, &name), &mut |_| {}).unwrap();
        online.replica.world.runtime.leave_undrawn(true);
        let mut body = stand(&mut online.replica, p.home[0], p.home[1]);
        let said = online.take_up(left, &mut body);
        online.act(&mut body, Action::Join);
        (Playing { online, body, home: p.home, wanderer: p.wanderer }, said)
    };

    // Stopped as one stops it. Meanwhile ann digs twice, takes the lantern away and sets down another,
    // which she takes away too; and bea, who has walked off, digs one hole there and one in ann's plot.
    server.stop().unwrap();
    gone(&mut [&mut ann, &mut bea]);
    let lantern = ann.online.replica.world.placed[0].id;
    for x in [0.0, 1.2] {
        let dug = dig(ann.body.feet, x);
        assert!(matches!(ann.online.act(&mut ann.body, dug), Some(Outcome::Done(_))));
    }
    ann.online.act(&mut ann.body, Action::Remove { id: lantern });
    let second = set(ann.body.feet, 1.0);
    let Some(Outcome::Done(made)) = ann.online.act(&mut ann.body, second) else { panic!("she sees it at once") };
    ann.online.act(&mut ann.body, Action::Remove { id: made.added[0] });
    let third = set(ann.body.feet, 0.0);
    ann.online.act(&mut ann.body, third);
    bea.body = Body::standing(&mut bea.online.replica.world.combined(), [47.0, 40.0, 54.0], 1.7).unwrap();
    let dug = dig(bea.body.feet, 0.0);
    bea.online.act(&mut bea.body, dug);
    let (was_ann, was_bea) = (ann.body.feet, bea.body.feet);
    server = again(&dir);
    let (a, said) = come_in_again(ann, &dir);
    ann = a;
    assert_eq!(said.as_deref(), Some("kept of what you did while the server was gone: 2 strokes dug, 2 things taken away, 2 things set down"));
    let (b, said) = come_in_again(bea, &dir);
    bea = b;
    assert_eq!(said.as_deref(), Some("kept of what you did while the server was gone: 1 stroke dug"));
    settle(&mut [&mut ann, &mut bea]);
    all_same(&server, &mut [&mut ann, &mut bea]);
    let world = &ann.online.replica.world;
    assert_eq!((world.edits.len(), world.placed.len()), (3, 1));
    let near = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 0.05);
    assert!(near(ann.body.feet, was_ann) && near(bea.body.feet, was_bea), "{:?} {:?}", ann.body.feet, bea.body.feet);
    assert!(world.stakes_of("ann").next().is_some_and(|s| s.is_for_good()), "her fence stands");
    let into = dig(was_ann, 0.5);
    let mut over = Body { feet: [was_ann[0] + 1.5, was_ann[1], was_ann[2]], ..bea.body.clone() };
    assert!(matches!(bea.online.act(&mut over, into), Some(Outcome::Denied(_))));

    // Broken down: it had answered this, and not saved it.
    settle(&mut [&mut ann, &mut bea]);
    server.stop().unwrap();
    let before = std::fs::read(&kept).unwrap();
    server = again(&dir);
    let ((a, none), (b, _)) = (come_in_again(ann, &dir), come_in_again(bea, &dir));
    (ann, bea) = (a, b);
    assert_eq!(none, None, "nothing was done meanwhile");
    let (holes, things) = (ann.online.replica.world.edits.len(), ann.online.replica.world.placed.len());
    let last = ann.online.replica.world.placed[0].id;
    play(&mut [&mut ann, &mut bea], 0.5);
    let action = dig(ann.body.feet, -0.9);
    ann.online.act(&mut ann.body, action);
    ann.online.act(&mut ann.body, Action::Remove { id: last });
    settle(&mut [&mut ann, &mut bea]);
    server.stop().unwrap();
    std::fs::write(&kept, before).unwrap();
    gone(&mut [&mut ann, &mut bea]);
    // What she was to take away is not there any more: that is said.
    let mut save = WorldSave::load(&kept).unwrap();
    save.elements.clear();
    save.relations.retain(|r| r.from.clone().element().is_none() && r.to.clone().element().is_none());
    save.lives = Default::default();
    save.save(&kept).unwrap();
    server = again(&dir);
    let (a, said) = come_in_again(ann, &dir);
    ann = a;
    let said = said.expect("there is something to say");
    assert!(said.starts_with("LOST of what you did while the server was gone: 1 thing taken away (") && said.ends_with("; kept of what you did while the server was gone: 1 stroke dug"), "{said}");
    assert_eq!((ann.online.replica.world.edits.len(), things), (holes + 1, 1));
    drop(bea);
    server.stop().unwrap();
}

/// Whoever joins has only the world's files, not the Gallery they came from: the server says what its
/// Gallery says of them, so a thing is found there by the same names as where it was made.
#[test]
fn what_may_be_placed_is_found_by_the_same_words_together() {
    use plateau_engine::gallery::{Authored, Gallery, Intake, Kind, Lineage, Query, Reuse};
    let dir = scratch("search");
    let root = dir.join("root");
    for path in ["areas/modules/garden.wasm", "elements/modules/seed.wasm", LANTERN] {
        std::fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        std::fs::copy(repo().join(path), root.join(path)).unwrap();
    }
    let gallery = Gallery::at(&root);
    for name in ["seed", "lantern"] {
        let bytes = std::fs::read(root.join(format!("elements/modules/{name}.wasm"))).unwrap();
        let authored =
            Authored { name: name.into(), description: String::new(), tags: Vec::new(), author: "test".into(), license: "test".into(), reuse: Reuse::Remix, tests: Default::default() };
        let intake = Intake {
            kind: Kind::Element,
            stem: name.into(),
            authored,
            lineage: Lineage::NEW,
            source: None,
            pictures: Vec::new(),
            prompt: None,
            imported_from: None,
            toolchain: "test".into(),
        };
        gallery.add(&bytes, intake).unwrap();
    }
    let mut options = options(&dir);
    options.root = root;
    let server = Server::start(options).unwrap();
    let online = Online::join(who(server.at, &dir, "bea"), &mut |_| {}).unwrap();
    for words in ["seed", "acorn", "light"] {
        let query = Query { words: words.into(), kind: Some(Kind::Element), ..Query::default() };
        let alone = gallery.search(&query).unwrap();
        assert!(!alone.is_empty(), "{words}");
        assert_eq!(query.rank(&online.rows), alone, "{words}");
    }
    assert_ne!(online.rows.iter().find(|r| r.name == "seed").unwrap().shown.to_lowercase(), "seed", "it calls itself otherwise");
    drop(online);
    server.stop().unwrap();
}
