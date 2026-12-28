//! The garden's surface in chunks (POC_PLAN.md, step 2): the coarse pass changes nothing but how
//! much is asked, neighbours meet without a seam, the triangles face out of the solid, and the
//! chunks a viewer wants fill the space about them once, with no gaps, at every size.

mod played;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use plateau_engine::chunk::{self, CELLS, Key, Making, Mesh};
use plateau_engine::edit::{Edit, EditLog, Edited, Shape};
use plateau_engine::rings::{self, COARSEST, Rings, finest, shown, wanted};
use plateau_engine::{Answer, Description, Material, Region, SIZES, WIDTH};

const SEED: u64 = 7;

/// The chunk at level `level` holding the point `at`.
fn holding(at: [f64; 3], level: i32) -> Key {
    let side = 2f64.powi(level) * CELLS as f64;
    Key::new(level, at.map(|c| (c / side).floor() as i32))
}

/// Chunks where the garden has something to mesh, at each size's finest level and coarser: the
/// crack, the bench's seat, a lily pad's pond, the gate, the lawn.
fn chunks() -> Vec<Key> {
    let mut keys = Vec::new();
    for at in [[53.7, 0.05, 30.0], [40.0, 4.5, 18.0], [22.0, -0.3, 36.0], [32.0, 1.2, 54.0], [30.0, 0.0, 30.0]] {
        for level in [-11, -10, -6, -4, -1, 0] {
            keys.push(holding(at, level));
        }
    }
    keys
}

fn made(key: Key, making: Making) -> (Option<Mesh>, usize) {
    let made = chunk::make_with(&mut played::area("garden", SEED), key, making).unwrap();
    (made.mesh, made.samples)
}

#[test]
fn the_coarse_pass_makes_the_same_surface_asking_far_less() {
    let plain = Making { coarse: false, skirts: false, shading: false, shade: None, simplify: false, finer: false };
    let (mut all, mut fewer, mut meshes) = (0, 0, 0);
    for key in chunks() {
        let (a, n) = made(key, plain);
        let (b, m) = made(key, Making { coarse: true, ..plain });
        assert_eq!(a, b, "{key:?}: the coarse pass changed the surface");
        all += n;
        fewer += m;
        meshes += a.is_some() as usize;
    }
    assert!(meshes >= 20, "only {meshes} of the chunks have a surface");
    assert!(fewer * 2 < all, "the coarse pass asked {fewer} points of {all}");
}

/// A mesh's edges that only one triangle has, as their ends' places in the area, to a micrometre.
fn open_edges(key: Key, mesh: &Mesh) -> Vec<([i64; 3], [i64; 3])> {
    let o = key.origin();
    let place = |v: u32| -> [i64; 3] { [0, 1, 2].map(|a| ((o[a] + mesh.positions[v as usize][a] as f64) * 1e6).round() as i64) };
    let mut count: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (pa, pb) = (place(a), place(b));
            *count.entry((pa.min(pb), pa.max(pb))).or_default() += 1;
        }
    }
    let mut edges: Vec<_> = count.into_iter().filter(|(_, n)| *n == 1).map(|(e, _)| e).collect();
    edges.sort();
    edges
}

#[test]
fn neighbouring_chunks_of_a_level_meet_without_a_seam() {
    let plain = Making { skirts: false, shading: false, ..Making::default() };
    let mut checked = 0;
    for key in chunks() {
        for axis in 0..3 {
            let mut next = key;
            next.at[axis] += 1;
            let (Some(a), _) = made(key, plain) else { continue };
            let (Some(b), _) = made(next, plain) else { continue };
            // Where the two meet: within a cell of their shared face, away from its edges (where
            // the mesh ends because the chunks do, along the other axes).
            let (o, v, side) = (next.origin(), key.voxel(), key.side());
            let near = |e: &([i64; 3], [i64; 3])| {
                [e.0, e.1].iter().all(|p| {
                    (0..3).all(|a| {
                        let c = p[a] as f64 * 1e-6;
                        if a == axis { (c - o[a]).abs() < v * 1.5 } else { c > o[a] + 1.5 * v && c < o[a] + side - 1.5 * v }
                    })
                })
            };
            let (ea, eb): (Vec<_>, Vec<_>) = (open_edges(key, &a).into_iter().filter(near).collect(), open_edges(next, &b).into_iter().filter(near).collect());
            // The same edges, but for a micrometre or so: each chunk keeps its vertices in 32-bit
            // floats from its own corner.
            let close = |p: [i64; 3], q: [i64; 3]| (0..3).all(|a| (p[a] - q[a]).abs() <= 4);
            assert_eq!(ea.len(), eb.len(), "{key:?} and the next along axis {axis} end at different edges");
            for e in &ea {
                assert!(
                    eb.iter().any(|f| (close(e.0, f.0) && close(e.1, f.1)) || (close(e.0, f.1) && close(e.1, f.0))),
                    "{key:?} ends at {e:?}, and the next along axis {axis} does not"
                );
            }
            checked += ea.len();
        }
    }
    assert!(checked > 500, "only {checked} edges where chunks meet");
}

#[test]
fn the_triangles_face_out_of_the_solid() {
    // Not at the coarsest levels, where the wall is thinner than a voxel and its two faces meet.
    for key in chunks().into_iter().filter(|k| k.level <= -2) {
        let (Some(mesh), _) = made(key, Making { skirts: false, ..Making::default() }) else { continue };
        let mut agree = 0;
        for t in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
            let (u, v) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| c[i] - a[i]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let g = mesh.normals[t[0] as usize];
            agree += (n[0] * g[0] + n[1] * g[1] + n[2] * g[2] > 0.0) as usize;
        }
        let triangles = mesh.indices.len() / 3;
        assert!(agree * 100 >= triangles * 97, "{key:?}: {agree} of {triangles} triangles face along the gradient");
    }
}

#[test]
fn skirts_hang_from_every_open_edge_and_hollows_are_darker() {
    let key = holding([53.7, 0.05, 30.0], -6);
    let (Some(bare), _) = made(key, Making { skirts: false, ..Making::default() }) else { panic!("no surface at the crack") };
    let (Some(skirted), _) = made(key, Making::default()) else { panic!() };
    let open = open_edges(key, &bare).len();
    assert!(skirted.indices.len() >= bare.indices.len() + open * 6, "skirts and collar missing");
    // The wall's foot, where it meets the ground, is darker than the open lawn.
    let (Some(lawn), _) = made(holding([30.0, 0.0, 30.0], -4), Making::default()) else { panic!("no lawn") };
    let mean = |m: &Mesh| m.open.iter().sum::<f32>() / m.open.len() as f32;
    assert!(mean(&lawn) > 0.9, "the lawn is {} open", mean(&lawn));
    assert!(bare.open.iter().any(|&o| o < 0.6), "nothing at the wall's foot is in shade");
}

#[test]
fn skirts_do_not_come_out_of_what_is_thinner_than_they_are_deep() {
    // The bench (80 cm thick), in voxels of half a metre and a metre: a skirt two
    // voxels deep hung from one face stood out of the other, up to a metre, and showed as dark lines
    // from afar (played by hand, 2026-11-29); hung only as deep as the chunk's own corners told, a
    // fifth of a metre, and a line still showed. What is hung or recessed into the solid stays in
    // it, to within a tenth of a voxel.
    let mut checked = 0;
    for level in [-1, 0] {
        let mut keys = HashSet::new();
        for at in [[35.0, 4.5, 16.4], [40.0, 7.5, 16.4], [45.0, 4.5, 18.0], [40.0, 4.5, 20.0], [40.0, 4.5, 15.5]] {
            keys.insert(holding(at, level));
        }
        for key in keys {
            let (Some(bare), _) = made(key, Making { skirts: false, ..Making::default() }) else { continue };
            let (Some(skirted), _) = made(key, Making::default()) else { panic!() };
            // What is not on the surface: the skirts' lower ends and the collar, recessed.
            let surface: HashSet<[u32; 3]> = bare.positions.iter().map(|p| p.map(f32::to_bits)).collect();
            let o = key.origin();
            let lowered: Vec<[f32; 3]> = skirted
                .positions
                .iter()
                .filter(|p| !surface.contains(&p.map(f32::to_bits)))
                .map(|p| [0, 1, 2].map(|a| (o[a] + p[a] as f64) as f32))
                // The bench's planks, legs and backrest, above where its legs meet the lawn.
                .filter(|p| (33.5..46.5).contains(&p[0]) && (1.0..8.5).contains(&p[1]) && (15.5..20.5).contains(&p[2]))
                .collect();
            let mut out = Vec::new();
            played::area("garden", SEED).sample(&lowered, key.size(), &mut out).unwrap();
            let voxel = key.voxel() as f32;
            for (p, a) in lowered.iter().zip(&out) {
                assert!(a.distance < 0.1 * voxel, "{key:?}: a skirt or collar stands {} out of the solid at {p:?}", a.distance);
            }
            checked += lowered.len();
        }
    }
    assert!(checked > 300, "only {checked} skirt and collar corners");
}


#[test]
fn the_empty_sky_is_asked_once() {
    let key = holding([30.0, 40.0, 30.0], -4);
    let (mesh, samples) = made(key, Making::default());
    assert!(mesh.is_none());
    assert_eq!(samples, 1);
}

/// Numbers from 0 to 1, the same every time (xorshift).
fn numbers(seed: u32) -> impl FnMut() -> f64 {
    let mut s = seed | 1;
    move || {
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        s as f64 / u32::MAX as f64
    }
}

/// That `keys`, wanted by a viewer at `eye`, `size` tall, hold every point between `lo` and `hi`
/// over the area once (`n` points, half of them near the eye), the finest about the eye.
fn fill_once(keys: &[Key], eye: [f64; 3], size: f32, (lo, hi): ([f64; 3], [f64; 3]), n: usize) {
    assert_eq!(keys[0].level, finest(size));
    assert!(keys.iter().all(|k| k.level >= keys[0].level && k.level <= COARSEST));
    let holds = |k: &Key, p: &[f64; 3]| (0..3).all(|a| (k.origin()[a]..k.origin()[a] + k.side()).contains(&p[a]));
    assert!(keys.iter().any(|k| k.level == finest(size) && holds(k, &eye)), "the eye at {eye:?} is not in a finest chunk");
    let mut next = numbers(0x2545_f491);
    for k in 0..n {
        let p: [f64; 3] = if k % 2 == 0 {
            [0, 1, 2].map(|a| (eye[a] + (next() * 2.0 - 1.0) * size as f64 * 4.0).clamp(lo[a], hi[a] - 1e-9))
        } else {
            [0, 1, 2].map(|a| lo[a] + next() * (hi[a] - lo[a]))
        };
        if p[0] < 0.0 || p[2] < 0.0 || p[0] >= WIDTH as f64 || p[2] >= WIDTH as f64 {
            continue;
        }
        let holders = keys.iter().filter(|k| holds(k, &p)).count();
        assert_eq!(holders, 1, "{p:?} is in {holders} chunks for a viewer {size} m tall at {eye:?}");
    }
}

#[test]
fn the_chunks_a_viewer_wants_fill_the_space_about_them_once() {
    let eyes = [[32.0, 1.6, 60.0], [53.65, 0.06, 30.0], [40.0, 13.0, 23.0], [0.3, 0.0, 63.9], [12.0, 30.0, 5.0]];
    for (_, size) in SIZES.iter().chain(&[(SIZES[0].0, 0.2), (SIZES[0].0, 5.0)]) {
        for eye in eyes {
            let mut rings = Rings::default();
            let keys = rings.wanted(eye, *size);
            fill_once(&keys, eye, *size, rings.reach().unwrap(), 20_000);
        }
    }
    // A tiny person sees eleven levels (-11..=-1); a person four (-4..=-1).
    assert_eq!(rings::finest(0.017), -11);
    assert_eq!(rings::finest(1.7), -4);
}

#[test]
fn blocks_lag_behind_a_walker_and_still_fill_the_space_once() {
    for (_, size) in SIZES {
        let mut rings = Rings::default();
        let mut next = numbers(7);
        let mut eye = [53.6, 0.5 * size as f64, 30.0];
        // Chunks wanted anew, a step: what the lag is there to save (a block let go of makes nothing).
        let (mut anew, mut anew_without_lag, mut before, mut before_without_lag) = (0, 0, HashSet::new(), HashSet::new());
        // To and fro about where it started, and drifting, a tenth of a height a step.
        for step in 0..400 {
            let way = if step % 40 < 20 { 1.0 } else { -1.0 };
            for a in [0, 2] {
                eye[a] = (eye[a] + (way * 0.7 + next() - 0.5) * 0.1 * size as f64).clamp(1.0, WIDTH as f64 - 1.0);
            }
            let keys = rings.wanted(eye, size);
            fill_once(&keys, eye, size, rings.reach().unwrap(), 400);
            let keys: HashSet<Key> = keys.into_iter().collect();
            let plain: HashSet<Key> = wanted(eye, size).into_iter().collect();
            if step > 0 {
                anew += keys.difference(&before).count();
                anew_without_lag += plain.difference(&before_without_lag).count();
            }
            (before, before_without_lag) = (keys, plain);
        }
        println!("a {size} m viewer: {anew} chunks wanted anew lagging, {anew_without_lag} not");
        if anew_without_lag > 0 {
            assert!(anew * 3 < anew_without_lag * 2, "a {size} m viewer wanted {anew} chunks anew lagging, {anew_without_lag} not");
        }
    }
    for (_, size) in SIZES {
        let mut rings = Rings::default();
        let mut eye = [32.0, 0.9 * size as f64, 40.0];
        for step in 0..24 {
            let angle = step as f64 * 0.6;
            let look = [angle.cos(), angle.sin()];
            eye[0] = (eye[0] + look[0] * 0.35 * size as f64).clamp(1.0, WIDTH as f64 - 1.0);
            eye[2] = (eye[2] + look[1] * 0.35 * size as f64).clamp(1.0, WIDTH as f64 - 1.0);
            let keys = rings.wanted(eye, size);
            fill_once(&keys, eye, size, rings.reach().unwrap(), 800);
        }
    }
}

/// That no chunk shown overlaps another: none is shown twice, or within another shown.
fn no_overlaps(shown: &[Key]) {
    let set: HashSet<Key> = shown.iter().copied().collect();
    assert_eq!(set.len(), shown.len(), "a chunk is shown twice");
    for k in shown {
        let mut p = *k;
        while p.level < COARSEST {
            p = p.parent();
            assert!(!set.contains(&p), "{k:?} is shown within {p:?}, also shown");
        }
    }
}

#[test]
fn what_is_shown_never_overlaps_and_stands_in_for_what_is_not_made() {
    for (_, size) in SIZES {
        let eye = [53.6, 0.5 * size as f64, 30.0];
        let mut rings = Rings::default();
        let old = rings.wanted(eye, size);
        // All made: all shown, as wanted.
        let (all, holes) = shown(&old, &|_| true);
        assert_eq!((all.len(), holes), (old.len(), 0));
        // Nothing made: nothing shown, every wanted chunk a hole.
        let (none, holes) = shown(&old, &|_| false);
        assert_eq!((none.len(), holes), (0, old.len()));
        // Some made at random: no overlaps, and only made chunks.
        let mut next = numbers(3);
        let made: HashSet<Key> = old.iter().flat_map(|k| [*k, k.parent()]).filter(|_| next() < 0.6).collect();
        let (some, _) = shown(&old, &|k| made.contains(&k));
        no_overlaps(&some);
        assert!(some.iter().all(|k| made.contains(k)));
        // A few steps on, with only the old view made: the new view is all stood in for.
        let mut eye = eye;
        let made: HashSet<Key> = old.iter().copied().collect();
        for _ in 0..6 {
            eye[0] += 0.3 * size as f64;
            let new = rings.wanted(eye, size);
            let (stand_ins, holes) = shown(&new, &|k| made.contains(&k));
            no_overlaps(&stand_ins);
            assert_eq!(holes, 0, "a {size} m viewer walking to {eye:?} with only the old view made sees holes");
        }
        // Grown, with only the smaller view made: the finer chunks stand in for the coarser.
        let grown = Rings::default().wanted(eye, size * 4.0);
        let (finer, _) = shown(&grown, &|k| made.contains(&k));
        no_overlaps(&finer);
        assert!(finer.iter().any(|k| k.level < finest(size * 4.0)), "nothing finer stands in for a viewer grown");
    }
}

/// The tiny in the cave: a person's world, and every larger, has wall where they stand, so the
/// coarser levels would be drawn as solid all about the eye, and the cave's far walls and roof
/// facing away. So the levels coarser than the last that sees the eye in the open are asked for
/// that one's viewer; in the open nothing changes. Found walking the table of step 5, in the
/// village under its bowl.
#[test]
fn in_a_hollow_only_the_small_see_the_coarser_levels_are_asked_for_a_viewer_who_sees_it() {
    let mut area = played::area("garden", SEED);
    let floor = area.describe().unwrap().places.iter().find(|p| p.name.contains("cave")).unwrap().at[1] as f64;
    let tiny = SIZES[0].1;
    let cave = [54.0, floor + 0.015, 30.15];
    let open = rings::open(&mut area, cave, tiny).unwrap();
    assert!(open < finest(SIZES[1].1), "in the cave the coarser levels are asked for a person ({open})");
    assert!(open > finest(tiny), "the tiny's own level and some above it see the cave ({open})");
    // In the open, nothing is capped: on the lawn, at every size.
    for (_, size) in SIZES {
        assert_eq!(rings::open(&mut area, [32.0, 0.9 * size as f64, 50.0], size).unwrap(), COARSEST, "a {size} m viewer on the lawn");
    }
    // The chunks wanted still fill the space once, and stand in for one another as before.
    let mut rings = Rings::default();
    let keys = rings.wanted_open(cave, tiny, open);
    fill_once(&keys, cave, tiny, rings.reach().unwrap(), 20_000);
    assert!(keys.iter().all(|k| k.asked == k.level.min(open)));
    let (all, holes) = shown(&keys, &|_| true);
    assert_eq!((all.len(), holes), (keys.len(), 0));
    let mut next = numbers(5);
    let made: HashSet<Key> = keys.iter().flat_map(|k| [*k, k.parent().capped(open)]).filter(|_| next() < 0.6).collect();
    let (some, _) = shown(&keys, &|k| made.contains(&k));
    no_overlaps(&some);
    assert!(some.iter().all(|k| made.contains(k)));
    // And the cave's roof is there in a coarse chunk over it, asked so, and not asked as before.
    let over = [54.0, floor + 0.3, 30.15];
    let level = finest(SIZES[1].1);
    let surface_near = |key: Key| {
        let mesh = chunk::make(&mut played::area("garden", SEED), key).unwrap().mesh;
        let o = key.origin();
        mesh.is_some_and(|m| m.positions.iter().any(|p| ((o[0] + p[0] as f64 - 54.0).powi(2) + (o[2] + p[2] as f64 - 30.15).powi(2)).sqrt() < 0.05 && o[1] + (p[1] as f64) < floor + 0.3))
    };
    let key = holding(over, level);
    assert!(!surface_near(key), "a person's chunk has no cave in it");
    assert!(surface_near(key.capped(open)), "asked for a viewer who sees the cave, it has");
}

/// A rough vertical wall right on `x = 37.0` — a plane where a fine level (`-8`) meets a coarser
/// one (`-6`) when a tiny viewer approaches it — must have no holes through the wall, while a
/// 2.2 cm cleft in it stays open when approached closely. Found walking `headland-sketched`.
#[test]
fn a_rough_wall_grazing_a_level_boundary_has_no_holes() {
    use plateau_sdk::{Answer, Area, Borders, Description, Material, Point, View, cuboid, detail, point};

    struct GrazingWall;
    impl Area for GrazingWall {
        fn new(_: u64) -> Self {
            GrazingWall
        }
        fn describe(&self) -> Description {
            Description { name: "Grazing".into(), places: Vec::new(), borders: Borders::of_ground(|_, _| 0.5) }
        }
        fn sample(&self, p: Point, view: &View) -> Answer {
            let rough = detail(p, view, 0.04, 0.04, 0x53);
            let wall = (p.x - 37.0 + rough) * 0.5;
            let cleft = cuboid(p - point(36.9, 0.53, 26.8), point(0.2, 0.03, 0.011));
            let d = if view.sees(0.06) > 0.0 { wall.max(-cleft) } else { wall };
            Answer::new(d.min((p.y - 0.5) * 0.7), Material::Stone)
        }
    }

    let mut area = played::Native(Box::new(GrazingWall));
    let cast = |area: &mut dyn Region, eye: [f64; 3], ys: &[f64], zs: &[f64]| -> usize {
        let mut rings = Rings::default();
        let keys = rings.wanted(eye, SIZES[0].1);
        let mut tris = Vec::new();
        for k in keys {
            let (o, s) = (k.origin(), k.side());
            if o[0] >= 37.1 || o[0] + s <= 36.9 || o[1] >= 0.9 || o[1] + s <= 0.5 || o[2] >= 27.0 || o[2] + s <= 26.6 {
                continue;
            }
            if let Some(m) = chunk::make(area, k).unwrap().mesh {
                let pt = |idx: u32| {
                    let p = m.positions[idx as usize];
                    [o[0] + p[0] as f64, o[1] + p[1] as f64, o[2] + p[2] as f64]
                };
                for t in m.indices.as_chunks::<3>().0 {
                    tris.push((pt(t[0]), pt(t[1]), pt(t[2])));
                }
            }
        }
        let mut missed = 0;
        for &y in ys {
            for &z in zs {
                let hit = tris.iter().any(|(a, b, c)| {
                    let (v0y, v0z) = (b[1] - a[1], b[2] - a[2]);
                    let (v1y, v1z) = (c[1] - a[1], c[2] - a[2]);
                    let (py, pz) = (y - a[1], z - a[2]);
                    let det = v0y * v1z - v0z * v1y;
                    if det.abs() < 1e-12 {
                        return false;
                    }
                    let u = (py * v1z - pz * v1y) / det;
                    let v = (v0y * pz - v0z * py) / det;
                    if u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6 {
                        let x = a[0] + u * (b[0] - a[0]) + v * (c[0] - a[0]);
                        (36.95..=37.10).contains(&x)
                    } else {
                        false
                    }
                });
                if !hit {
                    missed += 1;
                }
            }
        }
        missed
    };

    // Standing 26.6 cm from the wall (where level -8 meets level -6 on x = 37.0): zero holes above the cleft.
    let ys: Vec<f64> = (0..30).map(|i| 0.58 + i as f64 * 0.01).collect();
    let zs: Vec<f64> = (0..30).map(|i| 26.65 + i as f64 * 0.01).collect();
    let holes = cast(&mut area, [37.266, 0.515, 26.798], &ys, &zs);
    assert_eq!(holes, 0, "{holes} rays went through holes in the wall at x = 37.0");

    // Standing 3 cm in front of the cleft: the cleft itself stays open (rays pass straight through).
    let cleft_ys = [0.515, 0.525, 0.535, 0.545];
    let cleft_zs = [26.795, 26.800, 26.805];
    let open_rays = cast(&mut area, [37.03, 0.515, 26.80], &cleft_ys, &cleft_zs);
    assert_eq!(open_rays, cleft_ys.len() * cleft_zs.len(), "the cleft was plugged by the collar");
}

/// A crack in a rock only the small see, and a room behind it: the tiny before it, whose eye every
/// viewer sees in the open, sees the crack as far as the voxels are fine enough for it, then stone,
/// never through the rock. The coarser levels have neither crack nor room, and drew nothing where
/// the finer ended: the sky showed in the grotto of `pond-sketched` (played by hand, 2026-12-11).
#[test]
fn a_hollow_the_coarser_levels_do_not_have_is_closed_where_the_finer_end() {
    use plateau_sdk::{Answer, Area, Borders, Description, Material, Point, View, cuboid, point};

    const FRONT: f32 = 40.0;
    struct CrackedRock;
    impl Area for CrackedRock {
        fn new(_: u64) -> Self {
            CrackedRock
        }
        fn describe(&self) -> Description {
            Description { name: "Cracked".into(), places: Vec::new(), borders: Borders::of_ground(|_, _| 0.5) }
        }
        fn sample(&self, p: Point, view: &View) -> Answer {
            let rock = cuboid(p - point(32.0, 1.0, FRONT - 4.0), point(6.0, 3.0, 4.0));
            let solid = rock.min(p.y - 0.5);
            let crack = cuboid(p - point(32.0, 0.6, FRONT - 0.5), point(0.01, 0.1, 0.52));
            let room = cuboid(p - point(32.0, 0.6, FRONT - 1.4), point(0.4, 0.1, 0.5));
            let seen = view.sees(0.06);
            let cracked = solid.max(-crack.min(room));
            Answer::new(solid + (cracked - solid) * seen, Material::Stone)
        }
    }

    let mut area = played::Native(Box::new(CrackedRock));
    let tiny = SIZES[0].1;
    let viewer = finest(tiny);
    for out in [0.3, 0.1, 0.02] {
        let eye = [32.0, 0.5 + 0.9 * tiny as f64, FRONT as f64 + out];
        let open = rings::open(&mut area, eye, tiny).unwrap();
        assert_eq!(open, COARSEST, "{out} m before the rock every viewer sees the eye in the open");
        let keys = Rings::default().wanted_open(eye, tiny, open);
        // The triangles of the rock and all about it, facing as they are drawn.
        let mut tris = Vec::new();
        for k in keys {
            let (o, s) = (k.origin(), k.side());
            if o[0] >= 33.0 || o[0] + s <= 31.0 || o[1] >= 1.0 || o[1] + s <= 0.4 || o[2] >= FRONT as f64 || o[2] + s <= FRONT as f64 - 2.5 {
                continue;
            }
            if let Some(m) = chunk::make_for(&mut area, k, viewer).unwrap().mesh {
                let at = |i: u32| [0, 1, 2].map(|a| o[a] + m.positions[i as usize][a] as f64);
                tris.extend(m.indices.as_chunks::<3>().0.iter().map(|t| t.map(at)));
            }
        }
        // Rays north through the crack, over its whole height.
        let mut through = Vec::new();
        for x in -6..=6 {
            for y in 0..40 {
                let aim = [32.0 + x as f64 * 0.0011, 0.503 + y as f64 * 0.0047, FRONT as f64];
                let d = [0, 1, 2].map(|a| aim[a] - eye[a]);
                // The triangles facing the eye that the ray meets: on the inner side of all edges.
                let hit = tris.iter().any(|t| {
                    let e = t.map(|p| [0, 1, 2].map(|a| p[a] - eye[a]));
                    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                    let side = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| cross(a, b)[k] * d[k]).sum::<f64>();
                    e.iter().any(|p| p[2] < 0.0) && side(e[0], e[1]) <= 1e-12 && side(e[1], e[2]) <= 1e-12 && side(e[2], e[0]) <= 1e-12
                });
                if !hit {
                    through.push(aim);
                }
            }
        }
        assert!(through.is_empty(), "{out} m before the rock {} rays of 520 go through it: {:?}", through.len(), &through[..through.len().min(4)]);
    }
}

#[test]
fn every_level_a_viewer_sees_is_shaded_alike() {
    // The shading of a chunk's vertices was a share of each level's own viewer, asked from the
    // vertex: under the garden wall's coping a person saw 0.84 on voxels of 3 cm and 1.0 on 25 cm,
    // its face 1.0 and 0.65, and the band moved with the line between levels (played by hand,
    // 2026-11-29). Shaded for one viewer, from the surface, every level agrees.
    let person = plateau_engine::rings::finest(1.7);
    let spots: [([f64; 3], [f32; 3]); 4] = [
        ([53.7, 1.2, 30.0], [-1.0, 0.0, 0.0]), // the wall's face
        ([53.7, 2.3, 30.0], [-1.0, 0.0, 0.0]), // under its coping
        ([53.2, 0.0, 30.0], [0.0, 1.0, 0.0]),  // the lawn at its foot
        ([44.0, 0.0, 30.0], [0.0, 1.0, 0.0]),  // the open lawn
    ];
    for (p, n) in spots {
        let mut by_level = Vec::new();
        for level in -5..=-1 {
            let key = holding(p, level);
            // Not simplified: its vertices are asked where they are.
            let making = Making { shade: Some(person), simplify: false, ..Making::default() };
            let mesh = chunk::make_with(&mut played::area("garden", SEED), key, making).unwrap().mesh.unwrap();
            let o = key.origin();
            let near = 0.15 + 0.6 * key.voxel();
            let open: Vec<f32> = (0..mesh.positions.len())
                .filter(|&i| {
                    let q = mesh.positions[i];
                    let d = (0..3).map(|a| (o[a] + q[a] as f64 - p[a]).powi(2)).sum::<f64>().sqrt();
                    let m = mesh.normals[i];
                    d < near && m[0] * n[0] + m[1] * n[1] + m[2] * n[2] > 0.7
                })
                .map(|i| mesh.open[i])
                .collect();
            assert!(!open.is_empty(), "level {level} has no surface at {p:?}");
            by_level.push(open.iter().sum::<f32>() / open.len() as f32);
        }
        let (lo, hi) = by_level.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(hi - lo <= 0.1, "at {p:?} the levels shade {by_level:?}");
    }
}

/// How far `p` is from the triangle `t`.
fn to_triangle(p: [f32; 3], t: [[f32; 3]; 3]) -> f32 {
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let segment = |a: [f32; 3], b: [f32; 3]| {
        let (ab, ap) = (sub(b, a), sub(p, a));
        let t = (dot(ap, ab) / dot(ab, ab).max(1e-20)).clamp(0.0, 1.0);
        let q = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
        dot(sub(p, q), sub(p, q)).sqrt()
    };
    let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
    let inside = (0..3).all(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])), n) >= 0.0);
    if inside && dot(n, n) > 1e-20 {
        dot(sub(p, t[0]), n).abs() / dot(n, n).sqrt()
    } else {
        segment(t[0], t[1]).min(segment(t[1], t[2])).min(segment(t[2], t[0]))
    }
}

#[test]
fn flat_stretches_are_drawn_with_fewer_triangles_and_the_surface_stays() {
    // WORLD_PLAN.md, phase J: the tiny drew 1.3 million triangles, most of them flat lawn. Chunks
    // still meet exactly (`neighbouring_chunks_of_a_level_meet_without_a_seam` makes them so).
    // The lawn's height at (38, 50), asked of the area.
    let (mut lo, mut hi) = (-1.0f32, 1.0f32);
    let mut area = played::area("garden", SEED);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        let mut out = Vec::new();
        area.sample(&[[38.0, mid, 50.0]], 0.017, &mut out).unwrap();
        if out[0].distance < 0.0 { lo = mid } else { hi = mid }
    }
    let ground = 0.5 * (lo + hi) as f64;
    let (mut all, mut fewer) = (0, 0);
    for (at, level) in [([38.0, ground, 50.0], -11), ([38.0, ground, 50.0], -6), ([38.0, ground, 50.0], -4), ([53.7, 1.2, 30.0], -6), ([53.7, 1.2, 30.0], -4)] {
        let key = holding(at, level);
        let bare = Making { skirts: false, ..Making::default() };
        let (Some(plain), _) = made(key, Making { simplify: false, ..bare }) else { panic!("nothing at {at:?}") };
        let (Some(simple), _) = made(key, bare) else { panic!() };
        all += plain.indices.len() / 3;
        fewer += simple.indices.len() / 3;
        // Every vertex of the full surface (a sample of them) lies on the simplified one, to a
        // twentieth of a voxel.
        let v = key.voxel() as f32;
        let tris: Vec<[[f32; 3]; 3]> = simple.indices.as_chunks::<3>().0.iter().map(|t| t.map(|k| simple.positions[k as usize])).collect();
        let mut used: Vec<u32> = plain.indices.clone();
        used.sort_unstable();
        used.dedup();
        for &k in used.iter().step_by((used.len() / 150).max(1)) {
            let p = plain.positions[k as usize];
            let d = tris.iter().map(|&t| to_triangle(p, t)).fold(f32::MAX, f32::min);
            assert!(d < 0.05 * v, "level {level}: a vertex of the full surface is {d} from the simplified one");
        }
    }
    println!("{all} triangles drawn as {fewer}");
    assert!(fewer * 10 <= all * 7, "lawn and wall drawn with {fewer} triangles of {all}");
}

/// Bottom-up ring nesting guarantees at least one full chunk of each coarser level surrounds every
/// horizontal side of its finer block, so adjacent horizontal chunks never jump by 4× (e.g. 6.25 cm
/// directly to 25 cm voxels).
#[test]
fn horizontal_rings_never_jump_more_than_one_level() {
    for (_, size) in SIZES {
        let mut rings = Rings::default();
        // Walk across the garden including the south-wall approach where top-down lag used to pin
        // level -4 flush against level -3's low edge (jumping straight from -4 to -2 at x = 24).
        let path: [[f64; 3]; 5] = [
            [36.0, 1.65, 57.5],
            [33.5, 1.65, 57.5],
            [31.343, 1.65, 57.552],
            [56.0, 1.61, 56.0],
            [24.37, 0.5, 36.82],
        ];
        for eye in path {
            let keys = rings.wanted(eye, size);
            let holder = |p: [f64; 3]| -> Option<i32> {
                keys.iter()
                    .find(|k| (0..3).all(|a| p[a] >= k.origin()[a] && p[a] < k.origin()[a] + k.side()))
                    .map(|k| k.level)
            };
            for k in &keys {
                let o = k.origin();
                let s = k.side();
                let mid_y = o[1] + 0.5 * s;
                let eps = 1e-4;
                for probe in [
                    [o[0] - eps, mid_y, o[2] + 0.5 * s],
                    [o[0] + s + eps, mid_y, o[2] + 0.5 * s],
                    [o[0] + 0.5 * s, mid_y, o[2] - eps],
                    [o[0] + 0.5 * s, mid_y, o[2] + s + eps],
                ] {
                    if let Some(adj) = holder(probe) {
                        assert!(
                            (adj - k.level).abs() <= 1,
                            "at {eye:?} (size {size}): {k:?} abuts level {adj} at {probe:?}"
                        );
                    }
                }
            }
        }
    }
}

/// Swaying to and fro about a line where every level's grid has one (x = 32, the garden's middle)
/// swaps no more than the finest blocks, and only what is nearest: the coarser blocks, each with one
/// place only about the one within, all moved with the finest's, and a tiny swaying 6 mm there
/// swapped 540 chunks each way, up to voxels of half a metre (review of PR 25). And a viewer put
/// down elsewhere has the blocks of one who was always there.
#[test]
fn swaying_about_a_line_of_every_grid_swaps_no_coarse_chunks() {
    for size in [SIZES[0].1, 0.17, SIZES[1].1] {
        let finest = finest(size);
        let step = 2.0 * 2f64.powi(finest) * CELLS as f64;
        for line in [32.0, 24.0, 31.75, 40.0] {
            for (offset, sway, most, above) in (-20..=20).flat_map(|k| [(0.2, 54, 1), (0.4, 162, 3)].map(|(s, most, above)| (k as f64 * 0.125 * step, s * step, most, above))) {
                let eye = |side: f64| [line + offset + side * sway, 0.95 * size as f64, 40.3];
                let mut rings = Rings::default();
                for side in [-1.0, 1.0] {
                    rings.wanted(eye(side), size);
                }
                let a: HashSet<Key> = rings.wanted(eye(-1.0), size).into_iter().collect();
                assert!(rings.would_change(eye(1.0), size) == (rings.clone().wanted(eye(1.0), size).into_iter().collect::<HashSet<_>>() != a));
                let b: HashSet<Key> = rings.wanted(eye(1.0), size).into_iter().collect();
                let swapped: Vec<&Key> = b.difference(&a).collect();
                let coarsest = swapped.iter().map(|k| k.level).max().unwrap_or(finest);
                rings.wanted([eye(0.0)[0] - 9.0, eye(0.0)[1], 22.0], size);
                // Of the levels whose blocks there and here are apart (8 chunks of 1 m).
                let near = |keys: Vec<Key>| keys.into_iter().filter(|k| k.level <= -5).collect::<HashSet<_>>();
                assert_eq!(near(rings.wanted(eye(0.0), size)), near(wanted(eye(0.0), size)), "put down at x = {}", line + offset);
                assert!(swapped.len() <= most && coarsest <= finest + above, "a {size} m viewer swaying {sway} m about x = {} swaps {} chunks, up to level {coarsest}", line + offset, swapped.len());
            }
        }
    }
}

/// The ground under a thin slab is darkened, however thin, whatever of it the shading's reach comes
/// out beyond; and as dark drawn by each of the levels a person sees near by. A second probe, meant
/// to tell an area's short distances from a surface, passed through a 10 cm slab 30 cm up and left
/// the ground beneath wholly lit (review of PR 25).
#[test]
fn the_ground_under_a_thin_slab_is_darkened() {
    let person = finest(SIZES[1].1);
    for (under, thick) in [(0.2, 0.06), (0.3, 0.1), (0.4, 0.04), (0.4, 0.3)] {
        let slab = Edit::add(Shape::Box { half: [1.5, thick * 0.5, 1.5], round: 0.0 }, [10.0, 0.01 + under + thick * 0.5, 10.0], 0.0, Material::Wood, 1.7);
        let mut area = Edited::new(Level(0.01), Arc::new(EditLog::from_edits(vec![slab]).unwrap()));
        let key = holding([10.0, 0.01, 10.0], person);
        let mesh = chunk::make_with(&mut area, key, Making { shade: Some(person), skirts: false, simplify: false, ..Making::default() }).unwrap().mesh.unwrap();
        let o = key.origin();
        let beneath: Vec<f32> = (0..mesh.positions.len())
            .filter(|&i| {
                let p = [0, 1, 2].map(|a| o[a] + mesh.positions[i][a] as f64);
                mesh.normals[i][1] > 0.95 && (p[1] - 0.01).abs() < 0.02 && (p[0] - 10.0).abs() < 0.5 && (p[2] - 10.0).abs() < 0.5
            })
            .map(|i| mesh.open[i])
            .collect();
        let most = beneath.iter().copied().fold(0.0, f32::max);
        assert!(!beneath.is_empty() && most < 0.8, "{} points of the ground {under} m under a {thick} m slab, the lightest {most}", beneath.len());
    }
}

/// Level ground at a height, asked exactly.
struct Level(f32);
impl Region for Level {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> plateau_engine::Result<()> {
        out.clear();
        out.extend(points.iter().map(|p| Answer::new(p[1] - self.0, Material::Grass)));
        Ok(())
    }
    fn describe(&mut self) -> plateau_engine::Result<Description> {
        unreachable!("not asked")
    }
}

/// No chunk an edit changes is left as it was: where `affects_chunk` says it cannot reach one, the
/// chunk made again is the same, however near the edit and at every level a viewer sees. What a
/// chunk's shading asks was farther than the edits it was made again for (review of PR 25).
#[test]
fn a_chunk_an_edit_is_said_not_to_reach_is_drawn_the_same() {
    let mut spared = 0;
    for viewer in [finest(SIZES[0].1), finest(SIZES[1].1)] {
        for level in viewer..=viewer + 4 {
            // Ground a tenth of a chunk's side under its top, so what is above is near.
            let key = Key::new(level, [5, 0, 5]);
            let (o, side, voxel) = (key.origin().map(|c| c as f32), key.side() as f32, key.voxel() as f32);
            let ground = o[1] + side - 1.3 * voxel;
            let making = Making { shade: Some(viewer), ..Making::default() };
            let middle = [o[0] + 0.5 * side, ground, o[2] + 0.5 * side];
            let lip = Edit::add(Shape::Box { half: [4.0 * voxel, 0.4 * voxel, 4.0 * voxel], round: 0.0 }, [middle[0], ground + 5.0 * voxel, middle[2]], 0.0, Material::Wood, 1.7);
            for before in [vec![], vec![lip]] {
                let made = |edits: Vec<Edit>| chunk::make_with(&mut Edited::new(Level(ground), Arc::new(EditLog::from_edits(edits).unwrap())), key, making).unwrap().mesh;
                let was = made(before.clone());
                for away in (1..=40).map(|k| k as f32 * 0.5 * voxel) {
                    let half = [side, voxel, side];
                    let above = [middle[0], o[1] + side + away + voxel, middle[2]];
                    let beside = [o[0] + side + away + voxel, ground, middle[2]];
                    for edit in [
                        Edit::add(Shape::Box { half, round: 0.0 }, above, 0.0, Material::Stone, 1.7),
                        Edit::add(Shape::Box { half: [voxel, side, side], round: 0.0 }, beside, 0.0, Material::Stone, 1.7),
                        Edit::carve(Shape::Box { half: [voxel, side, side], round: 0.0 }, beside, 0.0, None, 1.7),
                    ] {
                        if edit.affects_chunk(key, viewer) {
                            continue;
                        }
                        spared += 1;
                        let mut after = before.clone();
                        after.push(edit);
                        assert!(made(after) == was, "level {level} for a viewer of level {viewer}: {edit:?}, {} voxels off, changed it unsaid", away / voxel);
                    }
                }
            }
        }
    }
    assert!(spared > 200, "{spared} edits spared a chunk");
}

/// Across levels -4 (6.25 cm) through -1 (50 cm), QEF sharp-feature placement, edge root-finding,
/// and sub-cell step detection preserve both the garden wall's 12 cm coping overhang and its
/// dark sun-facing underside normal so the coping shadow never disappears at a LOD boundary.
#[test]
fn coarse_wall_preserves_coping_overhang_and_underside_shadow_normal() {
    let sun = [0.48f32, 0.70, 0.53];
    let sun_len = (sun[0] * sun[0] + sun[1] * sun[1] + sun[2] * sun[2]).sqrt();
    let sun = sun.map(|c| c / sun_len);
    let person = finest(1.7);
    for level in -4..=-1 {
        let key = holding([24.0, 2.4, 54.3], level);
        let making = Making { shade: Some(person), skirts: false, simplify: false, ..Making::default() };
        let mesh = chunk::make_with(&mut played::area("garden", SEED), key, making).unwrap().mesh.expect("wall surface");
        let o = key.origin();
        let mut max_z = f64::NEG_INFINITY;
        let mut min_ndotl = f32::INFINITY;
        for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
            let wx = o[0] + p[0] as f64;
            let wy = o[1] + p[1] as f64;
            let wz = o[2] + p[2] as f64;
            if (20.0..28.0).contains(&wx) && (54.2..54.5).contains(&wz) {
                if (2.35..2.65).contains(&wy) {
                    max_z = max_z.max(wz);
                }
                if (2.15..2.48).contains(&wy) && n[2] >= 0.0 {
                    let ndotl = n[0] * sun[0] + n[1] * sun[1] + n[2] * sun[2];
                    min_ndotl = min_ndotl.min(ndotl);
                }
            }
        }
        assert!(max_z >= 54.39, "level {level}: coping overhang collapsed (max_z = {max_z:.4})");
        assert!(min_ndotl <= 0.05, "level {level}: coping underside shadow normal lost (min_ndotl = {min_ndotl:.3})");
    }
}

/// Owned chunk geometry is clipped flush to `[0, side]^3` so adjacent chunks of different LOD
/// levels meet directly on the shared boundary plane instead of leaving a `0.25 * voxel` recessed
/// trench or overlapping strip.
#[test]
fn clipped_chunk_geometry_stays_within_and_reaches_exact_bounds() {
    for level in [-4, -3, -2, -1] {
        let key = holding([24.0, 1.2, 54.3], level);
        let making = Making { skirts: false, simplify: false, ..Making::default() };
        let mesh = chunk::make_with(&mut played::area("garden", SEED), key, making).unwrap().mesh.expect("wall surface");
        let side = key.side() as f32;
        let eps = 1e-4 * key.voxel() as f32;
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        for p in &mesh.positions {
            for a in 0..3 {
                assert!(p[a] >= -eps && p[a] <= side + eps, "level {level}: vertex {p:?} outside [0, {side}]");
            }
            min_x = min_x.min(p[0]);
            max_x = max_x.max(p[0]);
        }
        assert!(min_x <= eps, "level {level}: wall mesh does not reach low face x=0 (min_x = {min_x})");
        assert!(max_x >= side - eps, "level {level}: wall mesh does not reach high face x={side} (max_x = {max_x})");
    }
}

/// For a tiny viewer too, every level's flat wall face is shaded alike: conservative SDF
/// bounding shells (`if coarse > 0.1 { coarse - 0.05 }`) must not darken one LOD band (such as
/// level -3 at `reach = 0.125 m`) relative to its neighbours.
#[test]
fn tiny_flat_wall_shaded_alike_across_levels() {
    let tiny = finest(0.017);
    let p = [50.0, 1.8, 54.3];
    let n = [0.0f32, 0.0, 1.0];
    let mut by_level = Vec::new();
    for level in -4..=-1 {
        let key = holding(p, level);
        let making = Making { shade: Some(tiny), skirts: false, simplify: false, ..Making::default() };
        let mesh = chunk::make_with(&mut played::area("garden", SEED), key, making).unwrap().mesh.unwrap();
        let o = key.origin();
        let near = 0.2 + 0.8 * key.voxel();
        let open: Vec<f32> = (0..mesh.positions.len())
            .filter(|&i| {
                let q = mesh.positions[i];
                let d = (0..3).map(|a| (o[a] + q[a] as f64 - p[a]).powi(2)).sum::<f64>().sqrt();
                let m = mesh.normals[i];
                d < near && m[0] * n[0] + m[1] * n[1] + m[2] * n[2] > 0.85
            })
            .map(|i| mesh.open[i])
            .collect();
        assert!(!open.is_empty(), "level {level} has no wall vertices near {p:?}");
        let mean = open.iter().sum::<f32>() / open.len() as f32;
        assert!(mean >= 0.95, "level {level} flat wall falsely darkened to open={mean:.3}");
        by_level.push(mean);
    }
    let (lo, hi) = by_level.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(hi - lo <= 0.05, "tiny flat wall levels disagree: {by_level:?}");
}

/// Coarse wall chunks (levels -2 and -1) expand the sub-cell coping step into sharp 2-vertex
/// geometry with vertical wall normals up to `y = 2.38`, crisp `[0, -1, 0]` underside normals, and
/// zero cross-axis normal leakage even right on clipped chunk boundaries (`z = 24`, `z = 16`).
#[test]
fn coarse_coping_step_geometry_has_no_normal_smear_or_boundary_dots() {
    let tiny = finest(0.017);
    for (key, z_bound) in [(Key::new(-2, [1, 0, 2]), 24.0), (Key::new(-1, [0, 0, 0]), 16.0)] {
        let making = Making { shade: Some(tiny), skirts: false, simplify: false, ..Making::default() };
        let mesh = chunk::make_with(&mut played::area("garden", SEED), key, making).unwrap().mesh.unwrap();
        let o = key.origin();
        let mut saw_underside = false;
        let mut saw_vertical_wall_top = false;
        for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
            let wx = o[0] + p[0] as f64;
            let wy = o[1] + p[1] as f64;
            let wz = o[2] + p[2] as f64;
            if !(10.25..10.45).contains(&wx) || !(z_bound - 2.0..=z_bound + 0.01).contains(&wz) {
                continue;
            }
            // Straight N-S west wall must not have spurious Z normal leakage from 90° edges.
            if (1.5..2.57).contains(&wy) {
                assert!(n[2].abs() < 0.08, "{key:?} wp=[{wx:.3},{wy:.3},{wz:.3}] has cross-axis normal leakage n={n:?}");
            }
            // Wall face below the coping must stay strictly vertical (no 63 cm downward smear).
            if (1.5..2.35).contains(&wy) && wx < 10.33 {
                assert!(n[1].abs() < 0.1, "{key:?} wp=[{wx:.3},{wy:.3},{wz:.3}] smeared downward normal n={n:?}");
            }
            if (2.36..2.40).contains(&wy) && n[1] < -0.95 {
                saw_underside = true;
            }
            if (2.36..2.40).contains(&wy) && wx < 10.33 && n[0] > 0.95 && n[1].abs() < 0.1 {
                saw_vertical_wall_top = true;
            }
        }
        assert!(saw_underside, "{key:?}: missing sharp downward underside vertices at y≈2.38");
        assert!(saw_vertical_wall_top, "{key:?}: missing vertical wall top vertices at y≈2.38");
    }
}

/// Moss at the foot of the garden's east wall (`foot + 0.35 m` high) keeps its area and height
/// across coarse LOD levels `-4` through `-1`: sub-voxel material-boundary refinement stops moss
/// patches from collapsing by 45% at level `-2` and bloating at level `-1` as the player walks past.
#[test]
fn moss_at_wall_keeps_area_and_height_across_levels() {
    let mut area = played::area("garden", SEED);
    let person = finest(1.7);
    let mut areas = Vec::new();
    for level in -4..=-1 {
        let side = 2f64.powi(level) * CELLS as f64;
        let c0 = [53.4, -0.2, 24.0].map(|c: f64| (c / side).floor() as i32);
        let c1 = [54.0, 0.8, 36.0].map(|c: f64| (c / side).floor() as i32);
        let making = Making { shade: Some(person), skirts: false, simplify: true, ..Making::default() };
        let mut moss_area = 0.0f64;
        let mut moss_max_y = f64::NEG_INFINITY;
        for x in c0[0]..=c1[0] {
            for y in c0[1]..=c1[1] {
                for z in c0[2]..=c1[2] {
                    let k = Key::new(level, [x, y, z]);
                    let Some(m) = chunk::make_with(&mut area, k, making).unwrap().mesh else { continue };
                    let o = k.origin();
                    for tri in m.indices.as_chunks::<3>().0 {
                        let p = tri.map(|i| {
                            let v = m.positions[i as usize];
                            [o[0] + v[0] as f64, o[1] + v[1] as f64, o[2] + v[2] as f64]
                        });
                        let mid = [0, 1, 2].map(|a| (p[0][a] + p[1][a] + p[2][a]) / 3.0);
                        if !(53.5..53.85).contains(&mid[0]) || !(-0.1..0.65).contains(&mid[1]) || !(24.0..36.0).contains(&mid[2]) {
                            continue;
                        }
                        let u = [0, 1, 2].map(|a| p[1][a] - p[0][a]);
                        let w = [0, 1, 2].map(|a| p[2][a] - p[0][a]);
                        let cx = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
                        let tri_area = 0.5 * (cx[0] * cx[0] + cx[1] * cx[1] + cx[2] * cx[2]).sqrt();
                        if tri_area <= 1e-12 || cx[0] / (2.0 * tri_area) > -0.5 {
                            continue;
                        }
                        let mc = tri.iter().filter(|&&i| m.materials[i as usize] == Material::Moss).count();
                        if mc > 0 {
                            moss_area += tri_area * (mc as f64 / 3.0);
                            for &i in tri {
                                if m.materials[i as usize] == Material::Moss {
                                    moss_max_y = moss_max_y.max(o[1] + m.positions[i as usize][1] as f64);
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(moss_max_y >= 0.27, "level {level}: moss height collapsed to {moss_max_y:.3} m");
        areas.push((level, moss_area));
    }
    let ref_area = areas[0].1;
    for &(level, a) in &areas[1..] {
        let ratio = (a - ref_area).abs() / ref_area;
        assert!(ratio <= 0.12, "level {level}: moss area {a:.3} m² diverges {:.1}% from level -4 ({ref_area:.3} m²)", ratio * 100.0);
    }
}

/// Straight walls (linear cells) and rounded corners (non-linear QEF cells) converge onto the
/// exact SDF zero-set across levels `-4` through `-1`: flat walls no longer shift 1.5 cm outward
/// across slope discontinuities and rounded corners no longer bulge 5 cm outward on 50 cm voxels.
#[test]
fn flat_wall_and_rounded_corner_stay_on_surface_across_levels() {
    let mut area = played::area("garden", SEED);
    let person = finest(1.7);
    for level in -4..=-1 {
        let making = Making { shade: Some(person), skirts: false, simplify: false, ..Making::default() };
        // Straight east wall face at x = 53.70, y ~ 1.2, z ~ 30.0.
        let k_wall = holding([53.7, 1.2, 30.0], level);
        let m_wall = chunk::make_with(&mut area, k_wall, making).unwrap().mesh.expect("wall");
        let o = k_wall.origin();
        let wall_xs: Vec<f64> = m_wall
            .positions
            .iter()
            .zip(&m_wall.normals)
            .filter_map(|(p, n)| {
                let (wx, wy, wz) = (o[0] + p[0] as f64, o[1] + p[1] as f64, o[2] + p[2] as f64);
                ((53.5..53.9).contains(&wx) && (0.9..1.6).contains(&wy) && (29.4..30.6).contains(&wz) && n[0] < -0.5).then_some(wx)
            })
            .collect();
        assert!(!wall_xs.is_empty(), "level {level}: no east wall vertices");
        for wx in wall_xs {
            assert!((wx - 53.70).abs() < 0.008, "level {level}: straight wall drifted to x = {wx:.4} (expected ~53.70)");
        }

        // Rounded outer wall corner around (54.0, y, 54.0), true radius 0.30 m -> (54.2121, 54.2121).
        let k_corner = holding([54.2, 1.2, 54.2], level);
        let m_corner = chunk::make_with(&mut area, k_corner, making).unwrap().mesh.expect("corner");
        let oc = k_corner.origin();
        let max_r = m_corner
            .positions
            .iter()
            .filter_map(|p| {
                let (wx, wy, wz) = (oc[0] + p[0] as f64, oc[1] + p[1] as f64, oc[2] + p[2] as f64);
                ((54.0..54.7).contains(&wx) && (0.8..2.0).contains(&wy) && (54.0..54.7).contains(&wz))
                    .then(|| ((wx - 54.0).powi(2) + (wz - 54.0).powi(2)).sqrt())
            })
            .fold(0.0f64, f64::max);
        assert!((max_r - 0.30).abs() < 0.012, "level {level}: rounded outer corner bulged to r = {max_r:.4} (expected 0.300)");
    }
}

/// Corner sub-cell step expansion preserves the 12 cm coping overhang and sharp underside normal
/// right at the gate jamb corner (`x = 32.75, y = 2.38, z = 54.30 -> 54.42`) on coarse levels.
#[test]
fn coping_overhang_stays_crisp_at_gate_corner() {
    let mut area = played::area("garden", SEED);
    let person = finest(1.7);
    let k = holding([32.8, 2.4, 54.3], -2);
    let making = Making { shade: Some(person), skirts: false, simplify: false, ..Making::default() };
    let m = chunk::make_with(&mut area, k, making).unwrap().mesh.expect("gate coping corner");
    let o = k.origin();
    let mut saw_wall_corner = false;
    let mut saw_lip_corner = false;
    let mut saw_underside = false;
    for (p, n) in m.positions.iter().zip(&m.normals) {
        let (wx, wy, wz) = (o[0] + p[0] as f64, o[1] + p[1] as f64, o[2] + p[2] as f64);
        if (32.70..32.80).contains(&wx) && (2.36..2.40).contains(&wy) {
            if (54.28..54.32).contains(&wz) {
                saw_wall_corner = true;
            }
            if (54.40..54.44).contains(&wz) {
                saw_lip_corner = true;
            }
            if n[1] < -0.95 && wz >= 54.28 {
                saw_underside = true;
            }
        }
    }
    assert!(saw_wall_corner, "gate coping corner lost recessed wall corner at z=54.30");
    assert!(saw_lip_corner, "gate coping corner lost protruding lip corner at z=54.42");
    assert!(saw_underside, "gate coping corner lost sharp underside normal at y=2.38");
}

/// Neighbouring coarse chunks with material-boundary refinement active (`shade: Some(person)`)
/// still share bit-identical boundary edges with zero seams across their shared face.
#[test]
fn neighbouring_coarse_chunks_with_material_refinement_meet_without_a_seam() {
    let person = finest(1.7);
    let plain = Making { shade: Some(person), skirts: false, shading: false, ..Making::default() };
    let mut checked = 0usize;
    // Two adjacent level -2 and level -3 chunks straddling the mossy east wall at z = 32.0.
    for level in [-3, -2] {
        let side = 2f64.powi(level) * CELLS as f64;
        let ix = (53.7 / side).floor() as i32;
        let iy = (0.1 / side).floor() as i32;
        let iz = (32.0 / side).floor() as i32 - 1;
        let a_key = Key::new(level, [ix, iy, iz]);
        let b_key = Key::new(level, [ix, iy, iz + 1]);
        let (Some(a), _) = made(a_key, plain) else { panic!("missing {a_key:?}") };
        let (Some(b), _) = made(b_key, plain) else { panic!("missing {b_key:?}") };
        let (o, v) = (b_key.origin(), b_key.voxel());
        let near = |e: &([i64; 3], [i64; 3])| {
            [e.0, e.1].iter().all(|p| {
                let (cx, cy, cz) = (p[0] as f64 * 1e-6, p[1] as f64 * 1e-6, p[2] as f64 * 1e-6);
                (cz - o[2]).abs() < v * 0.1 && cx > o[0] + v && cx < o[0] + side - v && cy > o[1] + v && cy < o[1] + side - v
            })
        };
        let (ea, eb): (Vec<_>, Vec<_>) = (open_edges(a_key, &a).into_iter().filter(near).collect(), open_edges(b_key, &b).into_iter().filter(near).collect());
        let close = |p: [i64; 3], q: [i64; 3]| (0..3).all(|a| (p[a] - q[a]).abs() <= 4);
        assert_eq!(ea.len(), eb.len(), "level {level}: refined boundary edge count mismatch ({} vs {})", ea.len(), eb.len());
        for e in &ea {
            assert!(
                eb.iter().any(|f| (close(e.0, f.0) && close(e.1, f.1)) || (close(e.0, f.1) && close(e.1, f.0))),
                "level {level}: refined chunk edge {e:?} has no match on neighbour"
            );
        }
        checked += ea.len();
    }
    assert!(checked > 20, "expected >20 refined boundary edges, got {checked}");
}

/// At a concave 90° wall-grass foot, ambient occlusion (`open`) must be darkest right inside the
/// crease (~0.35–0.42, NEVER an inverted bright stripe ~0.85) and brighten monotonically up the
/// wall and out across the grass, with consistent values and axis-aligned normals across levels
/// `-4..=-1`.
#[test]
fn wall_grass_foot_ao_is_monotonic_and_matches_across_levels() {
    let mut area = played::area("garden", SEED);
    let person = finest(1.7);
    for level in [-4, -3, -2, -1] {
        let key = holding([30.0, 0.2, 54.3], level);
        let making = Making { shade: Some(person), skirts: false, simplify: false, ..Making::default() };
        let mesh = chunk::make_with(&mut area, key, making).unwrap().mesh.unwrap();
        let o = key.origin();
        let mut foot_open = Vec::new();
        let mut mid_wall_open = Vec::new();
        let mut mid_wall_nz = Vec::new();
        let mut near_grass_open = Vec::new();
        for i in 0..mesh.positions.len() {
            let wx = o[0] + mesh.positions[i][0] as f64;
            let wy = o[1] + mesh.positions[i][1] as f64;
            let wz = o[2] + mesh.positions[i][2] as f64;
            if !(29.6..30.4).contains(&wx) {
                continue;
            }
            let n = mesh.normals[i];
            if (-0.05..0.04).contains(&wy) && (54.28..54.32).contains(&wz) {
                foot_open.push(mesh.open[i]);
            }
            if (0.06..0.22).contains(&wy) && (54.28..54.32).contains(&wz) {
                mid_wall_open.push(mesh.open[i]);
                mid_wall_nz.push(n[2]);
            }
            if (-0.05..0.05).contains(&wy) && (54.33..54.45).contains(&wz) && n[1] > 0.7 {
                near_grass_open.push(mesh.open[i]);
            }
        }
        assert!(!foot_open.is_empty(), "level {level}: missing foot crease vertices");
        assert!(!mid_wall_open.is_empty(), "level {level}: missing mid-wall vertices");
        let foot_max = foot_open.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let mid_min = mid_wall_open.iter().copied().fold(f32::INFINITY, f32::min);
        let min_nz = mid_wall_nz.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(foot_max <= 0.45, "level {level}: concave wall-grass foot inverted bright (open={foot_max:.3})");
        assert!(mid_min >= foot_max - 0.03, "level {level}: wall AO not monotonic (foot={foot_max:.3}, mid={mid_min:.3})");
        assert!(min_nz >= 0.98, "level {level}: refined mid-wall vertex has tilted normal (nz={min_nz:.3})");
        if !near_grass_open.is_empty() {
            let grass_max = near_grass_open.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            assert!(grass_max <= 0.65, "level {level}: grass near wall foot missing shade (open={grass_max:.3})");
        }
    }
}

/// Coarse wall coping fascia vertices (`expand_steps` `v_hi` at levels -2 and -1) must keep the
/// vertical face normal (not a 45° downward bevel normal), and `level 0` walls must stay at exact
/// architectural thickness inside the garden so no sudden cut zone appears along the wall's rim.
#[test]
fn coarse_coping_fascia_matches_vertical_normal_of_finer_levels() {
    let mut area = played::area("garden", SEED);
    let person = finest(1.7);
    for level in [-2, -1] {
        let key = holding([36.0, 2.5, 10.3], level);
        let making = Making { shade: Some(person), skirts: false, simplify: false, ..Making::default() };
        let mesh = chunk::make_with(&mut area, key, making).unwrap().mesh.unwrap();
        let o = key.origin();
        let mut saw_fascia_bot = false;
        for (p, n) in mesh.positions.iter().zip(&mesh.normals) {
            let wx = o[0] + p[0] as f64;
            let wy = o[1] + p[1] as f64;
            let wz = o[2] + p[2] as f64;
            if (34.5..37.5).contains(&wx) && (2.37..2.41).contains(&wy) && wz > 10.40 && n[2] > 0.5 {
                saw_fascia_bot = true;
                assert!(n[1].abs() < 0.1, "level {level}: coping fascia bottom smeared downward n={n:?}");
                assert!(n[2] > 0.95, "level {level}: coping fascia bottom not vertical n={n:?}");
            }
        }
        assert!(saw_fascia_bot, "level {level}: missing coping fascia bottom vertices");
    }
    // Level 0 north wall stays at exact architectural plane z=10.30 (no 45 cm widening cliff).
    let key0 = holding([36.0, 1.5, 10.3], 0);
    let mesh0 = chunk::make_with(&mut area, key0, Making { shade: Some(person), skirts: false, simplify: false, ..Making::default() }).unwrap().mesh.unwrap();
    let o0 = key0.origin();
    let zs: Vec<f64> = mesh0
        .positions
        .iter()
        .zip(&mesh0.normals)
        .filter_map(|(p, n)| {
            let (wx, wy, wz) = (o0[0] + p[0] as f64, o0[1] + p[1] as f64, o0[2] + p[2] as f64);
            ((34.0..38.0).contains(&wx) && (0.8..2.2).contains(&wy) && (10.1..11.0).contains(&wz) && n[2] > 0.7).then_some(wz)
        })
        .collect();
    assert!(!zs.is_empty(), "level 0 north wall missing");
    let mean_z = zs.iter().sum::<f64>() / zs.len() as f64;
    assert!((mean_z - 10.3).abs() < 0.03, "level 0 wall shifted from 10.30 to {mean_z:.4}");
}

/// The garden's lily pads are scene instances, solid and flat on the water, drawn whole at every
/// distance; `sample` draws none, a tiny stands on them, and moving solids pass through them
/// (`Material::gives_way`). Answered in `sample`, they were drawn smaller the coarser they were
/// drawn, and were gone from about 12 m off (`WORLD_PLAN.md`, left of Y).
#[test]
fn lily_pads_are_flat_on_the_water_at_every_distance() {
    let mut area = played::area("garden", SEED);
    let scene = area.scene().unwrap();
    let leaf = |mesh: u32| scene.meshes[mesh as usize].vertices.iter().all(|v| v.material == Material::Leaf);
    let pads: Vec<_> = scene.instances.iter().filter(|i| i.solid && leaf(i.mesh)).collect();
    assert!(pads.len() >= 10, "{} lily pads on the pond", pads.len());
    for pad in &pads {
        let m = &scene.meshes[pad.mesh as usize];
        let (lo, hi) = m.vertices.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(v.pos[1]), hi.max(v.pos[1])));
        assert!(lo == 0.0 && hi <= 0.01 && pad.scale[1] == 1.0, "a pad {lo}..{hi} m thick, scaled {:?}", pad.scale);
        assert!(pad.pos[1] == -0.3, "a pad floats at {} on water at -0.3", pad.pos[1]);
        let r = pad.scale[0];
        assert!((0.15..=0.3).contains(&r) && pad.scale[2] == r, "a pad {r} m in radius");
        assert!((pad.pos[0] - 22.0).hypot(pad.pos[2] - 36.0) + r <= 5.5, "a pad at {:?} reaches the shore", pad.pos);
    }
    // `sample` answers no leaves over the pond at either scale (pads live in `scene`, not voxels).
    let pts: Vec<[f32; 3]> = (-10..=10)
        .flat_map(|ix| (-10..=10).map(move |iz| [22.0 + ix as f32 * 0.5, -0.296, 36.0 + iz as f32 * 0.5]))
        .collect();
    let mut out = Vec::new();
    for size in [SIZES[0].1, SIZES[1].1] {
        area.sample(&pts, size, &mut out).unwrap();
        assert!(!out.iter().any(|a| a.material == Material::Leaf), "pond sample at size {size} answered Leaf");
    }
    // A tiny stands on a non-uniformly-scaled pad, and every pad gives way to a moving solid.
    let sw = plateau_engine::scene::SceneWorld::from_scene(&scene);
    let solids = sw.area_solids_overlapping([16.0, -0.4, 30.0], [28.0, -0.2, 42.0], &[]);
    assert_eq!(solids.len(), pads.len(), "every pad is registered as an area solid");
    assert!(solids.iter().all(|s| sw.area_solid_gives_way(s)), "lily pads give way to a raft moving through them");
    let pad = pads[0];
    let mut combined = plateau_engine::scene::Combined { region: &mut area, world: &sw };
    let tiny = plateau_engine::body::Body::standing(&mut combined, [pad.pos[0] as f64, 0.0, pad.pos[2] as f64], SIZES[0].1).unwrap();
    assert!((tiny.feet[1] - (-0.3 + 0.008)).abs() < 0.003, "tiny stands on pad at {}, expected ~-0.292", tiny.feet[1]);
}

/// The hand test's S6: from under the pond its top was a grid of tiles with torn pale strips hanging
/// between them, the skirts of its chunks. Level water is closed along itself.
#[test]
fn nothing_hangs_down_from_level_water() {
    let mut seen = 0;
    for level in [-11, -10, -7, -4] {
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (5, 3)] {
            let mut key = holding([24.0, -0.26, 36.0], level);
            key.at[0] += dx;
            key.at[2] += dz;
            for up in -1..=1 {
                let key = Key::new(level, [key.at[0], key.at[1] + up, key.at[2]]);
                let (Some(mesh), _) = made(key, Making::default()) else { continue };
                for t in mesh.indices.as_chunks::<3>().0 {
                    let [a, b, c] = t.map(|i| i as usize);
                    // Where it is only water, not its shore.
                    if [a, b, c].iter().any(|&i| mesh.materials[i] != Material::Water || mesh.normals[i][1] < 0.99) {
                        continue;
                    }
                    let [p, q, r] = [a, b, c].map(|i| mesh.positions[i]);
                    let (u, v) = ([0, 1, 2].map(|i| q[i] - p[i]), [0, 1, 2].map(|i| r[i] - p[i]));
                    let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                    let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                    if long > 1e-9 {
                        seen += 1;
                        assert!(n[1] > 0.9 * long, "{key:?}: a piece of level water faces {:?}", n.map(|c| c / long));
                    }
                }
            }
        }
    }
    assert!(seen > 100, "only {seen} pieces of water");
}
