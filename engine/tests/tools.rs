//! Phase H (`WORLD_PLAN.md`): materials below the surface, whole-brush tool checks, recorded
//! `Edit::tool`, `world` vs `workshop` mode, and the material economy (volume × density yield,
//! consumption on `Add`, carrying weight, undo/redo, save/reload, and replay tool verification).

mod played;

use std::path::PathBuf;

use plateau_engine::body::{self, Body};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World, replay, verify_save_edits};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode, material_props};
use plateau_engine::{Limits, Material, Region, SIZES, hash, laws, points_near};

const TINY: f32 = SIZES[0].1;
const PERSON: f32 = SIZES[1].1;
const TREE: &str = "elements/modules/tree.wasm";
const HILL: &str = "elements/modules/hill.wasm";
const LAWN: [f32; 3] = [38.0, 0.0, 50.0];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("tools").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The garden, with the material economy on: these tests are of it.
fn garden_save(mode: WorldMode) -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.mode = mode;
    save.rules.economy = true;
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn person(world: &mut World) -> Body {
    Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap()
}

fn act(world: &mut World, body: &mut Body, action: Action) -> Outcome {
    world.apply(Actor { id: "local", body }, action)
}

fn sampled(world: &mut World, at: [f32; 3], size: f32) -> u64 {
    let pts = points_near(at, 1.5, 2000, 31);
    let mut out = Vec::new();
    world.combined().sample(&pts, size, &mut out).unwrap();
    hash(&out)
}

#[test]
fn strata_helper_layers_deterministically_by_depth() {
    use plateau_sdk::{Material as SdkMat, strata};

    let layers = [(SdkMat::Grass, 0.08), (SdkMat::Soil, 0.7), (SdkMat::Stone, 0.0)];
    assert_eq!(strata(-1.0, &layers), SdkMat::Grass);
    assert_eq!(strata(0.0, &layers), SdkMat::Grass);
    assert_eq!(strata(0.05, &layers), SdkMat::Grass);
    assert_eq!(strata(0.08, &layers), SdkMat::Soil);
    assert_eq!(strata(0.50, &layers), SdkMat::Soil);
    assert_eq!(strata(0.78, &layers), SdkMat::Stone);
    assert_eq!(strata(100.0, &layers), SdkMat::Stone);
    assert_eq!(strata(f32::NAN, &layers), SdkMat::Grass);
    assert_eq!(strata(0.5, &[]), SdkMat::Stone);
    assert_eq!(strata(0.5, &[(SdkMat::Wood, 0.0)]), SdkMat::Wood);
}

#[test]
fn every_carried_area_keeps_materials_go_down() {
    for (name, _) in areas_played::AREAS {
        let mut native = played::area(name, 7);
        let d = native.describe().unwrap();
        assert_eq!(laws::materials_go_down(&mut native, &d, 1, 400).unwrap(), Ok(()), "{name} (native)");

        let path = repo_root().join(format!("areas/modules/{name}.wasm"));
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut wasm = plateau_engine::Wasm::new(&bytes, 7, Limits::default()).unwrap();
        let wd = wasm.describe().unwrap();
        assert_eq!(laws::materials_go_down(&mut wasm, &wd, 1, 400).unwrap(), Ok(()), "{name} (wasm)");
    }
}

/// Phases H and J (`WORLD_PLAN.md`): a shovel aimed at moss over stone takes the moss (and the
/// soil and grass it reaches) and leaves the stone: a carve that takes only what the tool may
/// (`Edit::only`), with no distance too long where it stops, the same when the save is opened.
#[test]
fn shovel_aimed_at_moss_over_stone_takes_the_moss_and_leaves_the_stone() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);

    // 1. East garden wall at the mossy patch around the crack mouth (x = 53.7, z = 30.0):
    //    surface is Moss (~3 cm skin), core is Stone.
    let mut out = Vec::new();
    let wall_y = 0.08;
    let moss_hit = [53.70, wall_y, 30.0];
    let core_pt = [53.95, wall_y, 30.0];
    world.region.sample(&[moss_hit, core_pt], PERSON, &mut out).unwrap();
    assert_eq!(out[0].material, Material::Moss, "wall face around crack is mossy");
    assert_eq!(out[1].material, Material::Stone, "wall core behind moss is stone");
    assert!(out[1].distance < -0.1, "wall core is solid stone");
    // Where the moss ends and the stone begins, along the line into the wall.
    let mut stone_at = moss_hit[0];
    while stone_at < 54.0 {
        let mut o = Vec::new();
        world.region.sample(&[[stone_at, wall_y, 30.0]], PERSON, &mut o).unwrap();
        if o[0].distance < 0.0 && o[0].material == Material::Stone {
            break;
        }
        stone_at += 0.002;
    }

    // A person's shovel (r = 0.45 m) aimed at the moss reaches into the stone: it takes the rest.
    let big_shovel = Edit::carve(Shape::Sphere { radius: 0.45 }, moss_hit, 0.0, None, PERSON);
    let res = act(&mut world, &mut body, Action::Sculpt { edit: big_shovel, hit: moss_hit, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } });
    let said = match &res {
        Outcome::Done(summary) => summary.said.clone().unwrap_or_default(),
        other => panic!("expected the shovel to take the moss, got {other:?}"),
    };
    assert!(said.to_lowercase().contains("stone"), "it says it leaves the stone: {said}");
    let stored = *world.edits.edits().last().unwrap();
    assert_eq!(stored.only, Some(Tool::Shovel.may_carve()), "the edit takes only what a shovel may");
    assert_eq!(stored.shape.radius(), 0.45, "not shrunk");

    // The moss is gone; the stone behind it is all there, stone; the lawn's soil in reach is gone.
    let mut out = Vec::new();
    let behind = [stone_at + 0.03, wall_y, 30.0];
    let soil = [53.45, -0.1, 30.0];
    world.region.sample(&[moss_hit, behind, core_pt, soil], PERSON, &mut out).unwrap();
    assert!(out[0].distance > 0.0, "the moss is taken: {:?}", out[0]);
    assert!(out[1].distance < 0.0 && out[1].material == Material::Stone, "the stone behind it stays: {:?}", out[1]);
    assert!(out[2].distance < -0.1 && out[2].material == Material::Stone, "the core stays: {:?}", out[2]);
    assert!(out[3].distance > 0.0, "the soil in reach is taken: {:?}", out[3]);

    // No distance too long about the carve: from point to point a distance changes no more than
    // the point moves (with a sliver for rounding).
    let step = 0.02f32;
    let mut grid = Vec::new();
    for x in 0..30 {
        for y in 0..30 {
            for z in 0..30 {
                grid.push([53.25 + x as f32 * step, wall_y - 0.3 + y as f32 * step, 29.7 + z as f32 * step]);
            }
        }
    }
    let mut d = Vec::new();
    world.region.sample(&grid, PERSON, &mut d).unwrap();
    let at = |x: usize, y: usize, z: usize| d[(x * 30 + y) * 30 + z].distance;
    for x in 0..29 {
        for y in 0..29 {
            for z in 0..29 {
                for (dx, dy, dz) in [(1, 0, 0), (0, 1, 0), (0, 0, 1)] {
                    let change = (at(x + dx, y + dy, z + dz) - at(x, y, z)).abs();
                    assert!(change <= step * 1.02, "a distance changes {change} over {step} at {:?}", grid[(x * 30 + y) * 30 + z]);
                }
            }
        }
    }

    // Opened again from its save (written out as text and read back), the world answers the
    // same, to the bit.
    let text = world.to_save().to_text();
    assert!(text.contains("only "), "the save says what the carve takes");
    let read = plateau_engine::edit::WorldSave::from_text(&text).unwrap();
    assert_eq!(read.edits, world.to_save().edits, "the edits read back are those saved");
    let again = open(read);
    let mut a = Vec::new();
    let mut b = Vec::new();
    world.region.sample(&grid, PERSON, &mut a).unwrap();
    let mut again = again;
    again.region.sample(&grid, PERSON, &mut b).unwrap();
    assert!(a.iter().zip(&b).all(|(p, q)| p.distance.to_bits() == q.distance.to_bits() && p.material == q.material), "the save opened answers otherwise");

    // 2. On the lawn (Grass 8 cm + Soil 70 cm over Stone bedrock), a deep 1.2 m shovel stroke
    //    takes the grass and soil and leaves the bedrock, whereas a pickaxe digs deep.
    let lawn_hit = [LAWN[0], 0.0, LAWN[2]];
    let deep_shovel = Edit::carve(Shape::Sphere { radius: 1.2 }, lawn_hit, 0.2, None, PERSON);
    let lawn_res = act(&mut world, &mut body, Action::Sculpt { edit: deep_shovel, hit: lawn_hit, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } });
    assert!(lawn_res.is_done(), "the shovel digs the lawn down to the bedrock: {lawn_res:?}");
    let stored = *world.edits.edits().last().unwrap();
    assert_eq!((stored.shape.radius(), stored.only), (1.2, Some(Tool::Shovel.may_carve())));
    let mut out = Vec::new();
    world.region.sample(&[[LAWN[0], -0.4, LAWN[2]], [LAWN[0], -1.0, LAWN[2]]], PERSON, &mut out).unwrap();
    assert!(out[0].distance > 0.0, "the soil is dug: {:?}", out[0]);
    assert!(out[1].distance < 0.0 && out[1].material == Material::Stone, "the bedrock stays: {:?}", out[1]);

    // Pickaxe digs straight through into the stone bedrock at full 1.2 m radius without shrinking.
    let pick_hit = [LAWN[0] - 6.0, 0.0, LAWN[2]];
    let deep_pick = Edit::carve(Shape::Sphere { radius: 1.2 }, pick_hit, 0.2, None, PERSON);
    let pick_res = act(&mut world, &mut body, Action::Sculpt {
        edit: deep_pick,
        hit: pick_hit,
        tool: Tool::Pickaxe,
        target: SculptTarget::Terrain { aimed: None },
    });
    assert!(pick_res.is_done(), "pickaxe digs soil+stone: {pick_res:?}");
    assert_eq!(world.edits.edits().last().unwrap().shape.radius(), 1.2);
    assert_eq!(world.edits.edits().last().unwrap().tool, Tool::Pickaxe);

    // 3. Also verify standalone Mossy Hill SDF element (mossy shoulder over stone core).
    let placed_hill = act(&mut world, &mut body, Action::Place {
        module: HILL.into(),
        pos: [28.0, 0.0, 50.0],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: Some(7),
        params: Vec::new(),
    });
    assert!(placed_hill.is_done(), "{placed_hill:?}");
    let hill_hit = body::look(&mut world.combined(), [28.0, 0.5, 54.0], [0.0, 0.0, -1.0], PERSON, 6.0).unwrap().unwrap().map(|c| c as f32);
    let hill_shovel = Edit::carve(Shape::Sphere { radius: 0.5 }, hill_hit, 0.1, None, PERSON);
    let hill_res = act(&mut world, &mut body, Action::Sculpt {
        edit: hill_shovel,
        hit: hill_hit,
        tool: Tool::Shovel,
        target: SculptTarget::Terrain { aimed: None },
    });
    match &hill_res {
        Outcome::Denied(why) => assert!(why.to_lowercase().contains("stone"), "{why}"),
        Outcome::Done(s) => {
            let said = s.said.as_deref().unwrap_or("");
            assert!(said.to_lowercase().contains("stone") && said.contains("shrunk"), "{said}");
        }
        other => panic!("unexpected result on mossy hill: {other:?}"),
    }
}

/// Played by hand (2026-11-28): a person's shovel dug the bank under a timber bridge, and its deck,
/// thinner than the whole-brush grid's spacing, slipped between the grid's points; the stroke
/// promoted the bridge and cut it. The bridge and the stroke are the ones that were played.
#[test]
fn a_shovel_never_cuts_a_thin_wooden_deck_it_reaches() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);
    let bridge = match act(&mut world, &mut body, Action::Place {
        module: "elements/modules/bridge.wasm".into(),
        pos: [27.657639, -0.29470804, 38.493504],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: None,
        params: Vec::new(),
    }) {
        Outcome::Done(s) => s.added[0],
        other => panic!("the bridge is placed: {other:?}"),
    };
    let dig = Edit::carve(Shape::Sphere { radius: 0.55863076 }, [27.974802, -0.15934998, 40.907825], 0.19552076, None, PERSON);
    let res = act(&mut world, &mut body, Action::Sculpt { edit: dig, hit: dig.center, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } });
    if let Outcome::Denied(why) = &res {
        assert!(why.contains("wood"), "a refusal names the wood: {why}");
    }
    assert!(!world.find(bridge).unwrap().is_promoted(), "the shovel did not turn the bridge into carvable solid: {res:?}");
    assert!(
        world.graph.relations().all(|r| r.to != plateau_engine::graph::Node::Element(bridge)
            || r.kind != plateau_engine::graph::Kind::CarvedInto),
        "nothing carved into the bridge"
    );

    // A saw at the same place may cut it.
    let saw = act(&mut world, &mut body, Action::Sculpt { edit: Edit { tool: Tool::Saw, ..dig }, hit: dig.center, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: None } });
    assert!(!matches!(&saw, Outcome::Denied(why) if why.contains("wood")), "a saw is not stopped by wood: {saw:?}");

    // Played by hand again: once carved, the bridge is in the SDF layer, and its planks are as
    // thin there. A pickaxe or a shovel beside the cut still stops at the wood.
    let from = [27.66f32, 4.0, 38.49];
    let (_, t) = world.scene.raycast_placed_owner(from, [0.0, -1.0, 0.0], 8.0).expect("the deck is under");
    let on_deck = [from[0], from[1] - t, from[2]];
    let notch = Edit { tool: Tool::Saw, ..Edit::carve(Shape::Sphere { radius: 0.08 }, on_deck, 0.01, None, PERSON) };
    let sawn = act(&mut world, &mut body, Action::Sculpt { edit: notch, hit: on_deck, tool: Tool::Saw, target: SculptTarget::Element(bridge) });
    assert!(world.find(bridge).unwrap().is_promoted(), "the saw carved the bridge: {sawn:?}");
    let carved_into = |world: &World| world.graph.relations().filter(|r| r.to == plateau_engine::graph::Node::Element(bridge) && r.kind == plateau_engine::graph::Kind::CarvedInto).count();
    let before = carved_into(&world);
    for (k, tool) in [Tool::Pickaxe, Tool::Shovel].into_iter().enumerate() {
        let near = Edit { center: [dig.center[0] + 0.05 * (k + 1) as f32, dig.center[1], dig.center[2]], tool, ..dig };
        let res = act(&mut world, &mut body, Action::Sculpt { edit: near, hit: near.center, tool, target: SculptTarget::Terrain { aimed: None } });
        match &res {
            Outcome::Denied(why) => assert!(why.contains("wood"), "a refusal names the wood: {why}"),
            Outcome::Done(s) => assert!(s.said.as_deref().is_some_and(|w| w.contains("wood")), "{tool:?} shrunk at the wood: {s:?}"),
            Outcome::Unchanged(_) => {}
        }
        assert_eq!(carved_into(&world), before, "{tool:?} carved nothing more into the bridge: {res:?}");
    }
}

/// Found by hand (2026-12-26, G64): with a felled willow's pieces near, the same dig made a hole half as
/// wide, for the stone deep under the lawn. What lies near has no part in how large a hole is: it is
/// left as it is, and the hole is the one shown.
#[test]
fn what_lies_near_does_not_decide_how_large_a_hole_is() {
    let ground = SculptTarget::Terrain { aimed: None };
    let at = [LAWN[0], 0.0, LAWN[2]];
    let dig = Edit::carve(Shape::Sphere { radius: 1.2 }, at, 0.2, None, PERSON);
    let sculpt = |edit: Edit, tool: Tool, target: SculptTarget| Action::Sculpt { edit, hit: edit.center, tool, target };
    let holed = |world: &mut World| -> Vec<bool> {
        let pts: Vec<[f32; 3]> = (0..9 * 9 * 9).map(|i| [at[0] + (i % 9 - 4) as f32 * 0.3, (i / 9 % 9 - 8) as f32 * 0.15 + 0.02, at[2] + (i / 81 - 4) as f32 * 0.3]).collect();
        let ids: Vec<u32> = world.placed.iter().map(|p| p.id).collect();
        let mut out = Vec::new();
        world.region.sample_marked(&pts, PERSON, &mut out, &mut plateau_engine::compose::Marked { skip: &ids, water: true, who: Vec::new() }).unwrap();
        out.iter().map(|a| a.distance > 0.0).collect()
    };

    let mut alone = open(garden_save(WorldMode::World));
    let mut body = person(&mut alone);
    assert!(act(&mut alone, &mut body, sculpt(dig, Tool::Shovel, ground)).is_done());
    let wanted = holed(&mut alone);

    // The log whole, and one that a saw has been at (it is in the SDF layer then).
    for sawn in [false, true] {
        let mut world = open(garden_save(WorldMode::World));
        let mut body = person(&mut world);
        let log = match act(&mut world, &mut body, Action::Place {
            module: "elements/modules/log.wasm".into(),
            pos: [at[0] + 0.9, 0.0, at[2]],
            yaw: 0.0,
            rot: None,
            scale: 1.0,
            fitted: false,
            opening: None,
            seed: Some(1),
            params: Vec::new(),
        }) {
            Outcome::Done(s) => s.added[0],
            other => panic!("the log is placed: {other:?}"),
        };
        if sawn {
            let (from, down) = ([at[0] + 0.9, 3.0, at[2]], [0.0, -1.0, 0.0]);
            let (_, t) = world.scene.raycast_placed_owner(from, down, 6.0).expect("the log is under");
            let top = [from[0], from[1] - t, from[2]];
            let notch = Edit { tool: Tool::Saw, ..Edit::carve(Shape::Sphere { radius: 0.06 }, top, 0.0, None, PERSON) };
            assert!(act(&mut world, &mut body, sculpt(notch, Tool::Saw, SculptTarget::Element(log))).is_done());
            // And by a stroke on the ground, as a save may have it.
            let more = Edit { center: [top[0], top[1], top[2] + 0.2], ..notch };
            assert!(act(&mut world, &mut body, sculpt(more, Tool::Saw, SculptTarget::Terrain { aimed: Some(log) })).is_done());
        }
        let was = world.find(log).unwrap().clone();
        let shape = world.carving_of(&was).map(|c| c.edits);
        let shown = world.stroke_shown("local", PERSON, &dig, at, Tool::Shovel, ground).expect("it can be dug");
        let done = act(&mut world, &mut body, sculpt(dig, Tool::Shovel, ground));
        let Outcome::Done(s) = &done else { panic!("dug beside the log: {done:?}") };
        assert!(s.said.as_deref().is_some_and(|w| w.contains("leaves the")), "{s:?}");
        let made = *world.edits.edits().last().unwrap();
        assert_eq!((made.shape, made.center), (dig.shape, dig.center), "whole");
        assert_eq!((shown.shape, shown.center), (made.shape, made.center), "what is shown is what one gets");
        assert_eq!(holed(&mut world), wanted, "the same hole as with nothing near (sawn: {sawn})");
        let now = world.find(log).unwrap().clone();
        assert_eq!(now.is_promoted(), sawn);
        assert_eq!(world.carving_of(&now).map(|c| c.edits), shape, "the log is as it was (sawn: {sawn})");

        // The same from its save, which a check of every tool passes; and undone and done again.
        let mut probe = Vec::new();
        for i in 0..4000 {
            probe.push([at[0] - 1.5 + (i % 20) as f32 * 0.15, -1.2 + (i / 20 % 10) as f32 * 0.2, at[2] - 1.5 + (i / 200) as f32 * 0.15]);
        }
        let field = |world: &mut World| -> Vec<(u32, Material)> {
            let mut out = Vec::new();
            world.region.sample(&probe, PERSON, &mut out).unwrap();
            out.iter().map(|a| (a.distance.to_bits(), a.material)).collect()
        };
        let after = field(&mut world);
        let save = plateau_engine::edit::WorldSave::from_text(&world.to_save().to_text()).unwrap();
        assert_eq!(verify_save_edits(&save, None, &repo_root(), Limits::default(), ModuleCheck::Strict).unwrap(), Ok(()));
        assert!(field(&mut open(save)) == after, "the save opened answers otherwise (sawn: {sawn})");
        assert!(act(&mut world, &mut body, Action::Undo).is_done());
        let back = world.find(log).unwrap().clone();
        assert_eq!((back.promoted, &back.local_edits), (was.promoted, &was.local_edits), "as it was before the dig");
        assert!(act(&mut world, &mut body, Action::Redo).is_done());
        assert!(field(&mut world) == after, "done again it is the same (sawn: {sawn})");
        for _ in 0..if sawn { 3 } else { 1 } {
            assert!(act(&mut world, &mut body, Action::Undo).is_done());
        }
        let plain = world.find(log).unwrap();
        assert!(!plain.is_promoted() && plain.local_edits.is_empty(), "all of it undone: {plain:?}");
    }
}

#[test]
fn saw_cannot_raise_stone_and_world_mode_enforces_rules_and_economy() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);

    assert_eq!(world.default_tool(), Tool::Hands);

    // 1. Workshop tool (`Tool::All`) is refused in `world` mode.
    let free_hill = Edit::add(Shape::Sphere { radius: 0.6 }, [LAWN[0], 0.3, LAWN[2]], 0.1, Material::Soil, PERSON);
    assert!(matches!(
        act(&mut world, &mut body, Action::Sculpt { edit: free_hill, hit: LAWN, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }),
        Outcome::Denied(r) if r.contains("workshop")
    ));

    // 2. Carving cannot repaint walls in `world` mode.
    let repaint = Edit::carve(Shape::Sphere { radius: 0.3 }, [LAWN[0], -0.1, LAWN[2]], 0.05, Some(Material::Wood), PERSON);
    assert!(matches!(
        act(&mut world, &mut body, Action::Sculpt { edit: repaint, hit: LAWN, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }),
        Outcome::Denied(r) if r.contains("repaint")
    ));

    // 3. Digging stone with Pickaxe yields stone mass (volume × density) into inventory.
    let stone_hit = [53.7, 1.0, 26.0]; // bare stone east wall
    let quarry = Edit::carve(Shape::Sphere { radius: 0.5 }, [53.95, 1.0, 26.0], 0.05, None, PERSON);
    let dug = act(&mut world, &mut body, Action::Sculpt {
        edit: quarry,
        hit: stone_hit,
        tool: Tool::Pickaxe,
        target: SculptTarget::Terrain { aimed: None },
    });
    assert!(dug.is_done(), "pickaxe quarries stone: {dug:?}");
    let stone_kg = world.inventory("local").get(Material::Stone);
    let expected_max = quarry.shape.volume_m3() * material_props(Material::Stone).density_kg_m3;
    assert!(stone_kg > 50.0 && stone_kg <= expected_max + 1.0, "expected stone yield in (50..={expected_max}], got {stone_kg}");

    // 4. Even WITH stone in inventory, a Saw CANNOT raise stone in `world` mode!
    let stone_mound = Edit::add(Shape::Sphere { radius: 0.25 }, [LAWN[0], 0.2, LAWN[2]], 0.05, Material::Stone, PERSON);
    let saw_add = act(&mut world, &mut body, Action::Sculpt {
        edit: stone_mound,
        hit: LAWN,
        tool: Tool::Saw,
        target: SculptTarget::Terrain { aimed: None },
    });
    match &saw_add {
        Outcome::Denied(why) => assert!(why.contains("Saw") && why.to_lowercase().contains("stone"), "unexpected saw denial: {why}"),
        other => panic!("Saw must not raise stone in world mode: {other:?}"),
    }

    // 5. Bare hands cannot raise stone either.
    assert!(matches!(
        act(&mut world, &mut body, Action::Sculpt { edit: stone_mound, hit: LAWN, tool: Tool::Hands, target: SculptTarget::Terrain { aimed: None } }),
        Outcome::Denied(r) if r.contains("hands") || r.contains("Hands")
    ));

    // 6. Pickaxe CAN raise stone using carried stone — and consumes it from inventory!
    let add_ok = act(&mut world, &mut body, Action::Sculpt {
        edit: stone_mound,
        hit: LAWN,
        tool: Tool::Pickaxe,
        target: SculptTarget::Terrain { aimed: None },
    });
    assert!(add_ok.is_done(), "pickaxe raises stone from inventory: {add_ok:?}");
    let stone_after = world.inventory("local").get(Material::Stone);
    assert!(stone_after < stone_kg - 10.0, "adding stone must consume carried stone ({stone_kg} -> {stone_after})");

    // 7. Raising more stone than carried is refused naming stone.
    let huge_stone = Edit::add(Shape::Sphere { radius: 2.0 }, [LAWN[0] + 5.0, 1.0, LAWN[2]], 0.1, Material::Stone, PERSON);
    let no_mat = act(&mut world, &mut body, Action::Sculpt {
        edit: huge_stone,
        hit: [LAWN[0] + 5.0, 0.0, LAWN[2]],
        tool: Tool::Pickaxe,
        target: SculptTarget::Terrain { aimed: None },
    });
    assert!(matches!(&no_mat, Outcome::Denied(r) if r.contains("not enough stone")), "{no_mat:?}");

    // 8. Undo/redo restores inventory bit-for-bit.
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert!((world.inventory("local").get(Material::Stone) - stone_kg).abs() < 1e-4, "undo add restores stone");
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert_eq!(world.inventory("local").get(Material::Stone), 0.0, "undo carve removes stone");
    assert!(act(&mut world, &mut body, Action::Redo).is_done());
    assert!((world.inventory("local").get(Material::Stone) - stone_kg).abs() < 1e-4, "redo carve restores stone");
    assert!(act(&mut world, &mut body, Action::Redo).is_done());
    assert!((world.inventory("local").get(Material::Stone) - stone_after).abs() < 1e-4, "redo add consumes stone");

    // 9. Switching to `workshop` mode through `World::apply` allows wall repainting & free `Add`.
    assert!(act(&mut world, &mut body, Action::SetMode { mode: WorldMode::Workshop }).is_done());
    assert_eq!(world.default_tool(), Tool::All);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: repaint, hit: LAWN, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: huge_stone, hit: [LAWN[0] + 5.0, 0.0, LAWN[2]], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
}

#[test]
fn carrying_weight_counts_carried_material_pack() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);

    // Place a tree and chop it so we have a carryable log (~400-700 kg, well below person's 1400 kg limit).
    let tree = match act(&mut world, &mut body, Action::Place {
        module: TREE.into(),
        pos: LAWN,
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: Some(11),
        params: Vec::new(),
    }) {
        Outcome::Done(s) => s.added[0],
        other => panic!("place tree failed: {other:?}"),
    };
    let pos = world.find(tree).unwrap().pos;
    let trunk = match act(&mut world, &mut body, Action::Cut {
        id: tree,
        hit: [pos[0], pos[1] + 0.9, pos[2]],
        dir: [1.0, 0.0, 0.0],
        tool: Tool::Saw,
        material: Some(Material::Wood),
    }) {
        Outcome::Done(s) => s.added[1],
        other => panic!("cut failed: {other:?}"),
    };
    world.finish_all_falls(None);

    // Empty pack: full walk speed and log is easily carried.
    assert_eq!(world.carry_speed_factor("local", PERSON), 1.0);
    assert!(act(&mut world, &mut body, Action::Grab { id: trunk }).is_done());
    assert!(act(&mut world, &mut body, Action::Return).is_done());

    // Quarry heavy stone from the east wall until pack + log exceeds person carry capacity (1400 kg).
    for k in 0..4 {
        let z = 22.0 + k as f32 * 1.4;
        let quarry = Edit::carve(Shape::Sphere { radius: 0.55 }, [53.95, 1.0, z], 0.02, None, PERSON);
        assert!(act(&mut world, &mut body, Action::Sculpt {
            edit: quarry,
            hit: [53.7, 1.0, z],
            tool: Tool::Pickaxe,
            target: SculptTarget::Terrain { aimed: None },
        }).is_done());
    }
    let pack_kg = world.inventory_mass_kg("local");
    assert!(pack_kg > 900.0, "expected heavy stone pack (> 900 kg), got {pack_kg}");
    assert!(world.carry_speed_factor("local", PERSON) < 0.80, "heavy pack slows walking pace");

    // Trying to grab the log while laden with stone is refused due to combined weight!
    let grab_heavy = act(&mut world, &mut body, Action::Grab { id: trunk });
    match &grab_heavy {
        Outcome::Denied(why) => assert!(why.contains("pack") || why.contains("heavy"), "expected heavy pack denial: {why}"),
        other => panic!("expected heavy pack to block grabbing log, got {other:?}"),
    }
}

#[test]
fn save_and_action_log_replay_check_every_edits_tool_and_round_trip_deterministically() {
    let dir = scratch("replay");
    let save_path = dir.join("world.plateau");
    let log_path = dir.join("session.jsonl");

    let start = garden_save(WorldMode::World);
    let mut world = open(start.clone());
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = person(&mut world);

    // 1. Dig soil on the lawn with Shovel.
    let dig_soil = Edit::carve(Shape::Sphere { radius: 0.35 }, [LAWN[0], -0.05, LAWN[2]], 0.05, None, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt {
        edit: dig_soil,
        hit: LAWN,
        tool: Tool::Shovel,
        target: SculptTarget::Terrain { aimed: None },
    }).is_done());

    // 2. Raise a small soil mound with Shovel using the dug soil.
    let add_soil = Edit::add(Shape::Sphere { radius: 0.25 }, [LAWN[0] + 2.0, 0.15, LAWN[2]], 0.05, Material::Soil, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt {
        edit: add_soil,
        hit: [LAWN[0] + 2.0, 0.0, LAWN[2]],
        tool: Tool::Shovel,
        target: SculptTarget::Terrain { aimed: None },
    }).is_done());

    // 3. Quarry stone from the east wall with Pickaxe.
    let quarry = Edit::carve(Shape::Sphere { radius: 0.4 }, [53.95, 1.1, 24.0], 0.05, None, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt {
        edit: quarry,
        hit: [53.7, 1.1, 24.0],
        tool: Tool::Pickaxe,
        target: SculptTarget::Terrain { aimed: None },
    }).is_done());

    // 4. Raise a small stone block with Pickaxe.
    let add_stone = Edit::add(Shape::Box { half: [0.15, 0.15, 0.15], round: 0.02 }, [LAWN[0] + 4.0, 0.15, LAWN[2]], 0.0, Material::Stone, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt {
        edit: add_stone,
        hit: [LAWN[0] + 4.0, 0.0, LAWN[2]],
        tool: Tool::Pickaxe,
        target: SculptTarget::Terrain { aimed: None },
    }).is_done());

    // 5. Place a tree and carve a tiny home into it with Saw.
    let tree = match act(&mut world, &mut body, Action::Place {
        module: TREE.into(),
        pos: [LAWN[0] - 4.0, 0.0, LAWN[2]],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: Some(7),
        params: Vec::new(),
    }) {
        Outcome::Done(s) => s.added[0],
        other => panic!("place tree failed: {other:?}"),
    };
    let tpos = world.find(tree).unwrap().pos;
    let home = Edit::carve(Shape::Sphere { radius: 0.02 }, [tpos[0], tpos[1] + 0.3, tpos[2]], 0.005, None, TINY);
    assert!(act(&mut world, &mut body, Action::Sculpt {
        edit: home,
        hit: home.center,
        tool: Tool::Saw,
        target: SculptTarget::Element(tree),
    }).is_done());

    // 6. Save and verify bit-exact text round-trip (mode, tools, inventories).
    world.set_log(None);
    world.save(&save_path).unwrap();
    let saved_text = std::fs::read_to_string(&save_path).unwrap();
    assert!(saved_text.contains("mode world\n"), "{saved_text}");
    assert!(saved_text.contains("tool shovel"), "{saved_text}");
    assert!(saved_text.contains("tool pickaxe"), "{saved_text}");
    assert!(saved_text.contains("tool saw"), "{saved_text}");
    assert!(saved_text.contains("inv local "), "{saved_text}");

    let loaded = WorldSave::load(&save_path).unwrap();
    assert_eq!(loaded.to_text(), saved_text, "save round-trips bit-exactly");
    assert_eq!(loaded.mode, WorldMode::World);
    assert_eq!(loaded.edits[0].tool, Tool::Shovel);
    assert_eq!(loaded.edits[1].tool, Tool::Shovel);
    assert_eq!(loaded.edits[2].tool, Tool::Pickaxe);
    assert_eq!(loaded.edits[3].tool, Tool::Pickaxe);
    assert_eq!(loaded.elements[0].local_edits[0].tool, Tool::Saw);

    // 7. Replaying the save verifies every edit's tool cleanly.
    assert_eq!(
        verify_save_edits(&loaded, None, &repo_root(), Limits::default(), ModuleCheck::Strict).unwrap(),
        Ok(())
    );

    // 8. Tampering with recorded tools in the save is caught by `verify_save_edits`!
    // (a) Forge stone quarry as `tool shovel` -> caught naming edit #2 and stone.
    let bad_carve_text = saved_text.replacen("tool pickaxe", "tool shovel", 1);
    let bad_carve = WorldSave::from_text(&bad_carve_text).unwrap();
    let err = verify_save_edits(&bad_carve, None, &repo_root(), Limits::default(), ModuleCheck::Strict)
        .unwrap()
        .expect_err("forged shovel on stone quarry must be refused");
    assert!(err.contains("edit #2") && err.to_lowercase().contains("stone"), "{err}");

    // (b) Forge stone add as `tool saw` -> caught naming edit #3, Saw, and stone.
    let mut bad_add = loaded.clone();
    bad_add.edits[3].tool = Tool::Saw;
    let err = verify_save_edits(&bad_add, None, &repo_root(), Limits::default(), ModuleCheck::Strict)
        .unwrap()
        .expect_err("forged saw raising stone must be refused");
    assert!(err.contains("edit #3") && err.contains("Saw") && err.to_lowercase().contains("stone"), "{err}");

    // (c) Forge wall repaint on carve in `world` mode -> caught.
    let mut bad_paint = loaded.clone();
    bad_paint.edits[0].material = Some(Material::Wood);
    let err = verify_save_edits(&bad_paint, None, &repo_root(), Limits::default(), ModuleCheck::Strict)
        .unwrap()
        .expect_err("forged wall repaint in world mode must be refused");
    assert!(err.contains("edit #0") && err.contains("repaint"), "{err}");

    // (d) Forge `tool all` in `world` mode -> caught.
    let mut bad_all = loaded.clone();
    bad_all.edits[0].tool = Tool::All;
    let err = verify_save_edits(&bad_all, None, &repo_root(), Limits::default(), ModuleCheck::Strict)
        .unwrap()
        .expect_err("forged workshop tool in world mode must be refused");
    assert!(err.contains("edit #0") && err.contains("workshop"), "{err}");

    // (e) Forge element local edit on wooden tree as `tool shovel` -> caught.
    let mut bad_el = loaded.clone();
    bad_el.elements[0].local_edits[0].tool = Tool::Shovel;
    let err = verify_save_edits(&bad_el, None, &repo_root(), Limits::default(), ModuleCheck::Strict)
        .unwrap()
        .expect_err("forged shovel on wooden tree must be refused");
    assert!(err.contains("element #") && err.to_lowercase().contains("wood"), "{err}");

    // 9. Action log replay produces bit-identical save, inventories, and SDF hashes —
    //    and matches canonical-NaN execution bit-for-bit.
    let log = ActionLog::read(&log_path).unwrap();
    let mut replayed = open(start.clone());
    replay(&mut replayed, &log).unwrap();
    let mut replayed_save = replayed.to_save();
    replayed_save.seal(&repo_root()).unwrap();
    assert_eq!(replayed_save.to_text(), world.to_save().to_text());
    assert_eq!(replayed.inventories, world.inventories);
    for size in [TINY, PERSON] {
        assert_eq!(sampled(&mut replayed, LAWN, size), sampled(&mut world, LAWN, size));
    }

    let mut canon = World::open(
        start,
        None,
        &repo_root(),
        Limits { canonical_nans: true, ..Limits::default() },
        ModuleCheck::Strict,
        PERSON,
    )
    .unwrap()
    .0;
    replay(&mut canon, &log).unwrap();
    let mut canon_save = canon.to_save();
    canon_save.seal(&repo_root()).unwrap();
    assert_eq!(canon_save.to_text(), world.to_save().to_text(), "canonical NaNs match bit-for-bit");
    assert_eq!(sampled(&mut canon, LAWN, PERSON), sampled(&mut world, LAWN, PERSON));
}

#[test]
fn saves_without_tool_mode_or_inv_load_with_their_defaults() {
    let bare = "plateau-world 17\narea The walled garden\nseed 7\n\
                sdf add sphere 32 0 48 1.5 blend 0.3 mat soil size 1.7\n\
                sdf carve sphere 32 0.2 48 0.4 blend 0.1 mat none size 1.7 author local\n";
    let save = WorldSave::from_text(bare).unwrap();
    assert_eq!(save.mode, WorldMode::Workshop);
    assert!(save.inventories.is_empty());
    assert_eq!(save.edits.len(), 2);
    assert_eq!(save.edits[0].tool, Tool::All);
    assert_eq!(save.edits[1].tool, Tool::All);
    assert_eq!(save.edit_authors, vec![None, Some("local".into())]);

    // Written back with an explicit `tool all`, which round-trips cleanly.
    let text = save.to_text();
    assert!(text.starts_with("plateau-world 17\n"));
    assert!(text.contains("tool all"));
    let again = WorldSave::from_text(&text).unwrap();
    assert_eq!(again.to_text(), text);
}

fn place_tree(world: &mut World, body: &mut Body, at: [f32; 3], seed: u64) -> u32 {
    match act(world, body, Action::Place { module: TREE.into(), pos: at, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(seed), params: Vec::new() }) {
        Outcome::Done(s) => s.added[0],
        other => panic!("place tree failed: {other:?}"),
    }
}

#[test]
fn sawing_a_tree_where_it_meets_the_ground_yields_only_its_wood() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);
    let tree = place_tree(&mut world, &mut body, LAWN, 11);
    let pos = world.find(tree).unwrap().pos;
    // A brush on the trunk's foot reaches into the soil under it: the soil is not carved (the
    // stroke is the tree's own), so it neither stops the saw nor goes into the pack.
    let notch = Edit::carve(Shape::Sphere { radius: 0.2 }, [pos[0], pos[1] + 0.05, pos[2]], 0.02, None, PERSON);
    let sawn = act(&mut world, &mut body, Action::Sculpt { edit: notch, hit: notch.center, tool: Tool::Saw, target: SculptTarget::Element(tree) });
    assert!(sawn.is_done(), "{sawn:?}");
    let inv = world.inventory("local");
    assert!(inv.get(Material::Wood) > 0.0, "the notch yields wood: {inv:?}");
    for m in [Material::Soil, Material::Stone, Material::Grass] {
        assert_eq!(inv.get(m), 0.0, "no {} from ground the stroke never carved: {inv:?}", m.name());
    }
    // The same stroke again yields nothing more: the wood there is gone.
    let wood = inv.get(Material::Wood);
    let again = Edit { center: [pos[0], pos[1] + 0.05 + 1e-3, pos[2]], ..notch };
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: again, hit: again.center, tool: Tool::Saw, target: SculptTarget::Element(tree) }).is_done());
    let more = world.inventory("local").get(Material::Wood) - wood;
    assert!(more < 0.1 * wood, "carving what is carved yields (almost) nothing: {more} after {wood}");
}

#[test]
fn carving_air_yields_nothing() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);
    let air = Edit::carve(Shape::Sphere { radius: 0.3 }, [LAWN[0], 3.0, LAWN[2]], 0.02, None, PERSON);
    let _ = act(&mut world, &mut body, Action::Sculpt { edit: air, hit: air.center, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } });
    assert!(world.inventory("local").is_empty(), "{:?}", world.inventory("local"));
}

#[test]
fn adding_into_the_ground_pays_for_what_it_turns_to_its_material() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);
    // Some stone to build with, from the east wall.
    let quarry = Edit::carve(Shape::Sphere { radius: 0.5 }, [53.95, 1.0, 26.0], 0.05, None, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: quarry, hit: [53.7, 1.0, 26.0], tool: Tool::Pickaxe, target: SculptTarget::Terrain { aimed: None } }).is_done());
    let have = world.inventory("local").get(Material::Stone);
    // A stone ball half sunk in the lawn: the soil inside it that becomes stone (all of it but
    // what lies deeper in the ground than in the ball) is paid for, not only its half in the air.
    let ball = Edit::add(Shape::Sphere { radius: 0.2 }, [LAWN[0], 0.0, LAWN[2]], 0.0, Material::Stone, PERSON);
    let added = act(&mut world, &mut body, Action::Sculpt { edit: ball, hit: LAWN, tool: Tool::Pickaxe, target: SculptTarget::Terrain { aimed: None } });
    assert!(added.is_done(), "{added:?}");
    let paid = have - world.inventory("local").get(Material::Stone);
    let whole = ball.shape.volume_m3() * material_props(Material::Stone).density_kg_m3;
    assert!(paid > 0.75 * whole && paid <= whole * 1.001, "paid {paid} kg for a ball of {whole} kg");
}

#[test]
fn undoing_an_add_gives_back_only_what_it_took() {
    use plateau_engine::physics::{BrushTarget, estimate_add_mass_kg};
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);
    let mound = Edit::add(Shape::Sphere { radius: 0.25 }, [LAWN[0] + 2.0, 0.15, LAWN[2]], 0.05, Material::Soil, PERSON).with_tool(Tool::Shovel);
    let need = estimate_add_mass_kg(&mound, Material::Soil, &mut BrushTarget::World { region: &mut world.region, near: &[] }).unwrap();
    // A pack a rounding's slack short of what the mound takes: allowed, and emptied.
    let short = need * (1.0 - 0.5e-4);
    world.inventories.entry("local".into()).or_default().add(Material::Soil, short);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: mound, hit: [LAWN[0] + 2.0, 0.0, LAWN[2]], tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }).is_done());
    assert_eq!(world.inventory("local").get(Material::Soil), 0.0);
    assert!(act(&mut world, &mut body, Action::Undo).is_done());
    assert_eq!(world.inventory("local").get(Material::Soil), short, "undo gives back what was taken, not what was asked");
    assert!(act(&mut world, &mut body, Action::Redo).is_done());
    assert_eq!(world.inventory("local").get(Material::Soil), 0.0);
}

#[test]
fn only_who_owns_the_world_switches_its_mode() {
    use plateau_engine::rules::AreaPolicy;
    let mut world = open(garden_save(WorldMode::World));
    world.rules.set_area(AreaPolicy::owned([0, 0], "alice"));
    let mut body = person(&mut world);
    let visitor = world.apply(Actor { id: "bob", body: &mut body }, Action::SetMode { mode: WorldMode::Workshop });
    assert!(matches!(&visitor, Outcome::Denied(r) if r.contains("mode")), "{visitor:?}");
    assert_eq!(world.mode, WorldMode::World);
    assert!(world.apply(Actor { id: "alice", body: &mut body }, Action::SetMode { mode: WorldMode::Workshop }).is_done());
    assert_eq!(world.mode, WorldMode::Workshop);
}

#[test]
fn workshop_mode_adds_with_any_tool() {
    let mut world = open(garden_save(WorldMode::Workshop));
    let mut body = person(&mut world);
    let mound = Edit::add(Shape::Sphere { radius: 0.25 }, [LAWN[0] + 2.0, 0.15, LAWN[2]], 0.05, Material::Soil, PERSON);
    for (k, tool) in [Tool::Saw, Tool::Hands].into_iter().enumerate() {
        let edit = Edit { center: [LAWN[0] + 2.0 + k as f32, 0.15, LAWN[2]], ..mound };
        let out = act(&mut world, &mut body, Action::Sculpt { edit, hit: edit.center, tool, target: SculptTarget::Terrain { aimed: None } });
        assert!(out.is_done(), "{tool:?}: {out:?}");
    }
}

#[test]
fn a_save_switched_to_world_mode_verifies_each_edit_under_its_own_mode() {
    let mut world = open(garden_save(WorldMode::Workshop));
    let mut body = person(&mut world);
    // Workshop edits: the workshop tool, a repainting carve.
    let hill = Edit::add(Shape::Sphere { radius: 0.6 }, [LAWN[0], 0.3, LAWN[2]], 0.1, Material::Soil, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: hill, hit: LAWN, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
    let paint = Edit::carve(Shape::Sphere { radius: 0.3 }, [LAWN[0] + 3.0, -0.1, LAWN[2]], 0.05, Some(Material::Wood), PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: paint, hit: LAWN, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
    // Then world mode, and a shovel.
    assert!(act(&mut world, &mut body, Action::SetMode { mode: WorldMode::World }).is_done());
    let dig = Edit::carve(Shape::Sphere { radius: 0.3 }, [LAWN[0] - 3.0, -0.05, LAWN[2]], 0.05, None, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: dig, hit: [LAWN[0] - 3.0, 0.0, LAWN[2]], tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }).is_done());
    let save = world.to_save();
    assert_eq!(save.edits.iter().map(|e| e.mode).collect::<Vec<_>>(), vec![WorldMode::Workshop, WorldMode::Workshop, WorldMode::World]);
    let text = save.to_text();
    let loaded = WorldSave::from_text(&text).unwrap();
    assert_eq!(loaded.to_text(), text, "per-edit mode round-trips");
    assert_eq!(verify_save_edits(&loaded, None, &repo_root(), Limits::default(), ModuleCheck::Strict).unwrap(), Ok(()));
    // A world-mode edit forged to the workshop tool is still caught.
    let mut bad = loaded.clone();
    bad.edits[2].tool = Tool::All;
    let err = verify_save_edits(&bad, None, &repo_root(), Limits::default(), ModuleCheck::Strict).unwrap().expect_err("forged");
    assert!(err.contains("edit #2") && err.contains("workshop"), "{err}");
}

#[test]
fn an_element_carved_then_carried_elsewhere_still_verifies() {
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);
    let tree = place_tree(&mut world, &mut body, LAWN, 11);
    let pos = world.find(tree).unwrap().pos;
    let trunk = match act(&mut world, &mut body, Action::Cut { id: tree, hit: [pos[0], pos[1] + 0.9, pos[2]], dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }) {
        Outcome::Done(s) => s.added[1],
        other => panic!("cut failed: {other:?}"),
    };
    world.finish_all_falls(None);
    // A notch sawn into the log where it lies.
    let at = world.find(trunk).unwrap().transform().local_to_world_point([0.0, 0.5, 0.0]);
    let notch = Edit::carve(Shape::Sphere { radius: 0.06 }, at, 0.01, None, PERSON);
    let sawn = act(&mut world, &mut body, Action::Sculpt { edit: notch, hit: at, tool: Tool::Saw, target: SculptTarget::Element(trunk) });
    assert!(sawn.is_done(), "{sawn:?}");
    // Carried and set down on its side by the stone wall.
    assert!(act(&mut world, &mut body, Action::Grab { id: trunk }).is_done());
    let side = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
    assert!(act(&mut world, &mut body, Action::Drop { pos: [52.6, 0.2, 30.0], rot: side }).is_done());
    let save = world.to_save();
    let el = save.elements.iter().find(|e| e.id == trunk).unwrap();
    assert!(!el.local_edits.is_empty());
    assert_eq!(verify_save_edits(&save, None, &repo_root(), Limits::default(), ModuleCheck::Strict).unwrap(), Ok(()));
}

#[test]
fn an_uprooted_tree_once_grabbed_stays_held() {
    use plateau_engine::graph::{GraphDelta, Relation};
    let mut world = open(garden_save(WorldMode::World));
    let mut body = person(&mut world);
    let tree = place_tree(&mut world, &mut body, LAWN, 11);
    // A size that could carry the tree but not pull up its roots.
    let size = SIZES
        .iter()
        .map(|s| s.1)
        .find(|&size| {
            body.size = size;
            matches!(act(&mut world, &mut body, Action::Grab { id: tree }), Outcome::Denied(r) if r.contains("Rooted in the ground"))
        })
        .expect("some size is held only by the roots");
    body.size = size;
    world.graph.add(Relation::uprooted(tree), &mut GraphDelta::default());
    let grabbed = act(&mut world, &mut body, Action::Grab { id: tree });
    assert!(grabbed.is_done(), "{grabbed:?}");
    assert!(world.can_still_hold("local", size), "what grabbing allowed, holding allows");
}

/// Unless a world switches the economy on (`economy on`), material is not counted, even in `world`
/// mode: digging removes it, building makes it out of nothing, nothing weighs in a pack; the tools'
/// rules still hold (played by hand, 2026-11-28: a person dug 47 t and could barely walk).
#[test]
fn without_the_economy_material_is_not_counted_but_tools_still_are() {
    let mut save = garden_save(WorldMode::World);
    save.rules.economy = false;
    let mut world = open(save.clone());
    let mut body = person(&mut world);
    assert!(!world.counts_material());

    for k in 0..6 {
        let dig = Edit::carve(Shape::Sphere { radius: 0.5 }, [LAWN[0] + k as f32 * 0.6, 0.0, LAWN[2]], 0.1, None, PERSON);
        let res = act(&mut world, &mut body, Action::Sculpt { edit: dig, hit: dig.center, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } });
        match res {
            Outcome::Done(s) => assert!(s.inventory.is_empty(), "nothing is carried away: {:?}", s.inventory),
            Outcome::Denied(why) => assert!(why.contains("stone"), "only the tools refuse: {why}"),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(world.inventory_mass_kg("local"), 0.0);
    assert_eq!(world.carry_speed_factor("local", PERSON), 1.0);

    // Built with nothing carried.
    let mound = Edit::add(Shape::Sphere { radius: 0.6 }, [LAWN[0] - 4.0, 0.0, LAWN[2]], 0.1, Material::Soil, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: mound, hit: mound.center, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }).is_done());

    // The tools' rules still hold: a saw raises no stone, a shovel digs no stone.
    let stone = Edit::add(Shape::Sphere { radius: 0.4 }, [LAWN[0] - 7.0, 0.0, LAWN[2]], 0.1, Material::Stone, PERSON);
    assert!(matches!(act(&mut world, &mut body, Action::Sculpt { edit: stone, hit: stone.center, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: None } }), Outcome::Denied(_)));

    // The rule is saved, and a save without it has none.
    assert!(!world.to_save().to_text().contains("economy"));
    let mut on = save;
    on.rules.economy = true;
    let text = on.to_text();
    assert!(text.contains("economy on\n"));
    assert!(WorldSave::from_text(&text).unwrap().rules.economy);
}

/// A person's shovel at `at` on the garden's lawn, where the ground is by now.
fn shovel(world: &mut World, body: &mut Body, x: f32, z: f32, radius: f32) {
    let top = body::look(&mut world.region, [x.into(), 6.0, z.into()], [0.0, -1.0, 0.0], PERSON, 20.0).unwrap().unwrap();
    let hit = top.map(|c| c as f32);
    let edit = Edit::carve(Shape::Sphere { radius }, hit, 0.35 * radius, None, PERSON);
    act(world, body, Action::Sculpt { edit, hit, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } });
}

/// Hand test, G1: over stone laid bare, each stroke of the shovel took a little more of it: 0.76 m by
/// eight strokes with the smaller of these brushes, 1.68 m with the larger. Stone stays.
#[test]
fn a_shovel_leaves_stone_whole_however_often_it_digs_there() {
    for radius in [1.275, 2.19] {
        let mut world = open(garden_save(WorldMode::Workshop));
        let mut body = person(&mut world);
        let mut points = Vec::new();
        for i in -12..=12 {
            for k in -12..=12 {
                points.extend((0..80).map(|j| [LAWN[0] + 0.16 * i as f32, 0.2 - 0.04 * j as f32, LAWN[2] + 0.16 * k as f32]));
            }
        }
        let (mut before, mut after) = (Vec::new(), Vec::new());
        world.region.sample(&points, PERSON, &mut before).unwrap();
        for k in 0..12 {
            let (dx, dz) = [(0.0, 0.0), (0.5, 0.2), (-0.4, 0.4)][k % 3];
            shovel(&mut world, &mut body, LAWN[0] + dx, LAWN[2] + dz, radius);
        }
        world.region.sample(&points, PERSON, &mut after).unwrap();
        let dug = before.iter().zip(&after).filter(|(b, a)| b.distance < 0.0 && b.material == Material::Soil && a.distance > 0.0).count();
        assert!(dug > 400, "the soil is dug: {dug} points");
        // How far into what was stone it is open now, down each column.
        let deepest = (0..points.len()).filter(|&i| before[i].distance < 0.0 && before[i].material == Material::Stone && after[i].distance > 0.0).map(|i| {
            let mut top = i;
            while top % 80 > 0 && before[top - 1].distance < 0.0 && before[top - 1].material == Material::Stone { top -= 1 }
            points[top][1] - points[i][1] + 0.04
        }).fold(0.0f32, f32::max);
        assert!(deepest < 0.03, "brush {radius}: {deepest} m of stone taken");
    }
}

/// Hand test, G9: the pebbles in the lawn hung in the air where the shovel had lowered it. Stones much
/// smaller than the brush go with the soil they lie in; none is left over air.
#[test]
fn no_pebble_hangs_where_the_shovel_lowered_the_lawn() {
    let mut world = open(garden_save(WorldMode::Workshop));
    let mut body = person(&mut world);
    // The tester's own stroke, and one more beside it.
    for x in [44.947723, 45.6] {
        let hit = [x, -0.019526964, 40.719105];
        let edit = Edit::carve(Shape::Sphere { radius: 0.91784805 }, hit, 0.3212468, None, PERSON);
        assert!(act(&mut world, &mut body, Action::Sculpt { edit, hit, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }).is_done());
    }
    // The rim of the ditch, in columns 3 mm apart: open, then stone, then open.
    let (step, up) = (0.003f32, 60usize);
    let mut hanging = Vec::new();
    for i in 0..200 {
        let x = 44.4 + step * i as f32;
        let mut points = Vec::new();
        for k in 0..200 {
            let z = 39.5 + step * k as f32;
            points.extend((0..up).map(|j| [x, 0.12 - 0.003 * j as f32, z]));
        }
        let mut out = Vec::new();
        world.region.sample(&points, TINY, &mut out).unwrap();
        for (c, column) in out.chunks(up).enumerate() {
            let top = column.iter().position(|a| a.distance < 0.0 && a.material == Material::Stone);
            if let Some(top) = top && column[top..].iter().any(|a| a.distance > 0.0005) {
                hanging.push(points[c * up + top]);
            }
        }
    }
    assert!(hanging.is_empty(), "{} columns of stone over air, one at {:?}", hanging.len(), hanging[0]);
}
