//! I5: what things do with each other. A river turns a wheel and the wheel a saw bench; a fire dries and
//! lights what lies by it; flowers seed flowers; and a digger holds a shovel, whose blade comes off.
use super::*;

pub(super) const ABOUT: [f32; 3] = [30.0, 0.2, 40.0];
const COURSE: [[f32; 2]; 3] = [[8.0, 30.0], [30.0, 32.0], [56.0, 30.0]];

fn ground_at(rec: &mut Rec, x: f32, z: f32) -> [f32; 3] {
    [x, rec.world().ground_height(x, z).unwrap(), z]
}

/// The river's middle at `x`, on its bed.
fn stream(rec: &mut Rec, x: f32) -> [f32; 3] {
    (0..80).map(|k| ground_at(rec, x, 28.0 + 0.1 * k as f32)).min_by(|a, b| a[1].total_cmp(&b[1])).unwrap()
}

fn wait(rec: &mut Rec, ticks: u32) {
    for _ in 0..ticks / plateau_engine::live::MOST_TICKS {
        rec.session.tick(plateau_engine::live::MOST_TICKS);
    }
    rec.tick(1);
}

pub(super) fn record(log: &Path) -> WorldSave {
    let mut start = WorldSave::new("Works", 3, vec![]);
    start.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/ground.wasm".into(), seed: 3 });
    start.rules.set_area(AreaPolicy::owned([0, 0], "ann").with_role("builder", plateau_engine::rules::RolePolicy::builder(), &["bea", "cal"]));
    start.rules.seeding = Some(1);
    let mut rec = Rec::new(&start, log, [[30.0, 4.0, 42.0], [38.0, 4.0, 46.0], [22.0, 4.0, 44.0]]);
    let laid = rec.world().river_along("elements/modules/river.wasm", &COURSE, 3.0, 1.0).unwrap();
    rec.done(0, laid);

    // The wheel in the stream, the bench on the bank with its shaft on the wheel's, a log in its bed.
    let bed = stream(&mut rec, 30.0);
    let wheel = (0..12)
        .find_map(|k| {
            let id = rec.done(0, place("water-wheel", [bed[0], bed[1] + 0.1 * k as f32 - 0.2, bed[2]], FRAC_PI_2))[0];
            if rec.world().wheel_power(id) > 0.0 {
                return Some(id);
            }
            rec.done(0, Action::Undo);
            None
        })
        .expect("a height that turns it");
    let end = rec.world().find(wheel).unwrap().transform().local_to_world_point([1.5, 1.0, 0.0]);
    let bench = [-3.0f32, 3.0, -4.0, 4.0, -5.0, 5.0]
        .into_iter()
        .find_map(|dz| {
            let at = ground_at(&mut rec, end[0] + 1.5, end[2] + dz);
            let id = rec.done(0, place("saw-bench", at, 0.0))[0];
            if rec.act(0, Action::Couple { from: wheel, to: id, on: true }).is_done() {
                return Some(id);
            }
            rec.done(0, Action::Remove { id });
            None
        })
        .expect("a place for the bench");
    let b = rec.world().find(bench).unwrap().pos;
    rec.done(0, place("log", [b[0], b[1] + 0.72, b[2]], 0.0));

    // Cal's fire, a log by it; and flowers by the river.
    let hearth = ground_at(&mut rec, 22.0, 41.0);
    rec.done(2, place("campfire", hearth, 0.0));
    let dry = rec.done(2, place("log", [hearth[0] + 0.8, hearth[1] + 0.02, hearth[2]], FRAC_PI_2))[0];
    for (x, z) in [(26.0, 34.0), (27.2, 34.3), (24.0, 34.6)] {
        let at = ground_at(&mut rec, x, z);
        rec.done(2, place("wildflower", at, 0.0));
    }

    // Bea, a digger, puts a shovel together, holds it, digs until its blade is dull, and takes that off.
    rec.done(1, Action::Become { module: "characters/modules/digger.wasm".into(), params: vec![PERSON], seed: None });
    let feet = rec.bodies[1].feet.map(|c| c as f32);
    let shaft = rec.done(1, place("shovel-shaft", [feet[0], feet[1] + 0.02, feet[2] - 0.3], 0.0))[0];
    let blade = rec.done(1, place("shovel-blade", [feet[0] + 0.4, feet[1] + 0.02, feet[2] - 0.3], 0.0))[0];
    rec.tick(4);
    let socket = rec.world().workings_of(shaft).unwrap().sockets[0].id;
    let grip = rec.world().workings_of(shaft).unwrap().grips[0].id;
    rec.done(1, Action::Fit { id: blade, to: shaft, socket });
    rec.done(1, Action::Hold { id: shaft, hand: 7, grip });
    let stroke = rec.world().workings_of(blade).unwrap().strokes[0].id;
    for k in 0..6 {
        let aim = {
            let at = [feet[0] - 0.5 + 0.2 * k as f32, 0.0, feet[2] - 0.8];
            let y = rec.world().ground_height(at[0], at[2]).unwrap();
            let eye = rec.bodies[1].eye();
            [at[0] - eye[0] as f32, y - eye[1] as f32, at[2] - eye[2] as f32]
        };
        rec.done(1, Action::Use { id: blade, stroke, aim });
        rec.tick(12);
    }
    rec.done(1, Action::Unfit { id: blade });

    // And the clock does the rest.
    // (Eighty seconds: the log takes fire after a minute, and by then flowers have seeded flowers.)
    wait(&mut rec, 5000);
    let w = rec.world();
    assert!(w.thing(bench).cuts > 0, "the bench cut");
    assert!(w.find(dry).is_none_or(|_| w.thing(dry).burning || w.thing(dry).burnt > 0), "the log by the fire burnt");
    let born = w.placed.iter().filter(|p| w.life(p.id).and_then(|l| l.family.as_ref()).is_some_and(|f| f.generation > 0)).count();
    assert!(born > 0, "a flower was born");
    rec.finish();
    start
}
