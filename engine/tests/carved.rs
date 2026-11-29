//! A sculpted `Scene` element draws itself (`plateau_engine::carved`): its own triangles kept as
//! made away from the carve, the carve's surface remade on the SDF physics reads, with no crack
//! between them, coloured as the element was (bark) or as cut wood; the same every time. In the
//! world, a promoted tree's layer carries its carved solid, and the terrain's chunks leave it out.

use std::collections::HashSet;
use std::path::PathBuf;

use plateau_engine::body::{self, Body};
use plateau_engine::carved::{Carver, Carving};
use plateau_engine::compose::ElementCatalog;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, Actor, LayerChange, Outcome, SculptTarget, World};
use plateau_engine::mesh_sdf::MeshSdf;
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::{Answer, Limits, Material, MeshData, Region, Scene};

const TREE: &str = "elements/modules/tree.wasm";
const PERSON: f32 = 1.7;
const LAWN: [f32; 3] = [38.0, 0.0, 50.0];
/// How bark and fresh-cut wood are tinted (`elements/tree`, `cut::cut_face_tint`).
const BARK: [u8; 3] = [215, 198, 178];
const CUT_WOOD: [u8; 3] = [248, 228, 192];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn tree_scene(catalog: &mut ElementCatalog) -> Scene {
    let tree = catalog.get_or_load(TREE).unwrap();
    tree.compiled.instantiate(7).unwrap().scene().unwrap()
}

fn solid_mesh(scene: &Scene) -> &MeshData {
    let solid: Vec<_> = scene.instances.iter().filter(|i| i.solid).collect();
    assert_eq!(solid.len(), 1, "a carved scene has one solid instance");
    &scene.meshes[solid[0].mesh as usize]
}

fn tris(mesh: &MeshData) -> Vec<[[f32; 3]; 3]> {
    mesh.indices.as_chunks::<3>().0.iter().map(|t| [0, 1, 2].map(|k| mesh.vertices[t[k] as usize].pos)).collect()
}

fn bits(t: &[[f32; 3]; 3]) -> [[u32; 3]; 3] {
    t.map(|p| p.map(f32::to_bits))
}

fn field(sdf: &MeshSdf, edits: &[Edit], p: [f32; 3]) -> f32 {
    let mut a = sdf.sample(p, f32::INFINITY).unwrap();
    for e in edits {
        a = e.apply(p, a);
    }
    a.distance
}

/// Where the trunk's bark is east of its axis at height `y` (on the SDF).
fn bark_east(sdf: &MeshSdf, y: f32) -> f32 {
    let (mut inside, mut outside) = (0.0f32, 1.5f32);
    for _ in 0..40 {
        let mid = 0.5 * (inside + outside);
        if sdf.sample([mid, y, 0.0], f32::INFINITY).unwrap().distance < 0.0 {
            inside = mid;
        } else {
            outside = mid;
        }
    }
    0.5 * (inside + outside)
}

#[test]
fn a_carved_tree_keeps_its_own_triangles_and_remakes_only_the_carve() {
    let mut catalog = ElementCatalog::new(repo_root(), Limits::default());
    let scene = tree_scene(&mut catalog);
    let sdf = catalog.get_or_build_mesh_sdf(TREE, 7, &[], &[]).unwrap().unwrap();
    let source = Carving::source_of(TREE, 7, &[]);

    let uncarved = Carver::new().carve(&scene, &Carving { source, sdf: sdf.clone(), clips: Vec::new(), edits: Vec::new() });
    let original = tris(solid_mesh(&uncarved));
    let non_solid = scene.instances.iter().filter(|i| !i.solid).count();
    assert_eq!(uncarved.instances.len(), non_solid + 1, "the canopy is kept, the solid merged into one instance");

    // A ball carved into the bark a metre up, from the east.
    let east = bark_east(&sdf, 1.0);
    let r = 0.15;
    let edit = Edit::carve(Shape::Sphere { radius: r }, [east + 0.05, 1.0, 0.0], 0.02, None, PERSON);
    let edits = vec![edit];
    let carving = Carving { source, sdf: sdf.clone(), clips: Vec::new(), edits: edits.clone() };
    let carved = Carver::new().carve(&scene, &carving);
    let mesh = solid_mesh(&carved);
    let out = tris(mesh);

    // Away from the carve, every original triangle is drawn exactly as it was.
    let made: HashSet<_> = out.iter().map(bits).collect();
    // Far from the carve all over (not only at its corners: a long trunk triangle may pass by it).
    let far = |t: &[[f32; 3]; 3]| {
        (0..=12).all(|i| {
            (0..=12 - i).all(|j| {
                let (u, v) = (i as f32 / 12.0, j as f32 / 12.0);
                let p = [0, 1, 2].map(|k| t[0][k] + (t[1][k] - t[0][k]) * u + (t[2][k] - t[0][k]) * v);
                edit.distance(p) > 0.12
            })
        })
    };
    let kept = original.iter().filter(|t| far(t)).filter(|t| made.contains(&bits(t))).count();
    let away = original.iter().filter(|t| far(t)).count();
    assert!(away > 100, "most of the tree is away from the carve ({away})");
    assert_eq!(kept, away, "every original triangle away from the carve is kept exactly");

    // Nothing is drawn inside what was carved, and the remade surface is on the SDF, within a
    // quarter of its grid's cell (a person's carve: 3.1 cm, a fortieth of their height).
    for v in &mesh.vertices {
        assert!(edit.distance(v.pos) > -0.01, "a vertex inside the carve: {:?}", v.pos);
        if edit.distance(v.pos) < 0.08 {
            let f = field(&sdf, &edits, v.pos);
            assert!(f.abs() < 0.25 * 0.03125, "a remade vertex off the surface by {f}: {:?}", v.pos);
        }
    }

    // The carved surface is cut wood; the bark about it is still bark.
    let cut = mesh.vertices.iter().filter(|v| v.tint == CUT_WOOD && edit.distance(v.pos) < 0.03).count();
    let bark = mesh.vertices.iter().filter(|v| v.tint == BARK && (0.0..0.06).contains(&edit.distance(v.pos))).count();
    assert!(cut > 20, "the carve is drawn as fresh-cut wood ({cut} vertices)");
    assert!(bark > 20, "the bark about the carve keeps its tint ({bark} vertices)");
    assert!(mesh.vertices.iter().all(|v| v.material == Material::Wood), "a tree's solid is wood");

    // No crack: every point of the carved surface about the carve is on a drawn triangle.
    let drawn = MeshSdf::from_solid_scene(&carved).unwrap();
    let mut asked = 0;
    for i in 0..24 {
        for j in 0..24 {
            // Where a ray from +z toward the trunk first meets the carved surface.
            let (x, y) = (east - 0.25 + 0.5 * i as f32 / 23.0, 0.75 + 0.5 * j as f32 / 23.0);
            let mut z = 0.45f32;
            let mut hit = None;
            while z > -0.45 {
                if field(&sdf, &edits, [x, y, z - 0.004]) < 0.0 {
                    let (mut out_z, mut in_z) = (z, z - 0.004);
                    for _ in 0..30 {
                        let mid = 0.5 * (out_z + in_z);
                        if field(&sdf, &edits, [x, y, mid]) < 0.0 { in_z = mid } else { out_z = mid }
                    }
                    hit = Some([x, y, 0.5 * (out_z + in_z)]);
                    break;
                }
                z -= 0.004;
            }
            let Some(p) = hit else { continue };
            if edit.distance(p) > 0.1 {
                continue;
            }
            asked += 1;
            let d = drawn.surface_at(p, 1.0).unwrap().distance;
            assert!(d < 0.004, "the drawn surface misses the carved one by {d} at {p:?}");
        }
    }
    assert!(asked > 40, "enough of the carved surface was asked ({asked})");

    // The same every time, made afresh or kept.
    let mut carver = Carver::new();
    let again = carver.carve(&scene, &carving);
    let kept_again = carver.carve(&scene, &carving);
    assert_eq!(solid_mesh(&again), mesh);
    assert_eq!(solid_mesh(&kept_again), mesh);
}

#[test]
fn a_rim_cut_by_a_box_stays_sharp() {
    let mut catalog = ElementCatalog::new(repo_root(), Limits::default());
    let scene = tree_scene(&mut catalog);
    let sdf = catalog.get_or_build_mesh_sdf(TREE, 7, &[], &[]).unwrap().unwrap();
    let east = bark_east(&sdf, 1.0);
    // A flat-floored notch: its floor at y = 0.94, cut in from the east.
    let edit = Edit::carve(Shape::Box { half: [0.3, 0.06, 0.6], round: 0.0 }, [east + 0.15, 1.0, 0.0], 0.0, None, PERSON);
    let carving = Carving { source: Carving::source_of(TREE, 7, &[]), sdf, clips: Vec::new(), edits: vec![edit] };
    let carved = Carver::new().carve(&scene, &carving);
    let mesh = solid_mesh(&carved);
    // The notch's floor is flat and level: its vertices are on it, facing up, not rounded off.
    let floor: Vec<_> = mesh.vertices.iter().filter(|v| (v.pos[1] - 0.94).abs() < 0.002 && v.pos[0] > east - 0.12 && v.normal[1] > 0.9).collect();
    assert!(floor.len() > 10, "the notch has a level floor ({} vertices)", floor.len());
    // Its rim (where floor meets bark) is a corner, not a bevel: nothing between floor and bark
    // facing half up and half out.
    let bevel = mesh
        .vertices
        .iter()
        .filter(|v| v.pos[1] > 0.941 && v.pos[1] < 0.95 && v.pos[0] > east - 0.12)
        .filter(|v| v.normal[1] > 0.35 && v.normal[1] < 0.85)
        .count();
    assert!(bevel <= 2, "the notch's rim is rounded ({bevel} bevel vertices)");
}

fn garden() -> World {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn done(outcome: Outcome) -> plateau_engine::live::Summary {
    match outcome {
        Outcome::Done(s) => s,
        other => panic!("not done: {other:?}"),
    }
}

#[test]
fn a_sculpted_tree_draws_itself_carved_and_the_chunks_leave_it_out() {
    let mut world = garden();
    let mut body = Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap();
    let tree = done(world.apply(
        Actor { id: "local", body: &mut body },
        Action::Place { module: TREE.into(), pos: LAWN, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() },
    ))
    .added[0];
    let solid_before = world.runtime.local_scene_of(tree).unwrap().instances.iter().filter(|i| i.solid).count();
    world.take_changes();

    // A shallow ball carved into the bark from the east.
    let east = body::look(&mut world.combined(), [LAWN[0] as f64 + 2.0, 1.0, LAWN[2] as f64], [-1.0, 0.0, 0.0], PERSON, 4.0).unwrap().unwrap()[0] as f32;
    let edit = Edit::carve(Shape::Sphere { radius: 0.12 }, [east + 0.04, 1.0, LAWN[2]], 0.02, None, PERSON);
    let hit = [east, 1.0, LAWN[2]];
    done(world.apply(Actor { id: "local", body: &mut body }, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(tree) } }));
    assert!(world.find(tree).unwrap().is_promoted(), "the tree is promoted by the carve");

    // Its layer is made again with its solid in it, carved (one instance, cut wood in it).
    let changes = world.take_changes();
    let spawned = changes
        .layers
        .iter()
        .rev()
        .find_map(|c| match c {
            LayerChange::Spawn { owner, scene } if *owner == tree => Some(scene),
            _ => None,
        })
        .expect("the tree's layer is made again");
    let mesh = solid_mesh(spawned);
    assert!(mesh.vertices.iter().any(|v| v.tint == CUT_WOOD), "the carve is drawn as cut wood");
    assert!(mesh.vertices.iter().any(|v| v.tint == BARK), "the rest is drawn as bark");
    assert!(solid_before >= 1);
    assert!(world.runtime.is_carved(tree));

    // Physics still has the tree in the SDF; the chunks draw the SDF without it.
    let composed = world.composed();
    assert_eq!(composed.sdf_elements.iter().filter(|e| e.placed.id == tree).count(), 1);
    let drawn = composed.without_promoted();
    assert!(drawn.sdf_elements.iter().all(|e| e.placed.id != tree));
    let mut c = world.combined();
    let mut out: Vec<Answer> = Vec::new();
    c.sample(&[[LAWN[0], 2.0, LAWN[2]]], PERSON, &mut out).unwrap();
    assert!(out[0].distance < 0.0, "the trunk is still solid to physics: {:?}", out[0]);
}

/// Played by hand (2026-11-28): a timber bridge dug round with a pickaxe (fifteen box strokes, 10
/// to 29 cm) was drawn with 538 thousand triangles from its 216, and its cut pieces with up to 1.2
/// million, until the graphics card ran out of memory: every plank triangle near a stroke was
/// divided down to a cell. Only those its kept part's edge crosses are divided now.
#[test]
fn a_bridge_carved_many_times_stays_light() {
    let mut catalog = ElementCatalog::new(repo_root(), Limits::default());
    let bridge = "elements/modules/bridge.wasm";
    let scene = catalog.get_or_load(bridge).unwrap().compiled.instantiate(7).unwrap().scene().unwrap();
    let sdf = catalog.get_or_build_mesh_sdf(bridge, 7, &[], &[]).unwrap().unwrap();
    let source = Carving::source_of(bridge, 7, &[]);
    let (lo, hi) = (sdf.lo(), sdf.hi());
    let mut edits = Vec::new();
    for k in 0..15 {
        let u = (k as f32 + 0.5) / 15.0;
        let half = [0.286, 0.214, 0.143, 0.1][k % 4];
        let at = [lo[0] + (hi[0] - lo[0]) * u, lo[1] + (hi[1] - lo[1]) * 0.4, lo[2] + (hi[2] - lo[2]) * (0.2 + 0.6 * ((k * 7 % 5) as f32 / 4.0))];
        edits.push(Edit::carve(Shape::Box { half: [half; 3], round: 0.07 * half }, at, 0.0, None, PERSON));
    }
    let original = tris(solid_mesh(&Carver::new().carve(&scene, &Carving { source, sdf: sdf.clone(), clips: Vec::new(), edits: Vec::new() }))).len();
    let carved = Carver::new().carve(&scene, &Carving { source, sdf: sdf.clone(), clips: Vec::new(), edits: edits.clone() });
    let n = tris(solid_mesh(&carved)).len();
    println!("bridge: {original} triangles, carved fifteen times: {n}");
    assert!(n < 150_000, "a carved bridge is drawn with {n} triangles (from {original})");
}

/// Carved elements drawn on a thread of their own (`World::carve_in_background`, as `play` does):
/// an action returns without waiting for them, a stroke superseded before it is drawn is never
/// shown, and once all are made every element draws exactly what it draws made at once.
#[test]
fn carvings_made_in_the_background_end_as_those_made_at_once() {
    use plateau_engine::live::Changes;
    let session = |background: bool| -> (World, Vec<Changes>, Vec<u32>) {
        let mut world = garden();
        world.carve_in_background(background);
        let mut body = Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap();
        let mut act = |world: &mut World, action| done(world.apply(Actor { id: "local", body: &mut body }, action));
        let tree = act(&mut world, Action::Place { module: TREE.into(), pos: LAWN, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() }).added[0];
        let east = body::look(&mut world.combined(), [LAWN[0] as f64 + 2.0, 1.0, LAWN[2] as f64], [-1.0, 0.0, 0.0], PERSON, 4.0).unwrap().unwrap()[0] as f32;
        let mut changes = Vec::new();
        for (k, y) in [1.0f32, 1.1, 1.2].into_iter().enumerate() {
            let edit = Edit::carve(Shape::Sphere { radius: 0.1 + 0.02 * k as f32 }, [east + 0.04, y, LAWN[2]], 0.02, None, PERSON);
            act(&mut world, Action::Sculpt { edit, hit: [east, y, LAWN[2]], tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(tree) } });
            changes.push(world.take_changes());
        }
        let cut = act(&mut world, Action::Cut { id: tree, hit: [LAWN[0], LAWN[1] + 1.1, LAWN[2]], dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) });
        changes.push(world.take_changes());
        world.wait_for_carvings();
        changes.push(world.take_changes());
        (world, changes, cut.added)
    };
    let (now, _, pieces) = session(false);
    let (later, changes, later_pieces) = session(true);
    assert_eq!(pieces, later_pieces);
    assert!(!later.runtime.carving_pending());

    // In the end, every element draws the same.
    for pl in &now.placed {
        assert_eq!(now.runtime.drawn_scene_of(pl.id), later.runtime.drawn_scene_of(pl.id), "element #{} drawn differently", pl.id);
    }
    // And what was last shown of each piece (its layer's last `Spawn`) is that drawing.
    let last_shown = |id: u32| {
        changes.iter().flat_map(|c| c.layers.iter()).rev().find_map(|c| match c {
            LayerChange::Spawn { owner, scene } if *owner == id => Some(scene.clone()),
            _ => None,
        })
    };
    for &id in &pieces {
        let pl = later.find(id).unwrap();
        let drawn = later.runtime.drawn_scene_of(id).unwrap();
        let shown = last_shown(id).expect("the piece is shown");
        let expect = plateau_engine::compose::transform_scene(drawn, pl.transform());
        assert_eq!(shown.meshes.len(), expect.meshes.len());
        assert_eq!(solid_mesh(&shown).indices.len(), solid_mesh(&expect).indices.len(), "piece #{id} last shown as finally drawn");
    }
}

/// A piece of a chop is drawn from its original's uncut solid with its cut plane (`Carving::clips`):
/// the bricks no plane comes near are the original's, kept, so a chop makes again only those along
/// the cut (played by hand 2026-11-28: every piece of a much-carved bridge was made whole again).
/// Kept or made afresh, a piece is drawn the same.
#[test]
fn a_piece_is_drawn_from_its_originals_bricks_made_again_only_along_the_cut() {
    use plateau_engine::cut::{ClipPlane, clip_scene};
    let mut catalog = ElementCatalog::new(repo_root(), Limits::default());
    let scene = tree_scene(&mut catalog);
    let sdf = catalog.get_or_build_mesh_sdf(TREE, 7, &[], &[]).unwrap().unwrap();
    let source = Carving::source_of(TREE, 7, &[]);
    // Carved all up the trunk, from the east, as a tiny's home and its stair might be.
    let mut edits = Vec::new();
    for k in 0..8 {
        let y = 0.4 + 0.2 * k as f32;
        let east = bark_east(&sdf, y);
        edits.push(Edit::carve(Shape::Sphere { radius: 0.12 }, [east + 0.03, y, 0.0], 0.02, None, PERSON));
    }
    let whole = Carving { source, sdf: sdf.clone(), clips: Vec::new(), edits: edits.clone() };
    let mut carver = Carver::new();
    carver.carve(&scene, &whole);
    let original_bricks = carver.bricks_made();
    assert!(original_bricks > 10, "the carving is made of bricks ({original_bricks})");

    // Chopped a metre up: the stump and the trunk.
    let plane = ClipPlane::new([0.0, 1.0, 0.0], 1.0);
    for (clip, name) in [(plane.flipped(), "stump"), (plane, "trunk")] {
        let piece = clip_scene(&scene, &[clip]);
        let carving = Carving { source, sdf: sdf.clone(), clips: vec![clip], edits: edits.clone() };
        let before = carver.bricks_made();
        let kept = carver.carve(&piece, &carving);
        let made = carver.bricks_made() - before;
        println!("{name}: {made} of {original_bricks} bricks made again");
        assert!(made * 2 <= original_bricks, "the {name} made {made} bricks again of its original's {original_bricks}");
        // The same, made afresh.
        let fresh = Carver::new().carve(&piece, &carving);
        assert_eq!(kept, fresh, "the {name} kept is the {name} made afresh");
        // Nothing of it is drawn on the side its plane takes away.
        for v in &solid_mesh(&kept).vertices {
            assert!(v.pos[0] * clip.normal[0] + v.pos[1] * clip.normal[1] + v.pos[2] * clip.normal[2] >= clip.offset - 0.02, "the {name} drawn past its cut at {:?}", v.pos);
        }
    }
}

/// A carved element is drawn within a budget (`MAX_CARVED_TRIANGLES`, coarser if it must) and at the
/// level of detail its distance asks (`World::set_view`): finer near, coarser far, not flickering
/// at the line between two (`WORLD_PLAN.md`, phase J).
#[test]
fn a_carved_element_is_drawn_in_its_budget_and_coarser_far_away() {
    use plateau_engine::carved::{MAX_CARVED_TRIANGLES, MAX_LEVEL};
    // A bridge carved all over with small strokes: at its finest, more than the budget.
    let mut catalog = ElementCatalog::new(repo_root(), Limits::default());
    let bridge = "elements/modules/bridge.wasm";
    let scene = catalog.get_or_load(bridge).unwrap().compiled.instantiate(7).unwrap().scene().unwrap();
    let sdf = catalog.get_or_build_mesh_sdf(bridge, 7, &[], &[]).unwrap().unwrap();
    let (lo, hi) = (sdf.lo(), sdf.hi());
    let mut edits = Vec::new();
    for k in 0..120 {
        let u = [(k * 37 % 120) as f32 / 120.0, (k * 11 % 7) as f32 / 7.0, (k * 53 % 120) as f32 / 120.0];
        let at = [0, 1, 2].map(|a| lo[a] + (hi[a] - lo[a]) * u[a]);
        edits.push(Edit::carve(Shape::Box { half: [0.05; 3], round: 0.005 }, at, 0.0, None, PERSON));
    }
    let carving = Carving { source: Carving::source_of(bridge, 7, &[]), sdf: sdf.clone(), clips: Vec::new(), edits };
    let mut carver = Carver::new();
    let drawn: Vec<usize> = (0..=MAX_LEVEL).map(|level| tris(solid_mesh(&carver.carve_at(&scene, &carving, level))).len()).collect();
    println!("triangles by level asked: {drawn:?}");
    assert!(drawn[0] <= MAX_CARVED_TRIANGLES, "within the budget, coarser if it must: {}", drawn[0]);
    assert!(drawn.windows(2).all(|w| w[1] <= w[0]), "coarser, fewer: {drawn:?}");
    assert!(drawn[MAX_LEVEL as usize] * 2 < drawn[0], "far away, much fewer: {drawn:?}");

    // In a world: a tree with a home carved in it, seen from near and far.
    let mut world = garden();
    let mut body = Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap();
    let tree = done(world.apply(
        Actor { id: "local", body: &mut body },
        Action::Place { module: TREE.into(), pos: LAWN, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() },
    ))
    .added[0];
    let east = body::look(&mut world.combined(), [LAWN[0] as f64 + 2.0, 1.0, LAWN[2] as f64], [-1.0, 0.0, 0.0], PERSON, 4.0).unwrap().unwrap()[0] as f32;
    let edit = Edit::carve(Shape::Sphere { radius: 0.12 }, [east + 0.04, 1.0, LAWN[2]], 0.02, None, PERSON);
    done(world.apply(Actor { id: "local", body: &mut body }, Action::Sculpt { edit, hit: [east, 1.0, LAWN[2]], tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(tree) } }));
    let at = |metres: f64| [LAWN[0] as f64 + metres, 1.5, LAWN[2] as f64];
    let near_tris = |w: &World| tris(solid_mesh(w.runtime.drawn_scene_of(tree).unwrap())).len();
    world.set_view(at(3.0), PERSON);
    assert_eq!(world.runtime.level_of(tree), Some(0));
    let near = near_tris(&world);
    world.set_view(at(400.0), PERSON);
    assert_eq!(world.runtime.level_of(tree), Some(MAX_LEVEL));
    let far = near_tris(&world);
    assert!(far < near, "far, fewer triangles: {far} against {near}");
    // At the line between levels 0 and 1 (eight heights), moving a little either way changes nothing.
    world.set_view(at(3.0), PERSON);
    let line = 8.0 * PERSON as f64 + 1.0;
    world.set_view(at(line + 0.2), PERSON);
    assert_eq!(world.runtime.level_of(tree), Some(0), "just past the line, still the finest");
    world.set_view(at(line * 1.5), PERSON);
    assert_eq!(world.runtime.level_of(tree), Some(1));
    world.set_view(at(line - 0.2), PERSON);
    assert_eq!(world.runtime.level_of(tree), Some(1), "just short of the line, still the coarser");
    // A tiny standing close sees it at its finest; far, in tiny heights, coarser.
    world.set_view(at(0.3), 0.017);
    assert_eq!(world.runtime.level_of(tree), Some(0));
    world.set_view(at(3.0), 0.017);
    assert_eq!(world.runtime.level_of(tree), Some(MAX_LEVEL));
}

/// Where a ray from `from` toward the trunk (west), at height `y` and depth `z`, first meets the
/// surface of `f`: stepped by the distance, which is never too long, so nothing thin is passed over.
fn east_hit(f: &dyn Fn([f32; 3]) -> f32, from: f32, y: f32, z: f32) -> Option<f32> {
    let mut x = from;
    for _ in 0..2000 {
        let d = f([x, y, z]);
        if d < 2e-5 {
            return Some(x);
        }
        x -= d.max(2e-5);
        if x < from - 1.0 {
            return None;
        }
    }
    None
}

/// A tiny's long dig (WORLD_PLAN.md, phase J; played by hand 2026-11-29): drawn at one grid all
/// over, it passed the budget and went a level coarser everywhere, its pits four cells across
/// where the tiny stood. Seen from an eye, it is drawn finest about the eye and coarser off, within
/// the budget, with no crack where bricks of two levels meet.
#[test]
fn a_long_dig_is_drawn_finest_about_the_eye_within_the_budget() {
    use plateau_engine::carved::{Eye, MAX_CARVED_TRIANGLES};
    const TINY: f32 = 0.017;
    let mut catalog = ElementCatalog::new(repo_root(), Limits::default());
    let scene = tree_scene(&mut catalog);
    let sdf = catalog.get_or_build_mesh_sdf(TREE, 7, &[], &[]).unwrap().unwrap();
    let bare = |p: [f32; 3]| sdf.sample(p, f32::INFINITY).unwrap().distance;
    // Pits 2.5 cm wide, 2 cm apart, over 24 cm of bark a metre up, each centred on the bark.
    let r = 0.0125;
    let east = bark_east(&sdf, 1.0);
    let mut edits = Vec::new();
    for i in 0..12 {
        for j in 0..12 {
            let (y, z) = (0.89 + 0.02 * i as f32, -0.11 + 0.02 * j as f32);
            let x = east_hit(&bare, east + 0.1, y, z).unwrap();
            edits.push(Edit::carve(Shape::Sphere { radius: r }, [x, y, z], 0.001, None, TINY));
        }
    }
    let carving = Carving { source: Carving::source_of(TREE, 7, &[]), sdf: sdf.clone(), clips: Vec::new(), edits: edits.clone() };
    // The tiny stands at one corner of the dig, looking at it.
    let first = edits[0].center;
    let eye = [first[0] + 0.02, first[1], first[2]];
    let mut carver = Carver::new();
    let carved = carver.carve_seen(&scene, &carving, 0, Some(Eye { at: eye, size: TINY }));
    let mesh = solid_mesh(&carved);
    let drawn = tris(mesh);
    println!("{} triangles drawn", drawn.len());
    assert!(drawn.len() <= MAX_CARVED_TRIANGLES, "drawn within the budget: {}", drawn.len());

    // The remade surface's triangles: about the eye a cell (2 mm) or so across, far off coarser.
    let fine = 2f32.powi(-9);
    let dist = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
    let longest = |t: &[[f32; 3]; 3]| dist(t[0], t[1]).max(dist(t[1], t[2])).max(dist(t[2], t[0]));
    // On a pit's wall: every corner on some pit's sphere, inside the bark.
    let carved_at = |t: &[[f32; 3]; 3]| t.iter().all(|&p| bare(p) < -0.002 && edits.iter().any(|e| e.distance(p).abs() < 0.001));
    let mid = |t: &[[f32; 3]; 3]| [0, 1, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
    let (mut near, mut far) = (0.0f32, 0.0f32);
    for t in drawn.iter().filter(|t| carved_at(t)) {
        let heights = dist(mid(t), eye) / TINY;
        if heights < 2.0 {
            near = near.max(longest(t));
        } else if heights > 16.0 {
            far = far.max(longest(t));
        }
    }
    println!("longest edge carved near the eye {near}, far off {far} (a fine cell {fine})");
    assert!(near > 0.0 && near <= 3.0 * fine, "about the eye, drawn at the finest: edges up to {near}");
    assert!(far > 3.0 * fine, "far off, coarser: edges up to {far}");

    // No crack: a ray from the east meets the drawn surface where it meets the carved one, all over
    // the dig and across every line between levels. The drawn triangles are binned by where they
    // lie across the ray (y, z), a centimetre a bin.
    let carved_field = |p: [f32; 3]| field(&sdf, &edits, p);
    let bin = |y: f32, z: f32| ((y / 0.01).floor() as i32, (z / 0.01).floor() as i32);
    let mut bins: std::collections::HashMap<(i32, i32), Vec<[[f32; 3]; 3]>> = Default::default();
    for t in &drawn {
        let (lo, hi) = (bin(t[0][1].min(t[1][1]).min(t[2][1]), t[0][2].min(t[1][2]).min(t[2][2])), bin(t[0][1].max(t[1][1]).max(t[2][1]), t[0][2].max(t[1][2]).max(t[2][2])));
        for by in lo.0..=hi.0 {
            for bz in lo.1..=hi.1 {
                bins.entry((by, bz)).or_default().push(*t);
            }
        }
    }
    // The nearest drawn triangle along the ray from the east at (y, z), by its x.
    let drawn_hit = |y: f32, z: f32| -> Option<f32> {
        let mut best: Option<f32> = None;
        for t in bins.get(&bin(y, z))? {
            // Barycentric in (y, z): the ray is along x.
            let (a, b, c) = (t[0], t[1], t[2]);
            let det = (b[1] - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (b[2] - a[2]);
            if det.abs() < 1e-14 {
                continue;
            }
            let u = ((y - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (z - a[2])) / det;
            let v = ((b[1] - a[1]) * (z - a[2]) - (y - a[1]) * (b[2] - a[2])) / det;
            if u < -1e-5 || v < -1e-5 || u + v > 1.0 + 1e-5 {
                continue;
            }
            let x = a[0] + u * (b[0] - a[0]) + v * (c[0] - a[0]);
            best = Some(best.map_or(x, |m: f32| m.max(x)));
        }
        best
    };
    let mut asked = 0;
    for i in 0..60 {
        for j in 0..60 {
            let (y, z) = (0.885 + 0.23 * i as f32 / 59.0, -0.115 + 0.23 * j as f32 / 59.0);
            if east_hit(&carved_field, east + 0.1, y, z).is_none() {
                continue;
            }
            asked += 1;
            // Where it meets the drawn surface is on the carved one (measured across it, not along
            // the ray, which may graze a pit's wall); through a crack it would go on deep inside.
            let got = drawn_hit(y, z).map(|x| carved_field([x, y, z]));
            assert!(got.is_some_and(|d| d.abs() < 0.004), "a crack at ({y}, {z}): the drawn surface met {got:?} from the carved one");
        }
    }
    assert!(asked > 3000, "enough of the dig was asked ({asked})");
    // And densely across every face a brick may have there (bricks are 16 cells, of 2, 4, 8 and
    // 16 mm: their faces lie on multiples of 3.125 cm), where a seam between two levels would be.
    let mut across = 0;
    for axis in 0..2 {
        let (lo, hi) = if axis == 0 { (0.885f32, 1.115f32) } else { (-0.115f32, 0.115f32) };
        let mut face = (lo / 0.03125).ceil() * 0.03125;
        while face < hi {
            for k in -6..=6 {
                for m in 0..24 {
                    let along = lo + (hi - lo) * m as f32 / 23.0;
                    let at = face + 0.0003 * k as f32;
                    let (y, z) = if axis == 0 { (at, along) } else { (along, at) };
                    if east_hit(&carved_field, east + 0.1, y, z).is_none() {
                        continue;
                    }
                    across += 1;
                    let got = drawn_hit(y, z).map(|x| carved_field([x, y, z]));
                    assert!(got.is_some_and(|d| d.abs() < 0.004), "a crack across a brick's face at ({y}, {z}): the drawn surface met {got:?} from the carved one");
                }
            }
            face += 0.03125;
        }
    }
    assert!(across > 2000, "enough of the faces were asked ({across})");
}

/// Phase J, step 2 (`WORLD_PLAN.md`): a piece of a cut keeps all its original's edits, and those
/// on the other piece change nothing it draws: its carving leaves them out.
#[test]
fn a_piece_is_carved_only_by_the_edits_that_reach_it() {
    let mut world = garden();
    let mut body = Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap();
    let tree = done(world.apply(
        Actor { id: "local", body: &mut body },
        Action::Place { module: TREE.into(), pos: LAWN, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() },
    ))
    .added[0];
    // Two notches in the trunk, at 0.4 m and 1.6 m, from the east.
    for y in [0.4f32, 1.6] {
        let east = body::look(&mut world.combined(), [LAWN[0] as f64 + 2.0, y as f64, LAWN[2] as f64], [-1.0, 0.0, 0.0], PERSON, 4.0).unwrap().unwrap()[0] as f32;
        let edit = Edit::carve(Shape::Sphere { radius: 0.08 }, [east, y, LAWN[2]], 0.0, None, PERSON);
        done(world.apply(Actor { id: "local", body: &mut body }, Action::Sculpt { edit, hit: [east, y, LAWN[2]], tool: Tool::Saw, target: SculptTarget::Element(tree) }));
    }
    // Sawn through at 0.9 m: a stump with the low notch, a trunk with the high one.
    let pos = world.find(tree).unwrap().pos;
    let cut = done(world.apply(Actor { id: "local", body: &mut body }, Action::Cut { id: tree, hit: [pos[0], pos[1] + 0.9, pos[2]], dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }));
    for &piece in &cut.added {
        let pl = world.find(piece).unwrap().clone();
        assert_eq!(pl.local_edits.len(), 2, "each piece keeps both notches among its edits");
        let carving = world.carving_of(&pl).expect("a carved piece");
        let ys: Vec<f32> = carving.edits.iter().map(|e| e.center[1]).collect();
        assert_eq!(ys.len(), 1, "piece {piece} is carved by the notch on its side only, not {ys:?}");
    }
}
