//! I5: what goes by itself. A wheel in a stream turns the saw bench of an author who knew nothing of
//! it, and that saws whatever wood is laid on it; what came of the wood is accounted for, dust and
//! all; and with nothing to turn it, it stands.
mod guest;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Inputs, Limits, PlayerState};

const RIVER: &str = "elements/modules/river.wasm";
const WHEEL: &str = "elements/modules/water-wheel.wasm";
const BENCH: &str = "elements/modules/saw-bench.wasm";
const LOG: &str = "elements/modules/log.wasm";
const CART: &str = "elements/modules/cart.wasm";
const CROOKED: &str = "elements/modules/crooked-log.wasm";
const PERSON: f32 = 1.7;
/// Where the wheel hangs in the stream, which runs along z.
const AT: [f32; 2] = [36.0, 46.0];
/// How high its axle is over the lawn, as high as the bench's shaft over its feet.
const SHAFT: f32 = 0.40;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("works");
        for m in ["areas/modules/garden.wasm", RIVER, WHEEL, BENCH, LOG, CART] {
            std::fs::create_dir_all(dir.join(m).parent().unwrap()).unwrap();
            std::fs::copy(repo().join(m), dir.join(m)).unwrap();
        }
        guest::build_element(&dir, "crooked-log", include_str!("corpus/tools/crooked-log.rs"));
        dir
    })
}

fn open(save: WorldSave) -> World {
    World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

struct Player(Body);

impl Player {
    fn act(&mut self, w: &mut World, action: Action) -> Outcome {
        w.apply_settled(Actor { id: "ann", body: &mut self.0 }, action)
    }

    #[track_caller]
    fn done(&mut self, w: &mut World, action: Action) -> Vec<u32> {
        match self.act(w, action) {
            Outcome::Done(s) => s.added,
            other => panic!("{other:?}"),
        }
    }

    #[track_caller]
    fn put(&mut self, w: &mut World, module: &str, pos: [f32; 3], yaw: f32, params: Vec<f32>) -> u32 {
        self.done(w, Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params })[0]
    }

    /// The world's clock run for `seconds`, as a window runs it.
    fn wait(&mut self, w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 15.0) as u32 {
            let ps = PlayerState::default();
            w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut self.0 }, &ps, 0, 0);
            self.0 = w.body_of("ann").cloned().unwrap_or_else(|| self.0.clone());
        }
    }
}

/// A stream falling `fall` metres in sixteen, a wheel hung in it, and a bench on the bank its shaft
/// reaches: the wheel and the bench.
fn works(fall: f32) -> (World, Player, u32, u32) {
    let mut save = WorldSave::new("Works", 7, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    let mut w = open(save);
    let mut ann = Player(Body::standing(&mut w.combined(), [44.0, 5.0, 46.0], PERSON).unwrap());
    let lawn = w.ground_height(AT[0] + 3.4, AT[1]).unwrap();
    ann.put(&mut w, RIVER, [AT[0], lawn - 0.12, AT[1]], 0.0, vec![2.4, 0.6, 1.0, 0.0, 0.5 * fall, -8.0, 0.0, -0.5 * fall, 8.0]);
    let bed = w.ground_height(AT[0], AT[1]).unwrap();
    let wheel = ann.put(&mut w, WHEEL, [AT[0], bed, AT[1]], 0.0, vec![lawn + SHAFT - bed]);
    let tip = w.find(wheel).unwrap().transform().local_to_world_point([2.6, lawn + SHAFT - bed, 0.0]);
    let bench = ann.put(&mut w, BENCH, [tip[0] + 0.62, lawn, tip[2]], 0.0, vec![]);
    (w, ann, wheel, bench)
}

/// Lays `module` on the bench, along it.
fn feed(w: &mut World, ann: &mut Player, bench: u32, module: &str, params: Vec<f32>) -> u32 {
    let at = w.find(bench).unwrap().transform().local_to_world_point([0.0, 0.64, 1.15]);
    ann.put(w, module, at, std::f32::consts::FRAC_PI_2, params)
}

fn kg(w: &World, id: u32) -> f32 {
    w.physics_of(id).unwrap().world_mass_kg
}

/// Everything in the world that was sawn from what `log` was, by id.
fn pieces(w: &World, log: u32) -> Vec<u32> {
    w.placed.iter().map(|p| p.id).filter(|&id| id > log).collect()
}

#[test]
fn a_wheel_turns_as_fast_as_its_stream_falls_and_not_at_all_in_still_water() {
    let (mut still, _, wheel, _) = works(0.0);
    assert_eq!(still.wheel_watts(wheel), 0.0);
    let (mut slow, _, wheel, _) = works(0.1);
    let (mut fast, _, other, _) = works(0.4);
    let (a, b) = (slow.wheel_watts(wheel), fast.wheel_watts(other));
    assert!(a > 20.0 && b > 4.0 * a && b < 5000.0, "{a} W and {b} W");
}

#[test]
fn a_stream_saws_a_log_up_and_all_of_it_is_accounted_for() {
    let (mut w, mut ann, wheel, bench) = works(0.4);
    let log_file = root().join("works.jsonl");
    let start = w.to_save();
    w.set_log(Some(ActionLog::create(&log_file).unwrap()));

    // First it is brought there on the cart.
    let there = w.find(bench).unwrap().pos;
    let lawn = |w: &mut World, x: f32, z: f32| w.ground_height(x, z).unwrap();
    let y = lawn(&mut w, there[0] + 3.0, there[2] + 5.0);
    let cart = ann.put(&mut w, CART, [there[0] + 3.0, y, there[2] + 5.0], 0.0, vec![]);
    ann.wait(&mut w, 1.0);
    let at = w.find(cart).unwrap().transform();
    let on = at.local_to_world_point([0.0, 0.46, -0.15]);
    let log = ann.put(&mut w, LOG, on, std::f32::consts::FRAC_PI_2, vec![]);
    ann.wait(&mut w, 1.0);
    let from = w.find(log).unwrap().pos;
    let handle = w.find(cart).unwrap().transform().local_to_world_point([0.0, 0.0, 1.45]);
    ann.0 = Body::standing(&mut w.combined(), [handle[0].into(), f64::from(handle[1]) + 1.0, handle[2].into()], PERSON).unwrap();
    for _ in 0..150 {
        let inputs = Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 };
        assert!(ann.act(&mut w, Action::Work { id: cart, control: 0, inputs, dt: 1.0 / 60.0 }).is_done());
        ann.act(&mut w, Action::Drive { ticks: 1 });
    }
    ann.done(&mut w, Action::Leave);
    let went = w.find(log).unwrap().pos;
    assert!((went[2] - from[2]).abs() > 1.0, "the log rode the cart: {from:?} to {went:?}");

    // Then onto the bench: by hand, for it is over the rails there.
    let whole = kg(&w, log);
    let onto = w.find(bench).unwrap().transform().local_to_world_point([0.0, 0.64, 1.15]);
    ann.0 = Body::standing(&mut w.combined(), [f64::from(onto[0]) + 1.6, f64::from(onto[1]) + 1.0, onto[2].into()], PERSON).unwrap();
    ann.done(&mut w, Action::Grab { id: log });
    let rot = plateau_engine::compose::yaw_quat(std::f32::consts::FRAC_PI_2);
    ann.done(&mut w, Action::Drop { pos: onto, rot });
    ann.wait(&mut w, 120.0);

    // Wood is neither lost nor made: what is left, the pieces, and the dust under the blade.
    let sawn = pieces(&w, log);
    assert!(w.find(log).is_none() && sawn.len() >= 4, "{sawn:?}");
    let left: f32 = sawn.iter().map(|&id| kg(&w, id)).sum();
    let dust = w.condition(bench).unwrap().dust as f32 / 1e6;
    assert!(dust > 0.0 && (left + dust - whole).abs() < 1e-3 * whole, "{left} + {dust} kg of {whole}");
    let short = sawn.iter().filter(|&&id| w.physics_of(id).unwrap().world_span < 0.45).count();
    assert!(short >= 3, "pieces as long as the bench says");
    // Sawn, it goes on lying there, and the wheel turns nothing.
    assert_eq!(w.fuel(wheel), None);
    // None of it is anyone's to undo.
    assert!(w.find(sawn[0]).is_some());

    let kept = w.to_save().to_text();
    w.set_log(None);
    let mut again = open(start);
    replay(&mut again, &ActionLog::read(&log_file).unwrap()).unwrap();
    assert_eq!(again.to_save().to_text(), kept, "the same from the log");
}

/// Set down by hand it comes to lie on the one rail or the other, a little across, or in the groove between
/// them, sunk as far as what rests may be: it is sawn as well (one in the groove stood there for good; found
/// trying the hand test's steps, 2026-12-31).
#[test]
fn a_log_is_sawn_wherever_on_the_bed_it_was_laid() {
    for aside in [-0.17f32, 0.0, 0.137, 0.17] {
        for by in [0.0f32, 0.12] {
            let (mut w, mut ann, _, bench) = works(0.4);
            let on = w.find(bench).unwrap().transform();
            let beside = on.local_to_world_point([2.4, 0.0, 1.15]);
            let y = w.ground_height(beside[0], beside[2]).unwrap();
            let log = ann.done(&mut w, Action::Place { module: LOG.into(), pos: [beside[0], y, beside[2]], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(3), params: vec![] })[0];
            ann.done(&mut w, Action::Grab { id: log });
            let rot = plateau_engine::compose::yaw_quat(std::f32::consts::FRAC_PI_2 + by);
            ann.done(&mut w, Action::Drop { pos: on.local_to_world_point([aside, 0.603, 1.151]), rot });
            ann.wait(&mut w, 60.0);
            let n = pieces(&w, log).len();
            assert!(w.find(log).is_none() && n >= 3, "{aside} m aside, turned by {by}: {n} pieces");
        }
    }
}

#[test]
fn anything_of_wood_is_sawn_and_nothing_of_stone_and_only_while_something_turns_the_saw() {
    let (mut w, mut ann, wheel, bench) = works(0.4);
    let stone = feed(&mut w, &mut ann, bench, CROOKED, vec![1.0]);
    ann.wait(&mut w, 20.0);
    assert!(w.find(stone).is_some() && w.condition(bench).is_none_or(|c| c.cut.is_none() && c.dust == 0));
    ann.done(&mut w, Action::Remove { id: stone });

    let timber = feed(&mut w, &mut ann, bench, CROOKED, vec![]);
    let whole = kg(&w, timber);
    for _ in 0..40 {
        if w.condition(bench).is_some_and(|c| c.cut.is_some()) {
            break;
        }
        ann.wait(&mut w, 0.25);
    }
    let cut = w.condition(bench).and_then(|c| c.cut).expect("a cut under way");
    assert_eq!(cut.of, timber);
    // Saved in the middle of a cut, it goes on from there.
    let text = w.to_save().to_text();
    assert_eq!(open(WorldSave::from_text(&text).unwrap()).condition(bench).unwrap().cut, Some(cut));

    // The wheel taken out of the stream: the saw stands, the cut half made.
    let there = w.find(wheel).unwrap().transform();
    ann.0 = Body::standing(&mut w.combined(), [f64::from(there.pos[0]) + 2.0, 5.0, f64::from(there.pos[2]) + 1.5], PERSON).unwrap();
    ann.done(&mut w, Action::Grab { id: wheel });
    ann.wait(&mut w, 1.0);
    let half = w.condition(bench).unwrap().clone();
    ann.wait(&mut w, 30.0);
    assert_eq!(w.condition(bench), Some(&half));
    assert!(w.find(timber).is_some());

    // Hung in it again, it saws on.
    ann.done(&mut w, Action::Return);
    ann.wait(&mut w, 90.0);
    assert!(w.find(timber).is_none());
    let left: f32 = pieces(&w, timber).iter().map(|&id| kg(&w, id)).sum();
    let dust = w.condition(bench).unwrap().dust as f32 / 1e6;
    assert!((left + dust - whole).abs() < 1e-3 * whole, "{left} + {dust} kg of {whole}");
}
