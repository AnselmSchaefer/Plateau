//! Phase L integration tests (`WORLD_PLAN.md`): player-made characters (`plateau:character@0.3.0`),
//! wall climbing, slow/strong carrying, mid-session swaps, room checks, `RuleBook` capability caps,
//! world graph `plays_as` + `owned_by`, save/reload SHA-256 verification, and bit-for-bit log replay.

use std::path::{Path, PathBuf};

use plateau_engine::body::{Body, Intent};
use plateau_engine::character::{CapabilityCaps, CharacterSpec, CompiledCharacter, check_character};
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::graph::{Kind, Node};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Limits, Region, SIZES, laws};

/// The one player of a world played alone.
const LOCAL_PLAYER: &str = "local";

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

    // Disallowed import (wasi / host outside plateau:character/host@0.3.0) must be refused.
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

    // Nothing turns about a joint its character does not have. The people have chests; the
    // badger has none, so its head hangs from its body.
    for rel in [nimble_path(), strong_path(), BADGER] {
        let spec = carried(rel);
        for r in spec.body.rig() {
            let has = |j| spec.body.parts.iter().any(|p| p.joint == j);
            assert!(has(r.joint) && r.parent.is_none_or(has), "{rel}: {r:?} turns about a joint it does not have");
        }
        let chest = if rel == BADGER { None } else { Some(Joint::Chest) };
        assert_eq!(parent(&spec, Joint::Neck), chest, "{rel}");
    }

    let mut spec = carried(strong_path());
    assert_eq!(parent(&spec, Joint::Elbow(0)), Some(Joint::Shoulder(0)));
    assert_eq!(parent(&spec, Joint::Knee(1)), Some(Joint::Hip(1)));
    assert_eq!(parent(&spec, Joint::Ankle(1)), Some(Joint::Knee(1)));
    assert_eq!(parent(&spec, Joint::Shoulder(0)), Some(Joint::Chest));

    // Without a chest, the neck and shoulders hang from the body; with one, from it, and it comes
    // before them.
    let chest = spec.body.parts.iter().position(|p| p.joint == Joint::Chest).unwrap();
    let torso = spec.body.parts.remove(chest);
    assert_eq!(parent(&spec, Joint::Shoulder(0)), None);
    assert_eq!(parent(&spec, Joint::Neck), None);
    spec.body.parts.push(Part { joint: Joint::Chest, pivot: torso.pivot, mesh: torso.mesh });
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
    // Its legs stand straight, each ending at its ankle (3.5 cm up), the hip 17 cm up.
    assert!(legs.iter().all(|l| l.tilt.abs() < 1e-3 && (l.hip - 0.135 / 0.4).abs() < 1e-3), "{legs:?}");
    // The belly's underside, about 7 cm up on a 40 cm body.
    assert!((badger.seat_drop() - 0.18).abs() < 0.02, "{}", badger.seat_drop());

    let mut strong = carried(strong_path()).body;
    assert_eq!(strong.legs().len(), 2);
    // The underside of its trousers, 0.81 m up: seated, that rests on the seat.
    assert!((strong.seat_drop() - 0.81 / 1.85).abs() < 0.02, "{}", strong.seat_drop());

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
    assert!(world.held_by(LOCAL_PLAYER).is_some());

    // Swap mid-session to nimble-tiny: cannot hold the bridge, so it is dropped cleanly onto the ground!
    let swap = world.apply(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None },
    );
    assert!(swap.is_done(), "swap to nimble-tiny failed: {swap:?}");
    assert!(world.held_by(LOCAL_PLAYER).is_none(), "heavy held bridge must be dropped on swap to nimble-tiny");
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
    // The same character, held to the caps of tile [0, 0] until it is asked where the body is.
    let (a, b) = (reloaded.active_character(LOCAL_PLAYER).unwrap(), world.active_character(LOCAL_PLAYER).unwrap());
    assert_eq!((&a.module, &a.sha256, &a.spec, &a.raw, a.own), (&b.module, &b.sha256, &b.spec, &b.raw, b.own));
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
        hands: Vec::new(),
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

/// Undone where the old body has no room, a change of character is kept to undo once there is
/// room, not lost (review of 2026-12-03).
#[test]
fn an_undo_without_room_is_kept_for_later() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let open_ground = body.feet;
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None }).is_done());
    let desc = world.region.describe().unwrap();
    let cave = desc.places.iter().find(|p| p.size == plateau_engine::Size::Tiny).expect("tiny cave place");
    body.feet = cave.at.map(|c| c as f64);
    let refused = world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Undo);
    assert!(matches!(refused, Outcome::Unchanged(_)), "no room for a person in the cave: {refused:?}");
    assert!((body.size - 0.017).abs() < 1e-4);
    body.feet = open_ground;
    let undone = world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Undo);
    assert!(undone.is_done(), "out in the open the undo is still there: {undone:?}");
    assert!((body.size - SIZES[1].1).abs() < 1e-4 && body.profile.is_none());
    assert!(world.active_character(LOCAL_PLAYER).is_none());
}

/// `J` goes round yourself, each character, and yourself again: `Unbecome` makes the player the
/// height they were before they became any (review of 2026-12-03: `J` never came back).
#[test]
fn unbecome_makes_the_player_themself_again() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let act = |world: &mut World, body: &mut Body, a: Action| world.apply(Actor { id: LOCAL_PLAYER, body }, a);
    assert!(matches!(act(&mut world, &mut body, Action::Unbecome), Outcome::Unchanged(_)), "already yourself");
    assert!(act(&mut world, &mut body, Action::Become { module: strong_path().into(), params: Vec::new(), seed: None }).is_done());
    assert!(act(&mut world, &mut body, Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None }).is_done());
    assert_eq!(world.active_character(LOCAL_PLAYER).unwrap().own, SIZES[1].1, "the height before any character is kept");
    let back = act(&mut world, &mut body, Action::Unbecome);
    assert!(back.is_done(), "{back:?}");
    assert!(world.active_character(LOCAL_PLAYER).is_none());
    assert!((body.size - SIZES[1].1).abs() < 1e-4 && body.profile.is_none());
    assert_eq!(world.graph.character_of(LOCAL_PLAYER), None, "plays_as is gone");
    assert!(laws::world_graph(&mut world).unwrap().is_ok());
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert_eq!(world.graph.character_of(LOCAL_PLAYER), Some(nimble_path()));
    assert!((body.size - 0.017).abs() < 1e-4);
    assert!(act(&mut world, &mut body, Action::Redo).is_done());
    assert!(world.active_character(LOCAL_PLAYER).is_none() && (body.size - SIZES[1].1).abs() < 1e-4);
}

/// A made character is as tall as it is made: the size keys do not grow it past the world, its
/// caps and its log (review of 2026-12-03).
#[test]
fn a_character_does_not_change_size_by_itself() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None }).is_done());
    let strength = body.strength_kg();
    body.grow_to(&mut world.combined(), SIZES[1].1).unwrap();
    assert!(body.change.is_none() && body.blocked, "growing is refused");
    for _ in 0..60 {
        body.step(&mut world.combined(), Intent::default(), 1.0 / 30.0).unwrap();
    }
    assert!((body.size - 0.017).abs() < 1e-4 && body.strength_kg() == strength);
}

/// A character is held to the caps of the tile it stands in, as it walks from one to another, and
/// a load holds it where the body is (review of 2026-12-03: only where it became one, and a load
/// always used tile [0, 0]).
#[test]
fn caps_hold_where_the_body_stands() {
    let dir = tmp_dir("caps-per-tile");
    let mut world = open_garden();
    let caps = CapabilityCaps { max_strength: Some(100.0), deny_abilities: vec!["shove".into()], ..CapabilityCaps::default() };
    world.rules.set_caps([1, 0], caps.clone());
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Become { module: strong_path().into(), params: Vec::new(), seed: None }).is_done());
    let free = world.player_strength_kg(LOCAL_PLAYER, body.size);
    assert!(free > 1000.0 && body.shove_impulse() > 0.0);
    // Into the next tile east.
    body.feet[0] += plateau_engine::WIDTH as f64;
    let said = world.hold_to_caps(LOCAL_PLAYER, &mut body);
    assert!(said.is_some_and(|s| s.contains("held")));
    assert!(world.player_strength_kg(LOCAL_PLAYER, body.size) <= 100.0 && body.strength_kg() <= 100.0);
    assert_eq!(body.shove_impulse(), 0.0, "shoving is denied here");
    assert!(laws::character_within_caps(&world.active_character(LOCAL_PLAYER).unwrap().spec, &caps).is_ok());
    assert!(laws::characters_within_caps(&world).is_ok());
    // Saved there and opened again: held to where the body is once it is asked.
    let path = dir.join("world.plateau");
    world.save(&path).unwrap();
    let (mut reloaded, _) = World::open(WorldSave::load(&path).unwrap(), None, &repo(), Limits::default(), ModuleCheck::Strict, SIZES[1].1).unwrap();
    assert_eq!(reloaded.active_character(LOCAL_PLAYER).unwrap().own, SIZES[1].1, "the player's own height is saved");
    let mut again = body.clone();
    reloaded.sync_body_profile(LOCAL_PLAYER, &mut again);
    let _ = reloaded.hold_to_caps(LOCAL_PLAYER, &mut again);
    assert!(reloaded.player_strength_kg(LOCAL_PLAYER, again.size) <= 100.0);
    // Back west, free again.
    body.feet[0] -= plateau_engine::WIDTH as f64;
    assert!(world.hold_to_caps(LOCAL_PLAYER, &mut body).is_some());
    assert_eq!(world.player_strength_kg(LOCAL_PLAYER, body.size), free);
}

/// A height cap shrinks a character's look and rig with its body (review of 2026-12-03).
#[test]
fn a_height_cap_shrinks_the_mesh_and_rig_too() {
    let bytes = std::fs::read(repo().join(strong_path())).unwrap();
    let raw = CompiledCharacter::load("strong", &bytes, Limits::default()).unwrap().eval(SEED, &[]).unwrap();
    let held = CapabilityCaps { max_height: Some(0.9), ..CapabilityCaps::default() }.clamp_spec(&raw);
    let ratio = held.body.height / raw.body.height;
    let top = |s: &CharacterSpec| s.body.parts.iter().flat_map(|p| p.mesh.vertices.iter().map(|v| v.pos[1])).fold(0.0f32, f32::max);
    assert!((top(&held) - ratio * top(&raw)).abs() < 1e-4, "the mesh is as tall as the body");
    let (a, b) = (raw.body.legs(), held.body.legs());
    assert!((a[0].hip - b[0].hip).abs() < 1e-4, "the legs keep their proportions: {:?} {:?}", a[0], b[0]);
    assert!(held.effective_shove() <= raw.effective_shove() * ratio + 1e-5);
    assert!(held.validate().is_ok(), "{:?}", held.validate());
}

/// The strong person's shove (an ability, phase L) moves a loose log through the one move; a person
/// without the ability cannot, and undo puts it back.
#[test]
fn a_strong_person_shoves_a_log_a_plain_one_cannot() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let act = |world: &mut World, body: &mut Body, a: Action| world.apply_settled(Actor { id: LOCAL_PLAYER, body }, a);
    let placed = act(
        &mut world,
        &mut body,
        Action::Place { module: "elements/modules/log.wasm".into(), pos: [32.0, 0.0, 42.6], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(3), params: Vec::new() },
    );
    let log = match placed {
        Outcome::Done(s) => s.added[0],
        other => panic!("place log failed: {other:?}"),
    };
    let was = world.find(log).unwrap().pos;
    let plain = act(&mut world, &mut body, Action::Shove { id: log, way: [1.0, 0.0] });
    assert!(matches!(plain, Outcome::Denied(ref why) if why.contains("cannot shove")), "{plain:?}");
    assert!(act(&mut world, &mut body, Action::Become { module: strong_path().into(), params: Vec::new(), seed: None }).is_done());
    let shoved = act(&mut world, &mut body, Action::Shove { id: log, way: [1.0, 0.0] });
    assert!(shoved.is_done(), "{shoved:?}");
    let now = world.find(log).unwrap().pos;
    assert!(now[0] - was[0] > 0.2 && (now[2] - was[2]).abs() < 0.05, "shoved east: {was:?} -> {now:?}");
    assert!(laws::world_graph(&mut world).unwrap().is_ok());
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert_eq!(world.find(log).unwrap().pos, was, "undo puts it back");
}

/// A character's sheet (`plateau_engine::look`) draws each carried character in every cell: the
/// figure covers some of each, and the sky the rest.
#[test]
fn every_carried_character_is_drawn_on_its_sheet() {
    for rel in [nimble_path(), strong_path(), "made/characters/badger/character.wasm"] {
        let bytes = std::fs::read(repo().join(rel)).expect(rel);
        let spec = CompiledCharacter::load(rel, &bytes, Limits::default()).unwrap().eval(SEED, &[]).unwrap();
        let cell = 64;
        let (pixels, w, h) = plateau_engine::look::sheet(&spec.body, cell);
        assert_eq!((w, h), (cell * plateau_engine::look::frames().len(), cell * plateau_engine::look::VIEWS.len()));
        for row in 0..plateau_engine::look::VIEWS.len() {
            for col in 0..plateau_engine::look::frames().len() {
                let sky = [186u8, 204, 222];
                let ground = [128u8, 140, 112];
                let figure = (1..cell)
                    .flat_map(|y| (1..cell).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        let p = pixels[(row * cell + y) * w + col * cell + x];
                        p != sky && p != ground && p != [90, 96, 104]
                    })
                    .count();
                assert!(figure > 20, "{rel}: cell ({row}, {col}) shows no figure ({figure} pixels)");
            }
        }
    }
}

/// A made character in water goes at its own swimming pace (review of 2026-12-03: `swim` was read
/// and capped but never used): the nimble tiny, held up on the garden's pond, swims slower than it
/// walks.
#[test]
fn a_character_swims_at_its_swimming_pace() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [24.37, 5.0, 36.82], SIZES[0].1).unwrap();
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Become { module: nimble_path().into(), params: Vec::new(), seed: None }).is_done());
    for _ in 0..10 {
        body.step(&mut world.combined(), Intent::default(), 1.0 / 60.0).unwrap();
    }
    assert_eq!(body.on, Some(plateau_engine::Material::Water), "the tiny is held up on the pond at {:?}", body.feet);
    assert!(body.swimming(&mut world.combined()).unwrap());
    for _ in 0..30 {
        body.step(&mut world.combined(), Intent { forward: 1.0, run: true, ..Default::default() }, 1.0 / 60.0).unwrap();
    }
    let pace = body.velocity[0].hypot(body.velocity[2]);
    assert!((pace - body.swim_speed()).abs() < 0.1 * body.swim_speed(), "swims at {pace}, its pace {}", body.swim_speed());
    assert!(pace < body.walk_speed(), "slower than it walks");
}

/// A shoved log slides over the lawn as it is, bumps and all, whichever way it lies and is
/// shoved: it rises over the ground as it goes and settles back onto it (from a session played by
/// hand on 2026-12-03, where a log on the garden's lawn was often "stuck where it is", held by the
/// few millimetres the lawn rose ahead of it).
#[test]
fn a_shoved_log_slides_over_the_bumps_of_the_lawn() {
    let mut world = open_garden();
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], SIZES[1].1).unwrap();
    let act = |world: &mut World, body: &mut Body, a: Action| world.apply_settled(Actor { id: LOCAL_PLAYER, body }, a);
    assert!(act(&mut world, &mut body, Action::Become { module: strong_path().into(), params: Vec::new(), seed: None }).is_done());
    let mut stuck = Vec::new();
    for (k, &(x, z)) in [(32.0f32, 42.6f32), (36.0, 50.0), (30.0, 46.0)].iter().enumerate() {
        for yaw in [0.0f32, 0.8, 1.57] {
            let placed = act(
                &mut world,
                &mut body,
                Action::Place { module: "elements/modules/log.wasm".into(), pos: [x, 0.0, z], yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(3 + k as u64), params: Vec::new() },
            );
            let Outcome::Done(s) = placed else { panic!("{placed:?}") };
            let id = s.added[0];
            for d in 0..8 {
                let a = d as f32 * std::f32::consts::FRAC_PI_4;
                let at = world.find(id).unwrap().pos;
                body.feet = [at[0] as f64 - 1.2 * a.sin() as f64, at[1] as f64, at[2] as f64 - 1.2 * a.cos() as f64];
                let out = act(&mut world, &mut body, Action::Shove { id, way: [a.sin(), a.cos()] });
                match out {
                    Outcome::Done(_) => {
                        let (into, of) = world.depth_in_solids(plateau_engine::live::Mover::Element(id)).unwrap();
                        assert!(into <= 0.02 * 2.0, "shoved {into} m into {of:?}");
                    }
                    other => stuck.push(format!("({x}, {z}) lying {yaw}, shoved {d}/8 round: {other:?}")),
                }
            }
            assert!(laws::world_graph(&mut world).unwrap().is_ok());
            act(&mut world, &mut body, Action::Remove { id });
        }
    }
    assert!(stuck.is_empty(), "{} of 72 shoves stuck:\n{}", stuck.len(), stuck.join("\n"));
}

/// The plain person is what a player is before they become anyone: it walks, runs, jumps, swims,
/// carries and sees bit for bit as a body without a character does, at every height it is asked.
/// So a remix of it changes what its maker changes, and nothing else.
#[test]
fn the_plain_person_does_exactly_what_a_player_does() {
    const PLAIN: &str = "characters/modules/plain-person.wasm";
    for height in [SIZES[1].1, SIZES[0].1, 0.4] {
        let mut world = open_garden();
        let mut plain = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], height).unwrap();
        let mut made = plain.clone();
        let become_it = Action::Become { module: PLAIN.into(), params: vec![height], seed: None };
        let out = world.apply(Actor { id: LOCAL_PLAYER, body: &mut made }, become_it);
        assert!(out.is_done(), "{out:?}");
        let has = made.profile.take().expect("a character's profile");
        assert_eq!(has, plateau_engine::body::BodyProfile { name: "Plain Person".into(), ..plateau_engine::body::BodyProfile::for_size(height) });
        assert_eq!(made, plain);
        made.profile = Some(has);
        for i in 0..240 {
            let intent = Intent { forward: 1.0, right: if i > 150 { 0.5 } else { 0.0 }, run: i > 80, jump: i % 60 == 59 };
            for body in [&mut plain, &mut made] {
                body.yaw += 0.01;
                body.step(&mut world.combined(), intent, 1.0 / 60.0).unwrap();
            }
            assert_eq!((made.feet, made.velocity, made.on, made.eye()), (plain.feet, plain.velocity, plain.on, plain.eye()), "{height} m, step {i}");
        }
    }
}
