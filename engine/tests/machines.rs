//! R4 (`WORLD_PLAN.md`): the engine's own floats on every machine. A module's are bit-exact by
//! design; the engine's physics is native Rust, and replicas of a shared world agree only if it
//! comes to the same on x86, on ARM, and however far the compiler optimized it. So sessions are kept
//! as they were recorded on one machine (`tests/corpus/machines/`), and each machine that runs this
//! (`.github/workflows/machines.yml`) plays them again: every outcome must be the one written down,
//! and every few lines the whole world's hash. The first line that is not is named.
//!
//! The recordings go where the engine computes most itself: a crowd cutting, carving, stacking and
//! undoing; everything that drives, rows, sails and flies; a landscape with its river, wild trees,
//! characters and the tools' rules. What is not in a log is asked besides: a landscape made from its
//! seed, bodies walking, what the chunks draw.
//!
//! After a change to what the engine does: `PLATEAU_KEEP=1 cargo test --release --test machines`,
//! then look at what changed, and let the other machines say whether they agree.

use std::f32::consts::FRAC_PI_2;
use std::fmt::Write;
use std::path::{Path, PathBuf};

use plateau_engine::body::{Body, Intent};
use plateau_engine::compose::{PlacedElement, euler_quat};
use plateau_engine::cut::placement_pos_for_aim;
use plateau_engine::edit::{Edit, SavedLandscape, SavedTile, Shape, WorldSave};
use plateau_engine::landscape::{Landscape, Shape as LandShape, Spec};
use plateau_engine::live::{Action, ActionLog, Gaze, LoggedPlayer, Outcome, SculptTarget, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::{AreaPolicy, Strengths};
use plateau_engine::session::{Session, Submission};
use plateau_engine::{Inputs, Limits, Material, Region, chunk, points_near};

const PERSON: f32 = 1.7;
/// Lines between two hashes kept for the long sessions. The island keeps every line.
const EVERY: usize = 16;

const CROWD: &str = "crowd";
const MOVERS: &str = "movers";
const WILDS: &str = "wilds";
const ISLAND: &str = "island";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn kept(name: &str) -> PathBuf {
    repo().join("engine/tests/corpus/machines").join(name)
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn element(name: &str) -> String {
    format!("elements/modules/{name}.wasm")
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.rules.set_area(AreaPolicy::owned([0, 0], "ann").with_role("builder", plateau_engine::rules::RolePolicy::builder(), &["bea", "cal"]));
    save
}

/// A hash of words, each as its bits.
#[derive(Clone, Copy)]
struct Hash(u64);

impl Hash {
    fn new() -> Hash {
        Hash(0xcbf2_9ce4_8422_2325)
    }

    fn add(&mut self, word: u64) {
        for b in word.to_le_bytes() {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

/// The log played on `start`: each part's hash, then what no log holds (`besides`). The first line
/// to come out otherwise than `log` has it is an error (`replay`).
fn played(name: &str, start: WorldSave, log: &Path, about: [f32; 3]) -> String {
    let lines = ActionLog::read(log).unwrap();
    let mut world = open(start);
    let mut out = String::new();
    let mut due = false;
    for (i, line) in lines.iter().enumerate() {
        if let Err(e) = replay(&mut world, std::slice::from_ref(line)) {
            panic!("{name}: this machine ({}, {}) comes to something else: {e}", std::env::consts::ARCH, std::env::consts::OS);
        }
        if name == ISLAND {
            island::check(&mut world, line.seq);
        }
        // No body of parts is in anything past the one move's tolerance, at any settled line.
        if !world.unsettled() {
            let into = plateau_engine::laws::body_penetrations(&mut world).collect::<Vec<_>>();
            assert!(into.is_empty(), "{name} line {}: vehicle, depth, obstacle {into:?}", line.seq);
        }
        if name == ISLAND || (i + 1) % EVERY == 0 || i + 1 == lines.len() {
            writeln!(out, "line {} {:016x}", line.seq, world.hash()).unwrap();
            due = true;
        }
        // A checkpoint can fall between two Settle lines. Keep its hash there, and
        // ask the physical laws at the first settled line, without adding any actions.
        if due && !world.unsettled() {
            check_graph(name, line.seq, &mut world);
            due = false;
        }
    }
    assert!(!due, "{name} ended with settling still to do");
    if name == ISLAND {
        island::reopen(&mut world);
    }
    besides(&mut world, about, &mut out);
    out
}

/// The graph's laws at a checkpoint, leaving the replay as it was. (Vehicle clearance is asked at
/// every settled line, `played`.)
fn check_graph(name: &str, seq: u64, world: &mut World) {
    use plateau_engine::laws;
    let before = world.hash();
    // A thing stays as it was placed until something near it changes, so only what settled is asked:
    // not the crowd's pillar, the grove's rope, or the island once its bench is placed (line 20).
    let only_placed = matches!(name, "crowd" | "grove") || (name == ISLAND && seq >= 20);
    let settled = |world: &mut World| if only_placed { Ok(()) } else { laws::nothing_falls_further(world) };
    if let Err(why) = laws::graph_and_contacts(world).unwrap().and_then(|_| settled(world)) {
        panic!("{name} line {seq}: {why}");
    }
    assert_eq!(world.hash(), before, "{name} line {seq}: checking the graph changed the replay");
}

/// What no log holds: how bodies of each size walk about `about`, and what is drawn there.
fn besides(world: &mut World, about: [f32; 3], out: &mut String) {
    for size in [PERSON, 0.17, 0.017] {
        let mut body = Body::standing(&mut world.combined(), [about[0] as f64, about[1] as f64 + 8.0, about[2] as f64], size).unwrap();
        let mut h = Hash::new();
        for k in 0..600u32 {
            body.yaw += 0.013;
            let intent = Intent { forward: 1.0, right: if k % 90 < 20 { 1.0 } else { 0.0 }, run: k % 200 > 120, jump: k % 70 == 0 };
            body.step(&mut world.walking("no one"), intent, 1.0 / 60.0).unwrap();
            body.feet.iter().for_each(|f| h.add(f.to_bits()));
            body.velocity.iter().for_each(|v| h.add(v.to_bits() as u64));
        }
        writeln!(out, "walked at {size} {:016x}", h.0).unwrap();
    }
    for (reach, size) in [(12.0, PERSON), (1.0, 0.017)] {
        let mut answers = Vec::new();
        world.region.sample(&points_near(about, reach, 4000, 3), size, &mut answers).unwrap();
        writeln!(out, "asked within {reach} {:016x}", plateau_engine::hash(&answers)).unwrap();
    }
    for level in [-3, -1, 1] {
        let side = 2f32.powi(level) * chunk::CELLS as f32;
        let mut h = Hash::new();
        let mut corners = 0usize;
        for k in 0..8 {
            let at = [k & 1, (k >> 1) & 1, k >> 2].map(|d| d as f32 - 0.5);
            let key = chunk::Key::new(level, [0, 1, 2].map(|a| (about[a] / side + at[a]).floor() as i32));
            let made = chunk::make(&mut world.region, key).unwrap();
            if let Some(mesh) = made.mesh {
                corners += mesh.positions.len();
                mesh.positions.iter().chain(&mesh.normals).flatten().for_each(|v| h.add(v.to_bits() as u64));
            }
        }
        writeln!(out, "drawn at level {level} {corners} corners {:016x}", h.0).unwrap();
    }
}

/// The recording `name`, played here, is as it was where it was made; with `PLATEAU_KEEP`, made
/// again by `record`.
fn holds(name: &str, about: [f32; 3], record: impl FnOnce(&Path) -> WorldSave) {
    let (start, log, hashes) = (kept(&format!("{name}.plateau")), kept(&format!("{name}.jsonl")), kept(&format!("{name}.hashes")));
    let keep = std::env::var_os("PLATEAU_KEEP").is_some();
    if keep {
        std::fs::create_dir_all(kept("")).unwrap();
        let mut save = record(&log);
        save.save_sealed(&start, &repo()).unwrap();
    }
    let now = played(name, WorldSave::load(&start).unwrap(), &log, about);
    if keep {
        std::fs::write(&hashes, &now).unwrap();
    }
    let was = std::fs::read_to_string(&hashes).unwrap();
    for (n, w) in now.lines().zip(was.lines()) {
        assert_eq!(n, w, "{name}: this machine ({}, {}) comes to something else", std::env::consts::ARCH, std::env::consts::OS);
    }
    assert_eq!(now, was);
}

/// Whoever records: a session, and where each player stands.
struct Rec {
    session: Session,
    tags: [u64; 3],
    bodies: [Body; 3],
    dice: u64,
}

const NAMES: [&str; 3] = ["ann", "bea", "cal"];

impl Rec {
    fn new(start: &WorldSave, log: &Path, at: [[f32; 3]; 3]) -> Rec {
        let mut world = open(start.clone());
        let bodies = at.map(|p| Body::standing(&mut world.combined(), p.map(|c| c as f64), PERSON).unwrap());
        world.set_log(Some(ActionLog::create(log).unwrap()));
        Rec { session: Session::new(world), tags: [0; 3], bodies, dice: 0x5eed_0001 }
    }

    fn world(&mut self) -> &mut World {
        self.session.world_mut()
    }

    fn act(&mut self, i: usize, action: Action) -> Outcome {
        self.tags[i] += 1;
        let b = &self.bodies[i];
        let player = LoggedPlayer { id: NAMES[i].into(), feet: b.feet, size: b.size, yaw: b.yaw, carried: None };
        let seq = self.session.submit(Submission { epoch: 0, tag: self.tags[i], player, action, named: Vec::new() }).unwrap();
        if let Some(b) = self.session.world().body_of(NAMES[i]) {
            self.bodies[i] = b.clone();
        }
        self.session.since(seq - 1).unwrap()[0].outcome.clone()
    }

    fn done(&mut self, i: usize, action: Action) -> Vec<u32> {
        let what = format!("{action:?}");
        match self.act(i, action) {
            Outcome::Done(s) => s.added,
            o => panic!("{} {what}: {o:?}", NAMES[i]),
        }
    }

    fn tick(&mut self, n: u32) {
        for _ in 0..n {
            self.session.tick(4);
        }
        for (i, who) in NAMES.iter().enumerate() {
            if let Some(b) = self.session.world().body_of(who) {
                self.bodies[i] = b.clone();
            }
        }
    }

    fn stand(&mut self, i: usize, at: [f32; 3]) {
        let size = self.bodies[i].size;
        self.bodies[i] = Body::standing(&mut self.world().combined(), [at[0] as f64, at[1] as f64 + 1.5, at[2] as f64], size).unwrap();
        self.act(i, Action::Walk { velocity: [0.0; 3], on: self.bodies[i].on, gaze: Gaze::default() });
    }

    /// `i` sits in `id` and works it with each of `how` (axes, buttons, steps of four ticks).
    fn ride(&mut self, i: usize, id: u32, how: &[(&[f32], u32, u32)]) {
        let seat = self.world().seat_place(id, 0).expect("a seat").at;
        self.stand(i, [seat[0], seat[1], seat[2] + 0.5]);
        self.done(i, Action::Sit { id, seat: 0 });
        for &(axes, buttons, n) in how {
            for _ in 0..n {
                self.act(i, Action::Work { id, control: 0, inputs: Inputs { control: 0, axes: axes.to_vec(), buttons }, dt: 1.0 / 15.0 });
                self.tick(1);
            }
        }
        self.act(i, Action::Leave);
        self.tick(6);
    }

    fn roll(&mut self, n: u64) -> u64 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        (self.dice >> 11) % n
    }

    fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.roll(10_000) as f32 / 10_000.0
    }

    fn finish(mut self) {
        self.world().set_log(None);
    }
}

fn place(module: &str, pos: [f32; 3], yaw: f32) -> Action {
    place_with(module, pos, yaw, 1.0, Vec::new())
}

fn place_with(module: &str, pos: [f32; 3], yaw: f32, scale: f32, params: Vec<f32>) -> Action {
    Action::Place { module: element(module), pos, yaw, rot: None, scale, fitted: false, opening: None, seed: Some(5), params }
}

fn sculpt(edit: Edit, tool: Tool) -> Action {
    Action::Sculpt { edit, hit: edit.center, tool, target: SculptTarget::Terrain { aimed: None } }
}

/// Three at close quarters doing whatever, by chance.
#[test]
fn a_crowd_comes_to_the_same_on_every_machine() {
    holds(CROWD, [41.0, 0.4, 47.0], |log| {
        let start = garden();
        let mut rec = Rec::new(&start, log, [[37.0, 5.0, 50.0], [41.0, 5.0, 51.0], [45.0, 5.0, 50.0]]);
        for k in 0..260 {
            let i = k % 3;
            let (x, z, yaw) = (rec.between(36.0, 47.0), rec.between(43.0, 51.0), rec.between(0.0, 6.2));
            let (y, r, what, pick) = (rec.between(-0.3, 0.9), rec.between(0.25, 0.8), rec.roll(20), rec.roll(1 << 20) as usize);
            let some = |w: &World| (!w.placed.is_empty()).then(|| w.placed[pick % w.placed.len()].clone());
            let held = rec.world().held_by(NAMES[i]).map(|h| h.id);
            let target = some(rec.world());
            let action = match (held, what) {
                (Some(id), 0..=9) => {
                    let rot = euler_quat(yaw, 0.2 * y, 0.0);
                    let ground = Body::standing(&mut rec.world().combined(), [x as f64, 6.0, z as f64], PERSON).unwrap().feet[1] as f32;
                    let Some(phys) = rec.world().physics_of(id) else { continue };
                    Action::Drop { pos: placement_pos_for_aim(&phys, [x, ground, z], rot, 1.0), rot }
                }
                (_, 0..=3) => sculpt(Edit::carve(Shape::Sphere { radius: r }, [x, y, z], 0.1, None, PERSON), Tool::All),
                (_, 4) => sculpt(Edit::carve(Shape::Box { half: [r, 0.5 * r, r], round: 0.05 }, [x, y, z], 0.0, None, PERSON), Tool::All),
                (_, 5) => sculpt(Edit::add(Shape::Sphere { radius: r }, [x, 0.0, z], 0.1, Material::Soil, PERSON), Tool::All),
                (_, 6..=9) => place(["log", "bridge", "tree", "log", "pillar", "lantern", "hill", "bench"][pick % 8], [x, 0.0, z], yaw),
                (_, 10 | 11) => match target {
                    Some(p) => Action::Grab { id: p.id },
                    None => continue,
                },
                (_, 12 | 13) => match target {
                    Some(p) => Action::Cut { id: p.id, hit: [p.pos[0], p.pos[1] + 0.8 * r + 0.3, p.pos[2]], dir: [0.6, 0.0, 0.8], tool: Tool::All, material: Some(Material::Wood) },
                    None => continue,
                },
                (_, 14) => match target {
                    Some(p) => {
                        let hit = [p.pos[0], p.pos[1] + 0.4, p.pos[2]];
                        let edit = Edit::carve(Shape::Sphere { radius: 0.3 }, hit, 0.05, None, PERSON);
                        Action::Sculpt { edit, hit, tool: Tool::All, target: SculptTarget::Element(p.id) }
                    }
                    None => continue,
                },
                (_, 15 | 16) => Action::Undo,
                (_, 17) => Action::Redo,
                _ => Action::Walk { velocity: [0.3 * y, 0.0, 0.1], on: Some(Material::Grass), gaze: Gaze::default() },
            };
            rec.act(i, action);
            rec.tick(1);
        }
        rec.finish();
        start
    });
}

/// All that has parts: wheels, hulls, oars, sails, wings, rotors, legs and a jet, on grass, water
/// and in the wind.
#[test]
fn what_moves_comes_to_the_same_on_every_machine() {
    holds(MOVERS, [21.0, 0.2, 40.0], |log| {
        let mut start = garden();
        start.rules.set_strengths([0, 0], Strengths { wind: [2.5, 0.0, 1.0], ..Strengths::default() });
        let mut rec = Rec::new(&start, log, [[34.0, 5.0, 46.0], [30.0, 5.0, 52.0], [46.0, 5.0, 46.0]]);
        let pond = [21.0f32, 36.0];
        let boat = rec.done(1, place("boat", [pond[0], -0.2, pond[1]], -FRAC_PI_2))[0];
        rec.ride(1, boat, &[(&[1.0, 0.3], 0, 30), (&[1.0, -0.6], 0, 20)]);
        rec.done(1, place("sailboat", [pond[0] - 3.0, -0.2, pond[1] + 1.0], -FRAC_PI_2));
        rec.tick(30);
        let car = rec.done(0, place("car", [30.0, 0.5, 46.0], -FRAC_PI_2))[0];
        rec.ride(0, car, &[(&[1.0, 0.0], 0, 22), (&[0.7, 1.0], 0, 20), (&[0.0, -0.5], 1, 10)]);
        let amphibian = rec.done(0, place("amphibian", [34.0, 0.5, pond[1]], FRAC_PI_2))[0];
        rec.ride(0, amphibian, &[(&[1.0, 0.0], 0, 70), (&[1.0, 0.5], 0, 20)]);
        let plane = rec.done(2, place("plane", [15.0, 0.5, 46.0], -FRAC_PI_2))[0];
        rec.ride(2, plane, &[(&[1.0, 0.0, 0.0], 0, 30), (&[1.0, 0.6, 0.0], 0, 25), (&[0.6, -0.2, 0.3], 0, 20)]);
        let copter = rec.done(2, place("copter", [42.0, 0.5, 52.0], 0.0))[0];
        rec.ride(2, copter, &[(&[1.0, 0.0, 0.0], 0, 30), (&[0.2, 0.7, 0.4], 0, 25), (&[-1.0, 0.0, 0.0], 0, 25)]);
        let kart = rec.done(0, place("jetkart", [34.0, 0.5, 50.0], -FRAC_PI_2))[0];
        rec.ride(0, kart, &[(&[1.0, 0.0], 0, 20), (&[0.4, 0.8], 0, 15)]);
        let strider = rec.done(1, place("strider", [40.0, 0.6, 46.0], 0.0))[0];
        rec.ride(1, strider, &[(&[1.0, 0.0], 0, 30), (&[0.8, 0.8], 0, 20)]);
        rec.tick(20);
        rec.finish();
        start
    });
}

/// The landscape the wilds lie on, kept by its seed.
const LAND: Spec = Spec { seed: 7, reach: 16, shape: LandShape::Mainland };


/// A landscape, its river and wild ground, a character, the tools' rules, and water let in.
#[test]
fn the_wilds_come_to_the_same_on_every_machine() {
    let land = Landscape::make(LAND);
    let river = land
        .courses
        .iter()
        .filter(|c| c.width > 3.0)
        .flat_map(|c| c.points.iter().copied())
        .find(|p| p[..2].iter().all(|c| (20.0..44.0).contains(&c.rem_euclid(64.0))) && land.holds_tile([(p[0] / 64.0).floor() as i32, (p[1] / 64.0).floor() as i32]))
        .expect("a river through the middle of a tile");
    let tile = [(river[0] / 64.0).floor() as i32, (river[1] / 64.0).floor() as i32];
    let ground = |dx: f32, dz: f32| {
        let (x, z) = (tile[0] as f32 * 64.0 + dx, tile[1] as f32 * 64.0 + dz);
        [x, land.height(x, z), z]
    };
    holds(WILDS, [river[0] + 3.0, river[2], river[1]], |log| {
        let tree = |id: u32, pos: [f32; 3]| PlacedElement {
            id,
            module: element("tree"),
            seed: 3 + id as u64,
            pos,
            yaw: id as f32,
            rot: None,
            scale: 0.5 + 0.2 * id as f32,
            stamp_size: PERSON,
            after_edits: 0,
            promoted: None,
            clips: Vec::new(), clip_limits: Vec::new(),
            local_edits: Vec::new(),
            part_edits: Vec::new(),
            author: None,
            params: Vec::new(),
            locked: false,
        };
        let mut start = WorldSave::with_elements("Wild ground by a river", 7, Vec::new(), vec![tree(1, ground(14.0, 14.0)), tree(2, ground(18.0, 16.0))]);
        start.tiles = vec![SavedTile { at: tile, module: "areas/modules/ground.wasm".into(), seed: 7 }];
        start.landscape = Some(SavedLandscape { path: "landscapes/machines.landscape".into(), sha256: land.hash(), spec: LAND, wild: "areas/modules/ground.wasm".into() });
        std::fs::create_dir_all(repo().join("landscapes")).unwrap();
        std::fs::write(repo().join("landscapes/machines.landscape"), land.encode()).unwrap();
        start.mode = WorldMode::World;
        start.rules.set_area(AreaPolicy::owned(tile, NAMES[0]).with_role("builder", plateau_engine::rules::RolePolicy::builder(), &NAMES[1..]));
        let up = |p: [f32; 3]| [p[0], p[1] + 10.0, p[2]];
        let mut rec = Rec::new(&start, log, [up(ground(12.0, 12.0)), up(ground(20.0, 12.0)), up(ground(16.0, 20.0))]);
        rec.done(0, Action::Become { module: "characters/modules/strong-person.wasm".into(), params: Vec::new(), seed: None });
        rec.done(2, Action::Become { module: "characters/modules/nimble-tiny.wasm".into(), params: Vec::new(), seed: None });
        for k in 0..14 {
            let t = k as f32;
            // A trench toward the river, then into it: what it opens floods.
            let d = ground(22.0 + 0.5 * t, 22.0 - 0.3 * t);
            let dig = |at: [f32; 3], r: f32| Edit::carve(Shape::Sphere { radius: r }, at, 0.1, None, PERSON);
            rec.act(0, sculpt(dig(d, 0.6), Tool::Shovel));
            rec.act(1, sculpt(dig([d[0] + 2.0, d[1] - 0.6, d[2]], 0.7), Tool::Pickaxe));
            rec.act(1, sculpt(dig([river[0] + 2.8 - 0.2 * t, river[2] - 0.3, river[1] + 0.3 * t], 0.6), Tool::Shovel));
            rec.act(2, Action::Walk { velocity: [0.1, 0.0, 0.0], on: Some(Material::Grass), gaze: Gaze::default() });
            rec.tick(1);
        }
        for (id, dir) in [(1, [1.0, 0.0, 0.0]), (2, [0.0, 0.0, -1.0])] {
            let Some(p) = rec.world().find(id).cloned() else { continue };
            rec.stand(0, [p.pos[0] + 1.0, p.pos[1], p.pos[2] + 0.6]);
            rec.act(0, Action::Cut { id, hit: [p.pos[0], p.pos[1] + 0.5, p.pos[2]], dir, tool: Tool::Saw, material: Some(Material::Wood) });
            rec.tick(2);
        }
        rec.act(1, place("log", ground(24.0, 24.0), 0.8));
        rec.act(0, Action::Undo);
        rec.act(1, Action::Undo);
        rec.act(2, Action::Unbecome);
        rec.tick(4);
        rec.finish();
        start
    });
}

/// A landscape is made of its seed and shape alike everywhere: kept by its hash in every save that
/// names it. The island is Z's demo's.
#[test]
fn a_landscape_is_made_the_same_on_every_machine() {
    let of = |spec: Spec| format!("seed {} reach {} {} {}\n", spec.seed, spec.reach, spec.shape.name(), Landscape::make(spec).hash());
    let island = island::SPEC;
    let now: String = [LAND, Spec { seed: 1, reach: 8, shape: LandShape::Mainland }, Spec { seed: 99, reach: 24, shape: LandShape::Mainland }, island].map(of).concat();
    let path = kept("landscapes.hashes");
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        std::fs::create_dir_all(kept("")).unwrap();
        std::fs::write(&path, &now).unwrap();
    }
    assert_eq!(now, std::fs::read_to_string(path).unwrap());
}

#[path = "machines/island.rs"]
mod island;

// Minimal saves from I0's movers lines 320 and 880, the bodies in contact alone. The recorded
// approaches stop short of these poses since I2 (`docs/ISLAND_BASELINE.md`); they are kept as
// probes of what a step does from them.

/// Each body's depth in solids at each of `drives` drives of four ticks, from the save `name`.
fn driven_from(name: &str, ids: &[u32], drives: usize) -> (World, Vec<Vec<f32>>) {
    use plateau_engine::live::{Actor, Mover};
    let mut world = open(WorldSave::load(&kept(name)).unwrap());
    let mut body = Body::of_size(PERSON);
    body.feet = [10.0, 0.0, 10.0];
    let mut depths = Vec::new();
    for _ in 0..=drives {
        depths.push(ids.iter().map(|&id| world.depth_in_solids(Mover::Element(id)).unwrap().0).collect());
        world.apply(Actor { id: "ann", body: &mut body }, Action::Drive { ticks: 4 });
    }
    (world, depths)
}

/// The boat's bow 7 cm into the car between the car's points (I0): each step now asks the car's
/// solid about the boat's points too. Driven on, they come apart.
#[test]
fn the_rowboat_and_the_amphibious_car_come_apart() {
    use plateau_engine::graph::Node;
    let mut world = open(WorldSave::load(&kept("boat-car.plateau")).unwrap());
    assert_eq!(plateau_engine::laws::body_penetrations(&mut world).collect::<Vec<_>>(), [(1, 0.06959641, Some(Node::Element(4)))]);
    let (mut world, depths) = driven_from("boat-car.plateau", &[1, 4], 40);
    for (k, d) in depths.iter().enumerate().skip(1) {
        assert!(d[0] <= depths[0][0] && d[1] <= depths[0][1], "drive {k}: {d:?}, from {:?}", depths[0]);
    }
    assert_eq!(plateau_engine::laws::body_penetrations(&mut world).count(), 0, "{:?}", depths.last());
}

/// The quadcopter 8 cm into a stone ledge (I0), where it went a little deeper each step. Put there, it
/// goes no deeper and comes out: with someone at its stick it flies off, with no one it comes to rest
/// within the tolerance (I5).
#[test]
fn the_quadcopter_comes_out_of_the_ledge() {
    for axes in [Some([1.0, 0.0, 0.0]), None] {
        let at = open(WorldSave::load(&kept("copter.plateau")).unwrap()).find(6).unwrap().pos;
        let (mut world, went) = worked_from("copter.plateau", 6, axes, 480);
        assert!((went[0].1 - 0.0785).abs() < 0.003, "{:?}", went[0]);
        for (k, w) in went.iter().enumerate().skip(1) {
            assert!(w.1 <= went[0].1 + 2e-3, "{axes:?}, tick {k}: {w:?}, from {:?}", went[0]);
        }
        let end = went.last().unwrap();
        assert!(axes.is_none() || apart(at, end.0) > 5.0, "from {at:?} to {end:?} in eight seconds");
        assert_eq!(plateau_engine::laws::body_penetrations(&mut world).count(), 0, "{axes:?}: {end:?}");
    }
}

/// Someone in the seat of `id` in the save `name`, holding `axes` at its control (or, with none, out of
/// it again) for `ticks` ticks of the clock: where it goes, and how deep in things it is, each tick.
fn worked_from(name: &str, id: u32, axes: Option<[f32; 3]>, ticks: usize) -> (World, Vec<([f32; 3], f32)>) {
    let mut world = open(WorldSave::load(&kept(name)).unwrap());
    let went = work_on(&mut world, id, axes, ticks);
    (world, went)
}

fn work_on(world: &mut World, id: u32, axes: Option<[f32; 3]>, ticks: usize) -> Vec<([f32; 3], f32)> {
    use plateau_engine::live::{Actor, Mover};
    let mut body = Body::of_size(PERSON);
    body.feet = world.find(id).unwrap().pos.map(f64::from);
    if axes.is_some() {
        world.apply(Actor { id: "local", body: &mut body }, Action::Sit { id, seat: 0 });
        assert!(world.seat_of("local").is_some_and(|s| s.0 == id), "no one in the seat of {id}");
    } else {
        body.feet = [10.0, 0.0, 10.0];
        world.wake(id);
    }
    let mut went = Vec::new();
    for _ in 0..ticks {
        if let Some(axes) = axes {
            let inputs = plateau_engine::Inputs { control: 0, axes: axes.to_vec(), buttons: 0 };
            world.apply(Actor { id: "local", body: &mut body }, Action::Work { id, control: 0, inputs, dt: 1.0 / 60.0 });
        }
        world.apply(Actor { id: "local", body: &mut body }, Action::Advance { ticks: 1 });
        world.apply(Actor { id: "local", body: &mut body }, Action::Drive { ticks: 1 });
        went.push((world.find(id).unwrap().pos, world.depth_in_solids(Mover::Element(id)).unwrap().0));
    }
    went
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// The hand test, G18: the amphibious car driven under the rowboat's side stayed there for good.
#[test]
fn a_car_driven_into_a_rowboat_backs_out_of_it() {
    let at = open(WorldSave::load(&kept("car-under-boat.plateau")).unwrap()).find(9).unwrap().pos;
    let (mut world, went) = worked_from("car-under-boat.plateau", 9, Some([-1.0, 0.0, 0.0]), 600);
    let (end, _) = *went.last().unwrap();
    assert!(apart(at, end) > 1.0, "from {at:?} to {end:?} in ten seconds of reverse");
    assert_eq!(plateau_engine::laws::body_penetrations(&mut world).count(), 0);
}

/// G18 again: rammed at full power for eight seconds, whichever way and however far off its middle.
#[test]
fn a_car_that_rams_a_rowboat_can_always_back_off() {
    use plateau_engine::live::Actor;
    let turn = std::f32::consts::TAU / 12.0;
    for (yaw, off) in [(0.0, 0.0), (0.0, 0.5), (turn, 0.5), (3.0 * turn, 0.0)] {
        let mut save = WorldSave::load(&kept("car-under-boat.plateau")).unwrap();
        save.elements.clear();
        save.relations.clear();
        save.bodies.clear();
        let mut world = open(save);
        let mut body = Body::of_size(PERSON);
        body.feet = [10.0, 0.0, 10.0];
        let mut put = |world: &mut World, name: &str, pos: [f32; 3], yaw: f32| {
            let mut act = place(name, pos, yaw);
            if let Action::Place { seed, .. } = &mut act {
                *seed = Some(5);
            }
            match world.apply_settled(Actor { id: "local", body: &mut body }, act) {
                plateau_engine::live::Outcome::Done(step) => step.added[0],
                out => panic!("{name}: {out:?}"),
            }
        };
        let boat = put(&mut world, "boat", [22.0, -0.3, 36.0], 0.3);
        let b = world.find(boat).unwrap().pos;
        let ahead = [-yaw.sin(), -yaw.cos()];
        let from = [b[0] - 3.4 * ahead[0] - off * ahead[1], -0.3, b[2] - 3.4 * ahead[1] + off * ahead[0]];
        let car = put(&mut world, "amphibian", from, yaw);
        let on = work_on(&mut world, car, Some([1.0, 0.0, 0.0]), 480);
        let back = work_on(&mut world, car, Some([-1.0, 0.0, 0.0]), 480);
        let (at, end) = (on.last().unwrap().0, back.last().unwrap().0);
        assert!(apart(at, end) > 0.5, "yaw {yaw}, {off} m off: from {at:?} to {end:?} in eight seconds of reverse");
    }
}

/// A car carved by a stroke of the terrain's tools is solid by its cells, and another's points are asked
/// of them as of its meshes: the rowboat's bow stays out of it (I5).
#[test]
fn a_carved_car_keeps_a_rowboat_out() {
    use plateau_engine::live::Actor;
    let mut save = WorldSave::load(&kept("car-under-boat.plateau")).unwrap();
    save.elements.clear();
    save.relations.clear();
    save.bodies.clear();
    for off in [0.0, 0.5] {
        let mut world = open(save.clone());
        let mut body = Body::of_size(PERSON);
        body.feet = [10.0, 0.0, 10.0];
        let mut act = |world: &mut World, act: Action| match world.apply_settled(Actor { id: "local", body: &mut body }, act) {
            plateau_engine::live::Outcome::Done(step) => step,
            out => panic!("{out:?}"),
        };
        let boat = act(&mut world, place("boat", [22.0, -0.3, 36.0], 0.3)).added[0];
        let b = world.find(boat).unwrap().pos;
        let car = act(&mut world, place("amphibian", [b[0] - off, -0.3, b[2] + 3.4], 0.0)).added[0];
        let c = world.find(car).unwrap().pos;
        let hit = plateau_engine::body::look(&mut world.combined(), [c[0], c[1] + 3.0, c[2]].map(f64::from), [0.0, -1.0, 0.0], PERSON, 5.0).unwrap().unwrap().map(|x| x as f32);
        let edit = Edit::carve(Shape::Sphere { radius: 0.08 }, hit, 0.02, None, PERSON);
        act(&mut world, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(car) } });
        assert!(world.find(car).unwrap().is_promoted(), "carved at {hit:?}");
        for axes in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]] {
            work_on(&mut world, car, Some(axes), 360);
            assert_eq!(plateau_engine::laws::body_penetrations(&mut world).count(), 0, "{off} m off, {axes:?}");
        }
    }
}

/// The hand test, G19: the copter hung in the air by the end of one arm, 4 cm in the wall's top.
#[test]
fn a_copter_caught_by_one_arm_tips_off_the_wall() {
    let at = open(WorldSave::load(&kept("copter-on-wall.plateau")).unwrap()).find(10).unwrap().pos;
    // Its lever down, its nose down and up, turned, and left alone.
    for axes in [Some([-1.0, 0.0, 0.0]), Some([-1.0, 0.0, -1.0]), Some([-1.0, 0.0, 1.0]), Some([-1.0, 1.0, 0.0]), None] {
        let (world, went) = worked_from("copter-on-wall.plateau", 10, axes, 360);
        let (end, deep) = *went.last().unwrap();
        assert!(end[1] < at[1] - 0.5, "{axes:?}: from {at:?} to {end:?} in six seconds, {deep} m in something, {:?}", world.vehicle(10));
        for (k, (_, deep)) in went.iter().enumerate() {
            assert!(*deep < 0.08, "{axes:?}, tick {k}: {deep} m deep");
        }
    }
}

/// The hand test, G83: the copter hung at the wall's top for good, by three points of one rotor's rim.
#[test]
fn a_copter_caught_by_a_rotors_rim_slips_off_the_wall() {
    let at = open(WorldSave::load(&kept("copter-by-its-rim.plateau")).unwrap()).find(11).unwrap().pos;
    for axes in [None, Some([0.0; 3]), Some([-1.0, 0.0, 0.0])] {
        let (world, went) = worked_from("copter-by-its-rim.plateau", 11, axes, 480);
        let end = went.last().unwrap().0;
        assert!(end[1] < at[1] - 1.5, "{axes:?}: from {at:?} to {end:?} in eight seconds, {:?}", world.vehicle(11));
    }
}

/// I2. Open one tick before the trunk grows. The tiny steps out after
/// the first attempt, leaving the same sapling to grow on the retry. A
/// rope hooked over the deck and a house on it rise with the deck.
#[test]
fn the_occupied_sapling_on_every_machine() {
    holds("grove", [20.0, 0.07, 24.0], |log| {
        let mut world = open(WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap());
        let mut body = Body::of_size(PERSON);
        body.feet = [20.0, 0.0, 26.0];
        for _ in 0..59 {
            world.apply(plateau_engine::live::Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 1 });
        }
        let branch = world.body_anchors(1).unwrap()[&7];
        let place = place("branch-platform", branch, 0.0);
        let out = world.apply_settled(plateau_engine::live::Actor { id: "ann", body: &mut body }, place);
        assert!(out.is_done(), "{out:?}");
        use plateau_engine::graph::Node;
        let tie = world.tie(&Node::Element(4), branch, &Node::Element(1), branch).unwrap();
        let out = world.apply_settled(plateau_engine::live::Actor { id: "ann", body: &mut body }, tie);
        assert!(out.is_done(), "{out:?}");
        let top = branch[1] + 0.014;
        for action in [
            place_with("hanging-rope", [branch[0] + 0.059, top - 0.195, branch[2]], 0.0, 1.0, vec![0.195]),
            place_with("tiny-house", [branch[0] - 0.03, top, branch[2]], 0.0, 1.0, Vec::new()),
        ] {
            let out = world.apply_settled(plateau_engine::live::Actor { id: "ann", body: &mut body }, action);
            assert!(out.is_done(), "{out:?}");
        }
        let riders = [5, 6].map(|id| world.find(id).unwrap().pos);
        let mut start = world.to_save();
        start.seal(&repo()).unwrap();
        let mut rec = Rec::new(&start, log, [[22.0, 2.0, 24.0]; 3]);
        rec.bodies[0] = Body::of_size(0.017);
        rec.bodies[0].feet = [branch[0].into(), (branch[1] + 0.014).into(), branch[2].into()];
        rec.act(0, Action::Join);
        rec.tick(1);
        let blocked = rec.world().life(1).unwrap();
        assert_eq!((blocked.value.form, blocked.value.wake_at), (2, Some(180)));
        assert!(blocked.refusal.is_some());
        assert_eq!(rec.world().find(4).unwrap().pos, branch);
        rec.stand(0, [22.0, 0.0, 24.0]);
        rec.tick(15);
        let grown = rec.world().life(1).unwrap();
        assert_eq!((grown.value.form, grown.value.last, grown.value.wake_at), (3, 180, None));
        let next = rec.world().body_anchors(1).unwrap()[&7];
        assert!(next[1] > branch[1]);
        assert_eq!(rec.world().find(4).unwrap().pos, next);
        for (id, was) in [5, 6].into_iter().zip(riders) {
            let now = rec.world().find(id).unwrap().pos;
            assert_eq!((now[0], now[2]), (was[0], was[2]));
            assert!((now[1] - was[1] - (next[1] - branch[1])).abs() < 1e-5, "{id}: {was:?} to {now:?}");
        }
        rec.finish();
        start
    });
}
