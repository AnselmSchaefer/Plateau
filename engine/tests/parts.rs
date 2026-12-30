//! What is fastened to what (`docs/FIX_PLAN.md`, group 3; the findings by their numbers in
//! `docs/HAND_FINDINGS.md`, R1): a saw takes off the limb it is held to, what is fastened goes with the
//! piece it is fastened to, what moves keeps a solid of its own however it is carved, and what hangs
//! hangs down. Each test does what the tester did.

use std::path::PathBuf;
use std::sync::Arc;

use plateau_engine::body::Body;
use plateau_engine::compose::{CompiledElement, PlacementTransform};
use plateau_engine::cut::{ClipPlane, clip_scene};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::hanging;
use plateau_engine::live::{Action, Actor, Footing, Outcome, SculptTarget, Summary, World};
use plateau_engine::mesh_sdf::MeshSdf;
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::scene::instance_local_to_world;
use plateau_engine::{Limits, Material, PlayerState, Scene};

const PERSON: f32 = 1.7;

fn open() -> World {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn act(world: &mut World, body: &mut Body, action: Action) -> Outcome {
    world.apply_settled(Actor { id: "local", body }, action)
}

fn done(outcome: Outcome) -> Summary {
    match outcome {
        Outcome::Done(s) => s,
        other => panic!("not done: {other:?}"),
    }
}

/// A `module` (of `seed`) on the lawn, someone beside it.
fn with(module: &str, seed: u64, scale: f32) -> (World, Body, u32) {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let place = Action::Place { module: module.into(), pos: [42.0, lawn, 44.0], yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(seed), params: Vec::new() };
    let id = done(act(&mut world, &mut body, place)).added[0];
    (world, body, id)
}

/// Where someone standing round about `id` sees wood of it `out` and more from its stem, and which way
/// they look: as the window aims, by a ray from the eye.
fn boughs(world: &World, id: u32, out: f32) -> Vec<([f32; 3], [f32; 3])> {
    let tf = world.find(id).unwrap().transform();
    let mut seen: Vec<([f32; 3], [f32; 3])> = Vec::new();
    for k in 0..16 {
        let a = k as f32 * std::f32::consts::TAU / 16.0;
        let eye = [tf.pos[0] + 3.0 * a.cos(), tf.pos[1] + 1.6, tf.pos[2] + 3.0 * a.sin()];
        for (aside, up) in (-6..=6).flat_map(|i| (0..12).map(move |j| (0.2 * i as f32, 0.12 * j as f32))) {
            let to = [-a.cos() - aside * a.sin(), up, -a.sin() + aside * a.cos()];
            let l = to.iter().map(|c| c * c).sum::<f32>().sqrt();
            let dir = to.map(|c| c / l);
            let Some((hit, t, _, Material::Wood)) = world.scene.raycast_placed_surface_material(eye, dir, 6.0) else { continue };
            let at = [0, 1, 2].map(|i| eye[i] + t * dir[i]);
            let from_stem = ((at[0] - tf.pos[0]).powi(2) + (at[2] - tf.pos[2]).powi(2)).sqrt();
            let new = seen.iter().all(|(p, _)| (0..3).map(|i| (p[i] - at[i]).powi(2)).sum::<f32>() > 0.04);
            if hit == id && from_stem > out && new {
                seen.push((at, dir));
            }
        }
    }
    seen
}

/// `K` on a bough takes that bough off, and the tree stays as it was (G6).
#[test]
fn sawing_a_bough_takes_the_bough_off_and_leaves_the_tree() {
    for (module, scale, out) in [("elements/modules/spreading-oak.wasm", 0.6, 0.4), ("elements/modules/tree.wasm", 1.0, 0.5), ("made/elements/old-willow/element.wasm", 1.0, 1.3)] {
        let (mut world, mut body, tree) = with(module, 7, scale);
        let whole = world.physics_of(tree).unwrap().world_mass_kg;
        let tf = world.find(tree).unwrap().transform();
        let from = world.state();
        let aims = boughs(&world, tree, out);
        assert!(aims.len() >= 8, "{module}: {} boughs in sight", aims.len());
        let (mut wrong, mut down, mut ends, all) = (Vec::new(), 0, 0, aims.len());
        for (hit, dir) in aims {
            world.restore(&from).unwrap();
            let got = act(&mut world, &mut body, Action::Cut { id: tree, hit, dir, tool: Tool::Saw, material: Some(Material::Wood) });
            // A twig's very end, less than the saw can hold.
            if matches!(&got, Outcome::Denied(why) if why.starts_with("too little would come off")) {
                ends += 1;
                continue;
            }
            let Outcome::Done(s) = got else {
                wrong.push(format!("{hit:.2?}: {got:?}"));
                continue;
            };
            let there: Vec<(u32, f32)> = s.added.iter().filter_map(|&id| Some((id, world.physics_of(id)?.world_mass_kg))).collect();
            let [(stays, a), (off, b)] = there[..] else {
                wrong.push(format!("{hit:.2?}: comes to {there:?}"));
                continue;
            };
            let ((stays, a), (off, b)) = if a > b { ((stays, a), (off, b)) } else { ((off, b), (stays, a)) };
            let centre = world.physics_of(off).unwrap().local_center;
            let fell = tf.local_to_world_point(centre)[1] - world.find(off).unwrap().transform().local_to_world_point(centre)[1];
            // The tree has all but the bough, and stands as it stood; the bough fell, or it is caught in
            // the tree's other boughs.
            let right = b > 0.0
                && b < 0.2 * whole
                && (a + b - whole).abs() < 0.02 * whole
                && world.footing(stays) == Some(Footing::Rooted)
                && world.find(stays).unwrap().transform() == tf
                && world.unborne().is_empty();
            if !right {
                wrong.push(format!("{hit:.2?}: {a:.1} kg stay {:?}, {b:.2} kg come off and {fell:.2} m down, of {whole:.1}; unborne {:?}", world.footing(stays), world.unborne()));
            }
            down += usize::from(fell > 0.5 * scale);
        }
        assert!(10 * ends <= all, "{module}: {ends} of {all} aims took off too little");
        assert!(10 * down >= 8 * (all - ends), "{module}: {down} of {all} boughs came down");
        assert!(wrong.is_empty(), "{module}: {wrong:#?}");
    }
}

fn load(module: &str) -> Arc<CompiledElement> {
    let bytes = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join(module)).unwrap();
    CompiledElement::load(module, &bytes, Limits::default()).unwrap()
}

/// Every element there is, carried or made.
fn all() -> Vec<Arc<CompiledElement>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found: Vec<String> = Vec::new();
    for dir in ["elements/modules", "made/elements"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap().flatten() {
            let name = entry.file_name().into_string().unwrap();
            let module = if name.ends_with(".wasm") { format!("{dir}/{name}") } else { format!("{dir}/{name}/element.wasm") };
            if module.ends_with(".wasm") && root.join(&module).is_file() {
                found.push(module);
            }
        }
    }
    found.sort();
    found.iter().map(|m| load(m)).collect()
}

/// Each part of `scene` that is fastened to its body: where, and what it is made of (its corners, in
/// the scene's frame).
type Part = ([f32; 3], Vec<[f32; 3]>);
fn parts(scene: &Scene) -> Vec<Part> {
    let mut out = Vec::new();
    for inst in &scene.instances {
        let mesh = &scene.meshes[inst.mesh as usize];
        for (f, range) in mesh.parts().filter(|(f, _)| f.to == 0) {
            out.push((instance_local_to_world(f.at, inst), mesh.indices[range].iter().map(|&i| instance_local_to_world(mesh.vertices[i as usize].pos, inst)).collect()));
        }
    }
    out
}

fn in_order(mut parts: Vec<Part>) -> Vec<Part> {
    parts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    parts
}

/// Cut anywhere, any way, no element's part is cut in two, lost or doubled: each is whole in the piece
/// that has the point it is fastened at (R1).
#[test]
fn whatever_is_cut_its_parts_stay_whole_with_the_piece_they_are_fastened_to() {
    let (mut asked, mut cut) = (0, 0);
    for element in all() {
        let scene = &element.preview_scene;
        let whole = parts(scene);
        let Some(solid) = MeshSdf::from_solid_scene(scene).filter(|_| !whole.is_empty()) else { continue };
        asked += 1;
        let (lo, hi) = (solid.lo(), solid.hi());
        for normal in [[0.0f32, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.6, 0.8]] {
            let along = |p: [f32; 3]| (0..3).map(|a| normal[a] * p[a]).sum::<f32>();
            for k in 1..12 {
                let offset = along(lo) + (along(hi) - along(lo)) * k as f32 / 12.0;
                let plane = ClipPlane { normal, offset };
                let back = ClipPlane { normal: normal.map(|c| -c), offset: -offset };
                let (above, below) = (parts(&clip_scene(scene, &[plane])), parts(&clip_scene(scene, &[back])));
                assert!(above.iter().all(|(at, _)| along(*at) >= offset - 1e-5), "{}: {normal:?} at {offset}", element.module);
                assert!(below.iter().all(|(at, _)| along(*at) <= offset + 1e-5), "{}: {normal:?} at {offset}", element.module);
                cut += usize::from(!above.is_empty() && !below.is_empty());
                assert_eq!(in_order([above, below].concat()), in_order(whole.clone()), "{}: {normal:?} at {offset}", element.module);
            }
        }
    }
    assert!(asked >= 12 && cut > 300, "{asked} elements, {cut} cuts through their parts");
}

/// The parts of the element `id` as it is shown that are fastened where it has no wood (any more).
fn left_hanging(world: &World, id: u32) -> (usize, usize) {
    let scene = world.runtime.local_scene_of(id).unwrap();
    let pl = world.find(id).unwrap();
    let solid = MeshSdf::from_solid_scene(scene).unwrap();
    let all = parts(scene);
    let bare = all.iter().filter(|(at, _)| {
        let there = solid.sample(*at, f32::INFINITY).unwrap();
        pl.local_edits.iter().fold(there, |a, e| e.apply(*at, a)).distance > 0.02
    });
    (all.len(), bare.count())
}

/// The tester sawed an oak through and a willow at 0.86 m, and what hung below the cut stayed in the
/// air (G7): now none does, however high it is sawn, and none is lost.
#[test]
fn no_leaf_stays_in_the_air_when_its_tree_is_sawn() {
    for (module, scale) in [("elements/modules/tree.wasm", 1.0), ("elements/modules/spreading-oak.wasm", 0.6), ("made/elements/old-willow/element.wasm", 0.5)] {
        let (mut world, mut body, tree) = with(module, 7, scale);
        let (whole, bare) = left_hanging(&world, tree);
        assert!(whole > 5 && bare == 0, "{module}: {bare} of {whole} on no wood as it was made");
        let (from, tf) = (world.state(), world.find(tree).unwrap().transform());
        let mut sawn = 0;
        for k in 0..12 {
            world.restore(&from).unwrap();
            // Along a level ray to the trunk, as one aims.
            let height = 0.3 + 0.17 * k as f32;
            let eye = [tf.pos[0], tf.pos[1] + height, tf.pos[2] + 3.0];
            let Some((_, t, _, _)) = world.scene.raycast_placed_surface_material(eye, [0.0, 0.0, -1.0], 6.0) else { continue };
            let hit = [eye[0], eye[1], eye[2] - t];
            let Outcome::Done(s) = act(&mut world, &mut body, Action::Cut { id: tree, hit, dir: [0.0, 0.0, -1.0], tool: Tool::Saw, material: Some(Material::Wood) }) else { continue };
            sawn += 1;
            let ids: Vec<u32> = world.placed.iter().map(|p| p.id).collect();
            let each: Vec<(usize, usize)> = ids.iter().map(|&id| left_hanging(&world, id)).collect();
            assert!(each.iter().all(|e| e.1 == 0), "{module} at {height:.2} m, {:?}: (parts, on no wood) {each:?}", s.said);
            assert_eq!(each.iter().map(|e| e.0).sum::<usize>(), whole, "{module} at {height:.2} m: {each:?}");
        }
        assert!(sawn >= 6, "{module}: sawn at {sawn} heights");
    }
}

const DOOR: &str = "elements/modules/hobbit-door.wasm";

/// `F` on the element `id` by someone `out` metres before it, and two seconds of the world after.
fn press(world: &mut World, body: &mut Body, id: u32, out: f32) -> Vec<String> {
    let tf = world.find(id).unwrap().transform();
    let at = tf.local_to_world_point([0.0, 0.0, out]);
    body.feet = [f64::from(at[0]), f64::from(at[1]), f64::from(at[2])];
    let ps = PlayerState { feet: at, eye: [at[0], at[1] + 1.5, at[2]], size: PERSON, look: tf.local_to_world_dir([0.0, 0.0, -out.signum()]), aim: tf.pos, holding_use: true, ..Default::default() };
    let said = world.interact(Actor { id: "local", body }, &ps, id, 1).into_iter().filter_map(|a| a.said).collect();
    for _ in 0..120 {
        world.tick(1.0 / 60.0, Actor { id: "local", body }, &PlayerState { holding_use: false, ..ps }, 0, 0);
    }
    said
}

/// How the instance `part` of `id` is turned now, in its element.
fn turned(world: &World, id: u32, part: u32) -> [f32; 4] {
    world.scene.dynamic[&(id, part)].local.rot
}

/// Whether there is wood of `id` at `at`, a point of its instance `part` in that one's own frame,
/// where the part is now: looked for along the part's own thickness.
fn wood_at(world: &World, id: u32, part: u32, at: [f32; 3]) -> bool {

    let now = world.scene.dynamic[&(id, part)].instance;
    let through = plateau_engine::compose::quat_rotate(now.rot, [0.0, 0.0, -1.0]);
    let from = instance_local_to_world([at[0], at[1], at[2] + 0.2], &now);
    world.scene.raycast_placed_surface_material(from, through, 0.4).is_some_and(|(hit, ..)| hit == id)
}

/// The tester carved a door, open, and it was shut and plain from then on, `F` moving its trim alone
/// (G39). A stroke at its frame leaves its leaf be; one through its leaf goes with the leaf; either way
/// it opens and shuts.
#[test]
fn a_carved_door_still_opens_and_shuts_and_its_hole_swings_with_it() {
    let (mut world, mut body, door) = with(DOOR, 7, 1.0);
    let shut = turned(&world, door, 1);
    let tf = world.find(door).unwrap().transform();
    // The leaf's middle and a plank of it to the side, in the leaf's own frame (from its hinge).
    let leaf = world.runtime.local_scene_of(door).unwrap().instances.iter().find(|i| i.id == 1).unwrap().pos;
    let own = |p: [f32; 3]| [0, 1, 2].map(|a| p[a] - leaf[a]);
    let (hole, beside) = (own([0.1, 1.2, 0.0]), own([-0.4, 1.2, 0.0]));
    let trim = |world: &World| {
        let scene = world.runtime.local_scene_of(door).unwrap();
        scene.instances.iter().map(|i| scene.meshes[i.mesh as usize].fastened.iter().filter(|f| f.to == 1).count()).sum::<usize>()
    };
    let all_trim = trim(&world);
    assert!(all_trim > 5 && wood_at(&world, door, 1, hole) && wood_at(&world, door, 1, beside));

    // Open, a stroke at the frame's top.
    press(&mut world, &mut body, door, 2.0);
    let open = turned(&world, door, 1);
    assert_ne!(open, shut);
    let carve = |world: &mut World, body: &mut Body, at: [f32; 3], radius: f32| {
        let edit = Edit::carve(Shape::Sphere { radius }, at, 0.0, None, PERSON);
        done(act(world, body, Action::Sculpt { edit, hit: at, tool: Tool::Saw, target: SculptTarget::Element(door) }))
    };
    carve(&mut world, &mut body, tf.local_to_world_point([0.0, 2.1, 0.0]), 0.12);
    assert_eq!((turned(&world, door, 1), turned(&world, door, 2)), (open, open), "open still, its trim with it");
    assert_eq!(trim(&world), all_trim);
    press(&mut world, &mut body, door, 2.0);
    assert_eq!((turned(&world, door, 1), turned(&world, door, 2)), (shut, shut));

    // Shut, a hole through the leaf: its trim over it is gone, and it opens with it.
    carve(&mut world, &mut body, tf.local_to_world_point([0.1, 1.2, 0.0]), 0.15);
    let left = trim(&world);
    assert!(left < all_trim, "{left} of {all_trim}");
    assert!(!wood_at(&world, door, 1, hole) && wood_at(&world, door, 1, beside));
    press(&mut world, &mut body, door, 2.0);
    assert_eq!((turned(&world, door, 1), turned(&world, door, 2)), (open, open));
    assert!(!wood_at(&world, door, 1, hole) && wood_at(&world, door, 1, beside), "the hole swings with it");

    // Kept, and taken back.
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("carved-door.plateau");
    world.save(&path).unwrap();
    let mut again = World::open(WorldSave::load(&path).unwrap(), None, &world.root.clone(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    assert!(!wood_at(&again, door, 1, hole) && wood_at(&again, door, 1, beside) && trim(&again) == left);
    assert_ne!(press(&mut again, &mut body, door, 2.0), Vec::<String>::new());
    done(act(&mut world, &mut body, Action::Undo));
    assert_eq!((trim(&world), turned(&world, door, 1)), (all_trim, open));
    assert!(wood_at(&world, door, 1, hole));
    press(&mut world, &mut body, door, 2.0);
    assert_eq!((turned(&world, door, 1), turned(&world, door, 2)), (shut, shut));
}

/// Away from who opens it where there is room, else to the side that has it, and through the soil only
/// where neither has (G38, decided 2026-12-27).
#[test]
fn a_door_opens_to_the_side_that_has_room() {
    let site = plateau_engine::site::SiteContext::load(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../made/elements/oak-hollow-door/element.site")).unwrap();
    // Room inwards and outwards; who opens it, before or behind the door; whether it swings inwards.
    for (room, from, inwards) in [([1.9, 1.9], 2.0, true), ([1.9, 1.9], -2.0, false), ([0.6, 1.9], 2.0, false), ([1.9, 0.6], -2.0, true), ([0.6, 0.6], 2.0, true), ([0.6, 0.6], -2.0, false)] {
        let mut params = site.params();
        params[plateau_engine::site::P_SWING..][..2].copy_from_slice(&room);
        let mut world = open();
        let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
        let lawn = world.ground_height(42.0, 44.0).unwrap();
        let place = Action::Place { module: DOOR.into(), pos: [42.0, lawn, 44.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params };
        let door = done(act(&mut world, &mut body, place)).added[0];
        press(&mut world, &mut body, door, from);
        // Hung at the left, its free edge is at +x: where is that now?
        let edge = plateau_engine::compose::quat_rotate(turned(&world, door, 1), [1.0, 0.0, 0.0])[2];
        assert!(edge.abs() > 0.8, "room {room:?}, from {from}: {edge}");
        assert_eq!(edge < 0.0, inwards, "room {room:?}, from {from}: {edge}");
    }
}

/// What hangs points down however its element lies, and lies along the ground where that is nearer than
/// it is long (G44: a felled willow's strands stood out like a comb's teeth), whole and as long as it was.
#[test]
fn what_hangs_hangs_down_however_its_tree_lies() {
    let mut world = open();
    let willow = load("made/elements/old-willow/element.wasm");
    let scene = &willow.preview_scene;
    assert!(hanging::any(scene));
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    for (pitch, roll) in [(0.0, 0.0), (0.4, 0.0), (1.57, 0.0), (0.0, 1.57), (2.4, 0.3), (3.1, 0.0)] {
        for up in [0.6f32, 9.0] {
            let tf = PlacementTransform::from_euler([42.0, lawn + up, 44.0], 0.7, pitch, roll, 0.5);
            let (left, hung) = hanging::taken(scene, PlacementTransform::new([0.0; 3], 0.0, 1.0));
            assert!(hung.len() > 20 && left.meshes.len() > scene.meshes.len());
            let (lo, hi) = hanging::reach(&hung, tf).unwrap();
            let ground = hanging::Ground::under(&mut world.region, lo, hi, PERSON).unwrap();
            // One by one, each from where it hangs.
            for one in &hung {
                let from = tf.local_to_world_point(one.at);
                let made = hanging::shown(std::slice::from_ref(one), PlacementTransform::new([0.0; 3], 0.0, 0.5), None);
                let long = -made.vertices.iter().map(|v| v.pos[1] - 0.5 * one.at[1]).fold(f32::INFINITY, f32::min);
                let mesh = hanging::shown(std::slice::from_ref(one), tf, Some(&ground));
                assert_eq!((mesh.vertices.len(), mesh.indices.len()), (made.vertices.len(), made.indices.len()));
                let at: Vec<[f32; 3]> = mesh.vertices.iter().map(|v| [0, 1, 2].map(|a| v.pos[a] + tf.pos[a])).collect();
                let low = at.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
                // A twig pressed into the ground has its strand lie on that.
                if from[1] > lawn + 0.3 {
                    assert!(at.iter().all(|p| p[1] <= from[1] + 0.1 * long + 0.02), "{pitch} {roll} {up}: none of it is over where it hangs");
                    let there = at.iter().filter_map(|p| world.ground_height(p[0], p[2])).fold(f32::INFINITY, f32::min);
                    assert!(low >= there - 0.05, "{pitch} {roll} {up}: at {low}, the lawn there at {there}");
                }
                // Hanging free (high up: the lawn is not level everywhere), it reaches as far down as it is long.
                if up > 5.0 && from[1] - long > lawn + 1.0 {
                    assert!((from[1] - low - long).abs() < 0.02, "{pitch} {roll} {up}: {} of {long}", from[1] - low);
                }
            }
        }
    }
    // In the hand it is drawn as one mesh, turned with it: down there too.
    let rot = plateau_engine::compose::euler_quat(0.0, 1.57, 0.0);
    let posed = hanging::posed(scene, rot);
    let strands = posed.meshes.last().unwrap();
    let (_, hung) = hanging::taken(scene, PlacementTransform::new([0.0; 3], 0.0, 1.0));
    let highest = hung.iter().map(|h| plateau_engine::compose::quat_rotate(rot, h.at)[1]).fold(f32::NEG_INFINITY, f32::max);
    assert!(strands.vertices.iter().all(|v| plateau_engine::compose::quat_rotate(rot, v.pos)[1] <= highest + 0.2));
}

/// What hangs stiff in itself (a lantern's head) is in nothing under it (G87: laid on a shelf, the lantern's
/// was 18 cm in the stone): it lies on its side by where it hangs from, however its element lies; and high up
/// it hangs free. Every element that has such a part.
#[test]
fn a_stiff_part_that_hangs_lies_on_what_is_under_it() {
    let mut world = open();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let mut heads = 0;
    for el in world.catalog.discover() {
        let made = PlacementTransform::new([0.0; 3], 0.0, 1.0);
        for inst in el.preview_scene.instances.iter().filter(|i| i.id != 0) {
            let mesh = &el.preview_scene.meshes[inst.mesh as usize];
            let Some(head) = hanging::Hung::whole(mesh, inst, made) else { continue };
            heads += 1;
            for (pitch, roll) in [(1.57, 0.0), (-1.57, 0.4), (0.0, 1.57), (0.3, -1.4), (3.1, 0.0)] {
                for (up, scale) in [(0.02f32, 0.5), (0.1, 1.0), (6.0, 1.0)] {
                    let lying = PlacementTransform::from_euler([42.0, 0.0, 44.0], 0.7, pitch, roll, scale);
                    // Its point so far over the lawn.
                    let tf = PlacementTransform { pos: [42.0, lawn + up - lying.local_to_world_point(head.at)[1], 44.0], ..lying };
                    let one = std::slice::from_ref(&head);
                    let (lo, hi) = hanging::reach(one, tf).unwrap();
                    let ground = hanging::Ground::under(&mut world.region, lo, hi, PERSON).unwrap();
                    let (from, free) = (tf.local_to_world_point(head.at), hanging::shown(one, tf, None));
                    let corners: Vec<[f32; 3]> = free.vertices.iter().map(|v| [0, 1, 2].map(|a| v.pos[a] + tf.pos[a] - from[a])).collect();
                    let laid = head.laid(tf, &ground);
                    assert_eq!(laid.is_none(), up > 5.0, "{}: {pitch} {roll}, {up} up", el.name);
                    let Some((turn, lift)) = laid else { continue };
                    let long = corners.iter().map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()).fold(0.0, f32::max);
                    assert!(lift < 0.6 * long, "{}: lifted {lift} of {long}", el.name);
                    for p in corners.iter().map(|&p| plateau_engine::compose::quat_rotate(turn, p)) {
                        let at = [from[0] + p[0], from[1] + p[1] + lift, from[2] + p[2]];
                        let under = world.ground_height(at[0], at[2]).unwrap();
                        assert!(at[1] > under - 0.03 * long, "{}: {pitch} {roll}, {up} up: {} in the ground", el.name, under - at[1]);
                    }
                }
            }
        }
    }
    assert!(heads > 0, "a lantern has one");
}

/// Two pieces a carve parts keep the box of what they were, and the aim took the one whose box it met
/// first: `K` on the standing trunk sawed a twig in the crown (G43).
#[test]
fn of_two_pieces_carved_apart_the_one_aimed_at_is_found() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let grown = Action::Place { module: "elements/modules/growing-oak.wasm".into(), pos: [42.0, lawn, 44.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: vec![2.0] };
    let oak = done(act(&mut world, &mut body, grown)).added[0];
    // Its trunk carved through under the crown.
    let hit = world.find(oak).unwrap().transform().local_to_world_point([0.0, 0.9, 0.0]);
    let edit = Edit::carve(Shape::Box { half: [0.4, 0.1, 0.4], round: 0.0 }, hit, 0.0, None, PERSON);
    done(act(&mut world, &mut body, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Element(oak) }));
    // Seen to fall, till it lies.
    (0..300).for_each(|_| world.tick_falling(1.0 / 30.0, &mut body));
    let pieces: Vec<u32> = world.placed.iter().map(|p| p.id).collect();
    assert!(pieces.len() >= 2, "{pieces:?}");
    // How far a point is from the wood each piece has left.
    let off = |world: &World, id: u32, p: [f32; 3]| {
        let pl = world.find(id).unwrap();
        let q = pl.transform().world_to_local_point(p);
        let made = world.catalog.cached_mesh_sdf_of(pl).unwrap().sample(q, f32::INFINITY).unwrap();
        pl.local_edits.iter().fold(made, |a, e| e.apply(q, a)).distance
    };
    let mut met = std::collections::BTreeMap::new();
    for k in 0..12 {
        let a = k as f32 * std::f32::consts::TAU / 12.0;
        let eye = [42.0 + 3.0 * a.cos(), lawn + 1.6, 44.0 + 3.0 * a.sin()];
        for (aside, up) in (-8..=8).flat_map(|i| (-14..8).map(move |j| (0.05 * i as f32, 0.06 * j as f32))) {
            let to = [-a.cos() - aside * a.sin(), up, -a.sin() + aside * a.cos()];
            let l = to.iter().map(|c| c * c).sum::<f32>().sqrt();
            let dir = to.map(|c| c / l);
            // As the window aims: what lies loose is drawn as it is cut, what stands is of the SDF.
            let drawn = world.scene.raycast_placed_surface_material(eye, dir, 6.0);
            if drawn.is_some_and(|(.., of)| of != Material::Wood) {
                continue; // Its leaves.
            }
            let drawn = drawn.map(|(id, t, ..)| (id, t));
            let field = world.raycast_placed_sdf(eye.map(f64::from), dir, PERSON, 6.0);
            let Some((id, t)) = drawn.into_iter().chain(field).min_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
            let at = [0, 1, 2].map(|i| eye[i] + t * dir[i]);
            let far = off(&world, id, at);
            assert!(far.abs() < 0.02, "#{id} is {far} from {at:?}, seen from {eye:?}");
            *met.entry(id).or_insert(0) += 1;
        }
    }
    assert!(pieces.iter().all(|id| met.get(id).is_some_and(|&n| n >= 10)), "{met:?} of {pieces:?}");
}
