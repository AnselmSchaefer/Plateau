//! What a player built is drawn from as far off as it is plainly to be seen (`docs/HAND_FINDINGS.md`,
//! G57): however thin, and wherever it lies on the grid of a chunk's corners (`lost`).
use std::sync::Arc;

use plateau_engine::chunk::{self, Key, Making};
use plateau_engine::compose::{Composed, ComposedLog};
use plateau_engine::edit::{Edit, EditLog, Edited, Shape};
use plateau_engine::lost::Finer;
use plateau_engine::rings::finest;
use plateau_engine::{Answer, Description, Material, Region, Result, SIZES};

/// Level ground at y = 0, asked exactly.
struct Lawn;
impl Region for Lawn {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
        out.clear();
        out.extend(points.iter().map(|p| Answer::new(p[1], Material::Grass)));
        Ok(())
    }
    fn describe(&mut self) -> Result<Description> {
        unreachable!("not asked")
    }
}

type Box3 = ([f32; 3], [f32; 3]);

fn stroke(add: bool, (lo, hi): Box3) -> Edit {
    let shape = Shape::Box { half: [0, 1, 2].map(|a| 0.5 * (hi[a] - lo[a])), round: 0.0 };
    let at = [0, 1, 2].map(|a| 0.5 * (hi[a] + lo[a]));
    if add { Edit::add(shape, at, 0.0, Material::Stone, SIZES[1].1) } else { Edit::carve(shape, at, 0.0, None, SIZES[1].1) }
}

/// The corners of what the chunks of `level` draw within `within`, in the world.
fn drawn(edits: &[Edit], level: i32, (lo, hi): Box3, finer: bool) -> Vec<[f32; 3]> {
    let mut area = Edited::new(Lawn, Arc::new(EditLog::from_edits(edits.to_vec()).unwrap()));
    let side = Key::new(level, [0; 3]).side() as f32;
    let [a, b] = [lo, hi].map(|p| p.map(|c| (c / side).floor() as i32));
    let mut out = Vec::new();
    for x in a[0]..=b[0] {
        for y in a[1]..=b[1] {
            for z in a[2]..=b[2] {
                let key = Key::new(level, [x, y, z]);
                let making = Making { shade: Some(finest(SIZES[1].1)), finer, simplify: false, ..Making::default() };
                let Some(mesh) = chunk::make_with(&mut area, key, making).unwrap().mesh else { continue };
                let o = key.origin().map(|c| c as f32);
                // Skirts, collars and lids aside: only what is part of a triangle there.
                out.extend(mesh.positions.iter().map(|p| [0, 1, 2].map(|k| o[k] + p[k])).filter(|p| (0..3).all(|k| lo[k] <= p[k] && p[k] <= hi[k])));
            }
        }
    }
    out
}

/// How much of `of` along its axis `a` the points `seen` span.
fn spans(seen: &[[f32; 3]], (lo, hi): Box3, a: usize) -> f32 {
    let (l, h) = seen.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), p| (l.min(p[a]), h.max(p[a])));
    if seen.is_empty() { 0.0 } else { (h - l) / (hi[a] - lo[a]) }
}

fn numbers(mut x: u32) -> impl FnMut() -> f32 {
    move || {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        x as f32 / u32::MAX as f32
    }
}

/// Beams, slabs and posts in the air, and slits and niches in the ground, of many sizes, at many
/// places on the grid: at every level where one is two fifths of a cell thick or more (some three to
/// seven pixels), it is there, at its length, and never a mere blade or needle of itself.
#[test]
fn what_was_built_is_there_at_every_distance_it_is_plainly_to_be_seen_from() {
    let mut next = numbers(0x2545_f491);
    let (mut asked, mut lost_before) = (0, 0);
    for level in -4..=0 {
        let cell = Key::new(level, [0; 3]).voxel() as f32;
        for share in [0.42, 0.55, 0.8, 1.1, 1.7] {
            let thin = share * cell;
            let long = 5.0 * cell;
            for shape in [[long, thin, long], [long, thin, thin], [thin, long, thin], [thin, long, long]] {
                for add in [true, false] {
                    let from = [next(), next(), next()].map(|r| (20.0 + r) * cell);
                    let lo = [from[0], if add { from[1] } else { -from[1] - shape[1] }, from[2]];
                    let of = (lo, [0, 1, 2].map(|a| lo[a] + shape[a]));
                    let about = (lo.map(|c| c - 0.3 * thin), [0, 1, 2].map(|a| of.1[a] + 0.3 * thin));
                    let edits = [stroke(add, of)];
                    let seen = drawn(&edits, level, about, true);
                    asked += 1;
                    lost_before += usize::from(drawn(&edits, level, about, false).is_empty());
                    for a in 0..3 {
                        let s = spans(&seen, of, a);
                        // A fifth of a cell, or all of itself but a third.
                        let least = if shape[a] == thin { 0.6f32.min(0.2 / share) } else { 0.6 };
                        assert!(s > least, "level {level}: {} of {shape:?} at {lo:?} (cells of {cell}) spans {s} of itself along {a}, {} corners", if add { "a beam" } else { "a slit" }, seen.len());
                    }
                }
            }
        }
    }
    println!("{lost_before} of {asked} were not there in a level's own cells");
    assert!(lost_before > asked / 6, "{lost_before} of {asked}: nothing is tried here");
}

/// The wall left between two rooms that were dug is no stroke's own: it is there all the same.
#[test]
fn the_wall_left_between_two_rooms_is_there() {
    let mut next = numbers(77);
    for level in -3..=0 {
        let cell = Key::new(level, [0; 3]).voxel() as f32;
        for share in [0.42, 0.55, 0.75] {
            let thin = share * cell;
            let from = [next(), next(), next()].map(|r| (20.0 + r) * cell);
            let long = 6.0 * cell;
            let room = |x: f32| ([x, -from[1] - long, from[2]], [x + long, -from[1], from[2] + long]);
            let (a, b) = (room(from[0]), room(from[0] + long + thin));
            let wall = ([a.1[0], a.0[1] + cell, a.0[2] + cell], [b.0[0], a.1[1] - cell, a.1[2] - cell]);
            let about = ([wall.0[0] - 0.2 * thin, wall.0[1], wall.0[2]], [wall.1[0] + 0.2 * thin, wall.1[1], wall.1[2]]);
            let seen = drawn(&[stroke(false, a), stroke(false, b)], level, about, true);
            for (k, least) in [(0, 0.6), (1, 0.6), (2, 0.6)] {
                let s = spans(&seen, wall, k);
                assert!(s > least, "level {level}: a wall {thin} thick (cells of {cell}) spans {s} of itself along {k}");
            }
        }
    }
}

/// What a chunk is made of is kept: a stroke at one end of a row of thin things makes only those it
/// reaches again, and the chunk is what it would be made afresh.
#[test]
fn a_stroke_beside_thin_things_makes_only_what_it_reaches_again() {
    let viewer = finest(SIZES[1].1);
    let key = Key::new(-2, [2, 0, 2]);
    let o = key.origin().map(|c| c as f32);
    // Slats a hand thick, all across the chunk.
    let mut edits: Vec<Edit> = (0..10).map(|k| 0.41 + 0.77 * k as f32).map(|x| stroke(true, ([o[0] + x, 0.3, o[2] + 0.4], [o[0] + x + 0.12, 1.2, o[2] + 7.5]))).collect();
    let composed = |edits: &[Edit], revision: u64| ComposedLog::new(Arc::new(EditLog::from_edits_with_revision(edits.to_vec(), revision).unwrap()), vec![], revision);
    let made = |log: &ComposedLog, finer: Option<&Finer>| chunk::make_scattered(&mut Composed::new(Lawn, Arc::new(log.clone())), key, viewer, &Default::default(), Some(log), finer).unwrap();
    let finer = Finer::default();
    let log = composed(&edits, 1);
    finer.changed(1, &|_, _| true);
    let first = made(&log, Some(&finer));
    assert_eq!(first.mesh, made(&log, None).mesh);
    assert!(made(&log, Some(&finer)).samples * 10 < first.samples, "nothing was kept");
    // A small block by the first of them.
    let block = stroke(true, ([o[0] + 0.7, 0.0, o[2] + 0.6], [o[0] + 1.0, 0.4, o[2] + 0.9]));
    edits.push(block);
    let log = composed(&edits, 2);
    finer.changed(2, &|key, viewer| block.affects_chunk(key, viewer));
    let (again, afresh) = (made(&log, Some(&finer)), made(&log, None));
    assert_eq!(again.mesh, afresh.mesh);
    assert_ne!(again.mesh, first.mesh);
    println!("{} points asked again, {} afresh", again.samples, afresh.samples);
    assert!(again.samples * 2 < afresh.samples, "{} points asked again, {} afresh", again.samples, afresh.samples);
    // One who has the world as it was neither takes what is new nor leaves what is old.
    assert_eq!(made(&composed(&edits[..10], 1), Some(&finer)).mesh, first.mesh);
    assert_eq!(made(&log, Some(&finer)).mesh, afresh.mesh);
}

/// What a level draws well enough is made in its own cells, and costs no more: a block, a step, a
/// floor of many blocks side by side, a hole.
#[test]
fn what_reaches_a_corner_is_not_made_finer() {
    let cell = Key::new(-2, [0; 3]).voxel() as f32;
    let at = [20.3 * cell, 0.0, 20.4 * cell];
    let block = |dx: f32, dy: f32, w: f32, h: f32| ([at[0] + dx * cell, dy * cell, at[2]], [at[0] + (dx + w) * cell, (dy + h) * cell, at[2] + 4.0 * cell]);
    let cases: [(&str, Vec<Edit>); 4] = [
        ("a block", vec![stroke(true, block(0.0, -1.0, 3.3, 3.7))]),
        ("a step", vec![stroke(true, block(0.0, -2.0, 6.0, 2.3))]),
        ("a floor", (0..6).map(|k| stroke(true, block(1.37 * k as f32, -1.0, 1.37, 1.6))).collect()),
        ("a hole", vec![stroke(false, block(0.0, -4.0, 3.2, 5.0))]),
    ];
    for (what, edits) in cases {
        let key = Key::new(-2, [0, 0, 0]);
        let made = |finer: bool| chunk::make_with(&mut Edited::new(Lawn, Arc::new(EditLog::from_edits(edits.clone()).unwrap())), key, Making { finer, ..Making::default() }).unwrap();
        let (with, without) = (made(true), made(false));
        assert_eq!(with.mesh, without.mesh, "{what}");
        assert!(with.samples < without.samples * 5 / 4, "{what}: {} points asked, {} without looking", with.samples, without.samples);
    }
}
