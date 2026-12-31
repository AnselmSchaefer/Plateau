//! I5: things made of pieces that come apart. A car and the engine that drives it, taken out and
//! another author's put in: what it weighs, what is left to burn, and what does not fit.
mod guest;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::WorldMode;
use plateau_engine::{Inputs, Limits, Material};

const CAR: &str = "elements/modules/car.wasm";
const MOTOR_CAR: &str = "elements/modules/motor-car.wasm";
const LITTLE: &str = "elements/modules/little-engine.wasm";
const PERSON: f32 = 1.7;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("assemblies");
        for m in ["areas/modules/garden.wasm", CAR, MOTOR_CAR] {
            std::fs::create_dir_all(dir.join(m).parent().unwrap()).unwrap();
            std::fs::copy(repo().join(m), dir.join(m)).unwrap();
        }
        guest::build_element(&dir, "little-engine", include_str!("corpus/tools/little-engine.rs"));
        dir
    })
}

fn open(save: WorldSave) -> World {
    World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn garden() -> World {
    let mut save = WorldSave::new("Assemblies", 7, vec![]);
    save.rules.economy = true;
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    open(save)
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
    fn denied(&mut self, w: &mut World, action: Action) -> String {
        match self.act(w, action) {
            Outcome::Denied(why) => why,
            other => panic!("expected a refusal: {other:?}"),
        }
    }

    fn place(&mut self, w: &mut World, module: &str, pos: [f32; 3], params: Vec<f32>) -> u32 {
        let id = self.done(w, Action::Place { module: module.into(), pos, yaw: -std::f32::consts::FRAC_PI_2, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params })[0];
        self.rest(w);
        id
    }

    fn rest(&mut self, w: &mut World) {
        for _ in 0..60 {
            if !w.vehicles_awake() {
                return;
            }
            self.act(w, Action::Drive { ticks: 8 });
        }
    }

    /// Stands beside the car, by its front.
    fn beside(&mut self, w: &mut World, car: u32) {
        let at = w.find(car).unwrap().transform().local_to_world_point([-1.4, 0.0, -0.3]);
        self.0 = Body::standing(&mut w.combined(), [f64::from(at[0]), f64::from(at[1]) + 1.0, f64::from(at[2])], PERSON).unwrap();
    }

    /// Drives the car `ticks` ticks at `go`, from its seat: how far it went.
    fn drive(&mut self, w: &mut World, car: u32, go: f32, ticks: u32) -> f32 {
        self.beside(w, car);
        self.done(w, Action::Sit { id: car, seat: 0 });
        let from = w.find(car).unwrap().pos;
        for _ in 0..ticks {
            let inputs = Inputs { control: 0, axes: vec![go, 0.0], buttons: 0 };
            assert!(self.act(w, Action::Work { id: car, control: 0, inputs, dt: 1.0 / 60.0 }).is_done());
            self.act(w, Action::Drive { ticks: 1 });
        }
        let to = w.find(car).unwrap().pos;
        for _ in 0..60 {
            let inputs = Inputs { control: 0, axes: vec![0.0, 0.0], buttons: 1 };
            self.act(w, Action::Work { id: car, control: 0, inputs, dt: 1.0 / 60.0 });
            self.act(w, Action::Drive { ticks: 1 });
        }
        self.done(w, Action::Leave);
        self.rest(w);
        ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt()
    }
}

fn started(w: &mut World) -> Player {
    Player(Body::standing(&mut w.combined(), [30.0, 5.0, 48.0], PERSON).unwrap())
}

/// What it weighs with all that is fastened to it.
fn weight(w: &World, id: u32) -> f32 {
    w.carry_physics(id).unwrap().world_mass_kg
}

#[test]
fn an_engine_is_taken_out_of_a_car_and_another_authors_put_in() {
    let mut w = garden();
    let log = root().join("engine.jsonl");
    w.set_log(Some(ActionLog::create(&log).unwrap()));
    let start = w.to_save();
    let mut ann = started(&mut w);
    let car = ann.place(&mut w, MOTOR_CAR, [28.0, 0.5, 46.0], vec![]);
    let engine = w.pieces_of(car)[0].1;
    let (all, own) = (weight(&w, car), w.physics_of(engine).unwrap().world_mass_kg);
    // Each is called what it is, though both are of one module.
    assert_eq!((w.element_name(car).as_str(), w.element_name(engine).as_str()), ("Motor Car", "Car Engine"));
    let (full, most) = w.fuel(engine).unwrap();
    assert_eq!((full, most), (32_000_000, 64_000_000));

    // It drives by its engine, which burns what it holds.
    assert!(ann.drive(&mut w, car, 1.0, 120) > 2.0);
    let burnt = full - w.fuel(engine).unwrap().0;
    assert_eq!(burnt, 120 * 1200, "18 kW at a quarter, two seconds");
    ann.done(&mut w, Action::Grab { id: engine });
    assert_eq!(w.pieces_of(car), []);

    // Out of it, the engine's weight and what it holds are the engine's alone.
    let bare = weight(&w, car);
    assert!((bare + own - all).abs() < 1e-3 * all, "{bare} + {own} kg was {all} kg");
    let at = w.find(car).unwrap().pos;
    ann.done(&mut w, Action::Drop { pos: [at[0], 0.0, at[2] + 3.0], rot: [0.0, 0.0, 0.0, 1.0] });
    assert_eq!(w.fuel(engine).unwrap().0, full - burnt);
    assert!(ann.drive(&mut w, car, 1.0, 90) < 0.05, "nothing drives it");

    // One for a bed of another make does not go in, and nothing has changed.
    let other = ann.place(&mut w, LITTLE, [at[0] - 1.0, 0.0, at[2] + 3.0], vec![1.0]);
    let little = ann.place(&mut w, LITTLE, [at[0] + 1.0, 0.0, at[2] + 3.0], vec![]);
    ann.beside(&mut w, car);
    ann.done(&mut w, Action::Grab { id: other });
    assert!(w.socket_for(other, car).unwrap_err().contains("engine-bed/2"));
    let before = w.hash();
    ann.denied(&mut w, Action::Fit { piece: other, host: car, socket: 1, plug: 7 });
    assert_eq!(w.hash(), before);
    ann.done(&mut w, Action::Drop { pos: [at[0] - 1.0, 0.0, at[2] + 3.0], rot: [0.0, 0.0, 0.0, 1.0] });

    // The other author's does, and drives it, as strong as it is.
    ann.beside(&mut w, car);
    ann.done(&mut w, Action::Grab { id: little });
    let (socket, plug) = w.socket_for(little, car).unwrap();
    ann.done(&mut w, Action::Fit { piece: little, host: car, socket, plug });
    assert_eq!(w.pieces_of(car), [(1, little)]);
    let with = weight(&w, car);
    assert!((with - bare - w.physics_of(little).unwrap().world_mass_kg).abs() < 1e-3 * with);
    // Full already, the old one does not go in as well.
    assert!(w.socket_for(engine, car).unwrap_err().contains("already"));
    assert!(ann.drive(&mut w, car, 1.0, 120) > 1.0);
    assert_eq!(w.fuel(little).unwrap().0, 3_000_000 - 120 * 400);
    assert_eq!(w.fuel(engine).unwrap().0, full - burnt, "the one on the lawn burns nothing");

    // Kept, and the same again from the log.
    let saved = w.to_save().to_text();
    assert_eq!(open(WorldSave::from_text(&saved).unwrap()).to_save().to_text(), saved);
    w.set_log(None);
    let mut again = open(start);
    replay(&mut again, &ActionLog::read(&log).unwrap()).unwrap();
    assert_eq!(again.to_save().to_text(), saved);
}

#[test]
fn a_car_stops_when_nothing_is_left_to_burn_and_goes_on_with_wood_put_in() {
    let mut w = garden();
    let mut ann = started(&mut w);
    let car = ann.place(&mut w, MOTOR_CAR, [28.0, 0.5, 46.0], vec![]);
    let little = ann.place(&mut w, LITTLE, [28.0, 0.0, 49.0], vec![]);
    let engine = w.pieces_of(car)[0].1;
    ann.beside(&mut w, car);
    ann.done(&mut w, Action::Grab { id: engine });
    ann.done(&mut w, Action::Drop { pos: [31.0, 0.0, 49.0], rot: [0.0, 0.0, 0.0, 1.0] });
    ann.done(&mut w, Action::Grab { id: little });
    ann.beside(&mut w, car);
    ann.done(&mut w, Action::Fit { piece: little, host: car, socket: 1, plug: 7 });
    // Backwards and forwards until it is empty: exactly what it held is burnt.
    for k in 0..200 {
        if w.fuel(little).unwrap().0 == 0 {
            break;
        }
        ann.drive(&mut w, car, if k % 2 == 0 { 1.0 } else { -1.0 }, 150);
    }
    assert_eq!(w.fuel(little).unwrap().0, 0);
    // It has burnt all it held: worked or not, it only rolls as the ground lets it (here it stands on a rise).
    let ways = [0.0, 1.0, -1.0].map(|go| {
        let kept = w.state();
        ann.drive(&mut w, car, go, 90);
        let to = w.find(car).unwrap().transform();
        w.restore(&kept).unwrap();
        (to.pos, to.rot)
    });
    assert!(ways[1] == ways[0] && ways[2] == ways[0], "nothing drives it: {ways:?}");

    // Wood from the pack; none there, none goes in.
    ann.done(&mut w, Action::SetMode { mode: WorldMode::World });
    ann.beside(&mut w, car);
    assert!(ann.denied(&mut w, Action::Fuel { id: little, kg: 0.25 }).contains("no wood"));
    assert!(ann.denied(&mut w, Action::Fuel { id: car, kg: 0.25 }).contains("burns nothing"));
    ann.done(&mut w, Action::SetMode { mode: WorldMode::Workshop });
    ann.done(&mut w, Action::Fuel { id: little, kg: 0.25 });
    assert_eq!(w.fuel(little).unwrap().0, 4_000_000);
    assert_eq!(w.inventory("ann").get(Material::Wood), 0.0);
    assert!(ann.drive(&mut w, car, 1.0, 120) > 1.0);
}

#[test]
fn a_car_of_one_piece_is_refined_where_it_stands() {
    let mut w = garden();
    let mut ann = started(&mut w);
    let car = ann.place(&mut w, CAR, [28.0, 0.5, 46.0], vec![]);
    let at = w.find(car).unwrap().transform();
    let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 0.01);
    let actor = Actor { id: "ann", body: &mut ann.0.clone() };
    let says = w.try_upgrade(&actor, Some(car), MOTOR_CAR, &[]).unwrap();
    ann.done(&mut w, Action::Upgrade { id: Some(car), module: MOTOR_CAR.into(), from: says.from, to: says.to, params: vec![] });
    assert!(near(w.find(car).unwrap().pos, at.pos), "it stands where it stood, on its springs");
    let engine = w.pieces_of(car)[0].1;
    assert_eq!(w.whole_of(engine), car);
    ann.rest(&mut w);
    assert!(ann.drive(&mut w, car, 1.0, 120) > 2.0);
    // Undone, it is the car it was, and no engine is left over.
    while w.pieces_of(car).len() == 1 {
        assert!(ann.act(&mut w, Action::Undo).is_done());
    }
    assert!(w.find(engine).is_none());
    assert_eq!(w.find(car).unwrap().module, CAR);
}
