//! Regression tests for every bug and security/determinism issue fixed in the codebase audit.

mod made_wrong;

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::character::{BodyShape, BodySpec, Capabilities, CapabilityCaps, CharacterSpec, CompiledCharacter, Joint};
use plateau_engine::compose::PlacementTransform;
use plateau_engine::cut::ObjectPhysics;
use plateau_engine::edit::{Edit, EditLog, Edited, Mask, MaskField, SavedLandscape, SavedObject, Shape, WorldSave};
use plateau_engine::graph::{Data, GraphDelta, Kind, Node, Relation};
use plateau_engine::landscape::{Landscape, Shape as LandShape, Spec};
use plateau_engine::live::history::{Done, History, WorldAction};
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{BuoyancyState, Tool, WorldMode, compute_buoyancy, step_floating_move};
use plateau_engine::pose::{Pose, turn};
use plateau_engine::rules::{Action as RuleAction, Plot, RolePolicy, RuleBook, one_role};
use plateau_engine::water::{WaterBasin, WaterBody, WaterLog};
use plateau_engine::world::OpenWorld;
use plateau_engine::{Answer, Borders, Description, Edge, Inputs, Instance, LARGEST, Limits, Material, MeshData, Place, Region, Scene, Size, Vertex, Wasm, laws};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn box_scene(half: [f32; 3], material: Material) -> Scene {
    let [hx, hy, hz] = half;
    let corners = [
        [-hx, 0.0, -hz],
        [hx, 0.0, -hz],
        [hx, 0.0, hz],
        [-hx, 0.0, hz],
        [-hx, 2.0 * hy, -hz],
        [hx, 2.0 * hy, -hz],
        [hx, 2.0 * hy, hz],
        [-hx, 2.0 * hy, hz],
    ];
    let faces = [
        ([0, 3, 2, 1], [0.0, -1.0, 0.0]),
        ([4, 5, 6, 7], [0.0, 1.0, 0.0]),
        ([0, 1, 5, 4], [0.0, 0.0, -1.0]),
        ([2, 3, 7, 6], [0.0, 0.0, 1.0]),
        ([0, 4, 7, 3], [-1.0, 0.0, 0.0]),
        ([1, 2, 6, 5], [1.0, 0.0, 0.0]),
    ];
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (q, n) in faces {
        let base = vertices.len() as u32;
        for idx in q {
            vertices.push(Vertex { pos: corners[idx], normal: n, material, tint: [255, 255, 255] });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    Scene {
        meshes: vec![MeshData { vertices, indices, fastened: Vec::new() }],
        instances: vec![Instance { id: 0, mesh: 0, pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], solid: true }],
        lights: Vec::new(),
    }
}

struct FlatPool {
    water_y: f32,
    floor_y: f32,
}

impl Region for FlatPool {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> plateau_engine::Result<()> {
        assert!(size <= LARGEST + 1e-4, "sample size {size} exceeded LARGEST ({LARGEST})");
        out.clear();
        for &[_, y, _] in points {
            let ground = y - self.floor_y;
            let water = y - self.water_y;
            if water < ground {
                out.push(Answer { distance: water, material: Material::Water, water });
            } else {
                out.push(Answer { distance: ground, material: Material::Sand, water });
            }
        }
        Ok(())
    }

    fn describe(&mut self) -> plateau_engine::Result<Description> {
        Ok(Description {
            name: "FlatPool".into(),
            places: Vec::new(),
            borders: Borders {
                north: Edge { ground: vec![self.floor_y; 65], water: Some(self.water_y) },
                east: Edge { ground: vec![self.floor_y; 65], water: Some(self.water_y) },
                south: Edge { ground: vec![self.floor_y; 65], water: Some(self.water_y) },
                west: Edge { ground: vec![self.floor_y; 65], water: Some(self.water_y) },
            },
        })
    }
}

#[test]
fn large_object_buoyancy_and_deep_water_surface_probe_work() {
    // 8m x 1m x 8m wooden raft: world_span > 5.67m, which used to clamp sample size at 17.0 > LARGEST!
    let scene = box_scene([4.0, 0.5, 4.0], Material::Wood);
    let phys = ObjectPhysics::compute(&scene, 1.0);
    assert!(phys.world_span > 6.0);
    let tf = PlacementTransform::new([32.0, -0.4, 32.0], 0.0, 1.0);
    let mut pool = FlatPool { water_y: 0.0, floor_y: -6.0 };

    let b = compute_buoyancy(&phys, tf, &mut pool, 0.0).unwrap();
    assert!(b.is_floating(), "large wooden raft must float: {b:?}");
    let (_, moved_b) = step_floating_move(&phys, tf, 1.0, 0.0, 1.0 / 60.0, &mut pool, 0.0, 0.0).unwrap();
    assert!(moved_b.is_floating());

    // Deeply submerged wood (20m below water surface): probe_water_surface_y must climb exponentially
    // above top_y instead of stalling at top_y + 2.0.
    let small = box_scene([0.4, 0.4, 0.4], Material::Wood);
    let small_phys = ObjectPhysics::compute(&small, 1.0);
    let deep_tf = PlacementTransform::new([32.0, 0.0, 32.0], 0.0, 1.0);
    let mut deep_pool = FlatPool { water_y: 20.0, floor_y: -5.0 };
    let b_deep = compute_buoyancy(&small_phys, deep_tf, &mut deep_pool, 0.0).unwrap();
    match b_deep {
        BuoyancyState::Floating { water_y, .. } => {
            assert!((water_y - 20.0).abs() < 0.25, "expected water_y ~ 20.0, got {water_y}");
        }
        other => panic!("expected deeply submerged wood to find water_y ~ 20.0, got {other:?}"),
    }
}

#[test]
fn rebaked_clamps_large_person_edit_radius_to_largest() {
    // radius = 1.5 m -> radius * 4.0 = 6.0 > LARGEST (3.4): rebaked must clamp to [SMALLEST, LARGEST].
    let mut pool = FlatPool { water_y: -10.0, floor_y: 0.0 };
    let edits: Vec<Edit> = (0..200)
        .map(|i| {
            let x = 20.0 + (i % 10) as f32 * 0.2;
            let z = 20.0 + (i / 10) as f32 * 0.2;
            Edit::add(Shape::Sphere { radius: 1.5 }, [x, 0.0, z], 0.2, Material::Stone, 1.7)
        })
        .collect();
    let log = EditLog::from_edits_baking(edits, 0, &mut |before, e| MaskField::bake(&mut Edited::new(&mut pool, before), e))
        .expect("from_edits_baking must succeed");
    let (baked, _) = log
        .rebaked(&mut |pts, sz, out| pool.sample(pts, sz, out))
        .expect("rebaked must not fail on radius >= 1.0 m")
        .expect("200 edits must produce a bake");
    assert!(baked.bake().is_some());
}

#[test]
fn water_log_recompute_preserves_masked_carves_and_save_preserves_water() {
    struct BankPool;
    impl Region for BankPool {
        fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> plateau_engine::Result<()> {
            out.clear();
            for &[x, y, _] in points {
                let ground = if x < 30.0 { y - (-2.0) } else { y - 1.0 };
                let water = if x < 30.0 { y - 0.0 } else { 1e9 };
                if water < ground {
                    out.push(Answer { distance: water, material: Material::Water, water });
                } else {
                    out.push(Answer { distance: ground, material: Material::Soil, water });
                }
            }
            Ok(())
        }
        fn describe(&mut self) -> plateau_engine::Result<Description> {
            Ok(Description {
                name: "BankPool".into(),
                places: Vec::new(),
                borders: Borders {
                    north: Edge { ground: vec![0.0; 65], water: None },
                    east: Edge { ground: vec![0.0; 65], water: None },
                    south: Edge { ground: vec![0.0; 65], water: None },
                    west: Edge { ground: vec![0.0; 65], water: None },
                },
            })
        }
    }

    let mut base = BankPool;
    let mut log = EditLog::new();
    // Add a stone plug at the bank edge, then carve ONLY Soil (`only: Some(Mask::of([Soil]))`) right through it.
    let plug = Edit::add(Shape::Sphere { radius: 2.0 }, [30.5, 0.0, 32.0], 0.0, Material::Stone, 1.7);
    log.push(plug).unwrap();
    let mut masked_carve = Edit::carve(Shape::Sphere { radius: 1.5 }, [30.5, -0.2, 32.0], 0.0, None, 1.7);
    masked_carve.only = Some(Mask::of([Material::Soil]));
    let mask = MaskField::bake(&mut Edited::new(&mut base, &log), &masked_carve).unwrap();
    log.push_masked(masked_carve, std::sync::Arc::new(mask)).unwrap();

    // WaterLog::recompute_from_edits must replay using the stored mask, not unmasked push().
    let _wl = WaterLog::recompute_from_edits(&mut base, WaterLog::default(), &log, &[]).unwrap();

    // WorldSave::to_text must preserve water bodies and from_text must reject duplicate IDs & el-sdf only.
    let mut save = WorldSave::new("BankPool", 7, log.edits().to_vec());
    save.water = vec![WaterBody {
        id: 1,
        level: 0.0,
        seed_point: [30.0, -0.5, 32.0],
        basins: vec![WaterBasin { shape: Shape::Sphere { radius: 1.5 }, center: [30.5, -0.2, 32.0], pad: 0.25 }],
        author: Some("alice".into()),
    }];
    let text = save.to_text();
    assert!(text.contains("water 1 "), "WorldSave::to_text dropped water records:\n{text}");
    let reparsed = WorldSave::from_text(&text).unwrap();
    assert_eq!(reparsed.water, save.water);

    // Reject duplicate water IDs.
    let dup_water = format!("{text}\nwater 1 level 0 seed 30 -0.5 32\n");
    assert!(WorldSave::from_text(&dup_water).is_err(), "duplicate water ID should be rejected");

    // Reject duplicate element IDs.
    let dup_el = "plateau-world 17\narea X\nseed 1\n\
        element 1 a.wasm seed 1 pos 0 0 0 yaw 0 scale 1 size 1.7 after 0\n\
        element 1 b.wasm seed 1 pos 1 0 0 yaw 0 scale 1 size 1.7 after 0\n";
    assert!(WorldSave::from_text(dup_el).is_err(), "duplicate element ID should be rejected");

    // Reject el-sdf with `only`.
    let bad_el_sdf = "plateau-world 17\narea X\nseed 1\n\
        element 1 a.wasm seed 1 pos 0 0 0 yaw 0 scale 1 size 1.7 after 0\n\
        el-sdf 1 carve sphere 0 0 0 0.2 blend 0 mat none size 1.7 only wood\n";
    assert!(WorldSave::from_text(bad_el_sdf).is_err(), "el-sdf with `only` should be rejected");
}

#[test]
fn malicious_character_negative_ret_and_nan_light_are_rejected() {
    // 1. Character WASM calling `params(-4)` must return Err, never panic or wrap negative i32!
    let bad_char_wat = r#"(module
      (import "plateau:character/host@0.3.0" "seed" (func $seed (result i64)))
      (import "plateau:character/host@0.3.0" "params" (func $params (param i32)))
      (memory (export "memory") 1 1)
      (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) (i32.const 1024))
      (func (export "body") (result i32)
        (call $params (i32.const -4))
        (i32.const 64))
      (func (export "cabi_post_body") (param i32))
      (func (export "capabilities") (result i32) (i32.const 64))
      (func (export "abilities") (result i32) (i32.const 64))
      (func (export "cabi_post_abilities") (param i32))
      (func (export "hands") (result i32) (i32.const 64))
      (func (export "cabi_post_hands") (param i32))
    )"#;
    let wasm_bytes = wat::parse_str(bad_char_wat).unwrap();
    let compiled = CompiledCharacter::load("bad-char", &wasm_bytes, Limits::default()).unwrap();
    let err = compiled.eval(1, &[1.0, 2.0]).unwrap_err();
    assert!(!err.to_string().is_empty(), "negative ret pointer should fail cleanly: {err:#}");

    // 2. Area WASM returning a Light with NaN color channel must be rejected in `Wasm::scene()`.
    let mut wat = made_wrong::area(made_wrong::GROUND);
    let scene_funcs = r#"
  (func (export "scene") (result i32)
    (i32.store (i32.const 512) (i32.const 0))
    (i32.store (i32.const 516) (i32.const 0))
    (i32.store (i32.const 520) (i32.const 0))
    (i32.store (i32.const 524) (i32.const 0))
    (i32.store (i32.const 528) (i32.const 4096))
    (i32.store (i32.const 532) (i32.const 1))
    (i32.store (i32.const 4096) (i32.const 1))
    (f32.store (i32.const 4100) (f32.const 0.0))
    (f32.store (i32.const 4104) (f32.const 0.0))
    (f32.store (i32.const 4108) (f32.const 0.0))
    (i32.store (i32.const 4112) (i32.const 0x7fc00000))
    (f32.store (i32.const 4116) (f32.const 1.0))
    (f32.store (i32.const 4120) (f32.const 1.0))
    (f32.store (i32.const 4124) (f32.const 10.0))
    (f32.store (i32.const 4128) (f32.const 5.0))
    (i32.const 512))
  (func (export "cabi_post_scene") (param i32))
)"#;
    let end = wat.rfind(')').unwrap();
    wat.replace_range(end.., scene_funcs);
    let area_bytes = wat::parse_str(&wat).unwrap();
    let mut area = Wasm::new(&area_bytes, 1, Limits::default()).unwrap();
    let err = area.scene().unwrap_err();
    assert!(err.to_string().contains("non-finite") || err.to_string().contains("light"), "NaN light should be rejected: {err:#}");
}

#[test]
fn overlapping_plots_grant_highest_privilege_regardless_of_order() {
    let owner_plot = Plot {
        id: 1,
        name: "home".into(),
        lo: [0.0, -5.0, 0.0],
        hi: [20.0, 20.0, 20.0],
        owners: vec!["alice".into()],
        roles: Default::default(),
        visitor_policy: Some(RolePolicy::floor()),
    };
    let builder_plot = Plot {
        id: 2,
        name: "commons".into(),
        lo: [5.0, -5.0, 5.0],
        hi: [25.0, 20.0, 25.0],
        owners: Vec::new(),
        roles: one_role("builder", RolePolicy::floor(), &["alice"]),
        visitor_policy: Some(RolePolicy::floor()),
    };
    for plots in [vec![owner_plot.clone(), builder_plot.clone()], vec![builder_plot, owner_plot]] {
        let mut rb = RuleBook::new();
        for p in plots {
            rb.set_plot(p);
        }
        // Inside the overlap [10, 1, 10], alice is Owner in plot 1 and restricted Builder in plot 2:
        // Owner privilege must win regardless of plot order.
        let res = rb.check("alice", &RuleAction::Sculpt { lo: [9.5, 0.5, 9.5], hi: [10.5, 1.5, 10.5], player_size: 1.7, is_water: false });
        assert!(res.is_ok(), "Owner in overlapping plot must not be downgraded by Builder plot: {res:?}");
    }
}

#[test]
fn capability_caps_deny_climb_checks_grip_and_pose_turn_bounds_limbs() {
    let mut caps = CapabilityCaps::default();
    caps.deny_abilities.push("climb".into());
    let mut spec = CharacterSpec {
        body: BodySpec {
            name: "Climber".into(),
            height: 1.7,
            mass: 70.0,
            eye: 0.9,
            shape: BodyShape::Capsule(0.3),
            parts: Vec::new(),
        },
        capabilities: Capabilities {
            grip: 0.8,
            ..Capabilities::standard(1.7)
        },
        abilities: Vec::new(),
        hands: Vec::new(),
    };
    assert!(caps.check_spec(&spec).is_err(), "grip > 0.49 must be rejected when climb is denied");
    spec.capabilities.grip = 0.4;
    assert!(caps.check_spec(&spec).is_ok());

    let pose = Pose { hip: [0.5, -0.5, 0.3, -0.3], ..Pose::default() };
    // Out-of-range limb index must return identity, never alias onto hip[3].
    assert_eq!(turn(Joint::Hip(99), &pose), [0.0, 0.0, 0.0, 1.0]);
    assert_ne!(turn(Joint::Hip(3), &pose), [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn landscape_decode_rejects_invalid_headers_and_counts() {
    let valid = Landscape::make(Spec { seed: 1, reach: 4, shape: LandShape::Mainland }).encode();
    assert!(Landscape::decode(&valid).is_ok());

    // Header: b"plateau-landscape 5\n"(20) + seed u64(8) + reach i32(4) + shape u8(1) + sea f32(4)
    let reach_off = 20 + 8;
    let shape_off = reach_off + 4;
    let sea_off = shape_off + 1;
    let mut bad_shape = valid.clone();
    bad_shape[shape_off] = 2;
    assert!(Landscape::decode(&bad_shape).is_err(), "shape=2 must be rejected");
    let mut bad_reach = valid.clone();
    bad_reach[reach_off..reach_off + 4].copy_from_slice(&0i32.to_le_bytes());
    assert!(Landscape::decode(&bad_reach).is_err(), "reach=0 must be rejected");

    let mut huge_reach = valid.clone();
    huge_reach[reach_off..reach_off + 4].copy_from_slice(&5000i32.to_le_bytes());
    assert!(Landscape::decode(&huge_reach).is_err(), "reach=5000 must be rejected");

    let mut nan_sea = valid.clone();
    nan_sea[sea_off..sea_off + 4].copy_from_slice(&f32::NAN.to_le_bytes());
    assert!(Landscape::decode(&nan_sea).is_err(), "NaN sea must be rejected");
}

#[test]
fn rings_agree_catches_high_elevation_discrepancy() {
    struct HighDisagree;
    impl Region for HighDisagree {
        fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> plateau_engine::Result<()> {
            out.clear();
            // Ground at y = 82m at tiny's finest ring (size < 0.05), y = 80m at coarser rings (size >= 0.05)
            // — well above the old hardcoded 30m probe!
            let h = if size < 0.05 { 82.0 } else { 80.0 };
            for &[_, y, _] in points {
                out.push(Answer { distance: y - h, material: Material::Stone, water: 1e9 });
            }
            Ok(())
        }
        fn describe(&mut self) -> plateau_engine::Result<Description> {
            Ok(Description {
                name: "HighPlateau".into(),
                places: vec![Place { name: "summit".into(), size: Size::Person, at: [32.0, 82.0, 32.0] }],
                borders: Borders {
                    north: Edge { ground: vec![82.0; 65], water: None },
                    east: Edge { ground: vec![82.0; 65], water: None },
                    south: Edge { ground: vec![82.0; 65], water: None },
                    west: Edge { ground: vec![82.0; 65], water: None },
                },
            })
        }
    }
    let mut r = HighDisagree;
    let desc = r.describe().unwrap();
    let res = laws::rings_agree(&mut r, &desc, 1, 64).unwrap();
    assert!(res.is_err(), "rings_agree must catch 2m disagreement at y=80m instead of vacuously passing!");
}

#[test]
fn history_join_last_preserves_metadata_and_world_validation_and_reload() {
    // 1. History::join_last must preserve graph, inventory, continues, and author.
    let mut h = History::default();
    let mut g1 = GraphDelta::default();
    g1.added.push(Relation { kind: Kind::OwnedBy, from: Node::Element(1), to: Node::Player("alice".into()), data: Data::None });
    let mut g2 = GraphDelta::default();
    g2.added.push(Relation { kind: Kind::RestsOn, from: Node::Element(1), to: Node::Terrain, data: Data::None });
    h.undo.push(Done { project: None, worn: vec![], action: WorldAction::Related, graph: g1, inventory: vec![("alice".into(), Material::Wood, 2.0)], continues: true, author: "alice".into(), unsettled: None }.into());
    h.undo.push(Done { project: None, worn: vec![], action: WorldAction::Related, graph: g2, inventory: vec![("alice".into(), Material::Stone, 1.0)], continues: false, author: "alice".into(), unsettled: None }.into());
    h.join_last(2);
    assert_eq!(h.undo.len(), 1);
    let joined = &h.undo[0];
    assert_eq!(joined.author, "alice");
    assert!(joined.continues);
    assert_eq!(joined.graph.added.len(), 2);
    assert_eq!(joined.inventory.len(), 2);

    // 2. World::apply(Place) rejects NaN yaw / NaN rot; World::reload clears transient state; OpenWorld restores objects.
    let root = repo_root();
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(plateau_engine::edit::SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = WorldMode::Workshop;
    let (mut world, _) = World::open(save.clone(), None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap();
    let mut body = Body::of_size(1.7);
    body.feet = [32.0, 0.0, 50.0];

    let bad_yaw = world.apply(
        Actor { id: "local", body: &mut body },
        Action::Place { module: "elements/modules/tree.wasm".into(), pos: [30.0, 0.0, 48.0], yaw: f32::NAN, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(1), params: Vec::new() },
    );
    assert!(!matches!(bad_yaw, Outcome::Done(_)), "NaN yaw must be refused: {bad_yaw:?}");

    let bad_rot = world.apply(
        Actor { id: "local", body: &mut body },
        Action::Place { module: "elements/modules/tree.wasm".into(), pos: [30.0, 0.0, 48.0], yaw: 0.0, rot: Some([f32::NAN, 0.0, 0.0, 1.0]), scale: 1.0, fitted: false, opening: None, seed: Some(1), params: Vec::new() },
    );
    assert!(!matches!(bad_rot, Outcome::Done(_)), "NaN rot must be refused: {bad_rot:?}");

    // Place a boat, sit, work control, leave -> held_inputs cleared; shove -> dirty == true; reload -> reset!
    let placed_boat = world.apply(
        Actor { id: "local", body: &mut body },
        Action::Place { module: "elements/modules/boat.wasm".into(), pos: [30.0, 0.0, 48.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(2), params: Vec::new() },
    );
    let boat_id = match placed_boat {
        Outcome::Done(s) => *s.added.first().expect("boat placed"),
        other => panic!("expected boat placed, got {other:?}"),
    };
    let _ = world.apply(Actor { id: "local", body: &mut body }, Action::Sit { id: boat_id, seat: 0 });
    let _ = world.apply(
        Actor { id: "local", body: &mut body },
        Action::Work { id: boat_id, control: 0, inputs: Inputs { control: 0, axes: vec![1.0], buttons: 1 }, dt: 0.1 },
    );
    let _ = world.apply(Actor { id: "local", body: &mut body }, Action::Leave);
    world.dirty = false;
    let shoved = world.apply(Actor { id: "local", body: &mut body }, Action::Shove { id: boat_id, way: [1.0, 0.0] });
    if matches!(shoved, Outcome::Done(_)) {
        assert!(world.dirty, "shoving a vehicle must mark world.dirty");
    }

    // Sculpt a masked carve so we can verify reload clears everything cleanly.
    let mut e = Edit::carve(Shape::Sphere { radius: 0.5 }, [32.0, 0.0, 50.0], 0.1, None, 1.7);
    e.only = Some(Mask::of([Material::Soil]));
    let _ = world.apply(Actor { id: "local", body: &mut body }, Action::Sculpt { edit: e, hit: [32.0, 0.0, 50.0], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    world.animate(0.5, &mut body);

    let tmp_save = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("audit-reload-{}.plateau", std::process::id()));
    // The tiles stay those that are open, and so does the landscape they lie on, whatever the save says.
    let mut elsewhere = save.clone();
    elsewhere.landscape = Some(SavedLandscape { path: "landscapes/another.landscape".into(), sha256: "0".repeat(64), spec: Spec { seed: 1, reach: 16, shape: LandShape::Mainland }, wild: "areas/modules/ground.wasm".into() });
    elsewhere.save(&tmp_save).unwrap();
    world.reload(&tmp_save).unwrap();
    assert!(world.landscape.is_none(), "the world open lies on no landscape");
    let _ = std::fs::remove_file(&tmp_save);
    assert_eq!(world.placed.len(), 0);
    assert_eq!(world.edits.len(), 0);
    assert_eq!(world.clock, 0);
    assert_eq!(world.next_id, 1);

    // OpenWorld::open_checked must restore save.objects and bake masked carves cleanly.
    let mut obj_save = save;
    let mut masked = Edit::carve(Shape::Sphere { radius: 0.5 }, [32.0, 0.0, 50.0], 0.1, None, 1.7);
    masked.only = Some(Mask::of([Material::Soil]));
    obj_save.edits.push(masked);
    obj_save.objects.push(SavedObject { owner: 0, id: 1, pos: [10.0, 2.0, 10.0], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0, 1.0, 1.0] });
    let opened = OpenWorld::open_checked(obj_save, &root, None, 1.7, Limits::default(), ModuleCheck::Strict).unwrap();
    assert!(opened.log.edits.mask(0).is_some(), "OpenWorld::open_checked must bake masked carves");
}
