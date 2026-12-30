//! What the window asks of the world as one plays: what `F` uses and what it says when it uses nothing,
//! which seat `C` means, and where what bobs is shown. Each does what a tester did (docs/HAND_FINDINGS.md).
use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, Actor, Gaze, Outcome, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::{Limits, Material, PlayerState, SIZES};

const PERSON: f32 = SIZES[1].1;
const TINY: f32 = SIZES[0].1;

fn garden() -> World {
    let mut save = WorldSave::new("Garden", 7, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn stand(world: &mut World, x: f64, z: f64, size: f32) -> Body {
    Body::standing(&mut world.combined(), [x, 20.0, z], size).unwrap()
}

fn done(world: &mut World, body: &mut Body, action: Action) -> Vec<u32> {
    match world.apply_settled(Actor { id: "ann", body }, action) {
        Outcome::Done(s) => s.added,
        other => panic!("{other:?}"),
    }
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], scale: f32) -> u32 {
    let action = Action::Place { module: format!("elements/modules/{module}.wasm"), pos, yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(1), params: vec![] };
    done(world, body, action)[0]
}

/// `F`, looking from `body`'s eyes at `at`, as the window does it: what is used, and what is said.
fn use_at(world: &mut World, body: &mut Body, at: [f32; 3]) -> ((u32, u32), String) {
    let eye = body.eye();
    let d = [0, 1, 2].map(|k| at[k] - eye[k] as f32);
    let far = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let look = d.map(|c| c / far);
    let hit = world.would_use(eye, look, body.size);
    let ps = PlayerState { feet: body.feet.map(|c| c as f32), eye: eye.map(|c| c as f32), look, velocity: [0.0; 3], size: body.size, grounded: true, holding_use: true, target: hit.1, aim: at, spin: [0.0; 3] };
    let said: Vec<String> = world.interact(Actor { id: "ann", body: &mut *body }, &ps, hit.0, hit.1).into_iter().filter_map(|a| a.said).collect();
    // In a shared world the same press is told as the same words.
    let told = world.apply(Actor { id: "ann", body }, Action::Press { gaze: Gaze { look, aim: at, hit, using: true } });
    assert!(!matches!(told, Outcome::Unchanged(ref why) if why.is_empty()), "{told:?}");
    (hit, said.join("; "))
}

/// G47: a lamp takes `F` on its post as on its switch; sawn in two, it says why it cannot shine; and
/// `F` at nothing says that there is nothing.
#[test]
fn a_press_is_always_answered() {
    let mut world = garden();
    let mut body = stand(&mut world, 38.0, 45.2, PERSON);
    let lamp = place(&mut world, &mut body, "lamp", [38.0, 0.0, 44.0], 1.0);
    let tf = world.find(lamp).unwrap().transform();
    let part = |world: &World, id: u32| {
        let i = world.scene.dynamic[&(id, 1)].clone();
        [0, 1, 2].map(|k| 0.5 * (i.world_lo[k] + i.world_hi[k]))
    };
    let switch = part(&world, lamp);
    let (hit, said) = use_at(&mut world, &mut body, switch);
    assert_eq!(hit, (lamp, 1));
    assert!(said.contains(" off, ") || said.contains(" on, "), "{said}");
    // 9 cm beneath the switch, on the post: four times of five the tester aimed there.
    let post = tf.local_to_world_point([0.0, tf.world_to_local_point(switch)[1] - 0.09, 0.0]);
    let (hit, said) = use_at(&mut world, &mut body, post);
    assert_eq!(hit, (lamp, 1), "the post is the lamp's");
    assert!(said.contains(" off, ") || said.contains(" on, "), "{said}");

    // Sawn between switch and bulb, the part with the energy says what it is.
    let hit = [post[0], switch[1] + 0.12, post[2]];
    let pieces = done(&mut world, &mut body, Action::Cut { id: lamp, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) });
    let base = *pieces.iter().find(|&&id| world.scene.dynamic.contains_key(&(id, 1))).expect("the switch is on one of them");
    let at = part(&world, base);
    let said = use_at(&mut world, &mut body, at).1;
    assert!(said.contains("is a powered base now: it can no longer be used"), "{said}");
    // And at nothing.
    let said = use_at(&mut world, &mut body, [38.0, 0.0, 60.0]).1;
    assert_eq!(said, "there is nothing here to use");
}

/// G14: `C` means the seat aimed at, or one before one, never the one 1.6 m behind.
#[test]
fn the_seat_meant_is_aimed_at_or_before_one() {
    let mut world = garden();
    let mut body = stand(&mut world, 38.0, 48.0, PERSON);
    let left = place(&mut world, &mut body, "bench", [36.6, 0.0, 46.6], 1.0);
    let right = place(&mut world, &mut body, "bench", [38.25, 0.0, 46.6], 1.0);
    let feet = body.feet;
    let ids = |look: [f32; 3], aimed: Option<u32>| world.seats_meant(feet, look, aimed, 2.4, 0.6 * PERSON).iter().map(|s| s.0).collect::<Vec<_>>();
    let ahead = [0.0, 0.0, -1.0];
    assert_eq!(ids(ahead, None)[0], right, "the nearest before one");
    assert_eq!(ids(ahead, Some(left))[0], left, "the one aimed at first, though it is further");
    assert!(ids([0.0, 0.0, 1.0], None).is_empty(), "both are behind: {:?}", world.seats_near(feet, 2.4));
    assert_eq!(ids([0.0, 0.0, 1.0], Some(right))[0], right);
    // One at hand is meant whichever way one looks: one turns round to sit down.
    let at = world.seat_place(right, 0).unwrap().at;
    let close = [f64::from(at[0]), feet[1], f64::from(at[2]) + 0.4];
    assert!(world.seats_meant(close, [0.0, 0.0, 1.0], None, 2.4, 0.6 * PERSON).iter().any(|s| s.0 == right));
}

/// G4: who stands on what bobs is carried with it by just as far as it is shown moved, so nothing drawn
/// where `bobbed` says needs to be moved again.
#[test]
fn a_tiny_on_a_bobbing_log_goes_as_far_as_the_log() {
    let mut world = garden();
    let mut body = stand(&mut world, 24.0, 44.0, PERSON);
    let log = place(&mut world, &mut body, "log", [24.0, 0.2, 36.0], 1.0);
    for _ in 0..240 {
        world.animate(1.0 / 60.0, &mut body);
    }
    let rest = world.find(log).unwrap().transform();
    let mut tiny = Body::standing(&mut world.combined(), [f64::from(rest.pos[0]), 5.0, f64::from(rest.pos[2])], TINY).unwrap();
    let (feet, was) = (tiny.feet[1], world.bobbed(log).unwrap());
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for _ in 0..240 {
        world.animate(1.0 / 60.0, &mut tiny);
        let up = f64::from(world.bobbed(log).unwrap().pos[1] - was.pos[1]);
        assert!((tiny.feet[1] - feet - up).abs() < 1e-4, "the log {up}, the tiny {}", tiny.feet[1] - feet);
        (lo, hi) = (lo.min(up), hi.max(up));
    }
    assert!(hi - lo > 0.004, "it bobs: {lo} to {hi}");
    assert_eq!(world.find(log).unwrap().transform(), rest, "and rests where it did");
}
