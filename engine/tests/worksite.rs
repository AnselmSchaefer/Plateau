//! I5: the I0 house built where tools and materials are real. The same approved plan costs a creative world
//! nothing; a survival one a machine and its fuel, stone and timber brought by hand, and the time each takes.
mod ground;

use std::path::Path;
use std::sync::OnceLock;

use ground::*;
use plateau_engine::blueprint::{self, Builder, Designs, Site};
use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::gallery::{Authored, Gallery, Intake, Kind, Lineage, Reuse};
use plateau_engine::live::projects::{Plan, Supplied};
use plateau_engine::live::{Action, ActionLog, Outcome, World, replay};
use plateau_engine::modules::sha256_hex;
use plateau_engine::physics::WorldMode;
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Inputs, Material, Tool};

const HOUSE: &[u8] = include_bytes!("corpus/house/house.json");
const ENTRY: &[u8] = include_bytes!("corpus/house/entry.json");
const PERSON: f32 = plateau_engine::SIZES[1].1;
const ANN: &str = "ann";
const STEPS: [&str; 6] = ["stairs", "passage", "front", "back", "entry.post", "entry.door"];

fn designs() -> &'static Designs {
    static DESIGNS: OnceLock<Designs> = OnceLock::new();
    DESIGNS.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("worksite-gallery");
        std::fs::remove_dir_all(&dir).ok();
        for (name, bytes) in [("entry", ENTRY), ("house", HOUSE)] {
            let authored = Authored { name: name.into(), description: "The I0 house.".into(), tags: vec![], author: ANN.into(), license: "CC0-1.0".into(), reuse: Reuse::Remix, tests: Default::default() };
            let intake = Intake { kind: Kind::Blueprint, stem: name.into(), authored, lineage: Lineage::NEW, source: None, pictures: vec![], prompt: None, imported_from: None, toolchain: "by hand".into() };
            Gallery::at(&dir).add(bytes, intake).unwrap();
        }
        Designs::read(&dir, &sha256_hex(HOUSE)).unwrap()
    })
}

/// The bank with three treads before it, as the I0 house has it.
fn bank(mode: WorldMode, real: bool) -> WorldSave {
    let mut edits = vec![Edit::add(Shape::Box { half: [3.0, 2.5, 3.0], round: 0.1 }, [32.0, 1.5, 46.0], 0.0, Material::Soil, PERSON)];
    for n in 0..3 {
        let y = 0.3 - 0.1 * n as f32;
        edits.push(Edit::add(Shape::Box { half: [0.8, y, 0.2], round: 0.0 }, [32.0, y, 49.35 + 0.4 * n as f32], 0.0, Material::Stone, PERSON));
    }
    let mut save = WorldSave::new("The walled garden", 7, edits);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.rules.set_area(AreaPolicy::owned([0, 0], ANN));
    save.mode = mode;
    save.rules.economy = mode == WorldMode::World;
    save.rules.real_tools = real.then_some(1);
    save
}

fn before_it(w: &mut World) {
    let body = Body { feet: [32.0, 0.0, 51.2], ..Body::of_size(PERSON) };
    join(w, ANN, body);
}

fn plan(save: WorldSave) -> Plan {
    let body = Body { feet: [32.0, 0.0, 51.0], ..Body::of_size(PERSON) };
    let by = Builder { root: repo(), who: ANN, body: &body };
    let e = blueprint::estimate(save, &by, designs(), &sha256_hex(HOUSE), Site::at([32.0, 0.6, 49.0], 0), None, &mut |_| {}).unwrap();
    assert!(e.trouble.is_empty(), "{:?}", e.trouble);
    Plan { id: 12, ..e.approved(|_| true) }
}

fn step(name: &str) -> Action {
    Action::BuildStep { project: 12, step: name.into(), delegated: true, found: false }
}

fn bring(w: &mut World, what: Supplied) -> String {
    done(w, ANN, Action::Supply { project: 12, what })
}

/// Until the work under way is done: how many ticks that was.
fn work_out(w: &mut World) -> u64 {
    let left = w.project(12).unwrap().busy_until().saturating_sub(w.clock);
    wait(w, ANN, left as u32);
    left
}

/// Felled logs laid out behind her, as many as `n`.
fn logs(w: &mut World, n: u32) -> Vec<u32> {
    (0..n)
        .map(|k| {
            let (x, z) = (29.5 + 2.4 * (k % 3) as f32, 54.0 + 0.7 * (k / 3) as f32);
            let y = w.ground_height(x, z).unwrap();
            place(w, ANN, "log", [x, y + 0.03, z], 1.0)
        })
        .collect()
}

#[test]
fn the_same_plan_in_a_creative_world_and_in_one_where_all_of_it_is_real() {
    // Creative: approved, and there.
    let mut free = open(bank(WorldMode::Workshop, false));
    before_it(&mut free);
    let free_plan = plan(free.to_save());
    done(&mut free, ANN, Action::StartProject { plan: free_plan.into() });
    for s in STEPS {
        done(&mut free, ANN, step(s));
    }
    assert_eq!((free.clock, free.inventory_mass_kg(ANN)), (0, 0.0), "no time, and nothing in the pack");

    // Survival, from the same bank. The plan is reckoned alike, and nothing of it is there yet.
    let path = std::env::temp_dir().join(format!("plateau-worksite-{}.jsonl", std::process::id()));
    let mut save = bank(WorldMode::World, true);
    let mut pack = plateau_engine::Inventory::new();
    pack.add(Material::Stone, 3600.0);
    save.inventories.insert(ANN.into(), pack);
    let mut w = open(save);
    let start = w.sealed_save().unwrap();
    w.set_log(Some(ActionLog::create(&path).unwrap()));
    before_it(&mut w);
    let approved = plan(w.to_save());
    done(&mut w, ANN, Action::StartProject { plan: approved.into() });
    done(&mut w, ANN, step("stairs"));
    assert!(refused(&mut w, ANN, step("passage")).contains("takes a tool in your hand, or a machine"));

    // The shovel in her hand would do it, had it a hundred blades.
    become_as(&mut w, ANN, DIGGER, PERSON);
    let y = w.body_of(ANN).unwrap().feet[1] as f32;
    let shovel = place(&mut w, ANN, "shovel", [32.0, y + 0.01, 50.9], 1.0);
    let p = w.find(shovel).unwrap().transform().local_to_world_point([0.0, 0.92, 0.0]);
    walk_to(&mut w, ANN, p[0], p[2] + 0.4);
    done(&mut w, ANN, Action::Hold { id: shovel, hand: 7, grip: 4 });
    let why = refused(&mut w, ANN, step("passage"));
    assert!(why.contains("strokes with Iron shovel") && why.contains("40 left"), "{why}");

    // A machine of hers beside the bank digs the passage and both halves of the room, one after the other,
    // out of its tank.
    let y = w.ground_height(35.8, 51.5).unwrap();
    let digger = place(&mut w, ANN, "excavator", [36.4, y + 0.02, 51.5], 1.0);
    wait(&mut w, ANN, 60);
    let tank = w.tank_left(digger).unwrap();
    let mut ticks = 0;
    for s in ["passage", "front", "back"] {
        done(&mut w, ANN, step(s));
        if s == "passage" {
            assert!(refused(&mut w, ANN, step("front")).contains("still being worked on"));
        }
        ticks += work_out(&mut w);
    }
    let used = tank - w.tank_left(digger).unwrap();
    assert!(ticks > 1000 && used > 500_000, "{ticks} ticks, {used} J");
    assert!(w.inventory_mass_kg(ANN) <= w.player_strength_kg(ANN, PERSON).max(3600.0) + 1.0, "what she cannot carry lies where it was dug");

    // The post takes three tonnes of stone. Hers now, brought in two goes.
    assert!(refused(&mut w, ANN, step("entry.post")).contains("bring 3000 kg more"));
    bring(&mut w, Supplied::Pack { material: Material::Stone, kg: 2000.0 });
    assert!(refused(&mut w, ANN, step("entry.post")).contains("bring 1000 kg more"));
    bring(&mut w, Supplied::Pack { material: Material::Stone, kg: 1600.0 });
    done(&mut w, ANN, step("entry.post"));
    work_out(&mut w);

    // The door takes six units of timber, 450 kg. Three logs are not that: the timber is out.
    let first = logs(&mut w, 3);
    walk_to(&mut w, ANN, 32.0, 53.0);
    for &id in &first {
        bring(&mut w, Supplied::Thing { id });
    }
    assert!(refused(&mut w, ANN, Action::Supply { project: 12, what: Supplied::Thing { id: first[0] } }).contains("not yours"), "a beam counts once");
    let why = refused(&mut w, ANN, step("entry.door"));
    assert!(why.contains("kg of timber") && why.contains("bring"), "{why}");
    let built = w.project(12).unwrap().completed();
    assert_eq!(built, 5);

    // Put away and opened again, out of timber still, nothing of what is done is asked for twice.
    let mut again = reopened(&w);
    assert_eq!((again.project(12), again.things_kept()), (w.project(12), w.things_kept()));
    before_it(&mut again);
    assert!(refused(&mut again, ANN, step("entry.door")).contains("bring"));

    // An oak felled for it, and the rest of the way in logs.
    let y = w.ground_height(28.0, 56.0).unwrap();
    let oak = place(&mut w, ANN, "tree", [28.0, y, 56.0], 0.5);
    let y = w.ground_height(29.0, 57.0).unwrap();
    let saw = place(&mut w, ANN, "hand-saw", [29.0, y + 0.02, 57.0], 1.0);
    let feet = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
    done(&mut w, ANN, Action::Release { hand: 7, pos: [feet[0] + 0.7, feet[1] + 0.03, feet[2]], rot: [0.0, 0.0, 0.0, 1.0] });
    walk_to(&mut w, ANN, 28.9, 57.2);
    done(&mut w, ANN, Action::Hold { id: saw, hand: 7, grip: 1 });
    walk_to(&mut w, ANN, 28.0, 57.0);
    let p = w.find(oak).unwrap().pos;
    let aim = toward(&w, ANN, [p[0], p[1] + 0.7, p[2]]);
    let out = act(&mut w, ANN, Action::Use { id: saw, stroke: 1, aim });
    let Outcome::Done(s) = &out else { panic!("{out:?}") };
    let trunk = s.added[1];
    let t = w.find(trunk).unwrap().pos;
    walk_to(&mut w, ANN, t[0] + 0.8, t[2] + 0.8);
    bring(&mut w, Supplied::Thing { id: trunk });
    for id in logs(&mut w, 6) {
        if w.project(12).unwrap().in_store()[0] >= 450_000 {
            break;
        }
        let l = w.find(id).unwrap().pos;
        walk_to(&mut w, ANN, l[0], l[2] + 0.8);
        bring(&mut w, Supplied::Thing { id });
    }
    before(&mut w);
    done(&mut w, ANN, step("entry.door"));
    let p = w.project(12).unwrap();
    assert_eq!((p.completed(), p.spent().ticks), (6, 1960), "each step once");
    assert_eq!(w.project_member(12, "entry.door").is_some(), free.project_member(12, "entry.door").is_some());
    laws_hold(&mut w);
    // The ground is the same in both worlds.
    let carves = |w: &World| w.edits.edits().iter().filter(|e| e.op == plateau_engine::Op::Carve).map(|e| (e.shape, e.center)).collect::<Vec<_>>();
    assert_eq!(carves(&w), carves(&free));

    w.set_log(None);
    let mut played = open(start);
    replay(&mut played, &ActionLog::read(&path).unwrap()).unwrap();
    assert_eq!(played.sealed_save().unwrap().to_text(), w.sealed_save().unwrap().to_text());
    std::fs::remove_file(&path).ok();
}

fn before(w: &mut World) {
    walk_to(w, ANN, 32.0, 51.2);
}

#[test]
fn what_was_brought_is_taken_back_only_while_nothing_is_made_of_it() {
    let mut save = bank(WorldMode::World, true);
    let mut pack = plateau_engine::Inventory::new();
    pack.add(Material::Stone, 100.0);
    pack.add(Material::Soil, 50.0);
    save.inventories.insert(ANN.into(), pack);
    let mut w = open(save);
    before_it(&mut w);
    let approved = plan(w.to_save());
    done(&mut w, ANN, Action::StartProject { plan: approved.into() });
    assert!(refused(&mut w, ANN, Action::Supply { project: 12, what: Supplied::Pack { material: Material::Soil, kg: 10.0 } }).contains("nothing is built of soil"));
    assert!(refused(&mut w, ANN, Action::Supply { project: 12, what: Supplied::Pack { material: Material::Stone, kg: 200.0 } }).contains("not enough stone"));
    bring(&mut w, Supplied::Pack { material: Material::Stone, kg: 100.0 });
    let log = logs(&mut w, 1)[0];
    walk_to(&mut w, ANN, 30.0, 53.0);
    let kg = w.weight_of(log);
    bring(&mut w, Supplied::Thing { id: log });
    let store = w.project(12).unwrap().in_store();
    assert!((store[0] as f32 * 1e-3 - kg).abs() < 0.02 * kg && store[1] == 100_000, "{store:?}, {kg}");
    done(&mut w, ANN, Action::Undo);
    assert!(w.find(log).is_some() && w.project(12).unwrap().in_store() == [0, 100_000]);
    done(&mut w, ANN, Action::Redo);
    assert!(w.find(log).is_none() && w.project(12).unwrap().in_store() == store);
    // In a creative world nothing is brought.
    let mut free = open(bank(WorldMode::Workshop, false));
    before_it(&mut free);
    let p = plan(free.to_save());
    done(&mut free, ANN, Action::StartProject { plan: p.into() });
    assert!(refused(&mut free, ANN, Action::Supply { project: 12, what: Supplied::Pack { material: Material::Stone, kg: 1.0 } }).contains("not made of what is brought"));
}

/// Someone in the excavator's seat digs with it as she would with a shovel: one stroke, a ball a metre
/// across, for so much of its tank; and a neighbour's plot stops it as it stops her.
#[test]
fn an_excavator_is_worked_from_its_seat_and_asks_as_a_shovel_does() {
    let mut save = survival();
    save.rules.real_tools = Some(1);
    let mut w = open(save);
    let body = stand(&mut w, 31.5, 44.0, PERSON);
    join(&mut w, ANN, body);
    let y = w.ground_height(30.0, 44.0).unwrap();
    let id = place(&mut w, ANN, "excavator", [30.0, y + 0.03, 44.0], 1.0);
    wait(&mut w, ANN, 60);
    let a = Action::Use { id, stroke: 1, aim: [0.0, -1.0, -0.6] };
    assert!(refused(&mut w, ANN, a.clone()).contains("work Excavator"));
    done(&mut w, ANN, Action::Sit { id, seat: 0 });
    let still = Action::Work { id, control: 0, inputs: Inputs { control: 0, axes: vec![0.0, 0.0], buttons: 1 }, dt: 1.0 / 60.0 };
    done(&mut w, ANN, still.clone());
    assert_eq!(w.strokes_of(ANN).len(), 1);
    let (tank, edits) = (w.tank_left(id).unwrap(), w.edits.len());
    done(&mut w, ANN, a.clone());
    let e = *w.edits.edits().last().unwrap();
    assert_eq!((w.edits.len(), e.tool, w.tank_left(id).unwrap()), (edits + 1, Tool::Shovel, tank - 60_000));
    assert!((e.shape.radius() - 0.5).abs() < 1e-6);
    assert!(refused(&mut w, ANN, a.clone()).contains("not yet"));
    // Dry, it digs no more.
    let mut save = w.to_save();
    save.modules.clear();
    save.things.get_mut(&id).unwrap().left = Some(59_999);
    save.things.get_mut(&id).unwrap().ready = 0;
    let her = w.body_of(ANN).cloned().unwrap();
    let mut w = open(save);
    join(&mut w, ANN, her);
    done(&mut w, ANN, still);
    assert!(refused(&mut w, ANN, a).contains("not enough left in its tank"));
}

#[test]
fn digging_clamps_scaled_machine_and_charges_grip_wear() {
    let mut w = open(bank(WorldMode::World, true));
    before_it(&mut w);
    let y = w.ground_height(33.5, 51.0).unwrap();
    let edit = Edit::carve(Shape::Sphere { radius: 0.8 }, [32.0, y, 50.0], 0.0, None, PERSON);
    // An oversized excavator's stroke radius is clamped to MOST_WORKED_RADIUS (same as live Aim/Use).
    let big = place(&mut w, ANN, "excavator", [33.5, y + 0.02, 51.0], 2.0);
    let dig = w.digging(ANN, &edit, Tool::Shovel).unwrap();
    let cap = plateau_engine::workings::Workings::MOST_WORKED_RADIUS;
    let min_strokes = (edit.shape.volume_m3() / (4.18879 * cap * cap * cap)).ceil() as u32;
    assert_eq!(dig.with, big);
    assert!(dig.strokes >= min_strokes, "got {} strokes, expected at least {min_strokes}", dig.strokes);
    done(&mut w, ANN, Action::Remove { id: big });

    // A held assembled shovel checks and records grip wear on the shaft as well as blade wear.
    become_as(&mut w, ANN, DIGGER, PERSON);
    let feet = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
    let shaft = place(&mut w, ANN, "shovel-shaft", [feet[0], feet[1] + 0.02, feet[2] - 0.4], 1.0);
    let blade = place(&mut w, ANN, "shovel-blade", [feet[0] + 0.4, feet[1] + 0.02, feet[2] - 0.4], 1.0);
    let socket = w.workings_of(shaft).unwrap().sockets[0].id;
    let grip_id = w.workings_of(shaft).unwrap().grips[0].id;
    let grip_lasts = w.workings_of(shaft).unwrap().grips[0].lasts;
    done(&mut w, ANN, Action::Fit { id: blade, to: shaft, socket });
    done(&mut w, ANN, Action::Hold { id: shaft, hand: 7, grip: grip_id });
    let small = Edit::carve(Shape::Sphere { radius: 0.25 }, [feet[0], feet[1], feet[2] - 0.8], 0.0, None, PERSON);
    let dig = w.digging(ANN, &small, Tool::Shovel).unwrap();
    assert_eq!(dig.with, blade);
    assert_eq!(dig.grip, Some((shaft, grip_id)));
    if grip_lasts > 0 {
        // Wear the shaft's grip out and confirm digging is refused.
        let mut save = w.to_save();
        save.modules.clear();
        save.things.entry(shaft).or_default().worn.insert(grip_id, grip_lasts);
        let her = w.body_of(ANN).cloned().unwrap();
        let mut w = open(save);
        join(&mut w, ANN, her);
        let err = w.digging(ANN, &small, Tool::Shovel).unwrap_err();
        assert!(err.contains("left in it"), "{err}");
    }
}
