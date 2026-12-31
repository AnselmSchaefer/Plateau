//! I4: one chosen thing is given another version of its module, and nothing else changes. Of two
//! carved oaks one becomes an oak that grows, the other stays as it is; both are checked after
//! undo, redo and opening the save again. What cannot be carried over is refused, the world as it
//! was.
mod guest;

use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, Upgrade, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::session::{Replica, Session};
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::{Limits, Material, Region};

const TREE: &str = "elements/modules/tree.wasm";
const SPREADING: &str = "elements/modules/spreading-oak.wasm";
const LAMP: &str = "elements/modules/lamp.wasm";
const LOG: &str = "elements/modules/log.wasm";
const Y: f32 = 0.07;
/// Both oaks stand in wet ground, so only what they are tells them apart.
const OAKS: [[f32; 3]; 2] = [[20.0, Y, 24.0], [28.0, Y, 24.0]];
const HALF: f32 = 0.5;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("Upgrades", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 1 });
    for (i, center) in OAKS.into_iter().enumerate() {
        save.water.push(WaterBody {
            id: i as u32 + 1, level: Y + 0.03, seed_point: center,
            basins: vec![WaterBasin { center, shape: Shape::Box { half: [0.2, 0.2, 0.2], round: 0.0 }, pad: 0.0 }],
            author: None,
        });
    }
    save
}

fn open_in(root: &Path, save: WorldSave) -> World {
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
}

fn open(save: WorldSave) -> World {
    open_in(repo(), save)
}

fn body() -> Body {
    let mut body = Body::of_size(1.7);
    body.feet = [24.0, 0.0, 27.0];
    body
}

fn act(w: &mut World, who: &str, action: Action) -> Outcome {
    let mut body = w.body_of(who).cloned().unwrap_or_else(body);
    w.apply_settled(Actor { id: who, body: &mut body }, action)
}

fn done(w: &mut World, action: Action) -> String {
    let out = act(w, "ann", action);
    assert!(out.is_done(), "{out:?}");
    out.said().unwrap_or_default().to_string()
}

fn denied(out: Outcome) -> String {
    match out {
        Outcome::Denied(why) => why,
        other => panic!("expected a refusal: {other:?}"),
    }
}

fn place(module: &str, pos: [f32; 3], scale: f32) -> Action {
    Action::Place { module: module.into(), pos, yaw: 0.4, rot: None, scale, fitted: false, opening: None, seed: Some(5), params: vec![] }
}

/// A notch as wide as a hand in the trunk's south side, a metre up.
fn notch(w: &mut World, id: u32) {
    let [x, y, z] = w.find(id).unwrap().pos;
    let at = [x, y + 0.5, z + 0.12];
    let edit = Edit::carve(Shape::Sphere { radius: 0.06 }, at, 0.0, None, 1.7);
    done(w, Action::Sculpt { edit, hit: at, tool: Tool::Saw, target: SculptTarget::Element(id) });
}

fn shown(w: &mut World, who: &str, id: Option<u32>, module: &str, params: &[f32]) -> Result<Upgrade, String> {
    let mut body = w.body_of(who).cloned().unwrap_or_else(body);
    let before = w.to_save();
    let shown = w.try_upgrade(&Actor { id: who, body: &mut body }, id, module, params);
    assert_eq!(w.to_save(), before, "looking changes nothing");
    shown
}

/// The upgrade as it was shown, asked for.
fn asked(shown: &Upgrade, id: Option<u32>, module: &str) -> Action {
    Action::Upgrade { id, module: module.into(), from: shown.from.clone(), to: shown.to.clone(), params: shown.params.clone() }
}

fn upgrade(w: &mut World, id: u32, module: &str) -> String {
    let shown = shown(w, "ann", Some(id), module, &[]).unwrap();
    done(w, asked(&shown, Some(id), module))
}

fn advance(w: &mut World, ticks: u32) {
    for _ in 0..ticks / 4 {
        done(w, Action::Advance { ticks: 4 });
    }
}

/// Two half-size oaks, a notch in each.
fn two_carved_oaks() -> World {
    let mut w = open(garden());
    for at in OAKS {
        done(&mut w, place(TREE, at, HALF));
    }
    notch(&mut w, 1);
    notch(&mut w, 2);
    w
}

/// Whether the notch is there still: air where the trunk was, wood beside it.
fn is_notched(w: &mut World, id: u32) -> bool {
    let [x, y, z] = w.find(id).unwrap().pos;
    let mut out = Vec::new();
    w.combined().sample(&[[x, y + 0.5, z + 0.1], [x, y + 0.5, z - 0.02]], 0.017, &mut out).unwrap();
    out[0].distance > 0.0 && out[1].distance < 0.0 && out[1].material == Material::Wood
}

#[test]
fn one_of_two_carved_oaks_becomes_one_that_grows() {
    let mut w = two_carved_oaks();
    let before = w.to_save();
    let still = w.find(2).unwrap().clone();
    let (solid, scene) = (w.physics_of(2).unwrap(), w.runtime.drawn_scene_of(2).unwrap().clone());
    let mass = w.physics_of(1).unwrap().world_mass_kg;
    let plan = shown(&mut w, "ann", Some(1), SPREADING, &[]).unwrap();
    assert_eq!(plan.names, ("Oak Tree".into(), "Spreading oak".into()));
    assert!(plan.same_shape);
    assert_eq!(plan.params, [0.0]);
    assert_eq!(plan.notes, ["what was carved and cut of it stays", "it begins as an old oak"]);

    let said = done(&mut w, asked(&plan, Some(1), SPREADING));
    assert_eq!(said, "Oak Tree upgraded to Spreading oak: what was carved and cut of it stays; it begins as an old oak");
    let up = w.find(1).unwrap().clone();
    let old = before.elements[0].clone();
    assert_eq!((up.module.as_str(), &up.params[..]), (SPREADING, &[0.0][..]));
    assert_eq!((up.id, up.seed, up.pos, up.yaw, up.scale, &up.local_edits, up.promoted, &up.author), (old.id, old.seed, old.pos, old.yaw, old.scale, &old.local_edits, old.promoted, &old.author));
    assert_eq!(w.owner_of(1), Some("ann"));
    assert_eq!(w.physics_of(1).unwrap().world_mass_kg, mass, "not a splinter of it is new");
    let one = |w: &mut World| {
        assert!(is_notched(w, 1) && is_notched(w, 2));
        assert_eq!(w.find(2), Some(&still));
        assert_eq!((w.physics_of(2).unwrap(), w.runtime.drawn_scene_of(2)), (solid, Some(&scene)));
        assert_eq!(w.life(2), None);
    };
    one(&mut w);

    // Undone, everything in the save is as it was; done again, as it became.
    let upgraded = w.to_save();
    done(&mut w, Action::Undo);
    let undone = w.to_save();
    assert_eq!((&undone.elements, &undone.relations, &undone.lives.get(1)), (&before.elements, &before.relations, &None));
    one(&mut w);
    done(&mut w, Action::Redo);
    assert_eq!((w.to_save().elements, w.to_save().relations), (upgraded.elements, upgraded.relations));
    assert_eq!(w.life(1).unwrap().value.form, 1);
    one(&mut w);

    // The clock moves the one and not the other, and an opened save goes on as the world does.
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("upgraded-oak.plateau");
    w.save(&path).unwrap();
    let mut cold = open(WorldSave::load(&path).unwrap());
    for w in [&mut w, &mut cold] {
        advance(w, 60);
        assert_eq!(w.reading(1, None).unwrap().stage, "an oak with a new bough", "{:?}", w.reading(1, None));
        assert_eq!(w.life(1).unwrap().refusal, None);
        assert!(w.physics_of(1).unwrap().world_mass_kg > mass);
        one(w);
    }
    // (A save says besides where those in the world stood.)
    let stood = cold.to_save().stood;
    assert_eq!(stood.len(), 1);
    assert_eq!(cold.to_save().to_text(), WorldSave { stood, ..w.to_save() }.to_text());

    // Undone now it is the static oak again, notch and all, whatever it has grown since; done
    // again, it begins again.
    done(&mut w, Action::Undo);
    assert_eq!(w.to_save().elements, before.elements);
    assert_eq!((w.life(1), w.physics_of(1).unwrap().world_mass_kg), (None, mass));
    one(&mut w);
    done(&mut w, Action::Redo);
    assert_eq!(w.life(1).unwrap().value.form, 1);
    advance(&mut w, 60);
    assert_eq!(w.life(1).unwrap().value.form, 2);
    one(&mut w);
}

#[test]
fn an_upgrade_comes_to_the_same_replayed_rolled_back_and_for_whoever_joins() {
    let start = two_carved_oaks().to_save();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("upgrades.jsonl");
    let mut w = open(start.clone());
    w.set_log(Some(ActionLog::create(&path).unwrap()));
    // As the window runs its clock, a line a frame.
    let frames = |w: &mut World| {
        let mut me = body();
        let ps = plateau_engine::PlayerState { feet: me.feet.map(|p| p as f32), size: me.size, ..Default::default() };
        for _ in 0..15 {
            w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut me }, &ps, 0, 0);
        }
    };
    upgrade(&mut w, 1, SPREADING);
    frames(&mut w);
    assert_eq!(w.life(1).unwrap().value.form, 2);
    done(&mut w, Action::Undo);
    done(&mut w, Action::Redo);
    frames(&mut w);
    w.set_log(None);
    let mut again = open(start.clone());
    replay(&mut again, &ActionLog::read(&path).unwrap()).unwrap();
    assert_eq!(again.to_save().to_text(), w.to_save().to_text());

    let mut w = open(start);
    let before = (w.state(), w.to_save());
    upgrade(&mut w, 1, SPREADING);
    let upgraded = (w.state(), w.to_save());
    w.restore(&before.0).unwrap();
    assert_eq!(w.to_save(), before.1);
    w.restore(&upgraded.0).unwrap();
    assert_eq!(w.to_save(), upgraded.1);
    advance(&mut w, 60);
    assert_eq!(w.life(1).unwrap().value.form, 2);
    w.restore(&before.0).unwrap();

    // A client upgrades its oak at once, and the session agrees; a second joins later.
    let mut session = Session::new(w);
    let joining = session.join("ann").unwrap();
    let mut ann = Replica::join("ann", &joining, repo(), Limits::default()).unwrap();
    let plan = shown(&mut ann.world, "ann", Some(1), SPREADING, &[]).unwrap();
    let mut me = body();
    let (sent, _) = ann.act(&mut me, asked(&plan, Some(1), SPREADING));
    assert_eq!(ann.world.find(1).unwrap().module, SPREADING, "guessed");
    session.submit(sent).unwrap();
    for _ in 0..15 {
        session.tick(4).unwrap();
    }
    ann.receive(&session.since(joining.seq).unwrap()).unwrap();
    assert_eq!(session.world().hash(), ann.world.hash());
    let bea = Replica::join("bea", &session.join("bea").unwrap(), repo(), Limits::default()).unwrap();
    assert_eq!(bea.world.life(1), session.world().life(1));
    assert_eq!(bea.world.find(1), session.world().find(1));
}

/// `src` with each of `changes` made, each once.
fn revised(src: &str, changes: &[(&str, &str)]) -> String {
    changes.iter().fold(src.to_string(), |s, (from, to)| {
        assert_eq!(s.matches(from).count(), 1, "{from}");
        s.replace(from, to)
    })
}

/// A guest built from `src` in a folder of `test`'s own: its module's path.
fn guest(test: &str, name: &str, src: &str) -> String {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("upgrades").join(test);
    guest::build_element(&dir, name, src);
    dir.join(format!("elements/modules/{name}.wasm")).to_str().unwrap().into()
}

const SPREADING_SRC: &str = include_str!("../../elements/spreading-oak/element.rs");

#[test]
fn what_cannot_be_carried_over_is_refused_and_changes_nothing() {
    let mut w = two_carved_oaks();
    let refused = |w: &mut World, who: &str, id: u32, module: &str| shown(w, who, Some(id), module, &[]).unwrap_err();
    assert_eq!(refused(&mut w, "bob", 1, SPREADING), "only its owner can upgrade Oak Tree");
    assert_eq!(refused(&mut w, "ann", 9, SPREADING), "no element #9 here");
    assert_eq!(refused(&mut w, "ann", 1, TREE), "Oak Tree is that version already");
    assert!(refused(&mut w, "ann", 1, "elements/modules/hill.wasm").starts_with("a landform is part of the land"));
    assert!(refused(&mut w, "ann", 1, LOG).contains("the new version is another shape: what was made of it would be lost"));
    assert!(refused(&mut w, "ann", 1, "elements/modules/nothing.wasm").starts_with("the new version could not be loaded"));

    // Asked with what was shown, or not at all.
    let plan = shown(&mut w, "ann", Some(1), SPREADING, &[]).unwrap();
    let before = w.to_save();
    let stale = Upgrade { from: plan.to.clone(), ..plan.clone() };
    assert_eq!(denied(act(&mut w, "ann", asked(&stale, Some(1), SPREADING))), "Oak Tree has been changed since: look at it again");
    let other = Upgrade { to: plan.from.clone(), ..plan.clone() };
    assert!(denied(act(&mut w, "ann", asked(&other, Some(1), SPREADING))).ends_with("is not the version that was shown"));
    assert_eq!(denied(act(&mut w, "bob", asked(&plan, Some(1), SPREADING))), "only its owner can upgrade Oak Tree");
    let bad = Upgrade { params: vec![7.0], ..plan.clone() };
    assert!(!act(&mut w, "ann", asked(&bad, Some(1), SPREADING)).is_done());
    assert_eq!(w.to_save(), before);
    assert_eq!(act(&mut w, "bob", Action::Undo), Outcome::Unchanged("nothing to undo".into()), "none of it is bob's");

    // A full-size oak has no room to grow in, and what is felled has no life to begin.
    done(&mut w, place(TREE, [36.0, Y, 24.0], 1.0));
    let why = refused(&mut w, "ann", 3, SPREADING);
    assert!(why.starts_with("Spreading oak would grow to ") && why.ends_with(" Its room here is 4 m, as far as anything may grow."), "{why}");
    let tf = w.find(3).unwrap().transform();
    done(&mut w, Action::Cut { id: 3, hit: tf.local_to_world_point([0.0, 1.0, 0.0]), dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) });
    let stump = w.placed.iter().map(|p| p.id).find(|&id| id > 3).unwrap();
    assert_eq!(refused(&mut w, "ann", stump, SPREADING), "Oak Tree is a piece cut from something: only a whole thing can be given a life");

    // Carried, it is upgraded in the hands (`held_tools.rs`).
    done(&mut w, place(LOG, [24.0, Y, 26.0], 0.2));
    let log = w.placed.last().unwrap().id;
    done(&mut w, Action::Grab { id: log });
    let plan = shown(&mut w, "ann", Some(log), TREE, &[]).unwrap();
    assert_eq!(plan.notes, ["it is another shape"]);
    done(&mut w, asked(&plan, Some(log), TREE));
    assert!(w.is_held(log) && w.find(log).unwrap().module == TREE);
}

#[test]
fn a_living_thing_goes_on_with_its_life_or_is_left_as_it_is() {
    let test = "life";
    // The same oak, which goes on to a second bough; one that writes its state otherwise; and one
    // whose first form is all it has.
    let further = guest(test, "further", &revised(SPREADING_SRC, &[
        ("Form { id: 2, name: \"an oak with a new bough\".into(), events: Subscriptions::default(), probes: vec![] },",
         "Form { id: 2, name: \"an oak with a new bough\".into(), events: Subscriptions::default(), probes: vec![
             Probe { id: 1, at: point(0.0, 0.015, 0.0), need: Fact::Wet, required: true },
             Probe { id: 2, at: TIP, need: Fact::Occupied, required: true } ] },
          Form { id: 7, name: \"a wide oak\".into(), events: Subscriptions::default(), probes: vec![] },"),
        ("high: 1.0", "high: 2.0"),
        ("form_id: revision as u16 + 1", "form_id: if revision == 2 { 7 } else { revision as u16 + 1 }"),
        ("        0 => Some(", "        0 | 1 => Some("),
        ("        1 => None,", "        2 => None,"),
        ("now.revision != 0 ||", ""),
        ("wet && now.samples[1].value != Some(false)", "false"),
        ("stage(u32::from(wet), now.tick)", "stage(now.revision + u32::from(wet), now.tick)"),
        ("    scene.build()\n}\n\nimpl Element", "    if revision >= 2 {
        let mut bough = MeshBuilder::new();
        bough.sweep_tube(&[(point(0.0, FORK, 0.0), 0.1), (point(-1.6, 1.9, 0.0), 0.05)], 7, true, Material::Wood);
        add(bough, true);
    }
    scene.build()\n}\n\nimpl Element"),
    ]));
    let garbled = guest(test, "garbled", &revised(SPREADING_SRC, &[("counter(1,", "counter(2,")]));

    let mut w = two_carved_oaks();
    upgrade(&mut w, 1, SPREADING);
    advance(&mut w, 60);
    let bough = w.to_save();
    let life = w.life(1).unwrap().clone();
    assert_eq!((life.value.form, life.value.wake_at, life.born, life.since), (2, None, 0, 60));
    assert!(shown(&mut w, "ann", Some(1), &garbled, &[]).unwrap_err().starts_with("the other version cannot read its state"));

    // Asleep in what was its last form, it wakes for what the new version has further.
    let plan = shown(&mut w, "ann", Some(1), &further, &[]).unwrap();
    assert_eq!((plan.same_shape, &plan.params[..]), (true, &[1.0][..]));
    assert_eq!(plan.notes, ["what was carved and cut of it stays", "it stays an oak with a new bough"]);
    done(&mut w, asked(&plan, Some(1), &further));
    let now = w.life(1).unwrap().clone();
    assert_eq!((now.value.form, now.value.state.clone(), now.born, now.since, now.room), (2, life.value.state.clone(), life.born, life.since, life.room));
    assert_eq!((now.value.wake_at, now.generation), (Some(w.clock + 60), life.generation + 1));

    // Undone before it grows, its life goes on in the earlier version as it was.
    done(&mut w, Action::Undo);
    assert_eq!(w.to_save().elements, bough.elements);
    let back = w.life(1).unwrap();
    assert_eq!((back.value.form, &back.value.state, back.born, back.since, back.room), (2, &life.value.state, life.born, life.since, life.room));
    done(&mut w, Action::Redo);
    advance(&mut w, 60);
    let grown = w.reading(1, None).unwrap();
    assert_eq!(grown.stage, "a wide oak", "{grown:?}");
    assert!(is_notched(&mut w, 1));

    // Undone once it has grown past what the earlier version knows, it is what it was then.
    done(&mut w, Action::Undo);
    assert_eq!(w.to_save().elements, bough.elements);
    let back = w.life(1).unwrap();
    assert_eq!((back.value.form, &back.value.state, back.born, back.since), (2, &life.value.state, life.born, life.since));

    // Made a plain oak again it would lose its bough, which is not the owner's to lose by accident.
    let why = shown(&mut w, "ann", Some(1), TREE, &[]).unwrap_err();
    assert!(why.contains("another shape: what was made of it would be lost"), "{why}");
    // The other, still in its first form, has the plain oak's wood: it may go back to being one.
    upgrade(&mut w, 2, SPREADING);
    assert!(upgrade(&mut w, 2, TREE).contains("it lives no longer"));
    assert_eq!(w.life(2), None);
    assert!(is_notched(&mut w, 2));
    done(&mut w, Action::Undo);
    assert_eq!(w.life(2).unwrap().value.form, 1);
}

#[test]
fn what_has_come_to_rest_on_new_growth_keeps_the_upgrade_from_being_undone() {
    let mut w = two_carved_oaks();
    upgrade(&mut w, 1, SPREADING);
    advance(&mut w, 60);
    // Bob lays a stick across the new bough.
    let at = w.find(1).unwrap().transform().local_to_world_point([1.6, 1.98, 0.0]);
    let stick = Action::Place { module: LOG.into(), pos: at, yaw: 0.0, rot: None, scale: 0.05, fitted: false, opening: None, seed: Some(1), params: vec![] };
    let out = act(&mut w, "bob", stick);
    assert!(out.is_done(), "{out:?}");
    let before = w.to_save();
    let why = denied(act(&mut w, "ann", Action::Undo));
    assert_eq!(why, "bob has built on it since: undo is refused");
    assert_eq!(w.to_save(), before);
    assert!(act(&mut w, "bob", Action::Undo).is_done());
    done(&mut w, Action::Undo);
    assert_eq!(w.find(1).unwrap().module, TREE);
}

#[test]
fn a_lamp_keeps_its_charge_and_its_place_in_time() {
    let src = include_str!("../../elements/lamp/element.rs");
    let blue = guest("lamp", "blue", &revised(src, &[("[1.0, 0.76, 0.42]", "[0.4, 0.6, 1.0]"), ("\"Brass work lamp\"", "\"Blue work lamp\"")]));
    let mut w = open(garden());
    done(&mut w, place(LAMP, [24.0, Y, 24.0], 1.0));
    advance(&mut w, 100);
    let was = w.life(1).unwrap().clone();
    assert!(was.value.stock < 300 && was.value.wake_at.is_some());
    assert_eq!(upgrade(&mut w, 1, &blue), "Brass work lamp upgraded to Blue work lamp: it stays lit");
    let now = w.life(1).unwrap();
    assert_eq!((&now.value, now.born), (&was.value, was.born), "no charge gained or lost, no second forgiven");
    assert_eq!(w.scene.lights[&(1, 1)].color, [0.4, 0.6, 1.0]);
    // It is not emptied into something that holds no charge.
    let why = shown(&mut w, "ann", Some(1), LOG, &[]).unwrap_err();
    assert_eq!(why, format!("Brass work lamp still holds {} mJ, which the new version has no place for", was.value.stock).replace("Brass", "Blue"));
    // Spent after the upgrade, it is not filled by undoing it.
    advance(&mut w, 100);
    let stock = w.life(1).unwrap().value.stock;
    assert!(stock < was.value.stock);
    done(&mut w, Action::Undo);
    assert_eq!((w.life(1).unwrap().value.stock, w.find(1).unwrap().module.as_str()), (stock, LAMP));
    assert_eq!(w.scene.lights[&(1, 1)].color, [1.0, 0.76, 0.42]);
}

#[test]
fn another_shape_is_let_in_only_where_nothing_was_made_of_the_old_one() {
    let mut w = open(garden());
    done(&mut w, place(LOG, [24.0, Y, 24.0], 1.0));
    let plan = shown(&mut w, "ann", Some(1), "elements/modules/bench.wasm", &[]).unwrap();
    assert!(!plan.same_shape);
    assert_eq!(plan.notes, ["it is another shape, set where it stood"]);
    // Someone where the new one would be is in the way.
    let mut near = Body::standing(&mut w.combined(), [24.0, 3.0, 24.0], 1.7).unwrap();
    near.feet[1] = f64::from(Y);
    w.players.insert("bob".into(), near);
    assert_eq!(shown(&mut w, "ann", Some(1), TREE, &[]).unwrap_err(), "bob stands where the new shape would be");
    w.players.remove("bob");
    // So is what rests on it.
    let top = w.physics_of(1).unwrap().local_hi[1] + Y;
    done(&mut w, place(LOG, [24.0, top, 24.0], 0.1));
    let rests = w.graph.supports_of(2);
    assert_eq!(rests, [plateau_engine::graph::Node::Element(1)]);
    assert!(shown(&mut w, "ann", Some(1), "elements/modules/bench.wasm", &[]).unwrap_err().ends_with("take it off first"));
    done(&mut w, Action::Remove { id: 2 });
    let before = w.to_save();
    done(&mut w, asked(&plan, Some(1), "elements/modules/bench.wasm"));
    assert_eq!(w.element_name(1), w.catalog.get("elements/modules/bench.wasm").unwrap().name);
    done(&mut w, Action::Undo);
    assert_eq!(w.to_save(), before);
    done(&mut w, Action::Redo);
    assert_eq!(w.find(1).unwrap().module, "elements/modules/bench.wasm");
}

#[test]
fn settings_go_over_by_name_and_what_has_no_place_is_said() {
    let src = include_str!("../../elements/seed/element.rs");
    let declared = "vec![Parameter { id: 1, name: \"delay in ticks\".into(), low: 1.0, high: 3600.0, initial: 60.0 }]";
    let with = |name: &str, params: &str, used: &str| guest("settings", name, &revised(src, &[(declared, params), ("input.params[0]", used)]));
    let more = with("more", "vec![
        Parameter { id: 9, name: \"depth\".into(), low: 0.0, high: 1.0, initial: 0.25 },
        Parameter { id: 1, name: \"delay in ticks\".into(), low: 1.0, high: 3600.0, initial: 60.0 }]", "input.params[1]");
    let brief = with("brief", "vec![Parameter { id: 1, name: \"delay in ticks\".into(), low: 1.0, high: 100.0, initial: 60.0 }]", "input.params[0]");
    let none = with("none", "vec![]", "60.0f32");
    let mut w = open(garden());
    let mut seed = place("elements/modules/seed.wasm", [24.0, Y, 24.0], 1.0);
    if let Action::Place { params, .. } = &mut seed {
        *params = vec![240.0];
    }
    done(&mut w, seed);
    let plan = shown(&mut w, "ann", Some(1), &more, &[]).unwrap();
    assert_eq!((&plan.params[..], &plan.notes[0][..]), (&[0.25, 240.0][..], "new: depth = 0.25"));
    let why = shown(&mut w, "ann", Some(1), &brief, &[]).unwrap_err();
    assert_eq!(why, "its delay in ticks is 240, and the new version takes 1 to 100: say what it is given");
    assert_eq!(shown(&mut w, "ann", Some(1), &brief, &[50.0]).unwrap().params, [50.0]);
    let plan = shown(&mut w, "ann", Some(1), &none, &[]).unwrap();
    assert_eq!((plan.params.len(), &plan.notes[0][..]), (0, "no longer has: delay in ticks"));
    // The same version given something else is set up again, its wake as it was.
    let wake = w.life(1).unwrap().value.wake_at;
    let plan = shown(&mut w, "ann", Some(1), "elements/modules/seed.wasm", &[30.0]).unwrap();
    assert_eq!(done(&mut w, asked(&plan, Some(1), "elements/modules/seed.wasm")), "Sleeping acorn set up again: it stays dormant");
    assert_eq!((w.life(1).unwrap().value.wake_at, &w.find(1).unwrap().params[..]), (wake, &[30.0][..]));
    done(&mut w, Action::Undo);
    assert_eq!(w.find(1).unwrap().params, [240.0]);
}

#[test]
fn what_is_mounted_on_it_stays_where_it_is_or_the_upgrade_is_refused() {
    use plateau_engine::graph::Node;
    let src = include_str!("../../elements/growing-oak/element.rs");
    let renamed = guest("ties", "renamed", &revised(src, &[("\"Growing oak\"", "\"Other oak\"")]));
    let unseated = guest("ties", "unseated", &revised(src, &[("Anchor { id: 7,", "Anchor { id: 8,")]));
    let deck_src = include_str!("../../elements/branch-platform/element.rs");
    let deck = guest("ties", "deck", deck_src);

    let oak = "elements/modules/growing-oak.wasm";
    let mut w = open(garden());
    let mut plant = place(oak, OAKS[0], 1.0);
    if let Action::Place { params, yaw, .. } = &mut plant {
        (*params, *yaw) = (vec![1.0], 0.0);
    }
    done(&mut w, plant);
    let at = w.body_anchors(1).unwrap()[&7];
    let mut platform = place("elements/modules/branch-platform.wasm", at, 1.0);
    if let Action::Place { yaw, .. } = &mut platform {
        *yaw = 0.0;
    }
    done(&mut w, platform);
    let tie = w.tie(&Node::Element(2), [20.33, 0.27, 24.0], &Node::Element(1), [20.0, 0.22, 24.0]).unwrap();
    done(&mut w, tie);
    let why = shown(&mut w, "ann", Some(1), &unseated, &[]).unwrap_err();
    assert_eq!(why, "something is mounted on Growing oak at a point the new version has not there: take it off first");
    // The deck's own kind of tie is its module's: another module's deck knows it not.
    let why = shown(&mut w, "ann", Some(2), &deck, &[]).unwrap_err();
    assert!(why.starts_with("the new version knows no `branch-platform/mount`: end that tie"), "{why}");
    let relations = w.to_save().relations;
    upgrade(&mut w, 1, &renamed);
    assert_eq!(w.to_save().relations, relations);
    // Grown, it lifts the deck as the version it was planted as would have.
    advance(&mut w, 60);
    assert_eq!(w.life(1).unwrap().value.form, 3, "{:?}", w.life(1));
    assert_eq!(w.find(2).unwrap().pos, w.body_anchors(1).unwrap()[&7]);
    let lifted = w.find(2).unwrap().pos;
    done(&mut w, Action::Undo);
    assert_eq!((w.find(1).unwrap().module.as_str(), w.life(1).unwrap().value.form), (oak, 3), "grown, it stays grown");
    assert_eq!(w.find(2).unwrap().pos, lifted);
}

#[test]
fn a_character_is_upgraded_in_place_and_never_drops_what_it_holds() {
    const STRONG: &str = "characters/modules/strong-person.wasm";
    let src = include_str!("../../characters/strong-person/character.rs");
    let leaper = guest("characters", "leaper", &revised(src, &[("jump: 0.25 * h", "jump: 0.6 * h"), ("\"Strong Person\"", "\"Leaping Person\"")]));
    let feeble = guest("characters", "feeble", &revised(src, &[("strength: 3800.0 * r * r * r", "strength: 2.0"), ("1e+01 * s * s * s", "1.0"), ("\"Strong Person\"", "\"Feeble Person\"")]));
    let mut w = open(garden());
    let mut me = body();
    let mut act = |w: &mut World, action: Action| w.apply_settled(Actor { id: "ann", body: &mut me }, action);
    let look = |w: &mut World, module: &str| {
        let mut body = w.body_of("ann").cloned().unwrap_or_else(body);
        w.try_upgrade(&Actor { id: "ann", body: &mut body }, None, module, &[])
    };
    assert_eq!(look(&mut w, &leaper).unwrap_err(), "you are no character: become one first");
    assert!(act(&mut w, Action::Become { module: STRONG.into(), params: vec![1.8], seed: Some(4) }).is_done());
    assert!(act(&mut w, place(LOG, [24.0, Y, 26.0], 1.0)).is_done());
    assert!(act(&mut w, Action::Grab { id: 1 }).is_done());
    let before = w.active_character("ann").unwrap().clone();
    assert_eq!(look(&mut w, STRONG).unwrap_err(), "you are that version of Strong Person already");
    assert_eq!(look(&mut w, &feeble).unwrap_err(), "Feeble Person could not carry Felled Log: put it down first");

    let plan = look(&mut w, &leaper).unwrap();
    assert_eq!((plan.names.1.as_str(), &plan.params[..], plan.same_shape), ("Leaping Person", &[1.8][..], true));
    let stale = Upgrade { from: plan.to.clone(), ..plan.clone() };
    assert!(!act(&mut w, asked(&stale, None, &leaper)).is_done());
    assert!(act(&mut w, asked(&plan, None, &leaper)).is_done());
    let now = w.active_character("ann").unwrap().clone();
    assert_eq!((now.seed, &now.params, now.own, &now.sha256), (before.seed, &before.params, before.own, &plan.to));
    assert!(now.spec.capabilities.jump > 2.0 * before.spec.capabilities.jump);
    assert_eq!(w.held_by("ann").unwrap().id, 1, "still in its hands");
    // Undone and done again; and a saved world opens with the version it was saved with.
    assert!(act(&mut w, Action::Undo).is_done());
    assert_eq!(w.active_character("ann"), Some(&before));
    assert!(act(&mut w, Action::Redo).is_done());
    assert_eq!(w.active_character("ann"), Some(&now));
    assert!(act(&mut w, Action::Return).is_done());
    let cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    assert_eq!(cold.active_character("ann").unwrap().raw, now.raw);
}

#[test]
fn undo_waits_for_players_to_leave_the_old_shape() {
    let mut w = open(garden());
    done(&mut w, place(TREE, [24.0, Y, 24.0], 1.0));
    upgrade(&mut w, 1, LOG);
    let mut near = Body::standing(&mut w.combined(), [24.0, 3.0, 24.0], 1.7).unwrap();
    near.feet[1] = f64::from(Y) + 0.4;
    w.players.insert("bob".into(), near);
    let before = w.to_save();
    let out = act(&mut w, "ann", Action::Undo);
    assert!(!out.is_done() && out.said().unwrap().contains("bob stands"), "{out:?}");
    assert_eq!(w.to_save(), before);
    w.players.remove("bob");
    done(&mut w, Action::Undo);
    assert_eq!(w.find(1).unwrap().module, TREE);
}

#[test]
fn a_revision_must_keep_the_switch_on_the_surviving_piece() {
    let src = include_str!("../../elements/lamp/element.rs");
    let other = guest("cut-lamp", "high", &src.replace("point(0.0, 0.11, 0.14)", "point(0.0, 0.52, 0.14)"));
    let mut w = open(garden());
    done(&mut w, place(LAMP, [24.0, Y, 24.0], 1.0));
    let hit = w.find(1).unwrap().transform().local_to_world_point([0.0, 0.45, 0.0]);
    done(&mut w, Action::Cut { id: 1, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) });
    let id = w.placed.iter().find(|e| w.has_switch(e.id)).unwrap().id;
    let why = shown(&mut w, "ann", Some(id), &other, &[]).unwrap_err();
    assert!(why.contains("lacks switch or bulb"), "{why}");
    let kept = guest("cut-lamp", "blue", &revised(src, &[("[1.0, 0.76, 0.42]", "[0.4, 0.6, 1.0]")]));
    upgrade(&mut w, id, &kept);
    let cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    assert!(cold.has_switch(id));
}
