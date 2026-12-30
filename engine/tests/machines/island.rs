//! I0: the physical control for Smart Elements, on the east shore of seed 1.
use super::*;

pub(super) const SPEC: Spec = Spec { seed: 1, reach: 32, shape: LandShape::Island };
const TINY: f32 = 0.017;
const SHORE: [f32; 3] = [1352.0, -22.0, 656.0];

fn ground(rec: &mut Rec, x: f32, z: f32) -> [f32; 3] {
    plateau_engine::body::look(&mut rec.world().combined(), [x as f64, -15.0, z as f64], [0.0, -1.0, 0.0], PERSON, 20.0)
        .unwrap().unwrap().map(|v| v as f32)
}

fn saw(rec: &mut Rec, id: u32, local: [f32; 3]) -> [u32; 2] {
    let hit = rec.world().find(id).unwrap().transform().local_to_world_point(local);
    rec.done(0, Action::Cut { id, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }).try_into().unwrap()
}

fn record(log: &Path) -> WorldSave {
    let land = Landscape::make(SPEC);
    let tile = [21, 10];
    let mut start = WorldSave::new("Oak by the sea", SPEC.seed, Vec::new());
    let module = "areas/modules/ground.wasm".to_string();
    start.tiles.push(SavedTile { at: tile, module: module.clone(), seed: SPEC.seed });
    start.landscape = Some(SavedLandscape {
        path: "landscapes/island-seed-1-reach-32.landscape".into(), sha256: land.hash(), spec: SPEC, wild: module,
    });
    start.mode = WorldMode::World;
    start.rules.set_area(AreaPolicy::owned(tile, "ann").with_role("builder", plateau_engine::rules::RolePolicy::builder(), &["bea"]));
    let mut rec = Rec::new(&start, log, [[1351.0, -16.0, 657.0], [1351.0, -16.0, 655.0], SHORE]);
    for (i, name) in ["strong-person", "nimble-tiny"].iter().enumerate() {
        rec.done(i, Action::Become { module: format!("characters/modules/{name}.wasm"), params: Vec::new(), seed: None });
    }
    let base = ground(&mut rec, SHORE[0], SHORE[2]);
    let oak = rec.done(0, place("tree", base, 0.0))[0];
    let [stump, trunk] = saw(&mut rec, oak, [0.0, 0.85, 0.0]);
    rec.tick(2);
    let [piece, _] = saw(&mut rec, trunk, [0.0, 1.65, 0.0]);
    rec.done(0, Action::Grab { id: piece });
    rec.stand(0, [1384.0, land.sea, 656.0]);
    let rot = euler_quat(0.0, FRAC_PI_2, 0.0);
    let pos = placement_pos_for_aim(&rec.world().physics_of(piece).unwrap(), [1387.0, land.sea, 656.0], rot, 1.0);
    rec.done(0, Action::Drop { pos, rot });
    rec.tick(2);

    let cap = rec.world().find(stump).unwrap().transform().local_to_world_point([0.0, 0.85, 0.0]);
    rec.stand(1, [cap[0], cap[1], cap[2] + 0.03]);
    let edit = Edit::carve(Shape::Sphere { radius: 0.01 }, [cap[0], cap[1] - 0.005, cap[2]], 0.0, None, TINY);
    rec.done(1, Action::Sculpt { edit, hit: cap, tool: Tool::Saw, target: SculptTarget::Element(stump) });
    rec.done(1, Action::Undo);
    rec.done(1, Action::Redo);

    let bench_at = ground(&mut rec, 1348.0, 660.0);
    rec.stand(0, [1348.0, bench_at[1], 661.0]);
    let bench = rec.done(0, place("bench", bench_at, 0.0))[0];
    saw(&mut rec, bench, [0.0, 0.45, 0.0]);
    rec.tick(2);
    rec.world().save(&kept("island-final.plateau")).unwrap();
    rec.finish();
    start
}

// The tiny's 2 cm sphere is centred 5 mm below the top of stump #2.
fn cavity(world: &mut World, carved: bool) {
    let stump = world.find(2).unwrap();
    assert_eq!(stump.local_edits.len(), usize::from(carved));
    let cap = stump.transform().local_to_world_point([0.0, 0.85, 0.0]);
    // Unpromoted scene triangles give unsigned distances. Measure the actual
    // surface from above, before and after the stump becomes an SDF.
    for (dx, depth) in [(0.0, if carved { 0.015 } else { 0.0 }), (0.02, 0.0)] {
        let from = [cap[0] + dx, cap[1] + 0.03, cap[2]].map(f64::from);
        let hit = plateau_engine::body::look(&mut world.combined(), from, [0.0, -1.0, 0.0], TINY, 0.06).unwrap().unwrap();
        let actual = cap[1] - hit[1] as f32;
        assert!((actual - depth).abs() < 0.001, "at offset {dx} m: depth {actual} m, expected {depth} m");
    }
}

fn survivors(world: &mut World) {
    assert!(world.floating.contains_key(&4));
    for (id, parent) in [(2, 1), (4, 3), (5, 3), (7, 6), (8, 6)] {
        assert_eq!(world.graph.parent_of(id).map(|p| p.0), Some(parent));
        assert_eq!(world.owner_of(id), Some("ann"));
    }
    // I3: each sawn half of bench #6 retains its 1 surviving seat.
    for half in [7, 8] {
        assert_eq!(world.runtime.affordances_of(half).unwrap().seats.len(), 1);
    }
    cavity(world, true);
}

pub(super) fn check(world: &mut World, seq: u64) {
    match seq {
        12 | 13 => assert_eq!(world.held_by("ann").unwrap().id, 4),
        14 => assert!(world.floating.contains_key(&4)),
        17..=20 => {
            assert_eq!(world.body_of("bea").unwrap().size, TINY);
            cavity(world, seq == 18 || seq == 20);
        }
        22 => assert_eq!(world.runtime.affordances_of(6).unwrap().seats.len(), 2),
        _ => {}
    }
}

pub(super) fn reopen(world: &mut World) {
    survivors(world);
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("island-replayed.plateau");
    world.save(&path).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved, std::fs::read_to_string(kept("island-final.plateau")).unwrap());
    let mut cold = open(WorldSave::load(&path).unwrap());
    plateau_engine::laws::world_graph(&mut cold).unwrap().unwrap();
    survivors(&mut cold);
    assert_eq!(cold.to_save().to_text(), saved);
}

#[test]
fn the_oak_and_bench_on_seed_one() {
    holds(ISLAND, SHORE, record);
}
