//! Phase L integration tests (`WORLD_PLAN.md`): player-made characters (`plateau:character@0.2.0`),
//! wall climbing, slow/strong carrying, mid-session swaps, room checks, `RuleBook` capability caps,
//! world graph `plays_as` + `owned_by`, save/reload SHA-256 verification, and bit-for-bit log replay.

use std::path::{Path, PathBuf};

use plateau_engine::body::{Body, Intent};
use plateau_engine::character::{CapabilityCaps, CharacterSpec, CompiledCharacter, check_character};
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::graph::{Kind, Node};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::rules::LOCAL_PLAYER;
use plateau_engine::{Limits, Region, SIZES, laws};

const SEED: u64 = 7;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn nimble_path() -> &'static str {
    "characters/modules/nimble-tiny.wasm"
}

fn strong_path() -> &'static str {
    "characters/modules/strong-person.wasm"
}

fn open_garden() -> World {
    let root = repo();
    let mut save = WorldSave::new("The walled garden", SEED, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: SEED });
    let (world, _) = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, SIZES[1].1).expect("open garden");
    world
}

fn tmp_dir(name: &str) -> PathBuf {
    let d = repo().join("target/test-characters").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn carried_characters_pass_check_bounds_and_nans_unseen() {
    let root = repo();
    for rel in [nimble_path(), strong_path()] {
        let bytes = std::fs::read(root.join(rel)).expect(rel);
        assert!(check_character(&bytes).is_ok(), "{rel} failed check_character");
        let compiled = CompiledCharacter::load(rel, &bytes, Limits::default()).expect("load");
        let spec = compiled.eval(SEED, &[]).expect("eval");
        assert!(spec.validate().is_ok());
        assert!(laws::character_nans_unseen(&bytes, SEED, &[]).unwrap().is_ok(), "{rel} failed nans_unseen");
    }

    // Disallowed import (wasi / host outside plateau:character/host@0.2.0) must be refused.
    let bad_wasm = wat_bytes_importing("env", "forbidden");
    assert!(check_character(&bad_wasm).is_err(), "module with unknown import must be rejected");
}

#[test]
fn articulated_meshes_decode_into_joints_and_parts() {
    use plateau_engine::character::Joint;

    let root = repo();
    let load = |rel: &str| {
        let bytes = std::fs::read(root.join(rel)).expect(rel);
        CompiledCharacter::load(rel, &bytes, Limits::default()).expect("load").eval(SEED, &[]).expect("eval")
    };

    // The nimble tiny is a biped with real limbs: root torso, neck head, 2 shoulders + 2 elbows
    // (arms with hands), 2 hips + 2 knees (legs with boots).
    let tiny = load(nimble_path());
    let joints: Vec<Joint> = tiny.body.parts.iter().map(|p| p.joint).collect();
    assert_eq!(joints.iter().filter(|j| **j == Joint::Root).count(), 1, "one root part: {joints:?}");
    assert_eq!(joints.iter().filter(|j| **j == Joint::Neck).count(), 1);
    for j in [Joint::Shoulder(0), Joint::Shoulder(1), Joint::Elbow(0), Joint::Elbow(1), Joint::Hip(0), Joint::Hip(1), Joint::Knee(0), Joint::Knee(1)] {
        assert!(joints.contains(&j), "nimble-tiny should have {j:?}, got {joints:?}");
    }
    for p in &tiny.body.parts {
        assert!(!p.mesh.vertices.is_empty() && !p.mesh.indices.is_empty());
        assert!(p.pivot[1] >= -0.1 * tiny.body.height && p.pivot[1] <= tiny.body.height + 0.1 * tiny.body.height);
    }

    // The badger is a quadruped: root body, tail, neck head, and 4 hips + 4 knees (front paws with
    // claws ride the front knees).
    let badger = load("made/characters/badger/character.wasm");
    let bjoints: Vec<Joint> = badger.body.parts.iter().map(|p| p.joint).collect();
    assert_eq!(bjoints.iter().filter(|j| **j == Joint::Root).count(), 1, "one root part: {bjoints:?}");
    assert_eq!(bjoints.iter().filter(|j| **j == Joint::Tail).count(), 1);
    assert_eq!(bjoints.iter().filter(|j| **j == Joint::Neck).count(), 1);
    for i in 0..4 {
        assert!(bjoints.contains(&Joint::Hip(i)) && bjoints.contains(&Joint::Knee(i)), "badger should have leg {i}, got {bjoints:?}");
    }

    // The strong person is articulated too: a root torso, a neck, two arms and two legs.
    let strong = load(strong_path());
    let sjoints: Vec<Joint> = strong.body.parts.iter().map(|p| p.joint).collect();
    assert_eq!(sjoints.iter().filter(|j| **j == Joint::Root).count(), 1, "one root part: {sjoints:?}");
    assert!(sjoints.contains(&Joint::Neck));
    for i in 0..2 {
        assert!(sjoints.contains(&Joint::Shoulder(i)) && sjoints.contains(&Joint::Elbow(i)), "arm {i}: {sjoints:?}");
        assert!(sjoints.contains(&Joint::Hip(i)) && sjoints.contains(&Joint::Knee(i)), "leg {i}: {sjoints:?}");
    }

    // Validation refuses a limb index beyond the cap and an out-of-range pivot.
    let mut bad = tiny.clone();
    bad.body.parts[0].joint = Joint::Hip(8);
    assert!(bad.validate().is_err(), "limb index 8 must be refused");
    let mut bad = tiny.clone();
    bad.body.parts[0].pivot[1] = 100.0 * tiny.body.height;
    assert!(bad.validate().is_err(), "pivot above the character must be refused");
}

fn carried(rel: &str) -> CharacterSpec {
    let bytes = std::fs::read(repo().join(rel)).expect(rel);
    CompiledCharacter::load(rel, &bytes, Limits::default()).expect("load").eval(SEED, &[]).expect("eval")
}

const BADGER: &str = "made/characters/badger/character.wasm";

#[test]
fn every_part_of_the_carried_characters_keeps_its_tint() {
    for rel in [nimble_path(), strong_path(), BADGER] {
        for p in carried(rel).body.parts {
            assert!(p.mesh.vertices.iter().all(|v| v.tint != [255; 3]), "{rel}: {:?} has untinted vertices", p.joint);
        }
    }
}

#[test]
fn a_rig_hangs_each_joint_from_the_nearest_one_the_character_has() {
    use plateau_engine::character::{Joint, Part};
    let parent = |spec: &CharacterSpec, j: Joint| spec.body.rig().iter().find(|r| r.joint == j).expect("in the rig").parent;

    // None of the carried characters has a chest, so nothing may hang from one.
    for rel in [nimble_path(), strong_path(), BADGER] {
        let spec = carried(rel);
        for r in spec.body.rig() {
            let has = |j| spec.body.parts.iter().any(|p| p.joint == j);
            assert!(has(r.joint) && r.parent.is_none_or(has), "{rel}: {r:?} turns about a joint it does not have");
        }
        assert_eq!(parent(&spec, Joint::Neck), None, "{rel}");
    }

    let mut spec = carried(strong_path());
    assert_eq!(parent(&spec, Joint::Elbow(0)), Some(Joint::Shoulder(0)));
    assert_eq!(parent(&spec, Joint::Knee(1)), Some(Joint::Hip(1)));
    assert_eq!(parent(&spec, Joint::Shoulder(0)), None);

    // With a chest, the neck and shoulders hang from it, and it comes before them.
    let torso = spec.body.parts.iter().find(|p| p.joint == Joint::Root).unwrap().mesh.clone();
    spec.body.parts.push(Part { joint: Joint::Chest, pivot: [0.0, 1.0, 0.0], mesh: torso });
    assert_eq!(parent(&spec, Joint::Neck), Some(Joint::Chest));
    assert_eq!(parent(&spec, Joint::Shoulder(1)), Some(Joint::Chest));
    let rig = spec.body.rig();
    let at = |j| rig.iter().position(|r| r.joint == j).unwrap();
    assert!(at(Joint::Chest) < at(Joint::Shoulder(0)) && at(Joint::Shoulder(0)) < at(Joint::Elbow(0)));

    // An elbow without its shoulder hangs from the next joint up.
    spec.body.parts.retain(|p| p.joint != Joint::Shoulder(0));
    assert_eq!(parent(&spec, Joint::Elbow(0)), Some(Joint::Chest));
    spec.body.parts.retain(|p| p.joint != Joint::Chest);
    assert_eq!(parent(&spec, Joint::Elbow(0)), None);
}

#[test]
fn legs_and_sitting_follow_the_rig() {
    use plateau_engine::character::Joint;
    let badger = carried(BADGER).body;
    let legs = badger.legs();
    assert_eq!(legs.len(), 4);
    assert!(legs[0].tilt > 0.1 && legs[2].tilt < -0.1, "front legs lean forward, back legs back: {legs:?}");
    // The belly's underside, 8 cm up on a 40 cm body.
    assert!((badger.seat_drop() - 0.2).abs() < 0.01, "{}", badger.seat_drop());

    let mut strong = carried(strong_path()).body;
    assert_eq!(strong.legs().len(), 2);
    assert!((strong.seat_drop() - 0.53 / 1.85).abs() < 0.01, "{}", strong.seat_drop());

    // Without hips there are no legs to move, and nothing is lowered.
    strong.parts.retain(|p| p.joint == Joint::Root);
    assert!(strong.legs().is_empty());
    assert_eq!(strong.seat_drop(), 0.0);
}

#[test]
fn a_module_made_for_an_earlier_interface_is_refused_saying_so() {
    let old = wat_bytes_importing("plateau:character/host@0.1.0", "seed");
    let why = check_character(&old).expect_err("refused").join("; ");
    assert!(why.contains("made for plateau:character/host@0.1.0") && why.contains("build it again"), "{why}");
}

/// Minimal wasm binary importing `module::name () -> ()`, built by hand (no extra crate).
fn wat_bytes_importing(module: &str, name: &str) -> Vec<u8> {
    let mut b = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
    // Type section: 1 func type () -> ()
    b.extend([0x01, 0x04, 0x01, 0x60, 0x00, 0x00]);
    // Import section: 1 import, a func of type 0 (both names under 128 bytes)
    let mut imp = vec![0x01];
    imp.push(module.len() as u8);
    imp.extend(module.as_bytes());
    imp.push(name.len() as u8);
    imp.extend(name.as_bytes());
    imp.extend([0x00, 0x00]);
    b.push(0x02);
    b.push(imp.len() as u8);
    b.extend(imp);
    b
}

#[test]
fn nimble_tiny_climbs_vertical_stone_wall_while_standard_tiny_cannot() {
    let mut world = open_garden();
    let east_yaw = -std::f32::consts::FRAC_PI_2; // forward = (+1, 0)

    // Add a clean vertical stone block (0.12 m tall, >7x tiny height) on the garden lawn at x = 33.0.
    let mut builder_body = Body::standing(&mut world.combined(), [33.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let ground_y = builder_body.feet[1] as f32;
    let wall_edit = plateau_engine::edit::Edit::add(
        plateau_engine::edit::Shape::Box { half: [0.06, 0.06, 0.25], round: 0.0 },
        [33.0, ground_y + 0.06, 44.0],
        0.0,
        plateau_engine::Material::Stone,
        SIZES[1].1,
    );
    assert!(world
        .apply(
            Actor { id: LOCAL_PLAYER, body: &mut builder_body },
            Action::Sculpt {
                edit: wall_edit,
                hit: [33.0, ground_y, 44.0],
                tool: plateau_engine::physics::Tool::All,
                target: plateau_engine::live::SculptTarget::Terrain { aimed: None },
            },
        )
        .is_done());

    // Standard tiny starts 1 cm in front of the west face (x = 32.94) and walks straight into it.
    let mut plain = Body::standing(&mut world.combined(), [32.925, ground_y as f64 + 0.5, 44.0], SIZES[0].1).unwrap();
    plain.yaw = east_yaw;
    let plain_start_y = plain.feet[1];
    for _ in 0..240 {
        plain.step(&mut world.combined(), Intent { forward: 1.0, ..Default::default() }, 1.0 / 30.0).unwrap();
    }

    // Nimble tiny starts at the exact same spot and walks forward into the sheer 0.12 m wall: climbs right to the top!
    let mut climber = Body::standing(&mut world.combined(), [32.925, ground_y as f64 + 0.5, 44.0], SIZES[0].1).unwrap();
    climber.yaw = east_yaw;
    let out = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut climber },
        Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None },
    );
    assert!(out.is_done(), "Become nimble-tiny failed: {out:?}");
    assert!(climber.climb_grip() >= 0.9, "nimble-tiny should have climb grip");
    let climb_start_y = climber.feet[1];
    for _ in 0..240 {
        climber.step(&mut world.combined(), Intent { forward: 1.0, ..Default::default() }, 1.0 / 30.0).unwrap();
    }

    let plain_gain = plain.feet[1] - plain_start_y;
    let climb_gain = climber.feet[1] - climb_start_y;
    assert!(plain_gain < 0.02, "standard tiny should not climb vertical wall (gained {plain_gain:.4} m)");
    assert!(climb_gain > 0.10, "nimble-tiny should climb up onto the 0.12 m stone wall (gained {climb_gain:.4} m)");
}

#[test]
fn strong_person_is_slower_yet_carries_heavier_and_faster_under_load() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let std_walk = body.walk_speed();
    let std_strength = world.player_strength_kg(LOCAL_PLAYER, body.size);

    // Place a medium-heavy uprootable tree (scale 0.85) nearby.
    let place = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Place {
            module: "elements/modules/tree.wasm".into(),
            pos: [32.0, 0.0, 41.0],
            yaw: 0.0,
            rot: None,
            scale: 0.85,
            fitted: false,
            opening: None,
            seed: Some(11),
            params: Vec::new(),
        },
    );
    let tree_id = match place {
        Outcome::Done(s) => s.added[0],
        other => panic!("place tree failed: {other:?}"),
    };

    // Standard person cannot uproot a rooted tree of this mass without chopping.
    let std_grab = world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Grab { id: tree_id });
    assert!(matches!(std_grab, Outcome::Denied(_)), "standard person should not uproot rooted 0.85x tree: {std_grab:?}");

    // Become Strong Person: walks slower, carries much heavier, and can uproot the tree!
    let became = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Become { module: strong_path().into(), params: Vec::new(), seed: None },
    );
    assert!(became.is_done(), "Become strong-person failed: {became:?}");
    assert!(body.walk_speed() < std_walk, "strong person ({}) should walk slower than standard ({std_walk})", body.walk_speed());
    assert!(
        world.player_strength_kg(LOCAL_PLAYER, body.size) > std_strength * 2.0,
        "strong person should have >2x carry strength"
    );

    let strong_grab = world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Grab { id: tree_id });
    assert!(strong_grab.is_done(), "strong person should uproot & carry tree: {strong_grab:?}");
    let loaded_pace = world.carry_speed_factor(LOCAL_PLAYER, body.size);
    assert!(loaded_pace > 0.85, "strong person carrying tree should keep high pace ({loaded_pace})");

    // Owned_by stays on the player (`@local`), while `plays_as` points to strong-person.
    assert_eq!(world.graph.owner_of(tree_id), Some(LOCAL_PLAYER));
    assert_eq!(world.graph.character_of(LOCAL_PLAYER), Some(strong_path()));
}

#[test]
fn mid_session_swap_drops_heavy_held_refuses_tight_growth_and_undoes_cleanly() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();

    // Become strong-person, place a bridge plank (solid unrooted wood), and pick it up.
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Become { module: strong_path().into(), params: Vec::new(), seed: None }).is_done());
    let placed = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Place {
            module: "elements/modules/bridge.wasm".into(),
            pos: [32.0, 0.0, 41.0],
            yaw: 0.0,
            rot: None,
            scale: 0.7,
            fitted: false,
            opening: None,
            seed: Some(3),
            params: Vec::new(),
        },
    );
    let bridge_id = match placed {
        Outcome::Done(s) => s.added[0],
        other => panic!("place bridge failed: {other:?}"),
    };
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Grab { id: bridge_id }).is_done());
    assert!(world.held.is_some());

    // Swap mid-session to nimble-tiny: cannot hold the bridge, so it is dropped cleanly onto the ground!
    let swap = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None },
    );
    assert!(swap.is_done(), "swap to nimble-tiny failed: {swap:?}");
    assert!(world.held.is_none(), "heavy held bridge must be dropped on swap to nimble-tiny");
    assert_eq!(world.graph.character_of(LOCAL_PLAYER), Some(nimble_path()));
    assert_eq!(world.graph.owner_of(bridge_id), Some(LOCAL_PLAYER), "ownership stays with player across swaps");
    assert!(laws::body_clear(&mut world.combined(), &body).unwrap().is_ok());
    assert!(laws::world_graph(&mut world).unwrap().is_ok());

    // Undo restores strong-person and graph `plays_as`.
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Undo).is_done());
    assert_eq!(world.graph.character_of(LOCAL_PLAYER), Some(strong_path()));
    assert!((body.size - 1.85).abs() < 1e-3);

    // Redo switches back to nimble-tiny.
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Redo).is_done());
    assert_eq!(world.graph.character_of(LOCAL_PLAYER), Some(nimble_path()));
    assert!((body.size - 0.017).abs() < 1e-4);

    // Move nimble-tiny into the garden's tiny cave behind the crack, then try to become strong-person: must be REFUSED!
    let desc = world.region.describe().unwrap();
    let cave = desc.places.iter().find(|p| p.size == plateau_engine::Size::Tiny).expect("tiny cave place");
    body.feet = cave.at.map(|c| c as f64);
    assert!(laws::body_clear(&mut world.combined(), &body).unwrap().is_ok(), "nimble-tiny should fit inside the cave");

    let refused = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Become { module: strong_path().into(), params: Vec::new(), seed: None },
    );
    assert!(matches!(refused, Outcome::Denied(_)), "growing to strong-person inside tiny cave must be refused, got {refused:?}");
    assert_eq!(world.graph.character_of(LOCAL_PLAYER), Some(nimble_path()), "character must remain nimble-tiny after refusal");
    assert!((body.size - 0.017).abs() < 1e-4, "body size must stay 0.017 m after refusal");
    assert!(laws::body_clear(&mut world.combined(), &body).unwrap().is_ok());
}

#[test]
fn area_caps_clamp_character_and_save_reload_checks_sha256() {
    let dir = tmp_dir("caps-and-save");
    let mut world = open_garden();
    let caps = CapabilityCaps {
        max_height: Some(1.4),
        max_speed: Some(0.8),
        max_strength: Some(900.0),
        deny_abilities: vec!["heavy-shove".into()],
    };
    world.rules.set_caps([0, 0], caps.clone());

    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let out = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Become { module: strong_path().into(), params: Vec::new(), seed: None },
    );
    assert!(out.is_done(), "Become under caps failed: {out:?}");

    let active = world.active_character(LOCAL_PLAYER).expect("active character");
    assert!(laws::character_within_caps(&active.spec, &caps).is_ok(), "clamped spec must satisfy character_within_caps");
    assert!(active.spec.body.height <= 1.4 + 1e-5);
    assert!(active.spec.capabilities.walk <= 0.8 + 1e-5);
    assert!(active.spec.capabilities.run <= 0.8 + 1e-5);
    assert!(active.spec.capabilities.strength <= 900.0 + 1e-4);
    assert!(active.spec.abilities.iter().all(|a| a.name != "heavy-shove"));

    // Save sealed `.plateau`, verify text contains `caps` and `character @local ... sha256 ...`, then reload.
    let save_path = dir.join("world.plateau");
    world.save(&save_path).expect("save world");
    let text = std::fs::read_to_string(&save_path).unwrap();
    assert!(text.contains("caps 0 0 "), "save should record caps:\n{text}");
    assert!(text.contains("character @local characters/modules/strong-person.wasm sha256 "), "save should record character:\n{text}");
    assert!(text.contains("rel plays_as @local char:characters/modules/strong-person.wasm"), "save should record plays_as:\n{text}");

    let loaded = WorldSave::load(&save_path).expect("parse save");
    let (reloaded, _) = World::open(loaded.clone(), None, &repo(), Limits::default(), ModuleCheck::Strict, SIZES[1].1).expect("reopen world");
    assert_eq!(reloaded.rules.capability_caps([0, 0]), caps);
    assert_eq!(reloaded.active_character(LOCAL_PLAYER), world.active_character(LOCAL_PLAYER));
    assert_eq!(reloaded.graph.character_of(LOCAL_PLAYER), Some(strong_path()));

    // Tampering with the recorded character SHA-256 must fail under ModuleCheck::Strict.
    let mut tampered = loaded;
    tampered.characters[0].sha256 = Some("0".repeat(64));
    for m in &mut tampered.modules {
        if m.path == strong_path() {
            m.sha256 = "0".repeat(64);
        }
    }
    assert!(
        World::open(tampered, None, &repo(), Limits::default(), ModuleCheck::Strict, SIZES[1].1).is_err(),
        "tampered character hash must be rejected under Strict check"
    );
}

#[test]
fn character_session_replays_bit_for_bit() {
    let dir = tmp_dir("replay");
    let log_path = dir.join("session.jsonl");
    let start_path = dir.join("start.plateau");

    let mut world = open_garden();
    world.save(&start_path).unwrap();
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));

    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let steps = [
        Action::Become { module: strong_path().into(), params: Vec::new(), seed: None },
        Action::Place {
            module: "elements/modules/bridge.wasm".into(),
            pos: [32.0, 0.0, 41.0],
            yaw: 0.0,
            rot: None,
            scale: 0.7,
            fitted: false,
            opening: None,
            seed: Some(5),
            params: Vec::new(),
        },
        Action::Grab { id: 1 },
        Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None },
        Action::Undo,
        Action::Redo,
    ];
    for act in steps {
        let out = world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, act);
        assert!(out.is_done(), "session step failed: {out:?}");
    }
    // Also log a refused growth inside the tiny cave.
    let desc = world.region.describe().unwrap();
    let cave = desc.places.iter().find(|p| p.size == plateau_engine::Size::Tiny).unwrap();
    body.feet = cave.at.map(|c| c as f64);
    let refused = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Become { module: strong_path().into(), params: Vec::new(), seed: None },
    );
    assert!(matches!(refused, Outcome::Denied(_)));

    let mut expected_save = world.to_save();
    expected_save.seal(&repo()).unwrap();
    let expected_text = expected_save.to_text();
    world.set_log(None);

    // Replay from start.plateau + session.jsonl and assert bit-exact world save equality!
    let start_save = WorldSave::load(&start_path).unwrap();
    let (mut replayed, _) = World::open(start_save, None, &repo(), Limits::default(), ModuleCheck::Strict, SIZES[1].1).unwrap();
    let lines = ActionLog::read(&log_path).unwrap();
    replay(&mut replayed, &lines).expect("replay must match every logged outcome");

    let mut actual_save = replayed.to_save();
    actual_save.seal(&repo()).unwrap();
    assert_eq!(actual_save.to_text(), expected_text, "replayed save must match bit-for-bit");
    assert!(replayed.graph.contains(&plateau_engine::graph::Relation::new(
        Kind::PlaysAs,
        Node::Player(LOCAL_PLAYER.into()),
        Node::Character(nimble_path().into()),
    )));
    assert!(Path::new(&log_path).exists());
}

#[test]
fn quadruped_balls_character_fits_open_ground_and_refuses_tiny_cave() {
    use plateau_engine::character::{Ball, BodyShape, BodySpec, Capabilities, CharacterSpec, Joint, Part};
    use plateau_engine::MeshData;

    let mut world = open_garden();
    // Exact quadruped ball layout of a 40 cm badger (nose ball extends to z = -0.32, r = 0.09).
    let badger = CharacterSpec {
        body: BodySpec {
            name: "Badger".into(),
            height: 0.40,
            mass: 12.0,
            eye: 0.70,
            shape: BodyShape::Balls(vec![
                Ball { center: [0.0, 0.15, 0.12], radius: 0.15 },
                Ball { center: [0.0, 0.15, -0.10], radius: 0.15 },
                Ball { center: [0.0, 0.26, -0.32], radius: 0.09 },
            ]),
            parts: vec![Part { joint: Joint::Root, pivot: [0.0; 3], mesh: MeshData::default() }],
        },
        capabilities: Capabilities::standard(0.40),
        abilities: Vec::new(),
    };
    assert!((badger.body.shape.radius() - 0.15).abs() < 1e-5, "quadruped radius should be max ball radius, not nose-to-tail length");

    // Standing at the garden start (32, _, 60) on open grass: must fit cleanly!
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 60.0], SIZES[1].1).unwrap();
    assert!(
        Body::fits_spec(&mut world.combined(), body.feet, body.yaw, &badger).unwrap(),
        "40 cm quadruped badger must have room on open grass at {:?}",
        body.feet
    );
    body.apply_character(&badger);
    assert!(laws::body_clear(&mut world.combined(), &body).unwrap().is_ok());

    // Walking forward 2 seconds on the lawn moves cleanly without getting stuck.
    let start_z = body.feet[2];
    for _ in 0..60 {
        body.step(&mut world.combined(), Intent { forward: 1.0, ..Default::default() }, 1.0 / 30.0).unwrap();
    }
    assert!(start_z - body.feet[2] > 0.3, "badger should walk forward smoothly across grass");

    // Inside the tiny cave, a 40 cm badger must be refused.
    let desc = world.region.describe().unwrap();
    let cave = desc.places.iter().find(|p| p.size == plateau_engine::Size::Tiny).unwrap();
    assert!(
        !Body::fits_spec(&mut world.combined(), cave.at.map(|c| c as f64), 0.0, &badger).unwrap(),
        "40 cm badger must NOT fit inside the tiny cave"
    );
}
