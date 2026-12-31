//! I4: what bounds a thing that grows by itself. A module that would never stop is left alone for an
//! hour where it wants for nothing, and each limit stops it in turn, saying which it was; what a
//! player is shown before planting is what it is planted with; and its owner, or the land's, holds it
//! as it is, lets it go on with the time it had left, or takes it away.
mod guest;

use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::compose::{CompiledElement, PlacementTransform};
use plateau_engine::edit::{SavedTile, Shape, WorldSave};
use plateau_engine::gallery::Kind;
use plateau_engine::live::lives::{Next, Refusal};
use plateau_engine::live::room::{Limit, MOST_ROOM};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::rules::AreaPolicy;
use plateau_engine::session::{Replica, Session};
use plateau_engine::trial::{Case, left_alone, stands};
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::{Limits, PlayerState};

const OAK: &str = "elements/modules/growing-oak.wasm";
const LAMP: &str = "elements/modules/lamp.wasm";
const WICK: &str = "elements/modules/wick.wasm";
const Y: f32 = 0.07;
const WET: [f32; 3] = [20.0, Y, 24.0];
const DRY: [f32; 3] = [28.0, Y, 24.0];

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// A stalk that puts on a hand of wood every half second while its foot is wet, and has as many
/// forms as the engine lets it have to do so in: it never decides to stop.
const STALK: &str = r#"
use plateau_sdk::{life::*, *};

struct Stalk;
const FORMS: u32 = 32;
const STEP: f32 = 0.2;
const TALL: f32 = 100.0;

fn shape(revision: u32) -> Scene {
    let mut scene = SceneBuilder::new();
    for i in 0..=revision {
        let mut wood = MeshBuilder::new();
        let (low, high) = (if i == 0 { -0.25 } else { STEP * i as f32 }, STEP * (i + 1) as f32);
        wood.sweep_tube(&[(point(0.0, low, 0.0), 0.05), (point(0.0, high, 0.0), 0.05)], 6, true, Material::Wood);
        let mesh = scene.add_mesh(wood.build());
        scene.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
    }
    scene.build()
}

fn stage(revision: u32, tick: u64) -> Result<Start, Failure> {
    let value = Life { form_id: revision as u16 + 1, state: counter(1, revision as u16) };
    Ok(Start { value, wake_at: (revision + 1 < FORMS).then_some(tick + 30) })
}

impl Element for Stalk {
    fn new(_: u64) -> Self { Stalk }
    fn name(&self) -> &str { "Stalk" }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> { Some(self) }
    fn scene(&self) -> Scene { shape(param(&params(), 0, 0.0) as u32) }
}

impl Lifecycle for Stalk {
    fn describe_forms(&self) -> Definition {
        Definition {
            forms: (0..FORMS).map(|i| Form {
                id: i as u16 + 1, name: format!("stalk {i}"), events: Subscriptions::default(),
                probes: vec![Probe { id: 1, at: point(0.0, 0.02, 0.0), need: Fact::Wet, required: true }],
            }).collect(),
            parameters: vec![Parameter { id: 1, name: "body revision".into(), low: 0.0, high: (FORMS - 1) as f32, initial: 0.0 }],
            mature: Some(MatureSize { lo: point(-0.05, -0.25, -0.05), hi: point(0.05, TALL, 0.05) }),
            stocked: 0,
        }
    }
    fn initial(&self, _: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> { stage(now.revision, now.tick) }
    fn validate_life(&self, input: DefinitionInput, current: Life) -> Result<(), Failure> {
        let expected = stage(input.params[0] as u32, 0)?.value;
        if current.form_id != expected.form_id || current.state != expected.state { return Err(Failure::BadState) }
        Ok(())
    }
    fn respond(&self, _: DefinitionInput, _: Life, _: Cause, now: Context) -> Result<Proposal, Failure> {
        let wet = now.samples[0].value.ok_or(Failure::Unavailable)?;
        Ok(Proposal { next: stage(now.revision + u32::from(wet), now.tick)?, spend: 0, revise_body: wet, commands: vec![], births: vec![] })
    }
    fn describe_body(&self, input: DefinitionInput, current: Life, revision: u32) -> Result<Body, Failure> {
        self.validate_life(input, current)?;
        Ok(Body {
            shape: shape(revision), parts: vec![], part_ids: vec![], anchors: vec![],
            offers: Affordances { seats: vec![], controls: vec![], climbs: vec![] }, seat_anchors: vec![], control_anchors: vec![], climb_anchors: vec![],
        })
    }
    fn partition(&self, _: DefinitionInput, _: Life, _: Separation, _: Vec<Fragment>, _: Context) -> Result<Vec<Survivor>, Failure> { Ok(vec![]) }
}
element!(Stalk);
"#;

/// The stalk with each of `changes` made, built in a folder of `test`'s own: its module's path.
fn stalk(test: &str, changes: &[(&str, &str)]) -> String {
    let src = changes.iter().fold(STALK.to_string(), |s, (from, to)| {
        assert_eq!(s.matches(from).count(), 1, "{from}");
        s.replace(from, to)
    });
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("limits").join(test);
    guest::build_element(&dir, "stalk", &src);
    dir.join("elements/modules/stalk.wasm").to_str().unwrap().into()
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("Limits", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 1 });
    save.water.push(WaterBody {
        id: 1, level: Y + 0.03, seed_point: WET,
        basins: vec![WaterBasin { center: WET, shape: Shape::Box { half: [0.3, 0.2, 0.3], round: 0.0 }, pad: 0.0 }],
        author: None,
    });
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, repo(), Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
}

fn again(w: &World) -> World {
    open(WorldSave::from_text(&w.to_save().to_text()).unwrap())
}

fn ask(w: &mut World, who: &str, action: Action) -> Outcome {
    let mut body = Body::of_size(1.7);
    body.feet = [24.0, 0.0, 28.0];
    w.apply_settled(Actor { id: who, body: &mut body }, action)
}

fn done(w: &mut World, who: &str, action: Action) -> String {
    let out = ask(w, who, action);
    assert!(out.is_done(), "{out:?}");
    out.said().unwrap_or_default().to_string()
}

fn plant(module: &str, pos: [f32; 3], params: Vec<f32>) -> Action {
    Action::Place { module: module.into(), pos, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(1), params }
}

fn pause(id: u32, paused: bool) -> Action {
    Action::Pause { id, paused }
}

/// `n` ticks of the clock, no one doing anything.
fn ticks(w: &mut World, n: u32) {
    let out = ask(w, "clock", Action::Tick { ticks: n });
    assert!(!matches!(out, Outcome::Denied(_)), "{out:?}");
}

fn seconds(w: &mut World, n: u32) {
    (0..15 * n).for_each(|_| ticks(w, 4));
}

fn form(w: &World, id: u32) -> u16 {
    w.life(id).unwrap().value.form
}

#[test]
fn a_thing_that_never_stops_is_stopped_by_each_limit_in_turn() {
    let hour = 3600;
    for (test, tall, world_cm, limit, height, why) in [
        ("own", "2.1", None, Limit::Own, 2.0, "Stalk would grow to 2.2 m. Its room here is 2.1 m, the size its author gave it."),
        ("world", "100.0", Some(250), Limit::World, 2.4, "Stalk would grow to 2.6 m. Its room here is 2.5 m, as far as this world lets a thing grow."),
        // Between them: neither lets it past the engine's.
        ("engine", "100.0", Some(900), Limit::Engine, 3.6, "Stalk would be 4.05 m from end to end. 4 m is as far as anything may grow."),
    ] {
        let module = stalk(test, &[("TALL: f32 = 100.0", &format!("TALL: f32 = {tall}"))]);
        let mut save = garden();
        save.rules.growth_room = world_cm;
        let mut w = open(save);
        done(&mut w, "ann", plant(&module, WET, vec![]));
        assert_eq!(w.bounds(1).unwrap().by[1][1], limit, "{test}");
        seconds(&mut w, hour);
        let r = w.life(1).unwrap().clone();
        assert_eq!(r.refusal, Some(Refusal::OutOfRoom), "{test}");
        assert!((w.physics_of(1).unwrap().local_hi[1] - height).abs() < 1e-4, "{test}: {}", w.physics_of(1).unwrap().local_hi[1]);
        let reading = w.reading(1, None).unwrap();
        assert_eq!((reading.next, reading.then), (Next::Stopped, Some(Err(why.into()))), "{test}");
        // Nothing of it is left to run: a step of growth each, and the one that was refused.
        assert_eq!(r.generation, u64::from(r.value.form) + 1, "{test}");
        let still = w.to_save();
        seconds(&mut w, 60);
        assert_eq!(WorldSave { clock: still.clock, played: still.played.clone(), ..w.to_save() }, still, "{test}");
        // As it was stopped, across a restart too; and it can still be taken away.
        let mut cold = again(&w);
        assert_eq!(cold.reading(1, None), w.reading(1, None), "{test}");
        done(&mut cold, "ann", Action::Remove { id: 1 });
        assert!(cold.placed.is_empty() && cold.life(1).is_none(), "{test}");
    }
}

#[test]
fn leaves_count_as_wood_does_against_the_most_anything_may_grow() {
    let mut w = open(garden());
    done(&mut w, "ann", Action::Place { module: OAK.into(), pos: WET, yaw: 0.0, rot: None, scale: 1.1, fitted: false, opening: None, seed: Some(1), params: vec![] });
    assert_eq!(w.bounds(1).unwrap().told(), "may grow to 4 m tall (as far as anything may grow), 1.716 m out (the size its author gave it) and 0.22 m deep (the size its author gave it); what is solid of it, to 4 m from end to end");
    seconds(&mut w, 5);
    assert_eq!((form(&w, 1), w.life(1).unwrap().refusal), (2, Some(Refusal::OutOfRoom)));
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("Growing oak would grow to 4.07 m. Its room here is 4 m, as far as anything may grow.".into())));
}

#[test]
fn an_unattended_trial_says_what_stopped_it_and_leaves_nothing() {
    let ground = std::fs::read(repo().join("areas/modules/ground.wasm")).unwrap();
    let bytes = |m: &str| std::fs::read(if m.starts_with('/') { m.into() } else { repo().join(m) }).unwrap();
    let left = left_alone(&ground, &bytes(&stalk("unattended", &[])), "stalk", None, 600.0).unwrap();
    assert_eq!((left.copies, left.going), (4, 0));
    assert_eq!(left.bounds.as_deref(), Some("may grow to 4 m tall (as far as anything may grow), 0.05 m out (the size its author gave it) and 0.25 m deep (the size its author gave it); what is solid of it, to 4 m from end to end"));
    let [(what, 4)] = &left.came_to[..] else { panic!("{left:?}") };
    assert_eq!(what, "\"stalk 17\", 3.60 m tall, stopped: Stalk would be 4.05 m from end to end. 4 m is as far as anything may grow.");
    assert_eq!(left.wakes, 18);
    // One that is done, one that runs down, and one that has no life at all.
    let oak = left_alone(&ground, &bytes(OAK), "growing-oak", None, 60.0).unwrap();
    assert_eq!(oak.came_to, [("\"mature oak\", 3.00 m tall, at rest: it asks for nothing more".to_string(), 4)]);
    assert_eq!(oak.lines()[1], "each may grow to 3.7 m tall, 1.56 m out and 0.2 m deep, the size its author gave it");
    let lamp = left_alone(&ground, &bytes(LAMP), "lamp", None, 60.0).unwrap();
    assert_eq!((lamp.bounds, lamp.going, lamp.came_to[0].1), (None, 0, 4));
    let half: Case = serde_json::from_str(r#"{"name": "half", "scale": 0.5, "steps": []}"#).unwrap();
    let tree = left_alone(&ground, &bytes("elements/modules/tree.wasm"), "tree", Some(&half), 5.0).unwrap();
    assert!(tree.came_to[0].0.starts_with("stand as they were placed, "), "{tree:?}");
}

/// The willow of `made/elements/willow` has its trunk and its limbs in one mesh. A box about all of it
/// is as low as the trunk and as wide as the crown, and on a slope was never found clear: most
/// seeds stopped at the young tree, though every test it was held to passed on level ground.
#[test]
fn a_crown_made_in_one_mesh_with_its_trunk_grows_on_a_slope() {
    let module = "made/elements/willow/element.wasm";
    let (save, sets) = stands(repo(), "areas/modules/ground.wasm", module, Kind::Element, None, "ann").unwrap();
    for seed in 1..=4 {
        let mut save = save.clone();
        save.elements.iter_mut().for_each(|p| p.seed = seed);
        let mut w = open(save);
        let mut body = Body::of_size(1.7);
        for _ in 0..15 * 8 {
            w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut body }, &PlayerState::default(), 0, 0);
        }
        let came_to: Vec<_> = sets.iter().map(|s| w.reading(s.id, None).map(|r| (r.stage, r.then.and_then(Result::err))).unwrap()).collect();
        assert_eq!(came_to, [
            ("a cutting".to_string(), None),
            ("a weeping willow".to_string(), None),
            ("a cutting".to_string(), Some("rock or earth is where it will grow".to_string())),
        ], "seed {seed}");
    }
}

#[test]
fn what_is_shown_before_planting_is_what_it_is_planted_with() {
    let el = CompiledElement::load(OAK, &std::fs::read(repo().join(OAK)).unwrap(), Limits::default()).unwrap();
    let lantern = CompiledElement::load("lantern", &std::fs::read(repo().join("elements/modules/lantern.wasm")).unwrap(), Limits::default()).unwrap();
    for (cm, scale, yaw) in [(None, 1.0, 0.0), (Some(300), 1.0, 0.7), (Some(120), 0.4, 2.0), (None, 1.05, -1.0)] {
        let mut save = garden();
        save.rules.growth_room = cm;
        let mut w = open(save);
        let tf = PlacementTransform::new(WET, yaw, scale);
        let before = w.to_save();
        let shown = w.bounds_if_planted(&el, tf).unwrap();
        assert_eq!(w.bounds_if_planted(&lantern, tf), None, "it does not grow");
        assert_eq!(w.to_save(), before);
        done(&mut w, "ann", Action::Place { module: OAK.into(), pos: tf.pos, yaw: 0.0, rot: Some(tf.rot), scale, fitted: false, opening: None, seed: Some(1), params: vec![] });
        let planted = w.bounds(1).unwrap();
        // To a rounding of its turn.
        let near = |a: &[[f32; 3]; 2], b: &[[f32; 3]; 2]| a.iter().flatten().zip(b.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(planted.by == shown.by && near(&planted.room, &shown.room), "{cm:?} {scale} {yaw}: {planted:?} {shown:?}");
        assert_eq!(w.life(1).unwrap().room, Some(planted.room));
        assert!(shown.room.iter().flatten().all(|v| v.abs() <= MOST_ROOM));
        // A rule changed since moves no room, and is no longer what limits it.
        if cm == Some(300) {
            assert_eq!(shown.by[1][1], Limit::World);
            w.rules.growth_room = Some(350);
            let now = w.bounds(1).unwrap();
            assert_eq!((now.room, now.by[1][1]), (planted.room, Limit::Planted));
            assert!(now.told().contains("3 m tall (the room it was planted with)"), "{}", now.told());
        }
    }
}

#[test]
fn paused_it_waits_as_long_as_it_is_held_and_goes_on_with_the_time_it_had_left() {
    let mut w = open(garden());
    let log = Path::new(env!("CARGO_TARGET_TMPDIR")).join("pause.jsonl");
    w.set_log(Some(ActionLog::create(&log).unwrap()));
    done(&mut w, "ann", plant(OAK, WET, vec![]));
    // Three quarters of a second in, a quarter is left to the sapling.
    (0..45).for_each(|_| ticks(&mut w, 1));
    assert_eq!(done(&mut w, "ann", pause(1, true)), "Growing oak is paused: it stays as it is until it is let go on");
    assert!(matches!(ask(&mut w, "ann", pause(1, true)), Outcome::Unchanged(_)));
    let held = w.life(1).unwrap().clone();
    assert_eq!((held.paused, w.reading(1, None).unwrap().next), (Some(45), Next::Paused(45)));
    seconds(&mut w, 100);
    assert_eq!(w.life(1), Some(&held));
    // Kept by a save, a joining player and a rollback.
    let mut cold = again(&w);
    assert_eq!(cold.life(1), Some(&held));
    assert_eq!(w.checkpoint().unwrap().open(repo(), Limits::default()).unwrap().life(1), Some(&held));
    let state = w.state();
    for world in [&mut w, &mut cold] {
        assert_eq!(done(world, "ann", pause(1, false)), "Growing oak goes on");
        assert_eq!(world.life(1).unwrap().paused, None);
        (0..14).for_each(|_| ticks(world, 1));
        assert_eq!(form(world, 1), 1, "a tick is left");
        ticks(world, 1);
        assert_eq!(form(world, 1), 2);
    }
    assert_eq!(w.to_save(), cold.to_save());
    w.set_log(None);
    let hash = w.hash();
    let mut replayed = open(garden());
    replay(&mut replayed, &ActionLog::read(&log).unwrap()).unwrap();
    assert_eq!(replayed.hash(), hash);
    w.restore(&state).unwrap();
    assert_eq!(w.life(1), Some(&held));
}

#[test]
fn whoever_owns_it_or_the_land_holds_it_and_no_one_else() {
    let mut save = garden();
    save.rules.set_area(AreaPolicy::owned([0, 0], "lena").with_role("builders", plateau_engine::rules::RolePolicy::builder(), &["ann", "bob"]));
    let mut w = open(save);
    done(&mut w, "ann", plant(OAK, WET, vec![]));
    let Outcome::Denied(why) = ask(&mut w, "bob", pause(1, true)) else { panic!("bob's word") };
    assert_eq!(why, "Growing oak is ann's: its owner may pause it, or whoever owns the land it stands on");
    done(&mut w, "lena", pause(1, true));
    seconds(&mut w, 5);
    assert_eq!(form(&w, 1), 1);
    // Held, it is retried by no one; its owner lets it go on.
    let generation = w.life(1).unwrap().generation;
    assert_eq!(ask(&mut w, "ann", Action::Reactivate { id: 1, generation }).said(), Some("Growing oak is paused: let it go on first"));
    done(&mut w, "ann", pause(1, false));
    seconds(&mut w, 5);
    assert_eq!(form(&w, 1), 3);
    assert!(ask(&mut w, "ann", pause(9, true)).said().unwrap().contains("nothing living is #9"));

    // A replica and its session agree.
    let mut session = Session::new(w);
    done(&mut session_world(&mut session), "ann", plant(OAK, DRY, vec![]));
    let joining = session.join("lena").unwrap();
    let mut lena = Replica::join("lena", &joining, repo(), Limits::default()).unwrap();
    let mut body = Body::of_size(1.7);
    body.feet = [24.0, 0.0, 28.0];
    let (sent, _) = lena.act(&mut body, pause(2, true));
    assert!(lena.world.life(2).unwrap().paused.is_some(), "guessed");
    session.submit(sent).unwrap();
    session.tick(4).unwrap();
    lena.receive(&session.since(joining.seq).unwrap()).unwrap();
    assert_eq!(session.world().hash(), lena.world.hash());
}

/// A world of `session`'s to set up in, before anyone has joined it.
fn session_world(session: &mut Session) -> impl std::ops::DerefMut<Target = World> + '_ {
    session.world_mut()
}

#[test]
fn a_paused_thing_can_be_cut_lit_no_more_and_put_back_as_it_was() {
    let mut w = open(garden());
    // A mature oak held, then sawn: its stump lives on, and is held as the oak was.
    done(&mut w, "ann", plant(OAK, WET, vec![2.0]));
    done(&mut w, "ann", pause(1, true));
    let hit = w.find(1).unwrap().transform().local_to_world_point([0.0, 0.55, 0.0]);
    let tool = w.default_tool();
    done(&mut w, "ann", Action::Cut { id: 1, hit, dir: [1.0, 0.0, 0.0], tool, material: None });
    let ids: Vec<u32> = w.placed.iter().map(|p| p.id).collect();
    let stump = *ids.iter().find(|&&id| w.life(id).is_some()).unwrap();
    done(&mut w, "ann", Action::Remove { id: *ids.iter().find(|&&id| id != stump).unwrap() });
    seconds(&mut w, 5);
    assert_eq!((form(&w, stump), w.life(stump).unwrap().paused.is_some()), (6, true));
    // Taken away and put back by undo, it is held still.
    done(&mut w, "ann", Action::Remove { id: stump });
    done(&mut w, "ann", Action::Undo);
    seconds(&mut w, 5);
    assert_eq!(form(&w, stump), 6);
    let mut cold = again(&w);
    for world in [&mut w, &mut cold] {
        done(world, "ann", pause(stump, false));
        seconds(world, 3);
        assert_eq!(form(world, stump), 7, "it sprouts again");
    }

    // A lamp held while it burns gives no light, and has as much left when it goes on.
    done(&mut w, "ann", plant(LAMP, DRY, vec![]));
    let lamp = w.placed.last().unwrap().id;
    seconds(&mut w, 1);
    let burning = |w: &World| w.scene.lights.keys().any(|(owner, _)| *owner == lamp);
    assert!(burning(&w));
    done(&mut w, "ann", pause(lamp, true));
    assert!(!burning(&w));
    seconds(&mut w, 60);
    done(&mut w, "ann", pause(lamp, false));
    assert!(burning(&w));
    seconds(&mut w, 1);
    assert_eq!(w.life(lamp).unwrap().value.stock, 180);
}

#[test]
fn a_wick_held_in_water_reads_it_again_when_it_goes_on() {
    let mut w = open(garden());
    done(&mut w, "ann", plant(WICK, [WET[0], Y + 0.02, WET[2]], vec![]));
    let start = w.life(1).unwrap().clone();
    done(&mut w, "ann", pause(1, true));
    seconds(&mut w, 4);
    let held = w.life(1).unwrap();
    assert_eq!((held.value.form, held.immersion.unwrap().check_at), (start.value.form, None));
    done(&mut w, "ann", pause(1, false));
    let went_on = w.life(1).unwrap().clone();
    assert_eq!(went_on.immersion.unwrap().check_at, Some(w.clock + 1));
    seconds(&mut w, 2);
    assert_eq!(w.life(1).unwrap().immersion.unwrap().check_at, None);
}

#[test]
fn cutting_a_paused_lamp_charges_only_the_time_it_burned() {
    let mut w = open(garden());
    done(&mut w, "ann", plant(LAMP, DRY, vec![]));
    ticks(&mut w, 4);
    done(&mut w, "ann", pause(1, true));
    seconds(&mut w, 6);
    let mut w = again(&w);
    let hit = w.find(1).unwrap().transform().local_to_world_point([0.0, 0.22, 0.0]);
    let tool = w.default_tool();
    done(&mut w, "ann", Action::Cut { id: 1, hit, dir: [1.0, 0.0, 0.0], tool, material: None });
    let base = w.placed.iter().find_map(|p| w.life(p.id)).unwrap();
    assert_eq!((base.value.stock, base.paused), (296, Some(w.clock)));

    // The parent stays paused during undo, so restoring the pieces spends no extra charge.
    let cut_at = w.clock;
    done(&mut w, "ann", Action::Undo);
    seconds(&mut w, 6);
    done(&mut w, "ann", Action::Redo);
    let base = w.placed.iter().find_map(|p| w.life(p.id)).unwrap();
    assert_eq!((base.value.stock, base.paused), (296, Some(cut_at)));
}
