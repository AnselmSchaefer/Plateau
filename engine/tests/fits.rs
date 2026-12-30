//! Whether a thing fits is asked of it as it will be, where it will be, before anything changes
//! (docs/HAND_FINDINGS.md, R3): of a body that changes size or becomes a character, and of a thing
//! set down. There is a place for it, near by and the way there free, or nothing changes.

use std::path::PathBuf;

use plateau_engine::body::{Body, CHANGE_SECONDS, Intent};
use plateau_engine::compose::{PlacementTransform, quat_rotate};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::revision::GROUND;
use plateau_engine::{Limits, Material, SIZES, laws};

const TINY: f32 = SIZES[0].1;
const PERSON: f32 = SIZES[1].1;
const LANTERN: &str = "elements/modules/lantern.wasm";
const LOG: &str = "elements/modules/log.wasm";
const UPRIGHT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A lawn, and who is on it.
struct Lawn {
    world: World,
    body: Body,
}

impl Lawn {
    fn new() -> Lawn {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let mut save = WorldSave::new("Lawn", 1, vec![]);
        save.tiles = vec![SavedTile { at: [0, 0], module: GROUND.into(), seed: 1 }];
        let mut world = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
        let body = Body::standing(&mut world.combined(), [32.0, 60.0, 44.0], PERSON).unwrap();
        Lawn { world, body }
    }

    fn y(&mut self, x: f32, z: f32) -> f32 {
        self.world.ground_height(x, z).unwrap()
    }

    fn act(&mut self, action: Action) -> Outcome {
        self.world.apply_settled(Actor { id: "ann", body: &mut self.body }, action)
    }

    fn done(&mut self, action: Action) -> Vec<u32> {
        match self.act(action.clone()) {
            Outcome::Done(s) => s.added,
            other => panic!("{action:?}: {other:?}"),
        }
    }

    /// A box of `of` put in, or taken out (`None`), from `lo` to `hi`.
    fn hew(&mut self, of: Option<Material>, lo: [f32; 3], hi: [f32; 3]) {
        let (at, half) = ([0, 1, 2].map(|a| 0.5 * (lo[a] + hi[a])), [0, 1, 2].map(|a| 0.5 * (hi[a] - lo[a])));
        let shape = Shape::Box { half, round: 0.0 };
        let edit = of.map_or_else(|| Edit::carve(shape, at, 0.0, None, PERSON), |of| Edit::add(shape, at, 0.0, of, PERSON));
        self.done(Action::Sculpt { edit, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    }

    fn place(&mut self, module: &str, pos: [f32; 3], scale: f32) -> Option<u32> {
        let place = Action::Place { module: module.into(), pos, yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(5), params: vec![] };
        self.act(place).is_done().then(|| self.world.placed.last().unwrap().id)
    }

    /// A body `size` tall dropped at `at`, standing there.
    fn stand(&mut self, at: [f32; 3], size: f32) -> Body {
        let mut body = Body::standing(&mut self.world.combined(), at.map(f64::from), size).unwrap();
        self.wait(&mut body, 0.2);
        body
    }

    fn wait(&mut self, body: &mut Body, seconds: f32) {
        for _ in 0..(seconds * 120.0) as usize {
            body.step(&mut self.world.combined(), Intent::default(), 1.0 / 120.0).unwrap();
        }
    }

    /// `body` asked to be `size` tall, and waited for: it is that now, or as it was, and in nothing.
    fn resize(&mut self, body: &mut Body, size: f32) -> bool {
        let was = body.clone();
        let may = body.grow_to(&mut self.world.combined(), size).unwrap();
        self.wait(body, CHANGE_SECONDS + 0.1);
        assert!(body.change.is_none());
        assert_eq!(body.size, if may { size } else { was.size }, "from {} to {size} at {:?}", was.size, was.feet);
        assert_eq!(body.blocked, !may);
        if !may {
            let off = (0..3).map(|a| (body.feet[a] - was.feet[a]).abs()).fold(0.0, f64::max);
            assert!(off < 0.02 * f64::from(was.size), "it is carried nowhere for nothing: {:?} to {:?}", was.feet, body.feet);
        }
        if size > was.size {
            let clear = laws::body_clear(&mut self.world.combined(), body).unwrap();
            assert!(clear.is_ok(), "{clear:?}: from {was:?} to {body:?}");
        }
        may
    }
}

/// G54: in a gap 10 cm wide, 27 cm deep and open above, a tiny asked to be a person and became
/// 39.6 cm tall: a person has room over the gap, and what is between has none in it.
#[test]
fn a_tiny_in_an_open_gap_grows_all_the_way_and_under_a_lid_not_at_all() {
    let mut l = Lawn::new();
    let y = l.y(32.0, 32.0);
    l.hew(None, [31.0, y - 0.27, 31.95], [33.0, y + 0.5, 32.05]);
    let mut tiny = l.stand([32.0, y - 0.2, 32.0], TINY);
    assert!(tiny.feet[1] < f64::from(y) - 0.25, "{:?}", tiny.feet);
    assert!(l.resize(&mut tiny, PERSON));
    assert!((tiny.feet[1] - f64::from(y)).abs() < 0.05, "stands over it: {:?}", tiny.feet);
    assert!(l.resize(&mut tiny, TINY));

    // A lid over it, thin enough to be stepped onto: under it there is no room, and none through it.
    let mut tiny = l.stand([32.0, y - 0.2, 32.0], TINY);
    l.hew(Some(Material::Stone), [30.5, y - 0.01, 31.0], [33.5, y + 0.05, 33.0]);
    assert!(!l.resize(&mut tiny, PERSON));
    assert_eq!(tiny.size, TINY);
    assert!(l.resize(&mut tiny, 0.1), "but a smaller size has room under it");
}

/// Under a table a person has no room, but beside it: the tiny is taken there, along the ground.
#[test]
fn room_is_looked_for_a_little_aside_and_no_farther() {
    let mut l = Lawn::new();
    let y = l.y(32.0, 32.0);
    l.hew(Some(Material::Stone), [30.0, y + 0.6, 31.0], [32.0, y + 0.7, 33.0]);
    let mut near = l.stand([31.8, y + 0.1, 32.0], TINY);
    assert!(l.resize(&mut near, PERSON));
    assert!(near.feet[0] > 32.1 && near.feet[0] < 32.8, "{:?}", near.feet);
    let mut far = l.stand([31.0, y + 0.1, 32.0], TINY);
    assert!(!l.resize(&mut far, PERSON));
    // A wall between: there is room beyond it, but no way there.
    l.hew(Some(Material::Stone), [31.95, y - 0.2, 30.0], [32.0, y + 0.7, 34.0]);
    let mut near = l.stand([31.8, y + 0.1, 32.0], TINY);
    assert!(!l.resize(&mut near, PERSON));
}

/// Room taken while one grows: it is looked for again, and without any one is as one was.
#[test]
fn who_is_walled_in_while_growing_is_again_as_they_were() {
    let mut l = Lawn::new();
    let y = l.y(32.0, 32.0);
    let mut tiny = l.stand([32.0, y + 0.1, 32.0], TINY);
    assert!(tiny.grow_to(&mut l.world.combined(), PERSON).unwrap());
    l.wait(&mut tiny, 0.3 * CHANGE_SECONDS);
    let between = tiny.size;
    assert!(between > TINY && between < 0.4, "{between}");
    l.hew(Some(Material::Stone), [28.0, y + 0.5, 28.0], [36.0, y + 1.0, 36.0]);
    l.wait(&mut tiny, CHANGE_SECONDS);
    assert!(tiny.blocked && tiny.change.is_none());
    assert_eq!(tiny.size, TINY);
}

/// The law (R3): wherever one asks for whatever size, one has it whole, in nothing solid, or keeps
/// the one one had. Over a lawn with walls, gaps, lids and hollows, and every size on the ladder.
#[test]
fn a_change_of_size_is_all_or_nothing_everywhere() {
    let mut l = Lawn::new();
    let y = l.y(32.0, 32.0);
    let mut roll = 7u64;
    let mut next = |least: f32, most: f32| {
        roll = roll.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        least + (most - least) * ((roll >> 40) as f32 / (1u64 << 24) as f32)
    };
    // A rock to the west, hollow in many places, some of them open above.
    l.hew(Some(Material::Stone), [22.0, y - 1.5, 29.0], [27.0, y + 1.5, 35.0]);
    let mut hollows = Vec::new();
    for k in 0..40 {
        let at = [next(22.6, 26.4), y + next(-0.5, 0.9), next(29.6, 34.4)];
        let half = [next(0.03, 0.4), next(0.03, 0.5), next(0.03, 0.4)];
        let top = if k % 4 == 0 { y + 2.0 } else { at[1] + half[1] };
        l.hew(None, [at[0] - half[0], at[1] - half[1], at[2] - half[2]], [at[0] + half[0], top, at[2] + half[2]]);
        hollows.push(at);
    }
    for k in 0..24 {
        let (x, z, wide) = (next(29.0, 35.0), next(29.0, 35.0), next(0.05, 1.2));
        match k % 3 {
            0 => l.hew(None, [x, y - next(0.05, 0.8), z], [x + wide, y + 0.4, z + next(0.05, 0.6)]),
            1 => l.hew(Some(Material::Stone), [x, y - 0.1, z], [x + 0.1, y + next(0.1, 1.5), z + wide]),
            _ => {
                let under = y + next(0.03, 1.2);
                l.hew(Some(Material::Stone), [x, under, z], [x + wide, under + 0.08, z + wide]);
            }
        }
    }
    let (mut grown, mut kept) = (0, 0);
    for k in 0..160 {
        let from = laws::LADDER[k / 2 % 4];
        let at = if k % 2 == 0 { [next(29.0, 36.0), y + next(-0.7, 1.4), next(29.0, 36.0)] } else { hollows[k / 2 % hollows.len()] };
        let mut body = l.stand(at, from);
        if laws::body_clear(&mut l.world.combined(), &body).unwrap().is_err() {
            continue; // Dropped inside something.
        }
        for to in laws::LADDER.into_iter().filter(|to| *to > from) {
            let mut body = body.clone();
            if l.resize(&mut body, to) { grown += 1 } else { kept += 1 }
        }
        assert!(l.resize(&mut body, TINY), "smaller is always possible");
    }
    assert!(grown > 100 && kept > 20, "{grown} grown, {kept} not");
}

/// Becoming a character is the same question: over the gap there is room, under the lid none.
#[test]
fn becoming_a_character_asks_the_same() {
    let becoming = Action::Become { module: "characters/modules/plain-person.wasm".into(), params: vec![], seed: None };
    let mut l = Lawn::new();
    let y = l.y(32.0, 32.0);
    l.hew(None, [31.0, y - 0.27, 31.95], [33.0, y + 0.5, 32.05]);
    l.body = l.stand([32.0, y - 0.2, 32.0], TINY);
    let below = l.body.feet;
    l.done(becoming.clone());
    assert!(l.body.size > 1.0 && l.body.feet[1] > below[1] + 0.2, "{:?}", l.body);
    laws::body_clear(&mut l.world.combined(), &l.body).unwrap().unwrap();
    l.body = l.stand([32.0, y - 0.2, 32.0], TINY);
    let mut l2 = Lawn::new();
    l2.hew(None, [31.0, y - 0.27, 31.95], [33.0, y + 0.5, 32.05]);
    l2.body = l2.stand([32.0, y - 0.2, 32.0], TINY);
    l2.hew(Some(Material::Stone), [30.5, y - 0.01, 31.0], [33.5, y + 0.05, 33.0]);
    let before = l2.body.clone();
    assert!(matches!(l2.act(becoming), Outcome::Denied(why) if why.starts_with("not enough room to become")));
    assert_eq!(l2.body, before);
}

/// A room in stone, `high` high, its floor on the lawn, about (32, 32) and open to the south.
fn room(l: &mut Lawn, high: f32) -> f32 {
    let y = l.y(32.0, 32.0);
    l.hew(Some(Material::Stone), [29.0, y - 0.5, 29.0], [35.0, y + high + 3.0, 35.0]);
    l.hew(None, [30.0, y, 30.0], [34.0, y + high, 35.5]);
    y
}

/// G56: a lamp 1.02 m tall set down on a shelf 94 cm under the ceiling was put 1.2 m above the
/// ceiling, inside the rock. It stays in the hand, and one is told what is wrong.
#[test]
fn what_is_too_tall_for_a_place_stays_in_the_hand() {
    let mut l = Lawn::new();
    let y = room(&mut l, 0.94);
    let lamp = l.place(LANTERN, [32.0, y, 40.0], 0.45).unwrap();
    l.done(Action::Grab { id: lamp });
    let on = PlacementTransform::with_rot([32.0, y + 0.02, 32.0], UPRIGHT, 0.45);
    let why = l.world.place_to_set_down(lamp, on).unwrap_err();
    assert!(why.starts_with("no room for Post Lantern there: 94.0 cm high, it needs 1.0"), "{why}");
    let before = l.world.to_save();
    assert_eq!(l.act(Action::Drop { pos: on.pos, rot: on.rot }), Outcome::Denied(why));
    assert_eq!(l.world.held_by("ann").map(|h| h.id), Some(lamp));
    assert_eq!(l.world.to_save(), before);
    // Laid on its side it fits, and it goes where the window was told it would.
    let side = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
    let lying = PlacementTransform::with_rot([32.5, y + 0.2, 32.0], side, 0.45);
    assert!(l.world.place_to_set_down(lamp, lying).is_ok());
    l.done(Action::Drop { pos: lying.pos, rot: lying.rot });
    assert!(l.world.held_by("ann").is_none());
    assert!(l.world.find(lamp).unwrap().pos[1] < y + 0.9);
}

/// A log whose end is held 7 cm in a wall comes out beside it (played by hand, 2026-11-28), not up on it.
#[test]
fn a_log_held_into_a_wall_is_set_down_beside_it() {
    let mut l = Lawn::new();
    let y = l.y(32.0, 32.0) + 0.5;
    l.hew(Some(Material::Stone), [28.0, y - 1.5, 28.0], [36.0, y, 38.0]);
    let log = l.place(LOG, [32.0, y + 0.3, 36.0], 0.5).unwrap();
    let boxed = |l: &World| {
        let (tf, scene) = (l.find(log).unwrap().transform(), l.runtime.local_scene_of(log).unwrap());
        let ends = scene.instances.iter().filter(|i| i.solid).flat_map(|i| scene.meshes[i.mesh as usize].vertices.iter().map(move |v| {
            let p = quat_rotate(i.rot, [0, 1, 2].map(|a| v.pos[a] * i.scale[a]));
            [0, 1, 2].map(|a| p[a] + i.pos[a])
        }));
        ends.map(|p| tf.local_to_world_point(p)).fold([f32::INFINITY, f32::NEG_INFINITY], |[a, b], p| [a.min(p[0]), b.max(p[0])])
    };
    let at = l.world.find(log).unwrap().transform();
    let [_, east] = boxed(&l.world);
    l.hew(Some(Material::Stone), [east - 0.07, y - 0.5, 28.0], [east + 0.5, y + 2.5, 34.0]);
    l.done(Action::Grab { id: log });
    let there = l.world.place_to_set_down(log, PlacementTransform { pos: [at.pos[0], at.pos[1] + 0.02, 32.0], ..at }).unwrap();
    assert!((there.pos[0] - at.pos[0] + 0.07).abs() < 0.03, "moved from {} to {}", at.pos[0], there.pos[0]);
    assert!((there.pos[1] - at.pos[1]).abs() < 0.1 && (there.pos[2] - 32.0).abs() < 0.01, "{there:?}");
}

/// The law (R3), over every element that can be carried: set down at many places in a room, it is
/// about where it was asked for and in nothing, or still in the hand and nothing has changed.
#[test]
fn everything_carried_is_set_down_whole_or_kept_in_the_hand() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
    let mut modules: Vec<String> = std::fs::read_dir(root.join("elements/modules")).unwrap().map(|f| format!("elements/modules/{}", f.unwrap().file_name().to_string_lossy())).collect();
    modules.sort();
    let (mut set, mut kept, mut carried) = (0, 0, 0);
    for module in modules {
        let mut l = Lawn::new();
        let y = room(&mut l, 1.0);
        l.hew(Some(Material::Stone), [30.0, y + 0.45, 30.0], [31.0, y + 0.55, 34.0]);
        let Some(id) = l.place(&module, [32.0, y + 0.05, 42.0], 0.4) else { continue };
        if !l.act(Action::Grab { id }).is_done() {
            continue;
        }
        carried += 1;
        for k in 0..12 {
            let (i, j) = ((k % 4) as f32, (k / 4) as f32);
            let asked = [30.1 + 1.25 * i, y + [0.0, 0.03, 0.56][k % 3], 30.1 + 1.9 * j];
            let before = l.world.to_save();
            let (name, span) = (l.world.element_name(id), l.world.physics_of(id).unwrap().world_span);
            let scale = l.world.find(id).unwrap().scale;
            let told = l.world.place_to_set_down(id, PlacementTransform::with_rot(asked, UPRIGHT, scale));
            if let Ok(there) = &told {
                // About where it was asked for, and in nothing: asked for there, it is moved no more.
                let off = [0, 1, 2].map(|a| there.pos[a] - asked[a]);
                assert!((0.0..=span).contains(&off[1]) && off[0].hypot(off[2]) <= 0.51 * span, "{name}, asked for at {asked:?}, is put at {there:?}");
                assert_eq!(l.world.place_to_set_down(id, *there).as_ref(), Ok(there), "{name}, asked for at {asked:?}");
            }
            match l.act(Action::Drop { pos: asked, rot: UPRIGHT }) {
                Outcome::Done(_) => {
                    set += 1;
                    assert!(told.is_ok());
                    let now = l.world.find(id).unwrap().transform();
                    assert!(now.pos[1] < y + 1.0, "{name}, asked for at {asked:?}, went through the ceiling: {now:?}");
                    if !l.act(Action::Grab { id }).is_done() {
                        break;
                    }
                }
                Outcome::Denied(why) => {
                    kept += 1;
                    assert_eq!(told, Err(why));
                    assert_eq!(l.world.held_by("ann").map(|h| h.id), Some(id));
                    assert_eq!(l.world.to_save(), before);
                }
                other => panic!("{other:?}"),
            }
        }
    }
    assert!(carried >= 8 && set > 30 && kept > 5, "{carried} carried, {set} set down, {kept} kept");
}

/// What is newly placed is asked the same (G88: an oak could be placed with its trunk in a wall): every element
/// that is rooted, its trunk in a block's side, is refused in the same words, and nothing has changed. Beside
/// the block its leaves may touch that.
#[test]
fn no_trunk_is_placed_in_a_wall() {
    let mut l = Lawn::new();
    let y = l.y(32.0, 32.0);
    l.hew(Some(Material::Stone), [28.0, y - 1.0, 28.0], [32.0, y + 2.5, 36.0]);
    let (mut trees, mut leaves) = (0, 0);
    for el in l.world.catalog.discover().into_iter().filter(|e| e.rooted && !e.is_sdf()) {
        let from = l.world.state();
        // Clear of it on the lawn, on it, in its side, and wholly in it.
        let Some(id) = l.place(&el.module, [40.0, y, 32.0], 1.0) else { continue };
        let phys = l.world.physics_of(id).unwrap();
        let wide = (phys.local_hi[0] - phys.local_lo[0]).max(phys.local_hi[2] - phys.local_lo[2]);
        trees += 1;
        l.world.restore(&from).unwrap();
        for x in [32.0, 31.0] {
            let before = l.world.to_save();
            let place = Action::Place { module: el.module.clone(), pos: [x, y, 32.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] };
            match l.act(place) {
                Outcome::Denied(why) => assert!(why.starts_with(&format!("no room for {} there: ", el.name)), "{why}"),
                other => panic!("{} at {x}: {other:?}", el.name),
            }
            assert_eq!(l.world.to_save(), before);
        }
        // As near as its wood allows, its leaves in the wall.
        let near = (0..200).map(|k| 32.0 + 0.02 * k as f32).find(|&x| l.place(&el.module, [x, y, 32.0], 1.0).is_some()).unwrap();
        assert!(near - 32.0 < 0.6 * wide + 0.05, "{}: {near}, {wide} wide", el.name);
        let reaches = el.preview_scene.instances.iter().filter(|i| !i.solid).flat_map(|i| el.preview_scene.meshes[i.mesh as usize].vertices.iter().map(move |v| plateau_engine::scene::instance_local_to_world(v.pos, i)));
        leaves += usize::from(reaches.map(|p| near + p[0]).fold(f32::INFINITY, f32::min) < 31.95);
        l.world.restore(&from).unwrap();
    }
    assert!(trees > 3 && leaves > 0, "{trees} trees, {leaves} with leaves in the wall");
}
