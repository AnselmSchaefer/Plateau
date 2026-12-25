//! I5: a river, a wheel in it, a bench the wheel turns, and wood brought to it by cart. None of the four
//! knows of the others.
mod ground;

use ground::*;
use plateau_engine::live::{Action, Outcome, World};
use plateau_engine::{Inputs, Tool, WorldSave};

const ANN: &str = "ann";
const PERSON: f32 = 1.7;
/// A river's course across the bare ground.
const COURSE: [[f32; 2]; 3] = [[8.0, 30.0], [30.0, 32.0], [56.0, 30.0]];

/// The bare ground with a river falling along it.
fn river() -> World {
    let mut save = WorldSave::new("Mill", 3, vec![]);
    save.tiles.push(plateau_engine::SavedTile { at: [0, 0], module: "areas/modules/ground.wasm".into(), seed: 3 });
    let mut w = open(save);
    let body = stand(&mut w, 30.0, 42.0, PERSON);
    join(&mut w, ANN, body);
    let laid = w.river_along("elements/modules/river.wasm", &COURSE, 3.0, 1.0).expect("a river runs there");
    done(&mut w, ANN, laid);
    w
}

/// Where the river's middle is at `x`, its bed there, and which way it runs across the ground.
fn stream(w: &mut World, x: f32) -> ([f32; 3], [f32; 2]) {
    let mut best = (f32::INFINITY, 0.0);
    for k in 0..80 {
        let z = 28.0 + 0.1 * k as f32;
        let y = w.ground_height(x, z).unwrap();
        if y < best.0 {
            best = (y, z);
        }
    }
    ([x, best.0, best.1], [1.0, 0.0])
}

/// A wheel in the stream at `x`, its axle across it, high enough that its blades dip and its axle does not.
fn wheel_at(w: &mut World, x: f32) -> u32 {
    let (bed, _) = stream(w, x);
    // Its stream runs along its z, and the river along x here.
    let yaw = std::f32::consts::FRAC_PI_2;
    for lift in 0..12 {
        let id = place_with(w, ANN, "water-wheel", [bed[0], bed[1] + 0.1 * lift as f32 - 0.2, bed[2]], yaw, 1.0, vec![]);
        if w.wheel_power(id) > 0.0 {
            return id;
        }
        done(w, ANN, Action::Undo);
    }
    panic!("no height turns the wheel");
}

/// A saw bench on the bank whose shaft meets the wheel's.
fn bench_by(w: &mut World, wheel: u32) -> u32 {
    let end = w.find(wheel).unwrap().transform().local_to_world_point([1.5, 1.0, 0.0]);
    for (dx, dz) in [(0.0f32, -3.0f32), (0.0, 3.0), (0.0, -4.0), (0.0, 4.0), (0.0, -5.0), (0.0, 5.0)] {
        let (x, z) = (end[0] + 1.5 + dx, end[2] + dz);
        let y = w.ground_height(x, z).unwrap();
        let id = place(w, ANN, "saw-bench", [x, y, z], 1.0);
        if w.workings_of(id).is_some() && act(w, ANN, Action::Couple { from: wheel, to: id, on: true }).is_done() {
            return id;
        }
        done(w, ANN, Action::Remove { id });
    }
    panic!("no place for the bench");
}

/// Wood of `kg` by what stands in the world, and what the bench wasted.
fn wood(w: &World, except: &[u32]) -> f32 {
    w.placed.iter().filter(|p| !except.contains(&p.id)).map(|p| w.weight_of(p.id)).sum()
}

#[test]
fn a_wheel_turns_in_a_river_and_stands_in_still_water_and_on_dry_land() {
    let mut w = river();
    let wheel = wheel_at(&mut w, 30.0);
    let watts = w.wheel_power(wheel);
    assert!((5.0..50_000.0).contains(&watts), "{watts} W");
    let y = w.ground_height(30.0, 50.0).unwrap();
    let dry = place(&mut w, ANN, "water-wheel", [30.0, y, 50.0], 1.0);
    assert_eq!(w.wheel_power(dry), 0.0);
    // The garden's pond stands level.
    let mut g = open(garden());
    let body = stand(&mut g, 32.0, 50.0, PERSON);
    join(&mut g, ANN, body);
    let pond_spot = (14..30)
        .flat_map(|ix| (36..48).map(move |iz| (ix as f32, iz as f32)))
        .find_map(|(x, z)| {
            let mut out = Vec::new();
            let pts: Vec<[f32; 3]> = (-20..=20).map(|k| [x, k as f32 * 0.05, z]).collect();
            plateau_engine::Region::sample(&mut g.region, &pts, PERSON, &mut out).ok()?;
            out.iter()
                .zip(&pts)
                .rev()
                .find(|(a, _)| a.material == plateau_engine::Material::Water && a.distance < 0.0)
                .map(|(_, p)| *p)
        })
        .expect("water in garden pond");
    let still = place(&mut g, ANN, "water-wheel", [pond_spot[0], pond_spot[1] + 0.5, pond_spot[2]], 1.0);
    assert_eq!(g.wheel_power(still), 0.0, "standing pond water turns no wheel");
    laws_hold(&mut g);
    laws_hold(&mut w);
}

#[test]
fn wood_comes_by_cart_and_leaves_in_lengths_and_every_gram_is_somewhere() {
    let mut w = river();
    let wheel = wheel_at(&mut w, 30.0);
    let bench = bench_by(&mut w, wheel);
    let bed = w.find(bench).unwrap().pos;

    // A log across a cart's bed, pushed a few steps: it goes with the cart by its weight alone.
    let from = [40.0, w.ground_height(40.0, 52.0).unwrap(), 52.0];
    let cart = place(&mut w, ANN, "cart", [from[0], from[1] + 0.05, from[2]], 1.0);
    let log = place(&mut w, ANN, "log", [from[0], from[1] + 0.75, from[2] - 0.1], 1.0);
    wait(&mut w, ANN, 120);
    assert!(w.graph.supports_of(log).contains(&plateau_engine::graph::Node::Element(cart)), "it lies on the cart");
    let handle = w.control_place(cart, 0).unwrap().at;
    walk_to(&mut w, ANN, handle[0], handle[2] + 0.5);
    let was = w.find(log).unwrap().pos;
    for _ in 0..90 {
        let mut body = w.body_of(ANN).cloned().unwrap();
        w.apply(plateau_engine::live::Actor { id: ANN, body: &mut body }, Action::Work { id: cart, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 60.0 });
        wait(&mut w, ANN, 1);
    }
    act(&mut w, ANN, Action::Leave);
    wait(&mut w, ANN, 60);
    let now = w.find(log).unwrap().pos;
    assert!(was[2] - now[2] > 0.4, "from {was:?} to {now:?}");
    laws_hold(&mut w);

    // Lifted from the cart into the bed. What is there before the bench cuts, in all.
    let near = w.find(cart).unwrap().pos;
    walk_to(&mut w, ANN, near[0] + 1.4, near[2]);
    done(&mut w, ANN, Action::Grab { id: log });
    let tools = [wheel, bench, cart];
    let kg = wood(&w, &tools);
    let into_bed = |w: &mut World, id: u32| {
        done(w, ANN, Action::Drop { pos: [bed[0], bed[1] + 0.72, bed[2]], rot: [0.0, 0.0, 0.0, 1.0] });
        assert!(w.find(id).is_some());
    };
    walk_to(&mut w, ANN, bed[0], bed[2] + 1.2);
    into_bed(&mut w, log);
    let mut seconds = 0;
    while w.thing(bench).cuts < 3 && seconds < 600 {
        wait(&mut w, ANN, 60);
        seconds += 1;
    }
    assert_eq!(w.thing(bench).cuts, 3, "a log of two metres, in half metres; the last is less than one and a half of them");
    wait(&mut w, ANN, 1200);
    assert_eq!(w.thing(bench).cuts, 3, "then there is nothing long enough");
    let pieces: Vec<u32> = w.placed.iter().filter(|p| p.module.ends_with("log.wasm")).map(|p| p.id).collect();
    assert_eq!(pieces.len(), 4);
    let waste = w.thing(bench).waste as f32 * 1e-6;
    let left = wood(&w, &tools);
    assert!(waste > 0.0 && (left + waste - kg).abs() < 0.01 * kg, "{left} kg and {waste} kg wasted, of {kg}");
    assert!(pieces.iter().all(|&id| w.owner_of(id) == Some(ANN)));
    laws_hold(&mut w);
    // The clock cut it, not she: her undo takes back what she did, never the log.
    let undone = act(&mut w, ANN, Action::Undo);
    assert!(!matches!(undone, Outcome::Denied(_)) && w.find(log).is_none(), "{undone:?}");
}

/// A bough sawn off a tree and hollowed is no log, and the bench has never heard of it. With the shaft
/// uncoupled it lies there whole.
#[test]
fn the_bench_cuts_what_it_never_heard_of_and_stands_without_power() {
    let mut w = river();
    let wheel = wheel_at(&mut w, 30.0);
    let bench = bench_by(&mut w, wheel);
    let bed = w.find(bench).unwrap().pos;
    let at = [bed[0] + 6.0, w.ground_height(bed[0] + 6.0, bed[2] + 6.0).unwrap(), bed[2] + 6.0];
    let tree = place(&mut w, ANN, "tree", at, 0.35);
    walk_to(&mut w, ANN, at[0] + 1.0, at[2]);
    let out = act(&mut w, ANN, Action::Cut { id: tree, hit: [at[0], at[1] + 0.3, at[2]], dir: [0.0, 0.0, 1.0], tool: Tool::Saw, material: None });
    let Outcome::Done(s) = out else { panic!("{out:?}") };
    let trunk = s.added[1];
    done(&mut w, ANN, Action::Couple { from: wheel, to: bench, on: false });
    done(&mut w, ANN, Action::Grab { id: trunk });
    walk_to(&mut w, ANN, bed[0], bed[2] + 1.2);
    // Laid along the bed.
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let long = w.physics_of(trunk).unwrap();
    let mid = 0.5 * (long.local_lo[1] + long.local_hi[1]) * 0.35;
    done(&mut w, ANN, Action::Drop { pos: [bed[0] + mid, bed[1] + 0.8, bed[2]], rot: [0.0, 0.0, half, half] });
    wait(&mut w, ANN, 1800);
    assert_eq!((w.thing(bench).cuts, w.find(trunk).is_some()), (0, true), "nothing turns it");
    done(&mut w, ANN, Action::Couple { from: wheel, to: bench, on: true });
    let mut seconds = 0;
    while w.thing(bench).cuts == 0 && seconds < 600 {
        wait(&mut w, ANN, 60);
        seconds += 1;
    }
    let at = w.find(trunk).map(|p| (p.pos, w.physics_of(trunk).unwrap()));
    assert!(w.thing(bench).cuts > 0 && w.find(trunk).is_none(), "{at:?}");
    // Halfway through, uncoupled: it stops, and what it had cut stays cut.
    done(&mut w, ANN, Action::Couple { from: wheel, to: bench, on: false });
    let cuts = w.thing(bench).cuts;
    wait(&mut w, ANN, 1200);
    assert_eq!(w.thing(bench).cuts, cuts);
    let mut again = reopened(&w);
    assert_eq!(again.thing(bench), w.thing(bench));
    laws_hold(&mut again);
}

/// Three made it, each asked for one thing and shown nothing but the shared guide (`make/ELEMENT_GUIDE.md`):
/// a birch, a timber wagon and a billet saw (`made/elements`, their writers' rounds beside them). Sawn down,
/// carted and cut into billets by a wheel in a river, which is a fourth's.
#[test]
fn what_three_made_apart_works_together() {
    let made = |name: &str| format!("made/elements/{name}/element.wasm");
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let mut w = river();
    let wheel = wheel_at(&mut w, 30.0);
    let shaft = w.find(wheel).unwrap().transform().local_to_world_point([1.5, 1.0, 0.0]);
    let saw = (0..60)
        .find_map(|k| {
            let (x, z) = (shaft[0] - 2.5 + 0.5 * (k % 6) as f32, shaft[2] + [-1.0, 1.0][k / 6 % 2] * (1.0 + 0.5 * (k / 12) as f32));
            let y = w.ground_height(x, z).unwrap();
            let id = place(&mut w, ANN, &made("billet-saw"), [x, y, z], 1.0);
            if act(&mut w, ANN, Action::Couple { from: wheel, to: id, on: true }).is_done() {
                return Some(id);
            }
            done(&mut w, ANN, Action::Remove { id });
            None
        })
        .expect("somewhere on the bank the wheel turns it");

    // Sawn off high up, then low down: a round timber as long as the wagon takes.
    let at = [40.0, w.ground_height(40.0, 50.0).unwrap(), 50.0];
    let birch = place(&mut w, ANN, &made("birch"), at, 1.0);
    walk_to(&mut w, ANN, at[0] + 0.8, at[2]);
    let sawn = |w: &mut World, id: u32, up: f32| {
        let out = act(w, ANN, Action::Cut { id, hit: [at[0], at[1] + up, at[2]], dir: [0.0, 0.0, 1.0], tool: Tool::Saw, material: None });
        let Outcome::Done(s) = out else { panic!("{out:?}") };
        s.added
    };
    let top = sawn(&mut w, birch, 2.1);
    let low = sawn(&mut w, top[0], 0.4);
    let timber = low[1];
    let p = w.physics_of(timber).unwrap();
    let (long, mid) = (p.local_hi[1] - p.local_lo[1], 0.5 * (p.local_hi[1] + p.local_lo[1]));
    assert!((1.5..1.9).contains(&long), "{long} m");

    // Along the wagon's bed, and pushed: it goes with it by its weight alone.
    let from = [44.0, w.ground_height(44.0, 52.0).unwrap(), 52.0];
    let wagon = place(&mut w, ANN, &made("timber-wagon"), [from[0], from[1] + 0.02, from[2]], 1.0);
    wait(&mut w, ANN, 60);
    done(&mut w, ANN, Action::Grab { id: timber });
    let bed = w.find(wagon).unwrap().pos;
    walk_to(&mut w, ANN, bed[0] + 1.2, bed[2]);
    done(&mut w, ANN, Action::Drop { pos: [bed[0], bed[1] + 0.75, bed[2] - mid], rot: [half, 0.0, 0.0, half] });
    wait(&mut w, ANN, 120);
    assert!(w.graph.supports_of(timber).contains(&plateau_engine::graph::Node::Element(wagon)), "it lies on the wagon");
    let (was, wagon_was) = (w.find(timber).unwrap().pos, w.find(wagon).unwrap().pos);
    // She walks behind it, a step at a time.
    for tick in 0..240 {
        if tick % 40 == 0 {
            act(&mut w, ANN, Action::Leave);
            let handle = w.control_place(wagon, 0).unwrap().at;
            walk_to(&mut w, ANN, handle[0], handle[2] + 0.4);
        }
        let mut body = w.body_of(ANN).cloned().unwrap();
        w.apply(plateau_engine::live::Actor { id: ANN, body: &mut body }, Action::Work { id: wagon, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 60.0 });
        wait(&mut w, ANN, 1);
    }
    act(&mut w, ANN, Action::Leave);
    wait(&mut w, ANN, 60);
    let (now, wagon_now) = (w.find(timber).unwrap().pos, w.find(wagon).unwrap().pos);
    assert!(wagon_was[2] - wagon_now[2] > 1.0, "the wagon went from {wagon_was:?} to {wagon_now:?}");
    assert!(((was[2] - now[2]) - (wagon_was[2] - wagon_now[2])).abs() < 0.3, "the timber from {was:?} to {now:?}");
    assert!(w.graph.supports_of(timber).contains(&plateau_engine::graph::Node::Element(wagon)));
    laws_hold(&mut w);

    // Into the saw's bed.
    walk_to(&mut w, ANN, wagon_now[0] + 1.3, wagon_now[2]);
    done(&mut w, ANN, Action::Grab { id: timber });
    let tools = [wheel, saw, wagon];
    let kg = wood(&w, &tools);
    let pieces = w.placed.len();
    let bed = w.find(saw).unwrap().pos;
    walk_to(&mut w, ANN, bed[0], bed[2] + 1.2);
    done(&mut w, ANN, Action::Drop { pos: [bed[0] + mid, bed[1] + 1.02, bed[2]], rot: [0.0, 0.0, half, half] });
    let until = |w: &mut World, cuts: u64| {
        for _ in 0..12_000 {
            if w.thing(saw).cuts >= cuts {
                break;
            }
            wait(w, ANN, 3);
        }
        w.thing(saw).cuts
    };
    assert_eq!(until(&mut w, 1), 1, "{:?} in {bed:?}", w.find(timber).map(|p| p.pos));
    // The wheel let go, it stands; coupled again, it goes on.
    done(&mut w, ANN, Action::Couple { from: wheel, to: saw, on: false });
    wait(&mut w, ANN, 1200);
    assert_eq!(w.thing(saw).cuts, 1);
    done(&mut w, ANN, Action::Couple { from: wheel, to: saw, on: true });
    assert_eq!(until(&mut w, 3), 3);
    wait(&mut w, ANN, 1200);
    let cuts = w.thing(saw).cuts;
    assert_eq!(w.placed.len(), pieces + cuts as usize, "each cut leaves one thing more");
    eprintln!("{cuts} cuts of {long} m, {kg} kg");
    let waste = w.thing(saw).waste as f32 * 1e-6;
    let left = wood(&w, &tools);
    assert!(waste > 0.0 && (left + waste - kg).abs() < 0.01 * kg, "{left} kg and {waste} kg wasted, of {kg}");
    laws_hold(&mut w);
    let mut again = reopened(&w);
    assert_eq!(again.sealed_save().unwrap().to_text(), w.sealed_save().unwrap().to_text());
    laws_hold(&mut again);
}

#[test]
fn milling_a_partially_burnt_log_conserves_mass() {
    let mut w = river();
    let wheel = wheel_at(&mut w, 30.0);
    let bench = bench_by(&mut w, wheel);
    let bed = w.find(bench).unwrap().pos;
    let log = place(&mut w, ANN, "log", [bed[0], bed[1] + 0.72, bed[2]], 1.0);
    // Mark the log half burnt, reopen, then let the mill cut it.
    let mut save = w.to_save();
    save.modules.clear();
    save.things.entry(log).or_default().burnt = 500_000;
    let her = w.body_of(ANN).cloned().unwrap();
    let mut w = open(save);
    join(&mut w, ANN, her);
    let before = w.weight_of(log);
    assert!(before < w.physics_of(log).unwrap().world_mass_kg * 0.6, "burnt log weighs less");
    for _ in 0..400 {
        if w.thing(bench).cuts > 0 {
            break;
        }
        wait(&mut w, ANN, 30);
    }
    assert!(w.thing(bench).cuts > 0, "bench cut the burnt log");
    let waste = w.thing(bench).waste as f32 * 1e-6;
    let left = wood(&w, &[wheel, bench]);
    assert!(
        (left + waste - before).abs() < 0.02 * before,
        "pieces ({left} kg) + waste ({waste} kg) must match burnt input ({before} kg)"
    );
    laws_hold(&mut w);
}
