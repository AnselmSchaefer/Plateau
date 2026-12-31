//! I3 exit tests: unified partition of living and inert elements across plane cuts and
//! component-mask splits, capability revalidation, resprouting, lamp energy partitioning,
//! adversarial guest fallback, felled-timber supports, and session/replay determinism.

mod guest;

use std::path::PathBuf;
use plateau_engine::body::Body;
use plateau_engine::compose::PlacedElement;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::graph::{Kind, Node, Relation};
use plateau_engine::live::feet::New;
use plateau_engine::live::lives::Refusal;
use plateau_engine::live::{Action, Actor, Footing, Gaze, Outcome, SculptTarget, Summary, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::session::{Replica, Session};
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::{Limits, Material};

const PERSON: f32 = 1.7;
const TINY: f32 = 0.017;
const OAK: &str = "elements/modules/growing-oak.wasm";
const TREE: &str = "elements/modules/tree.wasm";
const LAMP: &str = "elements/modules/lamp.wasm";
const BENCH: &str = "elements/modules/bench.wasm";
const PLATFORM: &str = "elements/modules/branch-platform.wasm";
const CRANK: &str = "elements/modules/crank.wasm";
const LANTERN: &str = "elements/modules/lantern.wasm";
const STRONG: &str = "characters/modules/strong-person.wasm";

/// Ground level at the wet lawn spot `(20.0, 0.07, 24.0)` in `garden.wasm` (matching `growth.rs`).
const WET_Y: f32 = 0.07;
const WET: [f32; 3] = [20.0, WET_Y, 24.0];
const LAWN: [f32; 3] = [38.0, 0.0, 44.0];
const POND: [f32; 3] = [22.0, -0.3, 36.0];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("Descendants", 7, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    // Wet soil pocket under WET so `growing-oak` sees water when planted at WET.
    save.water.push(WaterBody {
        id: 1,
        level: WET_Y + 0.03,
        seed_point: WET,
        basins: vec![WaterBasin { center: WET, shape: Shape::Box { half: [0.2, 0.2, 0.2], round: 0.0 }, pad: 0.0 }],
        author: None,
    });
    save
}

fn open(save: WorldSave, size: f32) -> World {
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, size).unwrap().0
}

fn standing(world: &mut World, at: [f32; 3], size: f32) -> Body {
    Body::standing(&mut world.combined(), [at[0].into(), (at[1] + 5.0).into(), at[2].into()], size).unwrap()
}

fn act(world: &mut World, player: &str, body: &mut Body, action: Action) -> Outcome {
    world.apply_settled(Actor { id: player, body }, action)
}

#[track_caller]
fn done(out: Outcome) -> Summary {
    match out {
        Outcome::Done(s) => s,
        other => panic!("expected Outcome::Done, got {other:?}"),
    }
}

fn denied(out: Outcome) -> String {
    match out {
        Outcome::Denied(r) => r,
        other => panic!("expected Outcome::Denied, got {other:?}"),
    }
}

fn ground_y(world: &mut World, x: f32, z: f32) -> f32 {
    let b = standing(world, [x, 0.0, z], PERSON);
    b.feet[1] as f32
}

#[allow(clippy::too_many_arguments)]
fn place(world: &mut World, player: &str, body: &mut Body, module: &str, at: [f32; 3], scale: f32, seed: u64, params: Vec<f32>) -> u32 {
    let y = if at == WET { WET_Y } else { ground_y(world, at[0], at[2]) };
    let s = done(act(
        world,
        player,
        body,
        Action::Place {
            module: module.into(),
            pos: [at[0], y, at[2]],
            yaw: 0.0,
            rot: None,
            scale,
            fitted: false,
            opening: None,
            seed: Some(seed),
            params,
        },
    ));
    s.added[0]
}

fn advance(world: &mut World, ticks: u32, group: u32) {
    let mut walker = Body::of_size(PERSON);
    walker.feet = [2.0, 2.0, 2.0];
    for tick in (0..ticks).step_by(group as usize) {
        done(act(world, "clock", &mut walker, Action::Advance { ticks: group.min(ticks - tick) }));
    }
}

fn cut_y(world: &mut World, player: &str, body: &mut Body, id: u32, local_y: f32) -> (u32, u32) {
    let tf = world.find(id).expect("element to cut").transform();
    let hit = tf.local_to_world_point([0.0, local_y, 0.0]);
    let s = done(act(world, player, body, Action::Cut { id, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }));
    assert!(s.added.len() >= 2, "cut must produce at least 2 pieces: {s:?}");
    let lower = s.added[0];
    let upper = s
        .added
        .iter()
        .skip(1)
        .copied()
        .find(|&p| world.find(p).is_some())
        .expect("at least one surviving upper piece");
    (lower, upper)
}

fn press_lamp(world: &World, id: u32) -> Action {
    let tf = world.find(id).expect("lamp").transform();
    let aim = tf.local_to_world_point([0.0, 0.11, 0.14]);
    Action::Press { gaze: Gaze { look: [0.0, -0.5, -0.86], aim, hit: (id, 1), using: true } }
}

fn holds_of(world: &World, id: u32) -> usize {
    world.runtime.affordances_of(id).map_or(0, |a| a.climbs.len())
}

// ---------------------------------------------------------------------------
// 1. Complete trunk, branch, stump, and root sequence + resprouting
// ---------------------------------------------------------------------------

#[test]
fn the_complete_trunk_branch_stump_and_root_sequence_and_resprouting() {
    let mut world = open(garden(), PERSON);
    let mut ann = standing(&mut world, [WET[0] + 1.8, 0.0, WET[2]], PERSON);
    let oak = place(&mut world, "ann", &mut ann, OAK, WET, 1.0, 1, vec![2.0]);
    assert_eq!(world.life(oak).unwrap().value.form, 3);
    assert_eq!(holds_of(&world, oak), 1, "mature oak has trunk climb hold");
    let oak_mass = world.physics_of(oak).unwrap().world_mass_kg;

    // A. High cut (above fork at y = 1.6 m): stump retains trunk climb & viability; crown loses climb & is inert.
    let (high_stump, high_crown) = cut_y(&mut world, "ann", &mut ann, oak, 1.6);
    assert_eq!(world.footing(high_stump), Some(Footing::Rooted));
    assert_eq!(holds_of(&world, high_stump), 1, "high stump keeps trunk climb below fork");
    assert_eq!(holds_of(&world, high_crown), 0, "detached crown loses trunk climb");
    assert_eq!(world.life(high_stump).map(|l| l.value.form), Some(10), "high stump keeps its climb");
    assert!(world.life(high_crown).is_none(), "detached crown is inert");
    assert_eq!(world.graph.parent_of(high_stump).map(|(p, _)| p), Some(oak));
    assert_eq!(world.graph.parent_of(high_crown).map(|(p, _)| p), Some(oak));
    assert_eq!(world.owner_of(high_stump), Some("ann"));
    assert_eq!(world.owner_of(high_crown), Some("ann"));
    let sum_high = world.physics_of(high_stump).unwrap().world_mass_kg + world.physics_of(high_crown).unwrap().world_mass_kg;
    assert!((sum_high - oak_mass).abs() < 1.0, "mass conserved across high cut: {sum_high} vs {oak_mass}");

    // Undo high cut restores the whole mature oak.
    done(act(&mut world, "ann", &mut ann, Action::Undo));
    assert!(world.find(oak).is_some() && world.find(high_stump).is_none());
    assert_eq!(world.life(oak).unwrap().value.form, 3);

    // B. Carve through a major lateral crown branch (sideways branch split via falls::split -> partition_element).
    // Branch 0 extends along ~+X from (0, 1.34, 0) through ~(0.42, 1.54, 0) to ~(0.85, 1.98, 0).
    let tf = world.find(oak).unwrap().transform();
    let bough_cut = tf.local_to_world_point([0.28, 1.52, 0.0]);
    let carve = Edit::carve(Shape::Box { half: [0.14, 0.42, 0.42], round: 0.0 }, bough_cut, 0.0, None, PERSON);
    let split = done(act(&mut world, "ann", &mut ann, Action::Sculpt { edit: carve, hit: bough_cut, tool: Tool::Saw, target: SculptTarget::Element(oak) }));
    assert!(split.added.len() >= 2 && !split.fell.is_empty(), "carving through bough parts at least one branch: {split:?}");
    let trunk_after_branch = split
        .added
        .iter()
        .copied()
        .find(|&id| world.find(id).is_some() && world.footing(id) == Some(Footing::Rooted))
        .expect("rooted trunk survives branch split");
    let fallen_branches = split.fell.clone();
    let branch = fallen_branches[0];
    assert_eq!(world.footing(trunk_after_branch), Some(Footing::Rooted));
    assert_eq!(holds_of(&world, trunk_after_branch), 1, "rooted trunk keeps climb after branch split");
    assert_eq!(world.life(trunk_after_branch).map(|l| l.value.form), Some(10), "pruned trunk stays viable and climbable");
    for &b in &fallen_branches {
        assert_eq!(world.footing(b), Some(Footing::Loose));
        assert_eq!(holds_of(&world, b), 0, "detached branch loses climb");
        assert!(world.life(b).is_none(), "detached branch is inert");
    }

    // C. Low cut (below the fork at y = 0.55 m): climb lost on both; stump grounded & viable, trunk falls inert.
    let (stump, felled_trunk) = cut_y(&mut world, "ann", &mut ann, trunk_after_branch, 0.55);
    assert_eq!(world.footing(stump), Some(Footing::Rooted));
    assert_eq!(world.footing(felled_trunk), Some(Footing::Loose));
    assert_eq!(holds_of(&world, stump), 0, "low stump loses trunk climb");
    assert_eq!(holds_of(&world, felled_trunk), 0, "felled trunk loses trunk climb");
    assert_eq!(world.life(stump).map(|l| l.value.form), Some(6));
    assert!(world.life(felled_trunk).is_none());

    // D. Carrying at both sizes + sawing a carried log again after setting it down + flotation.
    let mut tiny = standing(&mut world, [WET[0] + 2.0, 0.0, WET[2] + 1.5], TINY);
    assert!(matches!(act(&mut world, "ann", &mut tiny, Action::Grab { id: felled_trunk }), Outcome::Denied(_)));

    // Person grabs felled trunk, carries it clear of the stump, sets it down, and saws it again!
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: felled_trunk }));
    let drop_at = [WET[0] + 3.5, ground_y(&mut world, WET[0] + 3.5, WET[2]) + 0.35, WET[2]];
    let side = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: drop_at, rot: side }));
    let log_tf = world.find(felled_trunk).unwrap().transform();
    let log_mid = log_tf.local_to_world_point([0.0, 1.3, 0.0]);
    let log_axis = log_tf.local_to_world_dir([0.0, 1.0, 0.0]);
    let resaw = done(act(
        &mut world,
        "ann",
        &mut ann,
        Action::Cut { id: felled_trunk, hit: log_mid, dir: log_axis, tool: Tool::Saw, material: Some(Material::Wood) },
    ));
    // The two halves, or what they come apart into in turn (a twig behind the notch, by itself).
    let logs: Vec<u32> = resaw.added.iter().copied().filter(|&id| world.find(id).is_some()).collect();
    assert!(logs.len() >= 2, "carried log can be sawn again after setting down: {logs:?}");
    assert!(logs.iter().all(|&id| world.life(id).is_none()));

    // Drop a clean felled log into the pond -> floats!
    let clean_oak = place(&mut world, "ann", &mut ann, OAK, [LAWN[0], 0.0, LAWN[2]], 1.0, 9, vec![2.0]);
    let (_, clean_trunk) = cut_y(&mut world, "ann", &mut ann, clean_oak, 0.55);
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: clean_trunk }));
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [POND[0], 0.1, POND[2]], rot: side }));
    assert!(world.floating.contains_key(&clean_trunk), "felled unpromoted log floats in pond");

    // Tiny can carry a tiny-scale wood piece (carrying at both sizes: 0.025 scale bench weighs ~0.5 g < 1.4 g limit).
    // Where it stands on the bumps a tiny sees.
    let new = New::of(&world.catalog.get_or_load(BENCH).unwrap(), 3, &[]).unwrap();
    let on = |k: usize| [WET[0] + 2.2 + 0.02 * k as f32, 0.0, WET[2] + 1.5];
    let bench_at = (0..40).find_map(|k| {
        let [x, _, z] = on(k);
        let hit = plateau_engine::body::look(&mut world.region, [x.into(), 0.5, z.into()], [0.0, -1.0, 0.0], TINY, 2.0).unwrap()?;
        world.place_for(&new, hit.map(|c| c as f32), 0.0, 0.025, TINY).ok()
    });
    let bench_at = bench_at.expect("somewhere it stands");
    let tiny_bench = done(act(&mut world, "ann", &mut tiny, Action::Place { module: BENCH.into(), pos: bench_at.pos, yaw: 0.0, rot: Some(bench_at.rot), scale: 0.025, fitted: false, opening: None, seed: Some(3), params: vec![] })).added[0];
    done(act(&mut world, "ann", &mut tiny, Action::Grab { id: tiny_bench }));
    let ty = ground_y(&mut world, WET[0] + 2.3, WET[2] + 1.5);
    done(act(&mut world, "ann", &mut tiny, Action::Drop { pos: [WET[0] + 2.3, ty + 0.03, WET[2] + 1.5], rot: [0.0, 0.0, 0.0, 1.0] }));

    // E. Carve a tiny 2 cm hollow into the rooted stump at y = 0.025 (below the next root cut at 0.04).
    let stump_tf = world.find(stump).unwrap().transform();
    let hollow_world = stump_tf.local_to_world_point([0.07, 0.025, 0.0]);
    let hollow = Edit::carve(Shape::Sphere { radius: 0.01 }, hollow_world, 0.0, None, TINY);
    done(act(&mut world, "ann", &mut tiny, Action::Sculpt { edit: hollow, hit: hollow_world, tool: Tool::All, target: SculptTarget::Element(stump) }));
    assert!(world.find(stump).unwrap().is_promoted());
    let hollow_edits = world.find(stump).unwrap().local_edits.len();

    // F. Second cut separating stump wood from roots at y = 0.04 m.
    let (roots, collar) = cut_y(&mut world, "ann", &mut ann, stump, 0.04);
    assert_eq!(world.footing(roots), Some(Footing::Rooted), "root ball stays grounded");
    assert_eq!(world.footing(collar), Some(Footing::Loose), "stump collar detaches");
    assert_eq!(world.life(roots).map(|l| l.value.form), Some(6), "roots stay viable (anchor 3 retained)");
    assert!(world.life(collar).is_none(), "detached stump collar is inert");
    assert_eq!(world.find(roots).unwrap().local_edits.len(), hollow_edits, "2 cm hollow survives root cut");

    // Move collar and any nearby loose wood well clear of the roots so coppice shoot space is unobstructed
    // (near by where its wood lies: a crown's own middle, its tree's foot, is metres from it).
    let near = |world: &World, p: &PlacedElement| {
        let phys = world.physics_of(p.id).unwrap();
        let (lo, hi) = p.transform().world_bounds(plateau_engine::ElementBounds { lo: phys.local_lo, hi: phys.local_hi, blend: 0.0 });
        let off = |a: usize, at: f32| (lo[a] - at).max(at - hi[a]).max(0.0);
        off(0, WET[0]).hypot(off(2, WET[2])) < 1.2
    };
    let nearby_loose: Vec<u32> = world
        .placed
        .iter()
        .filter(|p| {
            p.id != roots
                && world.footing(p.id) == Some(Footing::Loose)
                && near(&world, p)
        })
        .map(|p| p.id)
        .collect();
    for (idx, loose_id) in nearby_loose.into_iter().enumerate() {
        done(act(&mut world, "ann", &mut ann, Action::Grab { id: loose_id }));
        let ax = WET[0] + 5.0 + idx as f32 * 0.8;
        let az = WET[2] + 3.0;
        let ay = ground_y(&mut world, ax, az);
        done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [ax, ay + 0.3, az], rot: [0.0, 0.0, 0.0, 1.0] }));
    }

    // G. Save and cold-reload after the double cut, then advance clock: ONLY viable roots resprout!
    let saved_text = world.to_save().to_text();
    let mut cold = open(WorldSave::from_text(&saved_text).unwrap(), PERSON);
    assert_eq!(cold.to_save().to_text(), saved_text, "save/reload text matches before resprout");

    for w in [&mut world, &mut cold] {
        advance(w, 60, 4);
        assert_eq!(w.life(roots).map(|l| l.value.form), Some(7), "viable rooted piece resprouts to form 7");
        // Pre-cut mature trunk (3.7 m) is NEVER restored: resprout reaches only coppice height (~0.65 m).
        let phys = w.physics_of(roots).unwrap();
        assert!(phys.local_hi[1] > 0.4 && phys.local_hi[1] < 0.85, "coppice shoot height, not full tree: {:?}", phys.local_hi);
        // Detached pieces remain inert and untouched (no shared mutable state).
        for inert in [collar, branch].into_iter().chain(logs.iter().copied()) {
            assert!(w.life(inert).is_none(), "detached piece #{inert} must stay inert");
        }
        // Tiny 2 cm hollow is still present in the resprouted roots!
        assert_eq!(w.find(roots).unwrap().local_edits.len(), hollow_edits);
    }
    assert_eq!(world.to_save().to_text(), cold.to_save().to_text(), "resprout is bit-identical across reload");

    // H. Cut the resprouted stump again cleanly (repeated cut after resprout).
    let re_tf = world.find(roots).unwrap().transform();
    let re_cut = done(act(
        &mut world,
        "ann",
        &mut ann,
        Action::Cut {
            id: roots,
            hit: re_tf.local_to_world_point([0.0, 0.25, 0.0]),
            dir: [1.0, 0.0, 0.0],
            tool: Tool::Saw,
            material: Some(Material::Wood),
        },
    ));
    let re_base = re_cut
        .added
        .iter()
        .copied()
        .find(|&p| world.find(p).is_some() && world.footing(p) == Some(Footing::Rooted))
        .expect("rooted base survives repeated cut after resprout");
    let re_shoot = re_cut
        .added
        .iter()
        .copied()
        .find(|&p| p != re_base && world.find(p).is_some() && world.footing(p) == Some(Footing::Loose))
        .expect("detached coppice shoot survives repeated cut after resprout");
    assert_eq!(world.footing(re_base), Some(Footing::Rooted));
    assert_eq!(world.footing(re_shoot), Some(Footing::Loose));
    assert!(world.life(re_shoot).is_none());
    let re_text = world.to_save().to_text();
    let re_saved = open(WorldSave::from_text(&re_text).unwrap(), PERSON);
    assert_eq!(re_saved.to_save().to_text(), re_text);
}

// ---------------------------------------------------------------------------
// 2. Pulling roots: tiny, person, stronger character, permissions, no resprout
// ---------------------------------------------------------------------------

#[test]
fn pulling_roots_checks_size_strength_permissions_and_stops_resprout() {
    let mut world = open(garden(), PERSON);
    let mut ann = standing(&mut world, [LAWN[0] + 4.0, 0.0, LAWN[2]], PERSON);
    let mut bob = standing(&mut world, [LAWN[0] - 4.0, 0.0, LAWN[2]], PERSON);
    let mut tiny = standing(&mut world, [LAWN[0] + 1.2, 0.0, LAWN[2] + 1.0], TINY);

    // Heavy static oak (`tree.wasm`) cut low to a stump: too heavy/rooted for tiny and ordinary person,
    // but `strong-person.wasm` CAN pull it up!
    let heavy = place(&mut world, "ann", &mut ann, TREE, LAWN, 1.0, 11, vec![]);
    let (heavy_stump, _) = cut_y(&mut world, "ann", &mut ann, heavy, 0.9);
    assert_eq!(world.footing(heavy_stump), Some(Footing::Rooted));
    assert!(matches!(act(&mut world, "ann", &mut tiny, Action::Grab { id: heavy_stump }), Outcome::Denied(_)));
    let person_denied = denied(act(&mut world, "ann", &mut ann, Action::Grab { id: heavy_stump }));
    assert!(person_denied.contains("Rooted in the ground"), "ordinary person blocked by roots: {person_denied}");

    // Stronger character (standing in open air) pulls up the heavy stump.
    done(act(&mut world, "ann", &mut ann, Action::Become { module: STRONG.into(), params: vec![], seed: Some(1) }));
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: heavy_stump }));
    assert!(world.is_held(heavy_stump), "strong character pulls up and carries heavy stump");
    let hy = ground_y(&mut world, LAWN[0], LAWN[2] + 5.0);
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [LAWN[0], hy + 0.4, LAWN[2] + 5.0], rot: [0.0, 0.0, 0.0, 1.0] }));
    assert!(world.graph.contains(&Relation::uprooted(heavy_stump)), "dropped heavy stump stays uprooted");
    assert_eq!(world.footing(heavy_stump), Some(Footing::Loose));

    // Growing oak stump on wet site: locked/owned by ann -> bob cannot pull; ann uproots -> no resprout!
    let oak = place(&mut world, "ann", &mut ann, OAK, WET, 1.0, 2, vec![2.0]);
    done(act(&mut world, "ann", &mut ann, Action::Lock { id: oak, locked: true }));
    let (stump, trunk) = cut_y(&mut world, "ann", &mut ann, oak, 0.5);
    assert!(world.is_locked(stump) && world.is_locked(trunk), "lock propagates to descendants");
    assert_eq!(world.life(stump).map(|l| l.value.form), Some(6));

    // Unauthorized player bob cannot pull ann's stump.
    assert!(matches!(act(&mut world, "bob", &mut bob, Action::Grab { id: stump }), Outcome::Denied(_)));

    // Owner unlocks and pulls up the stump with strong character -> uprooted; advancing clock does NOT resprout.
    done(act(&mut world, "ann", &mut ann, Action::Lock { id: stump, locked: false }));
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: stump }));
    let sy = ground_y(&mut world, WET[0] + 2.5, WET[2]);
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [WET[0] + 2.5, sy + 0.3, WET[2]], rot: [0.0, 0.0, 0.0, 1.0] }));
    assert!(world.graph.contains(&Relation::uprooted(stump)));
    assert_eq!(world.footing(stump), Some(Footing::Loose));
    advance(&mut world, 120, 4);
    assert_eq!(world.life(stump).map(|l| l.value.form), Some(6), "uprooted stump must not resprout");
}

// ---------------------------------------------------------------------------
// 3. Splitting a tree at its growth limit (`growth-room`)
// ---------------------------------------------------------------------------

#[test]
fn splitting_a_parked_oak_at_its_growth_limit_grants_no_extra_room() {
    for (cm, expects_resprout) in [(60u32, false), (66u32, true)] {
        let mut save = garden();
        save.rules.growth_room = Some(cm);
        let mut world = open(save, PERSON);
        let mut ann = standing(&mut world, [WET[0] + 2.0, 0.0, WET[2]], PERSON);
        let oak = place(&mut world, "ann", &mut ann, OAK, WET, 1.0, 1, vec![1.0]);
        assert_eq!(world.life(oak).unwrap().value.form, 2, "planted as sapling");
        let expected_room = world.life(oak).unwrap().room.unwrap();
        assert!((expected_room[1][1] - cm as f32 / 100.0).abs() < 1e-6);

        // Advance to wake: sapling tries to reach 3.7 m and parks on OutOfRoom.
        advance(&mut world, 60, 4);
        assert_eq!(world.life(oak).unwrap().refusal, Some(Refusal::OutOfRoom));

        // Felling a parked tree MUST still work.
        let (stump, top) = cut_y(&mut world, "ann", &mut ann, oak, 0.14);
        assert_eq!(world.graph.parent_of(stump).map(|(p, _)| p), Some(oak));
        assert_eq!(world.graph.parent_of(top).map(|(p, _)| p), Some(oak));
        assert_eq!(world.owner_of(stump), Some("ann"));
        assert_eq!(world.owner_of(top), Some("ann"));
        assert!(world.life(top).is_none());

        // Stump inherits the exact original growth room — zero extra allowance!
        let stump_life = world.life(stump).expect("stump is viable sapling stump");
        assert_eq!(stump_life.value.form, 4, "sapling stump (form 4)");
        assert_eq!(stump_life.room, Some(expected_room), "stump gains no extra growth room");

        // Move top clear of stump so growth space isn't blocked by fallen top.
        done(act(&mut world, "ann", &mut ann, Action::Grab { id: top }));
        let dy = ground_y(&mut world, WET[0] + 3.0, WET[2]);
        done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [WET[0] + 3.0, dy + 0.2, WET[2]], rot: [0.0, 0.0, 0.0, 1.0] }));

        advance(&mut world, 60, 4);
        let after = world.life(stump).unwrap();
        if expects_resprout {
            assert_eq!(after.value.form, 5, "resprout fits 66 cm room");
            assert_eq!(after.refusal, None);
        } else {
            assert_eq!(after.value.form, 4, "resprout (65 cm) refused in 60 cm room");
            assert_eq!(after.refusal, Some(Refusal::OutOfRoom));
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Lamp partition protocol: energy retained only with power source
// ---------------------------------------------------------------------------

#[test]
fn lamp_partition_retains_energy_only_with_power_source_and_disables_detached_casing() {
    let mut world = open(garden(), PERSON);
    let mut ann = standing(&mut world, [LAWN[0] + 0.8, 0.0, LAWN[2]], PERSON);
    let lamp = place(&mut world, "ann", &mut ann, LAMP, LAWN, 1.0, 5, vec![]);
    // `lamp.wasm` starts lit (form 2) with full stock (300 ticks).
    assert_eq!(world.life(lamp).unwrap().value.form, 2);
    assert_eq!(world.life(lamp).unwrap().value.stock, 300);
    assert!(!world.scene.lights.is_empty());

    // Burn 30 ticks while lit: event-driven lamp still stores (stock=300, last=0) until an event/partition settles it to 270.
    advance(&mut world, 30, 4);
    assert_eq!(world.life(lamp).unwrap().value.stock, 300);

    // A. Cut mid-stem (y = 0.22): base keeps power source (anchor 2) -> form 3 ("powered base"),
    //    exact settled stock 270 (300 - 30), dark, switch disabled; detached bulb/casing (anchor 3) is inert (0 stock, dark).
    let (base, casing) = cut_y(&mut world, "ann", &mut ann, lamp, 0.22);
    let base_life = world.life(base).expect("base keeps powered-base life");
    assert_eq!(base_life.value.form, 3, "powered base form");
    assert_eq!(base_life.value.stock, 270, "exact remaining energy conserved");
    assert_eq!(base_life.value.wake_at, None, "powered base does not burn energy");
    assert!(!world.has_switch(base), "detached base without bulb cannot be switched on");
    let try_base = press_lamp(&world, base);
    let _ = act(&mut world, "ann", &mut ann, try_base);
    assert_eq!(world.life(base).unwrap().value.form, 3, "pressing detached base leaves it dark in form 3");
    assert_eq!(world.life(base).unwrap().value.stock, 270);

    assert!(world.life(casing).is_none(), "detached casing is inert and cannot use base's energy");
    assert!(!world.has_switch(casing));
    let try_casing = press_lamp(&world, casing);
    let _ = act(&mut world, "ann", &mut ann, try_casing);
    assert!(world.life(casing).is_none(), "pressing detached casing leaves it inert");
    assert!(world.scene.lights.is_empty(), "neither half emits light");

    // Save/reload preserves exact powered base + inert casing.
    let saved_lamp = world.to_save().to_text();
    let reloaded = open(WorldSave::from_text(&saved_lamp).unwrap(), PERSON);
    assert_eq!(reloaded.to_save().to_text(), saved_lamp);
    assert_eq!(reloaded.life(base).unwrap().value.stock, 270);
    assert!(reloaded.life(casing).is_none());

    // Undo restores the lit lamp (still at stock=300, last=0, due at 300); Redo restores base (stock=270) + inert casing.
    done(act(&mut world, "ann", &mut ann, Action::Undo));
    assert_eq!(world.life(lamp).unwrap().value.form, 2);
    assert_eq!(world.life(lamp).unwrap().value.stock, 300);
    assert!(!world.scene.lights.is_empty());
    done(act(&mut world, "ann", &mut ann, Action::Redo));
    assert_eq!(world.life(base).unwrap().value.stock, 270);
    assert!(world.life(casing).is_none());

    // B. Cut above the bulb (top hood at y = 0.45): lower retains switch+power+bulb -> stays lit and usable!
    done(act(&mut world, "ann", &mut ann, Action::Undo));
    let (working, hood) = cut_y(&mut world, "ann", &mut ann, lamp, 0.45);
    assert_eq!(world.life(working).unwrap().value.form, 2, "intact working lamp stays lit");
    assert_eq!(world.life(working).unwrap().value.stock, 270);
    assert!(world.has_switch(working));
    assert!(world.life(hood).is_none(), "detached hood is inert");
    // Toggle off and back on, then burn remaining 270 ticks to depletion.
    let toggle = press_lamp(&world, working);
    done(act(&mut world, "ann", &mut ann, toggle.clone()));
    assert_eq!(world.life(working).unwrap().value.form, 1);
    done(act(&mut world, "ann", &mut ann, toggle));
    assert_eq!(world.life(working).unwrap().value.form, 2);
    advance(&mut world, 270, 4);
    assert_eq!(world.life(working).unwrap().value.form, 1, "burns out after remaining 270 ticks");
    assert_eq!(world.life(working).unwrap().value.stock, 0);
}

// ---------------------------------------------------------------------------
// 5. Adversarial guest partition proposals, traps, and severed anchor checks
// ---------------------------------------------------------------------------

#[test]
fn a_severed_socket_loses_its_relation() {
    // Carving away the socket ends the connection when the crank splits.
    let mut world = open(garden(), PERSON);
    let mut ann = standing(&mut world, [LAWN[0] + 1.0, 0.0, LAWN[2] + 2.0], PERSON);
    let crank = place(&mut world, "ann", &mut ann, CRANK, [LAWN[0], 0.0, LAWN[2]], 1.0, 1, vec![]);
    let lantern = place(&mut world, "ann", &mut ann, LANTERN, [LAWN[0] + 2.0, 0.0, LAWN[2]], 1.0, 1, vec![]);
    done(act(
        &mut world,
        "ann",
        &mut ann,
        Action::Relate {
            kind: "crank/powers".into(),
            from: Node::Element(crank),
            to: Node::Element(lantern),
            values: vec![],
            from_at: Some([0.0, 0.7, 0.0]),
            to_at: Some([0.0, 0.3, 0.0]),
        },
    ));
    let powers_count = |w: &World| {
        w.graph
            .relations()
            .filter(|r| matches!(r.kind, Kind::Declared(_) if w.graph.declaration(r.kind).is_some_and(|d| d.name.as_str() == "crank/powers")))
            .count()
    };
    assert_eq!(powers_count(&world), 1);
    let crank_tf = world.find(crank).unwrap().transform();
    let anchor_w = crank_tf.local_to_world_point([0.0, 0.7, 0.0]);
    let hole = Edit::carve(Shape::Sphere { radius: 0.08 }, anchor_w, 0.0, None, PERSON);
    done(act(&mut world, "ann", &mut ann, Action::Sculpt { edit: hole, hit: anchor_w, tool: Tool::Saw, target: SculptTarget::Element(crank) }));
    let _ = cut_y(&mut world, "ann", &mut ann, crank, 0.7);
    assert_eq!(powers_count(&world), 0, "severed/carved anchor must end OnCut::Anchor relation rather than defaulting to piece 0");
}

#[test]
fn partition_accepts_valid_proposals_and_rejects_bad_ones_atomically() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("descendants-guests");
    for light in [false, true] {
        let name = if light { "stock" } else { "body" };
        let source = include_str!("corpus/smart/partition.rs");
        guest::build_element(&dir, name, &format!("const LIGHT: bool = {light};\n{source}"));
        let module = dir.join(format!("elements/modules/{name}.wasm"));
        let cases: &[_] = if light {
            &["split stock", "duplicate stock"]
        } else {
            &["valid stump", "unknown form", "trap", "changed standalone scene", "invented grip", "upper anchor", "changed standalone offers"]
        };
        for (i, case) in cases.iter().enumerate() {
            let mut w = open(garden(), PERSON);
            let mut ann = standing(&mut w, [39.5, 0.0, 44.0], PERSON);
            let id = place(&mut w, "ann", &mut ann, module.to_str().unwrap(), LAWN, 1.0, i as u64 + 1, vec![]);
            let (a, b) = cut_y(&mut w, "ann", &mut ann, id, 0.4);
            for piece in [a, b] {
                assert_eq!(w.graph.parent_of(piece).unwrap().0, id);
                let expected = match (light, i, piece == a) {
                    (true, 0, _) => Some((3, 150)),
                    (false, 0, true) => Some((2, 0)),
                    _ => None,
                };
                assert_eq!(w.life(piece).map(|r| (r.value.form, r.value.stock)), expected, "{case} #{piece}");
                assert_eq!(holds_of(&w, piece), 0, "{case}");
            }
            let cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), PERSON);
            for piece in [a, b] {
                assert_eq!(cold.life(piece), w.life(piece), "{case}");
                assert_eq!(cold.runtime.local_scene_of(piece), w.runtime.local_scene_of(piece), "{case}");
                assert_eq!(cold.runtime.affordances_of(piece), w.runtime.affordances_of(piece), "{case}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 6. Occupied seat blocks cut; upright cut bench halves stay sittable
// ---------------------------------------------------------------------------

#[test]
fn occupied_seat_blocks_cut_and_upright_halves_stay_sittable() {
    let mut world = open(garden(), PERSON);
    let mut ann = standing(&mut world, [LAWN[0] + 1.0, 0.0, LAWN[2]], PERSON);
    done(act(&mut world, "ann", &mut ann, Action::Claim { tile: [0, 0] }));
    let mut bob = standing(&mut world, [LAWN[0] - 1.0, 0.0, LAWN[2]], PERSON);
    let bench = place(&mut world, "ann", &mut ann, BENCH, LAWN, 1.0, 7, vec![]);
    let tf = world.find(bench).unwrap().transform();

    // Bob sits on Ann's bench (seat 0).
    done(act(&mut world, "bob", &mut bob, Action::Sit { id: bench, seat: 0 }));

    // Even the owner (Ann) is denied cutting or carving an occupied bench!
    let hit = tf.local_to_world_point([0.0, 0.435, 0.0]);
    let cut = Action::Cut { id: bench, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) };
    let why_cut = denied(act(&mut world, "ann", &mut ann, cut.clone()));
    assert!(why_cut.contains("sitting on"), "unexpected denial: {why_cut}");
    let carve = Edit::carve(Shape::Sphere { radius: 0.05 }, hit, 0.0, None, PERSON);
    let why_carve = denied(act(&mut world, "ann", &mut ann, Action::Sculpt { edit: carve, hit, tool: Tool::Saw, target: SculptTarget::Element(bench) }));
    assert!(why_carve.contains("sitting on"), "unexpected denial: {why_carve}");

    // Bob stands up; Ann cuts the bench in half: each half offers 1 valid seat and can be sat on!
    done(act(&mut world, "bob", &mut bob, Action::Leave));
    let pieces = done(act(&mut world, "ann", &mut ann, cut)).added;
    assert_eq!(pieces.len(), 2);
    for &p in &pieces {
        assert_eq!(world.runtime.affordances_of(p).unwrap().seats.len(), 1);
        done(act(&mut world, "ann", &mut ann, Action::Sit { id: p, seat: 0 }));
        done(act(&mut world, "ann", &mut ann, Action::Leave));
    }

    // Flipping a half upside-down disables sitting on it.
    let upside_down = [1.0, 0.0, 0.0, 0.0];
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: pieces[0] }));
    let uy = ground_y(&mut world, LAWN[0] + 2.0, LAWN[2]);
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [LAWN[0] + 2.0, uy + 0.5, LAWN[2]], rot: upside_down }));
    assert!(matches!(act(&mut world, "ann", &mut ann, Action::Sit { id: pieces[0], seat: 0 }), Outcome::Denied(_)));
}

// ---------------------------------------------------------------------------
// 7. Felled-timber support: dismantle, recover, reuse, joint release vs break
// ---------------------------------------------------------------------------

#[test]
fn felled_timber_support_dismantle_recover_reuse_and_break_vs_unrelate() {
    let mut save = garden();
    save.mode = WorldMode::World;
    let mut world = open(save, PERSON);
    let mut ann = standing(&mut world, [LAWN[0] + 1.5, 0.0, LAWN[2]], PERSON);
    let mut bob = standing(&mut world, [LAWN[0] - 1.5, 0.0, LAWN[2]], PERSON);

    // Fell two mature oaks and trim off their crowns to obtain two clean felled timber posts.
    let trim_post = |world: &mut World, body: &mut Body, oak_id: u32| -> u32 {
        let (_, raw) = cut_y(world, "ann", body, oak_id, 0.5);
        let tf = world.find(raw).unwrap().transform();
        let hit = tf.local_to_world_point([0.0, 1.55, 0.0]);
        let s = done(act(world, "ann", body, Action::Cut { id: raw, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }));
        s.added[0]
    };
    let oak1 = place(&mut world, "ann", &mut ann, OAK, [LAWN[0] - 4.0, 0.0, LAWN[2]], 1.0, 1, vec![2.0]);
    let beam1 = trim_post(&mut world, &mut ann, oak1);
    let oak2 = place(&mut world, "ann", &mut ann, OAK, [LAWN[0] - 8.0, 0.0, LAWN[2]], 1.0, 2, vec![2.0]);
    let beam2 = trim_post(&mut world, &mut ann, oak2);
    let beam1_mass = world.physics_of(beam1).unwrap().world_mass_kg;

    // Carry beam1, lay it horizontally as a timber support beam, lock it, and rest `deck` squarely on its top.
    let side = [0.0, 0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2];
    let post_at = [LAWN[0], ground_y(&mut world, LAWN[0], LAWN[2] + 5.0) + 0.35, LAWN[2] + 5.0];
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: beam1 }));
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: post_at, rot: side }));
    done(act(&mut world, "ann", &mut ann, Action::Lock { id: beam1, locked: true }));

    // Over the middle of its trunk, where its wood is.
    let top_of = |w: &World, id: u32| -> [f32; 3] {
        let pl = w.find(id).unwrap();
        let (tf, wood) = (pl.transform(), w.catalog.cached_mesh_sdf_of(pl).unwrap());
        let at = tf.local_to_world_point([0.0, 0.8, 0.0]);
        let up = (0..500).map(|k| 0.5 - 0.001 * k as f32).find(|up| wood.sample(tf.world_to_local_point([at[0], at[1] + up, at[2]]), 9.0).is_some_and(|a| a.distance <= 0.0)).unwrap();
        [at[0], at[1] + up, at[2]]
    };
    let beam1_top = top_of(&world, beam1);
    let deck = done(act(
        &mut world,
        "ann",
        &mut ann,
        Action::Place {
            module: PLATFORM.into(),
            pos: [beam1_top[0], beam1_top[1] + 0.01, beam1_top[2]],
            yaw: 0.0,
            rot: None,
            scale: 1.0,
            fitted: false,
            opening: None,
            seed: Some(1),
            params: vec![0.1],
        },
    ))
    .added[0];
    let mount = |to| Action::Relate {
        kind: "branch-platform/mount".into(),
        from: Node::Element(deck),
        to: Node::Element(to),
        values: vec![1.0],
        from_at: None,
        to_at: None,
    };
    done(act(&mut world, "ann", &mut ann, mount(beam1)));
    assert!(world.is_held_up(deck), "platform held up by felled timber beam");
    let has_mount = |w: &World, to: u32| {
        w.graph.get(Kind::from_name("branch-platform/mount").unwrap(), &Node::Element(deck), &Node::Element(to)).is_some()
    };
    assert!(has_mount(&world, beam1), "branch-platform/mount relation active on beam1");
    let deck_y_before = world.find(deck).unwrap().pos[1];
    let beam1_lo_y = world.find(beam1).unwrap().transform().world_bounds(plateau_engine::ElementBounds {
        lo: world.physics_of(beam1).unwrap().local_lo,
        hi: world.physics_of(beam1).unwrap().local_hi,
        blend: 0.0,
    }).0[1];
    assert!(deck_y_before > beam1_lo_y + 0.12, "mounted deck rests elevated on beam1: {deck_y_before} vs {beam1_lo_y}");

    // Unauthorized player bob cannot release the joint or break ann's locked beam.
    let unrelate_beam1 = Action::Unrelate { kind: "branch-platform/mount".into(), from: Node::Element(deck), to: Node::Element(beam1) };
    assert!(matches!(act(&mut world, "bob", &mut bob, unrelate_beam1.clone()), Outcome::Denied(_)));
    let break_at = world.find(beam1).unwrap().transform().local_to_world_point([0.0, 1.0, 0.0]);
    let break_dir = world.find(beam1).unwrap().transform().local_to_world_dir([0.0, 1.0, 0.0]);
    let break_beam1 = Action::Cut { id: beam1, hit: break_at, dir: break_dir, tool: Tool::Saw, material: Some(Material::Wood) };
    assert!(matches!(act(&mut world, "bob", &mut bob, break_beam1), Outcome::Denied(_)));

    // A. Release joint (`Action::Unrelate`): beam stays intact (same ID, full mass) and joint is ended.
    done(act(&mut world, "ann", &mut ann, unrelate_beam1));
    assert!(world.find(beam1).is_some(), "releasing a joint keeps the beam whole");
    assert_eq!(world.physics_of(beam1).unwrap().world_mass_kg, beam1_mass);
    assert!(!has_mount(&world, beam1), "joint released cleanly without breaking the beam");

    // Dismantle & recover (`Grab` + `Drop` elsewhere): relocating beam1 drops the unmounted deck onto terrain;
    // then reuse (`Drop` + `Relate`) the exact same intact beam!
    done(act(&mut world, "ann", &mut ann, Action::Lock { id: beam1, locked: false }));
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: beam1 }));
    let reuse_at = [LAWN[0] + 2.5, ground_y(&mut world, LAWN[0] + 2.5, LAWN[2]) + 0.35, LAWN[2]];
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: reuse_at, rot: side }));
    assert_eq!(world.graph.supports_of(deck), vec![Node::Terrain], "relocating dismantled beam drops deck onto terrain");
    assert!(world.find(deck).unwrap().pos[1] < deck_y_before - 0.02, "deck settled lower after beam relocated");
    let reuse_top = top_of(&world, beam1);
    ann.feet = [reuse_top[0] as f64, ann.feet[1], reuse_top[2] as f64 + 1.5];
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: deck }));
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [reuse_top[0], reuse_top[1] + 0.01, reuse_top[2]], rot: [0.0, 0.0, 0.0, 1.0] }));
    done(act(&mut world, "ann", &mut ann, mount(beam1)));
    assert!(world.is_held_up(deck) && has_mount(&world, beam1), "reused beam supports the platform again");

    // B. Break part (`Action::Cut`): splits beam1 into two descendants, mass conserved, the piece at the joint keeps it!
    let break_tf = world.find(beam1).unwrap().transform();
    let break_hit = break_tf.local_to_world_point([0.0, 1.0, 0.0]);
    let break_axis = break_tf.local_to_world_dir([0.0, 1.0, 0.0]);
    let broke = done(act(&mut world, "ann", &mut ann, Action::Cut { id: beam1, hit: break_hit, dir: break_axis, tool: Tool::Saw, material: Some(Material::Wood) }));
    assert!(broke.added.len() >= 2);
    let (b_lo, b_hi) = (broke.added[0], broke.added[1]);
    assert!(world.find(beam1).is_none(), "breaking a part replaces it with descendants");
    // The piece that keeps the place it is mounted at keeps the deck (G96).
    assert!(!has_mount(&world, beam1) && has_mount(&world, b_lo) != has_mount(&world, b_hi), "one of them keeps the mount");
    assert_eq!(world.graph.parent_of(b_lo).map(|(p, _)| p), Some(beam1));
    assert_eq!(world.graph.parent_of(b_hi).map(|(p, _)| p), Some(beam1));
    let broken_mass = world.physics_of(b_lo).unwrap().world_mass_kg + world.physics_of(b_hi).unwrap().world_mass_kg;
    assert!((broken_mass - beam1_mass).abs() < 1.0, "broken beam mass accounted for: {broken_mass} vs {beam1_mass}");

    // C. Replace with second timber beam, undo, redo, save, and replay!
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: beam2 }));
    let rep_at = [reuse_at[0], ground_y(&mut world, reuse_at[0], reuse_at[2] + 4.0) + 0.35, reuse_at[2] + 4.0];
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: rep_at, rot: side }));
    let rep_top = top_of(&world, beam2);
    ann.feet = [rep_top[0] as f64, ann.feet[1], rep_top[2] as f64 + 1.5];
    done(act(&mut world, "ann", &mut ann, Action::Grab { id: deck }));
    done(act(&mut world, "ann", &mut ann, Action::Drop { pos: [rep_top[0], rep_top[1] + 0.01, rep_top[2]], rot: [0.0, 0.0, 0.0, 1.0] }));
    done(act(&mut world, "ann", &mut ann, mount(beam2)));
    assert!(world.is_held_up(deck) && has_mount(&world, beam2), "replacement beam holds up deck");

    let before_undo = world.hash();
    done(act(&mut world, "ann", &mut ann, Action::Undo));
    assert!(!has_mount(&world, beam2));
    done(act(&mut world, "ann", &mut ann, Action::Redo));
    assert_eq!(world.hash(), before_undo, "undo/redo after replacement is exact");

    let saved = world.to_save().to_text();
    let cold = open(WorldSave::from_text(&saved).unwrap(), PERSON);
    assert_eq!(cold.to_save().to_text(), saved, "reload after replacement matches bit-for-bit");
}

// ---------------------------------------------------------------------------
// 8. Undo/redo split, disconnect during settling (`Session`), reload & replay
// ---------------------------------------------------------------------------

#[test]
fn split_undo_redo_disconnect_during_settling_and_replay() {
    let mut w = open(garden(), PERSON);
    let mut ann_init = standing(&mut w, [WET[0] + 1.8, 0.0, WET[2]], PERSON);
    let oak = place(&mut w, "ann", &mut ann_init, OAK, WET, 1.0, 1, vec![2.0]);
    w.fall_limit = 1;

    let mut session = Session::new(w);
    let root = repo_root();
    let j_ann = session.join("ann").unwrap();
    let mut ann = Replica::join("ann", &j_ann, &root, Limits::default()).unwrap();
    let mut ann_body = standing(&mut ann.world, [WET[0] + 1.8, 0.0, WET[2]], PERSON);
    let j_bea = session.join("bea").unwrap();
    let mut bea = Replica::join("bea", &j_bea, &root, Limits::default()).unwrap();
    let mut bea_body = standing(&mut bea.world, [WET[0] - 1.8, 0.0, WET[2]], PERSON);

    let mut sent = session.seq();
    let sync = |session: &Session, sent: &mut u64, reps: &mut [&mut Replica]| {
        let lines = session.since(*sent).unwrap();
        *sent = session.seq();
        for r in reps {
            r.receive(&lines).unwrap();
        }
    };

    // Both join.
    let (a_join, _) = ann.act(&mut ann_body, Action::Join);
    let (b_join, _) = bea.act(&mut bea_body, Action::Join);
    session.submit(a_join);
    session.submit(b_join);
    sync(&session, &mut sent, &mut [&mut ann, &mut bea]);

    // Ann cuts the oak; with fall_limit = 1, settling spans multiple ticks.
    let tf = session.world().find(oak).unwrap().transform();
    let cut = Action::Cut {
        id: oak,
        hit: tf.local_to_world_point([0.0, 0.6, 0.0]),
        dir: [1.0, 0.0, 0.0],
        tool: Tool::Saw,
        material: Some(Material::Wood),
    };
    let (ask_cut, _) = ann.act(&mut ann_body, cut);
    session.submit(ask_cut);
    sync(&session, &mut sent, &mut [&mut ann, &mut bea]);

    // Bea disconnects right during settling!
    let (b_depart, _) = bea.act(&mut bea_body, Action::Depart);
    session.submit(b_depart);
    sync(&session, &mut sent, &mut [&mut ann]);

    // Advance session ticks until settling finishes.
    for _ in 0..16 {
        if !session.world().unsettled() {
            break;
        }
        session.tick(1);
        sync(&session, &mut sent, &mut [&mut ann]);
    }
    assert!(!session.world().unsettled(), "session finished settling cleanly");
    assert_eq!(ann.world.hash(), session.world().hash(), "replica matches primary after settling");

    // Bea reconnects after settling: fresh join checkpoint matches primary bit-for-bit!
    let j_bea2 = session.join("bea").unwrap();
    let bea2 = Replica::join("bea", &j_bea2, &root, Limits::default()).unwrap();
    assert_eq!(bea2.world.hash(), session.world().hash(), "reconnected client matches primary");

    // Undo and redo the split through the session; replica and cold reload stay bit-identical.
    let settled_elements = session.world().placed.clone();
    let (ask_undo, _) = ann.act(&mut ann_body, Action::Undo);
    session.submit(ask_undo);
    sync(&session, &mut sent, &mut [&mut ann]);
    assert!(session.world().find(oak).is_some(), "undo restored original oak");
    assert_eq!(ann.world.hash(), session.world().hash());

    let (ask_redo, _) = ann.act(&mut ann_body, Action::Redo);
    session.submit(ask_redo);
    sync(&session, &mut sent, &mut [&mut ann]);
    for _ in 0..16 {
        if !session.world().unsettled() {
            break;
        }
        session.tick(1);
        sync(&session, &mut sent, &mut [&mut ann]);
    }
    let redone_hash = session.world().hash();
    assert_eq!(session.world().placed, settled_elements, "redone split matches original settled geometry bit-for-bit");
    assert_eq!(ann.world.hash(), redone_hash, "replica matches primary after undo/redo");

    // Cold reload after save matches bit-for-bit (save text, placed elements, and lives).
    let text = session.world().to_save().to_text();
    let cold = open(WorldSave::from_text(&text).unwrap(), PERSON);
    assert_eq!(cold.to_save().to_text(), text, "cold reload save matches settled session bit-for-bit");
    assert_eq!(cold.placed, session.world().placed);
}

#[test]
fn undoing_the_first_carve_restores_mass_and_seats_and_redo_respects_occupants() {
    let mut w = open(garden(), PERSON);
    let mut ann = standing(&mut w, [39.0, 0.0, 44.0], PERSON);
    let mut bob = standing(&mut w, [37.0, 0.0, 44.0], PERSON);
    let id = place(&mut w, "ann", &mut ann, BENCH, LAWN, 1.0, 7, vec![]);
    done(act(&mut w, "ann", &mut ann, Action::Claim { tile: [0, 0] }));
    let hit = w.find(id).unwrap().transform().local_to_world_point([-0.38, 0.435, -0.03]);
    let edit = Edit::carve(Shape::Sphere { radius: 0.07 }, hit, 0.0, None, PERSON);
    let stats = |w: &World| (w.physics_of(id).unwrap(), w.runtime.affordances_of(id).unwrap().clone());
    let before = stats(&w);
    done(act(&mut w, "ann", &mut ann, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Element(id) }));
    let carved = stats(&w);
    assert!(carved.0.world_mass_kg < before.0.world_mass_kg);
    assert_eq!(carved.1.seats.len(), 1);
    done(act(&mut w, "ann", &mut ann, Action::Undo));
    assert_eq!(stats(&w), before);
    assert_eq!(stats(&open(w.to_save(), PERSON)), before);
    done(act(&mut w, "bob", &mut bob, Action::Sit { id, seat: 0 }));
    assert!(denied(act(&mut w, "ann", &mut ann, Action::Redo)).contains("sitting"));
    assert_eq!(w.seat_of("bob"), Some((id, 0)));
    assert_eq!(stats(&w), before);
    done(act(&mut w, "bob", &mut bob, Action::Leave));
    done(act(&mut w, "ann", &mut ann, Action::Redo));
    assert_eq!(stats(&w), carved);
}

#[test]
fn a_cut_cannot_be_redone_under_another_player() {
    let mut w = open(garden(), PERSON);
    let mut ann = standing(&mut w, [39.0, 0.0, 44.0], PERSON);
    let mut bob = standing(&mut w, [37.0, 0.0, 44.0], PERSON);
    let id = place(&mut w, "ann", &mut ann, BENCH, LAWN, 1.0, 7, vec![]);
    cut_y(&mut w, "ann", &mut ann, id, 0.435);
    done(act(&mut w, "ann", &mut ann, Action::Undo));
    done(act(&mut w, "bob", &mut bob, Action::Sit { id, seat: 0 }));
    assert!(denied(act(&mut w, "ann", &mut ann, Action::Redo)).contains("sitting"));
    assert_eq!(w.seat_of("bob"), Some((id, 0)));
    done(act(&mut w, "bob", &mut bob, Action::Leave));
    done(act(&mut w, "ann", &mut ann, Action::Redo));
    assert!(w.find(id).is_none());
}

#[test]
fn a_saw_parts_existing_additions_but_allows_later_repairs() {
    let mut w = open(garden(), PERSON);
    let mut ann = standing(&mut w, [39.0, 0.0, 44.0], PERSON);
    let id = place(&mut w, "ann", &mut ann, BENCH, LAWN, 1.0, 7, vec![]);
    let add = |w: &mut World, ann: &mut Body, id, x, radius| {
        let hit = w.find(id).unwrap().transform().local_to_world_point([x, 0.52, -0.03]);
        let edit = Edit::add(Shape::Sphere { radius }, hit, 0.0, Material::Wood, PERSON);
        done(act(w, "ann", ann, Action::Sculpt { edit, hit, tool: Tool::All, target: SculptTarget::Element(id) }));
    };
    add(&mut w, &mut ann, id, 0.0, 0.19);
    let before = w.physics_of(id).unwrap().world_mass_kg;
    let (left, right) = cut_y(&mut w, "ann", &mut ann, id, 0.52);
    let inside = |w: &World, id, x| {
        let pl = w.find(id).unwrap();
        let p = [x, 0.52, -0.03];
        let base = w.catalog.cached_mesh_sdf_of(pl).unwrap().sample(p, f32::INFINITY).unwrap();
        pl.local_edits.iter().fold(base, |a, e| e.apply(p, a)).distance < 0.0
    };
    let split = |w: &World| {
        let after = w.physics_of(left).unwrap().world_mass_kg + w.physics_of(right).unwrap().world_mass_kg;
        assert!((before - after).abs() < 1.0, "voxel mass before {before}, after {after}");
        for (i, piece) in [left, right].into_iter().enumerate() {
            assert_eq!(inside(w, piece, -0.08), i == 0);
            assert_eq!(inside(w, piece, 0.08), i == 1);
        }
    };
    split(&w);
    // A split mask is a plain carved box with a plane through it (a sawn limb's planes are no clips
    // of the whole, so they need match none). Neither a malformed save record nor a player's stroke
    // can create one.
    let mut invalid = w.to_save();
    let half = invalid.elements.iter_mut().find(|e| e.id == left).unwrap();
    let mask = half.local_edits.last_mut().unwrap();
    let edit = *mask;
    mask.blend = 0.1;
    assert!(WorldSave::from_text(&invalid.to_text()).is_err());
    let refused = act(&mut w, "ann", &mut ann, Action::Sculpt { edit, hit: LAWN, tool: Tool::All, target: SculptTarget::Element(left) });
    assert!(denied(refused).contains("cut mask"));
    let reload = |w: &World| open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), PERSON);
    split(&reload(&w));
    done(act(&mut w, "ann", &mut ann, Action::Undo));
    assert_eq!(w.physics_of(id).unwrap().world_mass_kg, before);
    done(act(&mut w, "ann", &mut ann, Action::Redo));
    split(&w);
    add(&mut w, &mut ann, left, 0.03, 0.09);
    assert!(inside(&reload(&w), left, 0.08));
}

#[test]
fn roots_cut_below_the_collar_cannot_grow_a_detached_shoot() {
    for height in [-0.05, 0.015] {
        let mut w = open(garden(), PERSON);
        let mut ann = standing(&mut w, [22.0, 0.0, 24.0], PERSON);
        let id = place(&mut w, "ann", &mut ann, OAK, WET, 1.0, 7, vec![1.0]);
        let (root, top) = cut_y(&mut w, "ann", &mut ann, id, height);
        let before = w.physics_of(root).unwrap();
        assert!((before.local_hi[1] - height).abs() < 1e-5);
        done(act(&mut w, "ann", &mut ann, Action::Grab { id: top }));
        done(act(&mut w, "ann", &mut ann, Action::Drop { pos: [23.0, 0.3, 24.0], rot: [0.0, 0.0, 0.0, 1.0] }));
        let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), PERSON);
        for world in [&mut w, &mut cold] {
            advance(world, 60, 4);
            assert_eq!(world.physics_of(root), Some(before));
            if height < 0.0 {
                assert!(world.life(root).is_none());
            } else {
                assert_eq!(world.life(root).unwrap().value.form, 4);
                assert!(world.life(root).unwrap().refusal.is_some());
            }
        }
    }
}

#[test]
fn redoing_a_cut_cannot_restore_charge_spent_while_whole() {
    for ticks in [1, 300] {
        let mut world = open(garden(), PERSON);
        let mut ann = standing(&mut world, [LAWN[0] + 0.8, 0.0, LAWN[2]], PERSON);
        let lamp = place(&mut world, "ann", &mut ann, LAMP, LAWN, 1.0, 5, vec![]);
        cut_y(&mut world, "ann", &mut ann, lamp, 0.22);
        done(act(&mut world, "ann", &mut ann, Action::Undo));
        // One tick is spent even before the next scheduled wake has settled it.
        advance(&mut world, ticks, 4);
        let before = world.to_save();
        let out = act(&mut world, "ann", &mut ann, Action::Redo);
        assert!(matches!(out, Outcome::Unchanged(ref why) if why.contains("cannot redo the cut")), "{out:?}");
        assert_eq!(world.to_save(), before);
        assert!(world.has_switch(lamp));
    }
}
