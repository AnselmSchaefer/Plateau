//! Phase T (`WORLD_PLAN.md`): the landscape, made once from a seed, read back from its bytes to the
//! same hash, and given to tiles as their part of it: what a tile reads of it (`plateau_sdk::Land`)
//! is what the engine reads (`Landscape::height`), and two tiles side by side read the same along
//! their shared edge.

use plateau_engine::landscape::{Landscape, Shape, Spec, WayKind, Window};

/// A small landscape: two kilometres across, made quickly in a test.
fn small() -> Landscape {
    Landscape::make(Spec { seed: 7, reach: 16, shape: Shape::Mainland })
}

/// What the SDK makes of a window, as an area is given it.
fn as_sdk(w: &Window) -> plateau_sdk::Land {
    use plateau_sdk::bindings::plateau::region::types as t;
    plateau_sdk::Land::from_raw(t::Land {
        west: w.west,
        north: w.north,
        spacing: w.spacing,
        across: w.across,
        heights: w.heights.clone(),
        sea: w.sea,
        courses: w
            .courses
            .iter()
            .map(|c| t::Course {
                kind: t::CourseKind::River,
                width: c.width,
                depth: c.depth,
                bank: c.bank,
                level_slope: c.level_slope,
                steepest: c.steepest,
                points: c.points.iter().map(|p| t::CoursePoint { x: p[0], z: p[1], level: p[2] }).collect(),
            })
            .collect(),
        lakes: w.lakes.iter().map(|l| t::Lake { level: l.level, cells: l.cells.clone() }).collect(),
        ways: w
            .ways
            .iter()
            .map(|w| t::Way {
                kind: match w.kind {
                    plateau_engine::landscape::WayKind::Path => t::WayKind::Path,
                    plateau_engine::landscape::WayKind::Road => t::WayKind::Road,
                },
                width: w.width,
                points: w.points.iter().map(|p| t::WayPoint { x: p[0], z: p[1], y: p[2] }).collect(),
            })
            .collect(),
    })
}

#[test]
fn a_landscape_is_made_the_same_and_read_back_to_its_hash() {
    let a = small();
    let b = small();
    assert_eq!(a.hash(), b.hash(), "made twice from one seed, the same");
    // And the same as ever: a landscape kept is named by its hash, and one made otherwise from its
    // seed is another, whose tiles no longer meet (found 2026-12: a constant's last digit).
    assert_eq!(a.hash(), "71cd166ad72dd3c3a82f6ee3b8a71293d902f6e1d7eab9e5f39d5d8ae5223fd6");
    let read = Landscape::decode(&a.encode()).unwrap();
    assert_eq!(read, a);
    assert_eq!(read.hash(), a.hash());
    let other = Landscape::make(Spec { seed: 8, reach: 16, shape: Shape::Mainland });
    assert_ne!(other.hash(), a.hash(), "another seed, another landscape");
    let mut bytes = a.encode();
    bytes.truncate(bytes.len() - 3);
    assert!(Landscape::decode(&bytes).is_err(), "cut short, refused");
}

#[test]
fn the_middle_is_a_plain_and_rivers_run_downhill_to_their_ends() {
    let land = small();
    // About the middle, where the first tiles are made, the ground is near nought and gentle.
    for &(x, z) in &[(0.0, 0.0), (32.0, 32.0), (-60.0, 90.0), (100.0, -40.0)] {
        let h = land.height(x, z);
        assert!(h.abs() < 3.0, "the plain at ({x}, {z}) is {h} m high");
        assert!(land.slope(x, z) < 0.15, "the plain at ({x}, {z}) is {} steep", land.slope(x, z));
    }
    assert!(!land.courses.is_empty(), "rivers are drawn");
    for c in &land.courses {
        for w in c.points.windows(2) {
            assert!(w[1][2] <= w[0][2], "a river rises along its course: {c:?}");
        }
        for p in &c.points {
            // In a lake, under its water (at its level, or lower where it came in lower).
            let in_lake = land.lake_at(p[0], p[1]).is_some_and(|l| l.2 > 0.5 && p[2] <= l.1);
            assert!(in_lake || p[2] <= land.height(p[0], p[1]), "a river's water above the ground under it at {p:?}");
        }
    }
    let longest = land.courses.iter().map(|c| c.points.len()).max().unwrap();
    println!("{} courses, the longest {longest} points; heights {:.1} to {:.1}", land.courses.len(), land.heights().iter().cloned().fold(f32::MAX, f32::min), land.heights().iter().cloned().fold(f32::MIN, f32::max));
}

#[test]
fn a_tile_reads_the_landscape_as_the_engine_does_and_its_neighbour_meets_it() {
    let land = small();
    for at in [[0, 0], [-3, 2], [5, -7], [-16, -16], [15, 15]] {
        let w = land.window(at);
        let sdk = as_sdk(&w);
        let (ox, oz) = (at[0] as f32 * 64.0, at[1] as f32 * 64.0);
        for k in 0..400 {
            let (x, z) = (-20.0 + (k % 20) as f32 * 5.3, -20.0 + (k / 20) as f32 * 5.3);
            let (mine, engine) = (sdk.height(x, z), land.height(x + ox, z + oz));
            assert!((mine - engine).abs() < 1e-3 * (1.0 + engine.abs()), "tile {at:?} at ({x}, {z}) reads {mine}, the engine {engine}");
        }
        // Along its east edge, as its neighbour reads its west one.
        let east = as_sdk(&land.window([at[0] + 1, at[1]]));
        for s in 0..=64 {
            let z = s as f32;
            let (a, b) = (sdk.height(64.0, z), east.height(0.0, z));
            assert!((a - b).abs() < 1e-3 * (1.0 + a.abs()), "tile {at:?}'s east edge at z = {z}: {a} against {b}");
        }
    }
}

// The ground (`areas/ground`) on a landscape, as its module.

use std::sync::{Arc, Mutex};

use plateau_engine::atlas::{Atlas, SEAM_HALF, WILD_KEPT, tile_params};
use plateau_engine::{Answer, Compiled, Description, Limits, Material, Region, Result, laws};

const SEED: u64 = 7;
const PERSON: f32 = 1.7;

fn repo_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn ground() -> Compiled {
    Compiled::new(&std::fs::read(repo_root().join("areas/modules/ground.wasm")).expect("run areas/build.sh"), Limits::default()).unwrap()
}

/// A landscape reaching its mountains and its coast: five kilometres across.
fn wide() -> Landscape {
    Landscape::make(Spec { seed: 7, reach: 40, shape: Shape::Mainland })
}

/// The ground's tile at `at` on `land`.
fn tile(ground: &Compiled, land: &Landscape, at: [i32; 2]) -> plateau_engine::Wasm {
    ground.instantiate_in(SEED, &tile_params(at), Some(Arc::new(land.window(at)))).unwrap()
}

fn answer(region: &mut dyn Region, p: [f32; 3], size: f32) -> Answer {
    let mut out = Vec::new();
    region.sample(&[p], size, &mut out).unwrap();
    out[0]
}

/// Where the first surface is going down from `top` at `(x, z)` of the tile, and what it is.
fn surface(region: &mut dyn Region, x: f32, z: f32, top: f32, bottom: f32) -> (f32, Material) {
    let mut y = top;
    assert!(answer(region, [x, y, z], PERSON).distance > 0.0, "({x}, {top}, {z}) is inside something");
    while y > bottom {
        let a = answer(region, [x, y - 0.01, z], PERSON);
        if a.distance <= 0.0 {
            return (y, a.material);
        }
        y -= 0.01;
    }
    panic!("no surface at ({x}, {z}) from {top} to {bottom}");
}

/// The tiles of each sort: on the plain at the middle, by a river, on the coast, in the mountains,
/// and where a road and a path cross a tile's edge.
fn sorts(land: &Landscape) -> Vec<(&'static str, [i32; 2])> {
    let tile_of = |x: f32, z: f32| [(x / 64.0).floor() as i32, (z / 64.0).floor() as i32];
    let river = land.courses.iter().max_by_key(|c| c.points.len()).unwrap();
    let mid = river.points[river.points.len() / 2];
    let mut coast = [0, 0];
    for k in 0..60 {
        let z = k as f32 * 64.0 + 32.0;
        if land.height(32.0, z) < land.sea + 3.0 {
            coast = tile_of(32.0, z);
            break;
        }
    }
    let (lo, hi) = land.extent();
    let (mut peak, mut best) = ([0, 0], f32::MIN);
    for gz in (lo / 64.0) as i32..(hi / 64.0) as i32 {
        for gx in (lo / 64.0) as i32..(hi / 64.0) as i32 {
            let h = land.height(gx as f32 * 64.0 + 32.0, gz as f32 * 64.0 + 32.0);
            if h > best {
                (peak, best) = ([gx, gz], h);
            }
        }
    }
    assert_ne!(coast, [0, 0], "a coast to the south");
    let mut out = vec![("plain", [0, 0]), ("river", tile_of(mid[0], mid[1])), ("coast", coast), ("mountain", peak)];
    for (sort, kind) in [("road", WayKind::Road), ("path", WayKind::Path)] {
        let (at, _, _) = way_crossings(land, kind).into_iter().nth(2).unwrap_or_else(|| panic!("a {sort} across tiles"));
        out.push((sort, at));
    }
    out
}

/// Where each way of `kind` crosses a tile's edge, away from the garden's tile and from rivers: the
/// tile it enters, the place (world x, z), and its surface's height there.
fn way_crossings(land: &Landscape, kind: WayKind) -> Vec<([i32; 2], [f32; 2], f32)> {
    let mut out = Vec::new();
    for w in land.ways.iter().filter(|w| w.kind == kind) {
        for s in w.points.windows(2) {
            let (a, b) = (s[0], s[1]);
            for axis in 0..2 {
                let (lo, hi) = (a[axis].min(b[axis]), a[axis].max(b[axis]));
                let line = (lo / 64.0).ceil() * 64.0;
                if line > hi || hi - lo < 1e-3 {
                    continue;
                }
                let t = (line - a[axis]) / (b[axis] - a[axis]);
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let near_river = land.courses.iter().any(|c| c.points.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < c.width + 2.0 * c.bank + 24.0));
                let at = [(p[0] / 64.0).floor() as i32, (p[1] / 64.0).floor() as i32];
                let along = (b[1 - axis] - a[1 - axis]).abs() / (b[axis] - a[axis]).abs().max(1e-3);
                if !near_river && at != [0, 0] && at != [0, -1] && at != [-1, 0] && along < 1.0 {
                    out.push((at, p, a[2] + (b[2] - a[2]) * t));
                }
            }
        }
    }
    out
}

#[test]
fn the_ground_on_a_landscape_keeps_the_laws_in_every_sort_of_tile() {
    let land = wide();
    let ground = ground();
    for (sort, at) in sorts(&land) {
        let mut area = tile(&ground, &land, at);
        let d: Description = area.describe().unwrap();
        for (law, verdict) in [
            ("sizes agree", laws::sizes_agree(&mut area, &d, 1, 300).unwrap()),
            ("never too long", laws::never_too_long(&mut area, &d, 1, 300).unwrap()),
            ("surfaces have an inside", laws::surfaces_have_an_inside(&mut area, &d, 1, 300).unwrap()),
            ("materials go down", laws::materials_go_down(&mut area, &d, 1, 300).unwrap()),
        ] {
            assert_eq!(verdict, Ok(()), "the {sort} tile {at:?}: {law}");
        }
    }
}

#[test]
fn the_ground_follows_the_landscape_and_its_tiles_meet() {
    let land = wide();
    let ground = ground();
    for (sort, at) in sorts(&land) {
        let mut here = tile(&ground, &land, at);
        let (ox, oz) = (at[0] as f32 * 64.0, at[1] as f32 * 64.0);
        // Within the swell's half metre and the roughness of the landscape, where no river's banks
        // are cut.
        let by_a_river = |x: f32, z: f32| {
            land.courses.iter().any(|c| {
                let reach = c.width * 0.5 + 2.0 * c.bank + 3.0;
                c.points.windows(2).any(|w| {
                    let (a, b) = (w[0], w[1]);
                    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                    let t = (((x - a[0]) * dx + (z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
                    let (ex, ez) = (x - a[0] - dx * t, z - a[1] - dz * t);
                    (ex * ex + ez * ez).sqrt() < reach
                })
            })
        };
        for k in 0..16 {
            let (x, z) = (4.0 + (k % 4) as f32 * 18.0, 4.0 + (k / 4) as f32 * 18.0);
            if by_a_river(x + ox, z + oz) {
                continue;
            }
            let h = land.height(x + ox, z + oz);
            let (y, m) = surface(&mut here, x, z, h + 30.0, h - 30.0);
            if m != Material::Water && m != Material::Sand {
                assert!((y - h).abs() < 0.9, "the {sort} tile {at:?} at ({x}, {z}): the ground at {y}, the landscape at {h}");
            }
        }
        // Its east and south edges, as the tiles beyond them have theirs.
        let east: fn(f32) -> ([f32; 2], [f32; 2]) = |s| ([64.0, s], [0.0, s]);
        let south: fn(f32) -> ([f32; 2], [f32; 2]) = |s| ([s, 64.0], [s, 0.0]);
        for (step, edge) in [([1, 0], east), ([0, 1], south)] {
            let mut there = tile(&ground, &land, [at[0] + step[0], at[1] + step[1]]);
            for s in 0..=16 {
                let (a, b) = edge(s as f32 * 4.0);
                let h = land.height(a[0] + ox, a[1] + oz);
                let (ya, ma) = surface(&mut here, a[0], a[1], h + 30.0, h - 30.0);
                let (yb, mb) = surface(&mut there, b[0], b[1], h + 30.0, h - 30.0);
                assert!((ya - yb).abs() < 0.03 && ma == mb, "the {sort} tile {at:?} meets the one {step:?} of it at {a:?}: {ya} {ma:?} against {yb} {mb:?}");
            }
        }
    }
}

#[test]
fn a_river_of_the_landscape_crosses_tiles_without_a_step() {
    let land = wide();
    let ground = ground();
    // Where each course crosses a tile's edge: the water there from either side, the same.
    let mut crossings = 0;
    let mut tiles = std::collections::BTreeSet::new();
    for c in land.courses.iter().filter(|c| c.points.len() >= 8).take(6) {
        for w in c.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            for axis in 0..2 {
                let (lo, hi) = (a[axis].min(b[axis]), a[axis].max(b[axis]));
                let line = (lo / 64.0).ceil() * 64.0;
                if line > hi || hi - lo < 1e-3 {
                    continue;
                }
                let t = (line - a[axis]) / (b[axis] - a[axis]);
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let level = a[2] + (b[2] - a[2]) * t;
                let g = [(p[0] / 64.0).floor() as i32, (p[1] / 64.0).floor() as i32];
                let (before, after) = if axis == 0 { ([g[0] - 1, g[1]], g) } else { ([g[0], g[1] - 1], g) };
                let mut seen = Vec::new();
                for at in [before, after] {
                    let mut region = tile(&ground, &land, at);
                    let (x, z) = (p[0] - at[0] as f32 * 64.0, p[1] - at[1] as f32 * 64.0);
                    seen.push(surface(&mut region, x, z, level + 3.0, level - 8.0));
                    tiles.insert(at);
                }
                assert_eq!(seen[0].1, Material::Water, "the river at {p:?} (level {level}), seen from {before:?}");
                assert_eq!(seen[1].1, Material::Water, "the river at {p:?} (level {level}), seen from {after:?}");
                assert!((seen[0].0 - seen[1].0).abs() < 0.02, "the river steps at {p:?}: {} against {}", seen[0].0, seen[1].0);
                assert!((seen[0].0 - level).abs() < 0.3, "the river at {p:?} stands at {}, its course says {level}", seen[0].0);
                crossings += 1;
            }
        }
    }
    assert!(crossings >= 6 && tiles.len() >= 6, "{crossings} crossings over {} tiles", tiles.len());
}

#[test]
fn where_a_river_widens_or_another_flows_in_its_water_is_open() {
    let land = wide();
    let ground = ground();
    // Where a course ends in another's water (the river widening, or a tributary flowing in): the
    // first surface across the end of its channel, and just past it, is water at the level there.
    // A coat of sand about each channel by itself stood across the other's water (a spit).
    let mut ends = 0;
    for (i, c) in land.courses.iter().enumerate() {
        let n = c.points.len();
        let (end, before) = (c.points[n - 1], c.points[n - 2]);
        if end[2] < land.sea + 0.6 {
            continue;
        }
        let into = land.courses.iter().enumerate().any(|(j, o)| {
            j != i && o.width >= c.width && o.points.windows(2).any(|w| distance_to(w[0], w[1], end) < 0.25 * o.width)
        });
        if !into {
            continue;
        }
        let (dx, dz) = (end[0] - before[0], end[1] - before[1]);
        let l = dx.hypot(dz);
        let (ax, az) = (dx / l, dz / l);
        let half = 0.5 * c.width;
        for (along, across) in [(0.0, 0.0), (0.6, 0.0), (0.9, 0.0), (0.6, 0.5), (0.6, -0.5)] {
            let p = [end[0] + (ax * along - az * across) * half, end[1] + (az * along + ax * across) * half];
            let at = [(p[0] / 64.0).floor() as i32, (p[1] / 64.0).floor() as i32];
            let mut region = tile(&ground, &land, at);
            let (x, z) = (p[0] - at[0] as f32 * 64.0, p[1] - at[1] as f32 * 64.0);
            let (y, m) = surface(&mut region, x, z, end[2] + 3.0, end[2] - 8.0);
            assert_eq!(m, Material::Water, "the end of course {i} at {end:?}, {along} and {across} of its half width on: {m:?} at {y}");
            assert!((y - end[2]).abs() < 0.3, "the water at the end of course {i} at {end:?} stands at {y}");
        }
        ends += 1;
        if ends == 12 {
            break;
        }
    }
    assert!(ends >= 6, "{ends} courses ending in another's water");
}

#[test]
fn a_river_of_the_landscape_keeps_the_grounds_coat_on_its_banks() {
    let land = wide();
    let ground = ground();
    // Across the longest courses, at their middles, out over both banks: no soil laid bare.
    let mut long: Vec<_> = land.courses.iter().filter(|c| c.points.len() >= 6).collect();
    long.sort_by_key(|c| std::cmp::Reverse(c.points.len()));
    let mut seen = 0;
    for c in long.into_iter().take(4) {
        let k = c.points.len() / 2;
        let (a, b) = (c.points[k - 1], c.points[k]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dz);
        let (nx, nz) = (-dz / l, dx / l);
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let reach = 0.5 * c.width + 2.0 * c.bank + 2.0;
        let mut s = -reach;
        while s <= reach {
            let p = [mid[0] + nx * s, mid[1] + nz * s];
            let at = [(p[0] / 64.0).floor() as i32, (p[1] / 64.0).floor() as i32];
            let mut region = tile(&ground, &land, at);
            let (x, z) = (p[0] - at[0] as f32 * 64.0, p[1] - at[1] as f32 * 64.0);
            let h = land.height(p[0], p[1]);
            let (y, m) = surface(&mut region, x, z, h + 20.0, h - 30.0);
            assert_ne!(m, Material::Soil, "{s} m across the course at {mid:?}: the bank bare at {y}");
            assert_ne!(m, Material::Stone, "{s} m across the course at {mid:?}: the bank bare at {y}");
            seen += 1;
            s += 0.5;
        }
    }
    assert!(seen > 40, "{seen} points across");
}

/// How far `p` is from the stretch `a` to `b` across the ground (each `[x, z, ...]`).
fn distance_to(a: [f32; 3], b: [f32; 3], p: [f32; 3]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
    (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dz * t)
}

#[test]
fn the_sea_lies_where_the_landscape_is_below_it() {
    let land = wide();
    let ground = ground();
    let (_, coast) = sorts(&land).into_iter().find(|(s, _)| *s == "coast").unwrap();
    let mut sea = None;
    'look: for gz in coast[1]..coast[1] + 20 {
        for k in 0..64 {
            let (x, z) = (k as f32, 32.0);
            let at = [coast[0], gz];
            if land.height(x + at[0] as f32 * 64.0, z + gz as f32 * 64.0) < land.sea - 2.0 {
                sea = Some((at, x, z));
                break 'look;
            }
        }
    }
    let (at, x, z) = sea.expect("the sea somewhere south of the coast");
    let mut region = tile(&ground, &land, at);
    let (y, m) = surface(&mut region, x, z, land.sea + 5.0, land.sea - 60.0);
    assert_eq!(m, Material::Water, "the sea at {at:?} ({x}, {z})");
    assert!((y - land.sea).abs() < 0.05, "the sea's surface at {y}, its level {}", land.sea);
}

#[test]
fn a_hollow_holds_a_lake_held_by_ground_all_round_and_rivers_run_at_its_level_not_under_its_rim() {
    let land = wide();
    assert!(land.lakes.len() >= 10, "{} lakes", land.lakes.len());
    // Read back to the same lakes.
    assert_eq!(Landscape::decode(&land.encode()).unwrap().lakes, land.lakes);
    // Held all round: about each lake's region, where its water ends, the ground stands over it.
    let (first, across) = (land.first(), land.across());
    for (l, lake) in land.lakes.iter().enumerate() {
        let inside = |k: u32| lake.cells.binary_search(&k).is_ok();
        for &k in &lake.cells {
            let (i, j) = (k as usize % across, k as usize / across);
            let outer = [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)].iter().any(|&(di, dj)| !inside(((j as i64 + dj) * across as i64 + i as i64 + di) as u32));
            if outer {
                let (x, z) = (first + i as f32 * 8.0, first + j as f32 * 8.0);
                assert!(land.height(x, z) > lake.level + 0.5, "lake {l}: its edge at ({x}, {z}) is {} m, its water {}", land.height(x, z), lake.level);
            }
        }
    }
    // Its middle is water: the deepest point of each of the first lakes.
    for lake in land.lakes.iter().take(6) {
        let deepest = lake.cells.iter().map(|&k| (first + (k as usize % across) as f32 * 8.0, first + (k as usize / across) as f32 * 8.0)).min_by(|a, b| land.height(a.0, a.1).total_cmp(&land.height(b.0, b.1))).unwrap();
        assert_eq!(land.cover(deepest.0, deepest.1), Material::Water, "the deepest of a lake at {deepest:?}");
    }
    // A river leaving a hollow runs from its lake's level: nowhere is the ground over it by more
    // than its banks are cut back (without lakes, at one spot in fourteen, and as far as 260 m).
    let (mut spots, mut over) = (0, 0);
    for c in &land.courses {
        for w in c.points.windows(2) {
            for t in 0..4 {
                let t = t as f32 / 4.0;
                let p = [w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t, w[0][2] + (w[1][2] - w[0][2]) * t];
                spots += 1;
                if land.height(p[0], p[1]) - p[2] > c.bank {
                    over += 1;
                }
            }
        }
    }
    assert!((over as f32) < 0.005 * spots as f32, "{over} of {spots} spots of rivers under the ground by more than their banks");
}

#[test]
fn a_river_in_a_lake_is_at_its_level_and_comes_into_it_from_no_lower() {
    // A river from a shallow hollow upstream (no lake) came into a lake below its level and ran
    // through it and out over its dam so: a step of water where it came in and where it left
    // (on seed 1, in five lakes, as much as 29 cm). Now the lake is lowered to the river's level.
    let land = Landscape::make(Spec { seed: 1, reach: 24, shape: Shape::Mainland });
    let (mut in_lakes, mut into) = (0, 0);
    for c in &land.courses {
        let inside: Vec<Option<f32>> = c.points.iter().map(|p| land.lake_at(p[0], p[1]).filter(|l| l.2 > 0.9).map(|l| l.1)).collect();
        for (p, lake) in c.points.iter().zip(&inside) {
            if let Some(level) = lake {
                in_lakes += 1;
                assert!((p[2] - level).abs() < 0.005, "a river in a lake at ({}, {}): its water at {}, the lake's {level}", p[0], p[1], p[2]);
            }
        }
        for (w, l) in c.points.windows(2).zip(inside.windows(2)) {
            if let [None, Some(level)] = l {
                into += 1;
                assert!(w[0][2] >= level - 0.005, "a river comes into a lake at ({}, {}) at {}, below its level {level}", w[1][0], w[1][1], w[0][2]);
            }
        }
    }
    assert!(in_lakes >= 20 && into >= 3, "{in_lakes} points of rivers in lakes, {into} coming into one");
}

#[test]
fn the_ground_fills_a_lake_to_its_level_and_tiles_meet_across_it() {
    let land = wide();
    let ground = ground();
    let (first, across) = (land.first(), land.across());
    // A lake a tile's edge crosses, the landscape under its water there.
    let mut found = None;
    'look: for lake in &land.lakes {
        for &k in &lake.cells {
            let (x, z) = (first + (k as usize % across) as f32 * 8.0, first + (k as usize / across) as f32 * 8.0);
            if x.rem_euclid(64.0) == 0.0 && land.lake_at(x, z).is_some_and(|l| l.2 > 0.99) && land.height(x, z) < lake.level - 0.8 {
                found = Some((x, z, lake.level));
                break 'look;
            }
        }
    }
    let (x, z, level) = found.expect("a lake across a tile's edge");
    let east = [(x / 64.0) as i32, (z / 64.0).floor() as i32];
    let west = [east[0] - 1, east[1]];
    let mut seen = Vec::new();
    for at in [west, east] {
        let mut region = tile(&ground, &land, at);
        let (lx, lz) = (x - at[0] as f32 * 64.0, z - at[1] as f32 * 64.0);
        seen.push(surface(&mut region, lx, lz, level + 3.0, level - 20.0));
        assert_eq!(laws::meets_the_landscape(&mut region, &land, at).unwrap(), Ok(()), "the tile {at:?} on the lake");
    }
    for (y, m) in &seen {
        assert_eq!(*m, Material::Water, "the lake at ({x}, {z})");
        assert!((y - level).abs() < 0.03, "the lake at ({x}, {z}) stands at {y}, its level {level}");
    }
}

#[test]
fn roads_run_from_the_garden_to_the_coast_and_paths_to_lakes_and_both_keep_off_the_water() {
    let land = wide();
    let roads: Vec<_> = land.ways.iter().filter(|w| w.kind == WayKind::Road).collect();
    let paths: Vec<_> = land.ways.iter().filter(|w| w.kind == WayKind::Path).collect();
    assert!(roads.len() >= 2 && !paths.is_empty(), "{} roads, {} paths", roads.len(), paths.len());
    // The first road begins at the garden and ends on the coast.
    let (start, end) = (roads[0].points[0], roads[0].points[roads[0].points.len() - 1]);
    assert!((start[0] - 32.0).hypot(start[1] - 60.0) < 12.0, "the first road begins at the garden, not at {start:?}");
    assert!(land.height(end[0], end[1]) < land.sea + 4.0, "the first road ends on the coast, not at {end:?} ({} m)", land.height(end[0], end[1]));
    for w in &land.ways {
        for s in w.points.windows(2) {
            for k in 0..=4 {
                let t = k as f32 / 4.0;
                let (x, z, y) = (s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t, s[0][2] + (s[1][2] - s[0][2]) * t);
                let h = land.height(x, z);
                assert!(h > land.sea, "a {:?} under the sea at ({x}, {z})", w.kind);
                let in_lake = land.lake_at(x, z).is_some_and(|l| l.2 > 0.9 && h < l.1 - 0.3);
                assert!(!in_lake, "a {:?} in a lake at ({x}, {z})", w.kind);
                // Its surface on the ground: a road cut and built up within a metre or so (a
                // little more where it is held to its steepest), a path on it.
                // On a bridge and the ramps up to it, a road stands higher.
                let bridged = land.bridges.iter().any(|b| (x - b.centre[0]).hypot(z - b.centre[1]) < b.span() + 16.0);
                let most = if w.kind == WayKind::Road { 1.5 } else { 0.6 };
                assert!(bridged || (y - h).abs() < most, "a {:?} at ({x}, {z}) stands {} m off the ground", w.kind, y - h);
            }
        }
        // Its climb over every 20 m along it: a road gentle (held to 0.25), a path no steeper than a
        // person walks.
        let along: Vec<f32> = std::iter::once(0.0).chain(w.points.windows(2).scan(0.0, |d, s| {
            *d += (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
            Some(*d)
        })).collect();
        let steepest = if w.kind == WayKind::Road { 0.26 } else { 0.6 };
        for i in 0..w.points.len() {
            if let Some(j) = (i + 1..w.points.len()).find(|&j| along[j] - along[i] >= 20.0) {
                let (run, rise) = (along[j] - along[i], (w.points[j][2] - w.points[i][2]).abs());
                assert!(rise <= steepest * run, "a {:?} climbs {rise} m in {run} m from {:?}", w.kind, w.points[i]);
            }
        }
    }
    // Each path ends at a lake's water.
    for p in &paths {
        let e = p.points[p.points.len() - 1];
        let near = (0..16).any(|k| {
            let a = k as f32 * std::f32::consts::TAU / 16.0;
            let (x, z) = (e[0] + 12.0 * a.cos(), e[1] + 12.0 * a.sin());
            land.lake_at(x, z).is_some_and(|l| l.2 > 0.9 && land.height(x, z) < l.1)
        });
        assert!(near, "a path ends at {e:?}, no lake's water within 12 m");
    }
}

#[test]
fn a_way_crosses_tiles_at_its_height_and_of_its_stuff_and_the_tiles_meet_it() {
    let land = wide();
    let ground = ground();
    for kind in [WayKind::Road, WayKind::Path] {
        let crossings = way_crossings(&land, kind);
        assert!(crossings.len() >= 4, "{} crossings of {kind:?}s", crossings.len());
        for (at, p, y) in crossings.into_iter().take(6) {
            // The tile it enters and the one it leaves (beside it across the edge it crosses).
            let (lx, _) = (p[0] - at[0] as f32 * 64.0, p[1] - at[1] as f32 * 64.0);
            let other = if lx < 0.01 { [at[0] - 1, at[1]] } else { [at[0], at[1] - 1] };
            let mut seen = Vec::new();
            for t in [at, other] {
                let mut region = tile(&ground, &land, t);
                let (x, z) = (p[0] - t[0] as f32 * 64.0, p[1] - t[1] as f32 * 64.0);
                seen.push(surface(&mut region, x, z, y + 3.0, y - 3.0));
                assert_eq!(laws::meets_the_landscape(&mut region, &land, t).unwrap(), Ok(()), "the {kind:?}'s tile {t:?}");
            }
            for (sy, m) in &seen {
                assert_eq!(*m, kind.material(), "the {kind:?} at {p:?}");
                assert!((sy - y).abs() < 0.05, "the {kind:?} at {p:?} stands at {sy}, its height {y}");
            }
            assert!((seen[0].0 - seen[1].0).abs() < 0.02, "the {kind:?} steps at {p:?}: {} against {}", seen[0].0, seen[1].0);
        }
    }
}

/// A small landscape whose road crosses its river on a tile's edge (seed 24's, two kilometres
/// across: at (-616, 128.3), 0.3 m south of z = 128), the deck and the water under it on the edge.
fn bridged() -> Landscape {
    Landscape::make(Spec { seed: 24, reach: 16, shape: Shape::Mainland })
}

#[test]
fn a_road_crosses_a_river_on_a_bridge_the_river_running_under_it_and_the_tiles_meet_it() {
    use plateau_engine::landscape::{DECK_DEPTH, DECK_LEAST, PARAPET_HIGH, flat_dist, meet, way_nearest};
    let ground = ground();
    let tile_of = |x: f32, z: f32| [(x / 64.0).floor() as i32, (z / 64.0).floor() as i32];
    let mut at_edge = 0;
    for land in [wide(), bridged()] {
        // Every road crosses every river it meets high over its water: none fords.
        let mut crossings = 0;
        for w in land.ways.iter().filter(|w| w.kind == WayKind::Road) {
            for s in w.points.windows(2) {
                for c in &land.courses {
                    for r in c.points.windows(2) {
                        if let Some((t, u, _)) = meet(s[0], s[1], r[0], r[1]) {
                            let (level, water) = (s[0][2] + (s[1][2] - s[0][2]) * t, r[0][2] + (r[1][2] - r[0][2]) * u);
                            assert!(level - water >= 2.0 * DECK_LEAST - 0.01, "a road fords a river at {:?}, {} m over its water", s[0], level - water);
                            crossings += 1;
                        }
                    }
                }
            }
        }
        assert!(crossings > 0 && crossings == land.bridges.len(), "{crossings} crossings, {} bridges", land.bridges.len());
        for b in &land.bridges {
            let w = &land.ways[b.way];
            let local = |x: f32, z: f32| {
                let t = tile_of(x, z);
                (t, x - t[0] as f32 * 64.0, z - t[1] as f32 * 64.0)
            };
            let (t, x, z) = local(b.centre[0], b.centre[1]);
            let mut region = tile(&ground, &land, t);
            // Its deck at the road's surface, of stone; open air under it; the river's water under that.
            let (top, m) = surface(&mut region, x, z, b.level + 3.0, b.level - 3.0);
            assert_eq!(m, Material::Stone, "the bridge at {:?}", b.centre);
            assert!((top - b.level).abs() < 0.05, "the bridge at {:?}: its deck at {top}, the road at {}", b.centre, b.level);
            let under = answer(&mut region, [x, b.water + 0.5 * (b.level - DECK_DEPTH - b.water), z], PERSON);
            assert!(under.distance > 0.2, "the bridge at {:?}: no room under it ({under:?})", b.centre);
            let water = answer(&mut region, [x, b.water - 0.1, z], PERSON);
            assert!(water.distance < 0.0 && water.material == Material::Water, "the bridge at {:?}: no water under it ({water:?})", b.centre);
            // A low wall along each side of it.
            let (_, near) = way_nearest(&w.points, b.centre[0], b.centre[1]);
            let k = w.points.windows(2).position(|s| flat_dist([s[0][0], s[0][1]], [near[0], near[1]]) + flat_dist([s[1][0], s[1][1]], [near[0], near[1]]) <= flat_dist([s[0][0], s[0][1]], [s[1][0], s[1][1]]) + 0.01).unwrap();
            let (a, c) = (w.points[k], w.points[k + 1]);
            let len = flat_dist([a[0], a[1]], [c[0], c[1]]);
            let (dx, dz) = ((c[0] - a[0]) / len, (c[1] - a[1]) / len);
            for side in [-1.0f32, 1.0] {
                let off = side * (w.width * 0.5 - 0.15);
                let (wall, m) = surface(&mut region, x - dz * off, z + dx * off, b.level + 3.0, b.level - 3.0);
                assert!(m == Material::Stone && (wall - (b.level + PARAPET_HIGH)).abs() < 0.08, "the bridge at {:?}: its wall at {wall} ({m:?})", b.centre);
            }
            // Along the road from before it to past it (by its own line, a quarter metre at a
            // time), its surface where the road's is, without a step.
            let mut stations: Vec<[f32; 3]> = Vec::new();
            let mut walked = 0.0;
            let mut centre_at = 0.0;
            for (j, s) in w.points.windows(2).enumerate() {
                let len = flat_dist([s[0][0], s[0][1]], [s[1][0], s[1][1]]);
                if j == k {
                    centre_at = walked + flat_dist([s[0][0], s[0][1]], [near[0], near[1]]);
                }
                let n = (len / 0.25).ceil() as usize;
                for i in 0..n {
                    let t = i as f32 / n as f32;
                    stations.push([s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t, walked + len * t]);
                }
                walked += len;
            }
            let mut last: Option<(f32, f32)> = None;
            let mut regions: Vec<([i32; 2], plateau_engine::Wasm)> = vec![(t, region)];
            for st in stations.iter().filter(|st| (st[2] - centre_at).abs() <= b.span() + 12.0) {
                let (_, on) = way_nearest(&w.points, st[0], st[1]);
                let along = st[2] - centre_at;
                let (t, x, z) = local(st[0], st[1]);
                if !regions.iter().any(|r| r.0 == t) {
                    regions.push((t, tile(&ground, &land, t)));
                }
                let region = &mut regions.iter_mut().find(|r| r.0 == t).unwrap().1;
                let (sy, m) = surface(region, x, z, on[2] + 3.0, on[2] - 3.0);
                assert_eq!(m, Material::Stone, "the road over the bridge at {:?}, {along} m along", b.centre);
                assert!((sy - on[2]).abs() < 0.06, "the road over the bridge at {:?}, {along} m along: at {sy}, its height {}", b.centre, on[2]);
                if let Some((l, a)) = last {
                    assert!((sy - l).abs() < 0.25 * (along - a) + 0.05, "the road over the bridge at {:?} steps {} m, {along} m along", b.centre, sy - l);
                }
                last = Some((sy, along));
            }
            // Every tile it reaches meets the landscape, the deck at its edge too.
            let reach = b.span() + w.width;
            let touched: std::collections::BTreeSet<[i32; 2]> = [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0), (0.0, 0.0)].iter().map(|(sx, sz)| tile_of(b.centre[0] + sx * reach, b.centre[1] + sz * reach)).collect();
            at_edge += (touched.len() > 1) as usize;
            for t in touched {
                let mut region = tile(&ground, &land, t);
                assert_eq!(laws::meets_the_landscape(&mut region, &land, t).unwrap(), Ok(()), "the tile {t:?} by the bridge at {:?}", b.centre);
            }
        }
    }
    assert!(at_edge > 0, "no bridge reaches a tile's edge");
    // A ground that fords where the bridge is (the river cut through the road, as the ground was
    // before bridges) is refused where the bridge lies on the edge, from either side.
    let land = bridged();
    let b = land.bridges.iter().find(|b| (b.centre[1] - 128.0).abs() < 1.0).expect("seed 24's bridge on z = 128");
    for t in [tile_of(b.centre[0], 127.0), tile_of(b.centre[0], 129.0)] {
        let mut region = Fords { inner: tile(&ground, &land, t), bridge: b.clone(), half: 0.5 * land.ways[b.way].width + 1.0, origin: [t[0] as f32 * 64.0, t[1] as f32 * 64.0] };
        let broken = laws::joins_broken(&mut region, &land, t).unwrap();
        assert!(broken.iter().any(|j| j.why.contains("on a bridge")), "the ground before bridges at {t:?}: {:?}", broken.first().map(|j| &j.why));
    }
}

#[test]
fn a_tile_that_does_not_carry_a_road_across_its_edge_is_refused() {
    let land = wide();
    let (at, p, y) = way_crossings(&land, WayKind::Road)[2];
    // The ground, not told of the ways: it lays no road.
    let mut window = land.window(at);
    assert!(!window.ways.is_empty());
    window.ways.clear();
    let mut region = ground().instantiate_in(SEED, &tile_params(at), Some(Arc::new(window))).unwrap();
    let (lx, lz) = (p[0] - at[0] as f32 * 64.0, p[1] - at[1] as f32 * 64.0);
    let (_, m) = surface(&mut region, lx, lz, y + 3.0, y - 3.0);
    assert_ne!(m, Material::Stone, "a ground told of no ways lays no road");
    let why = laws::meets_the_landscape(&mut region, &land, at).unwrap().expect_err("it does not carry the road");
    assert!(why.contains("road"), "{why}");
}

/// A tile that fords where a bridge carries the road over the river, as the ground did before
/// bridges: what its ground answers, with the deck taken away down to the river's water.
struct Fords<R> {
    inner: R,
    bridge: plateau_engine::landscape::Bridge,
    /// How far either side of the road's middle the ford is cut.
    half: f32,
    /// The tile's corner in the world.
    origin: [f32; 2],
}

impl<R: Region> Region for Fords<R> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        self.inner.sample(points, size, out)?;
        let b = &self.bridge;
        for (p, a) in points.iter().zip(out.iter_mut()) {
            let (dx, dz) = (p[0] + self.origin[0] - b.centre[0], p[2] + self.origin[1] - b.centre[1]);
            let along = dx * b.ahead[0] + dz * b.ahead[1];
            let across = (dz * b.ahead[0] - dx * b.ahead[1]).abs();
            // Over the water, within the deck's reach: open, as far as the water or the cut's side
            // (never further than what is there).
            let room = (p[1] - b.water).min(self.half - across).min(along + b.reach[0]).min(b.reach[1] - along);
            if room > 0.0 {
                *a = Answer::new(room, Material::Grass);
            }
        }
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        self.inner.describe()
    }
}

/// A stand-in tile that notes how far outside its square it is asked about.
struct Probe {
    worst: Arc<Mutex<f32>>,
}

impl Region for Probe {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
        let mut worst = self.worst.lock().unwrap();
        out.clear();
        for p in points {
            let outside = (-p[0]).max(p[0] - 64.0).max(-p[2]).max(p[2] - 64.0);
            *worst = worst.max(outside);
            out.push(Answer::new(p[1], Material::Grass));
        }
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        unreachable!()
    }
}

#[test]
fn wilderness_is_made_about_the_made_tiles_and_no_tile_is_asked_outside_its_square() {
    let worst = Arc::new(Mutex::new(f32::MIN));
    let made = vec![([0, 0], Probe { worst: worst.clone() }), ([1, 0], Probe { worst: worst.clone() })];
    let wild_worst = worst.clone();
    let made_count = Arc::new(Mutex::new(0));
    let counted = made_count.clone();
    let mut atlas = Atlas::new(made).unwrap().with_wild(Box::new(move |_| {
        *counted.lock().unwrap() += 1;
        Ok(Probe { worst: wild_worst.clone() })
    }));
    let mut out = Vec::new();
    // Batches as chunks ask them: each a few tiles, all about two kilometres.
    for b in 0..400 {
        let (cx, cz) = (((b * 7919) % 2000) as f32 - 1000.0, ((b * 104_729) % 2000) as f32 - 1000.0);
        let points: Vec<[f32; 3]> = (0..256).map(|k| [cx + (k % 16) as f32 * 9.7, 0.5, cz + (k / 16) as f32 * 9.7]).collect();
        atlas.sample(&points, PERSON, &mut out).unwrap();
        assert!(out.iter().all(|a| (a.distance - 0.5).abs() < 1e-5), "the wilderness answers as its tiles do");
    }
    let worst = *worst.lock().unwrap();
    assert!(worst <= SEAM_HALF + 1e-3, "a tile was asked {worst} m outside its square");
    assert!(atlas.wild_kept() <= WILD_KEPT, "{} wilderness tiles kept", atlas.wild_kept());
    assert!(*made_count.lock().unwrap() > WILD_KEPT, "wilderness let go and made again");
}

#[test]
fn the_ground_meets_the_landscape_at_every_edge_of_every_sort_of_tile() {
    let land = wide();
    let ground = ground();
    for (sort, at) in sorts(&land) {
        let mut area = tile(&ground, &land, at);
        assert_eq!(laws::meets_the_landscape(&mut area, &land, at).unwrap(), Ok(()), "the {sort} tile {at:?}");
    }
    // And where a river crosses a tile's edge: the river's tile and the tiles its course enters.
    let river = land.courses.iter().max_by_key(|c| c.points.len()).unwrap();
    let mut crossed = std::collections::BTreeSet::new();
    for q in &river.points {
        crossed.insert([(q[0] / 64.0).floor() as i32, (q[1] / 64.0).floor() as i32]);
    }
    for at in crossed.into_iter().take(8) {
        let mut area = tile(&ground, &land, at);
        assert_eq!(laws::meets_the_landscape(&mut area, &land, at).unwrap(), Ok(()), "the river's tile {at:?}");
    }
}

/// A world on `land` of the brook made wrong on purpose and the ground beside it, east.
fn brook_world(land: &Landscape, path: &std::path::Path, mode: plateau_engine::WorldMode) -> plateau_engine::edit::WorldSave {
    use plateau_engine::edit::{SavedLandscape, SavedTile, WorldSave};
    let mut save = WorldSave::new("A brook off the edge", SEED, Vec::new());
    save.tiles = vec![
        SavedTile { at: [0, 0], module: "areas/modules/brook-off-the-edge.wasm".into(), seed: SEED },
        SavedTile { at: [1, 0], module: "areas/modules/ground.wasm".into(), seed: SEED },
    ];
    save.landscape = Some(SavedLandscape { path: path.to_string_lossy().into_owned(), sha256: land.hash(), spec: land.spec, wild: "areas/modules/ground.wasm".into() });
    save.mode = mode;
    save
}

#[test]
fn a_tile_whose_brook_ends_at_its_edge_is_refused_in_world_mode() {
    use plateau_engine::live::World;
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::WorldMode;
    let land = small();
    let brook = Compiled::new(&std::fs::read(repo_root().join("areas/modules/brook-off-the-edge.wasm")).expect("run areas/build.sh"), Limits::default()).unwrap();
    let mut area = brook.instantiate_in(SEED, &tile_params([0, 0]), Some(Arc::new(land.window([0, 0])))).unwrap();
    // It reads the landscape, so is held to it; the garden, made before the landscape, does not.
    let read = |name: &str| std::fs::read(repo_root().join("areas/modules").join(name)).unwrap();
    assert!(plateau_engine::check::reads_landscape(&read("brook-off-the-edge.wasm")) && plateau_engine::check::reads_landscape(&read("ground.wasm")));
    assert!(!plateau_engine::check::reads_landscape(&read("garden.wasm")));
    let why = laws::meets_the_landscape(&mut area, &land, [0, 0]).unwrap().expect_err("its brook runs off its east edge");
    assert!(why.contains("east edge") && why.contains("no river or sea"), "{why}");
    // The ground beside it meets the landscape: only the brook's tile is the matter.
    let mut beside = tile(&ground(), &land, [1, 0]);
    assert_eq!(laws::meets_the_landscape(&mut beside, &land, [1, 0]).unwrap(), Ok(()));

    let path = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("plateau-brook-{}.landscape", std::process::id()));
    std::fs::write(&path, land.encode()).unwrap();
    let open = |mode| World::open(brook_world(&land, &path, mode), None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON);
    let refused = format!("{:#}", open(WorldMode::World).err().expect("not opened in world mode"));
    assert!(refused.contains("[0, 0]") && refused.contains("does not meet the landscape"), "{refused}");
    // In workshop mode it opens, the broken join kept to be shown.
    let world = open(WorldMode::Workshop).expect("opened in workshop mode").0;
    assert_eq!(world.broken_joins.iter().map(|j| j.at).collect::<Vec<_>>(), vec![[0, 0]]);
    // Posted where it breaks: on its east edge, where its brook runs off, and nowhere else.
    let brook = &world.broken_joins[0];
    assert!(brook.reads_landscape && brook.broken[0].why.contains("no river or sea"));
    for p in brook.broken.iter().flat_map(|b| &b.places) {
        assert!((p[0] - 64.0).abs() < 0.1 && (0.0..=64.0).contains(&p[2]), "posted at {p:?}");
    }
    std::fs::remove_file(&path).ok();
}

#[test]
fn a_tile_made_before_the_landscape_is_blended_and_where_its_joins_break_is_posted() {
    use plateau_engine::edit::{SavedLandscape, SavedTile, WorldSave};
    use plateau_engine::live::World;
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::WorldMode;
    let land = small();
    let path = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("plateau-garden-{}.landscape", std::process::id()));
    std::fs::write(&path, land.encode()).unwrap();
    let mut save = WorldSave::new("The garden on a landscape", SEED, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: SEED }];
    save.landscape = Some(SavedLandscape { path: path.to_string_lossy().into_owned(), sha256: land.hash(), spec: land.spec, wild: "areas/modules/ground.wasm".into() });
    save.mode = WorldMode::World;
    // Opened in world mode: it is blended, not held to the landscape.
    let world = World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).expect("opened").0;
    // Its walls stand above the landscape's ground at its edges: posted there, on its edges.
    let garden = world.broken_joins.iter().find(|j| j.at == [0, 0]).expect("the garden's joins judged");
    assert!(!garden.reads_landscape);
    let places: Vec<_> = garden.broken.iter().flat_map(|b| &b.places).collect();
    assert!(!places.is_empty());
    for p in places {
        let on_edge = [p[0], 64.0 - p[0], p[2], 64.0 - p[2]].iter().any(|d| d.abs() < 0.1);
        assert!(on_edge && (-0.1..=64.1).contains(&p[0]) && (-0.1..=64.1).contains(&p[2]), "posted at {p:?}");
    }
    std::fs::remove_file(&path).ok();
}


/// Z's island (`WORLD_PLAN.md`): land rising out of the sea on every side, the first tiles on dry
/// plain in the middle, a peak off it, rivers running out to every shore and roads to the shore
/// four ways; its shape kept in its bytes, so one made as a mainland from its seed is another.
#[test]
fn an_island_has_the_sea_all_round_and_rivers_to_every_shore() {
    let land = Landscape::make(Spec { seed: 1, reach: 32, shape: Shape::Island });
    let read = Landscape::decode(&land.encode()).unwrap();
    assert_eq!(read.spec.shape, Shape::Island);
    assert_eq!(read.hash(), land.hash());
    assert_ne!(Landscape::make(Spec { shape: Shape::Mainland, ..land.spec }).hash(), land.hash());

    // The sea all round: every point along the landscape's edge, and a little in, is under it.
    let (lo, hi) = land.extent();
    for k in 0..=64 {
        let t = lo + (hi - lo) * k as f32 / 64.0;
        for (x, z) in [(t, lo + 100.0), (t, hi - 100.0), (lo + 100.0, t), (hi - 100.0, t)] {
            assert!(land.height(x, z) < land.sea - 5.0, "the sea at ({x}, {z}): {} m", land.height(x, z));
        }
    }
    // The middle tile, where the first tiles are made, dry and gentle.
    for (x, z) in [(0.0, 0.0), (64.0, 0.0), (0.0, 64.0), (64.0, 64.0), (32.0, 32.0)] {
        let h = land.height(x, z);
        assert!(h > land.sea + 10.0 && h < land.sea + 40.0, "the middle at ({x}, {z}): {h} m");
    }
    // A peak well above the plain.
    assert!(land.heights().iter().any(|&h| h > land.sea + 150.0), "no peak");
    // Rivers running into the sea on every side: each quarter has a river whose last point is at
    // the sea, out past half the island.
    let mut sides = [false; 4];
    for c in &land.courses {
        let &[x, z, level] = c.points.last().unwrap();
        if level <= land.sea + 0.5 && (x * x + z * z).sqrt() > 700.0 {
            let side = if z.abs() > x.abs() { if z > 0.0 { 0 } else { 1 } } else if x > 0.0 { 2 } else { 3 };
            sides[side] = true;
        }
    }
    assert_eq!(sides, [true; 4], "rivers to the shore south, north, east, west");
    // Roads from the middle to the shore, more than one way.
    let shores = land
        .ways
        .iter()
        .filter(|w| w.kind == WayKind::Road)
        .filter_map(|w| [w.points.first(), w.points.last()].into_iter().flatten().find(|p| land.height(p[0], p[1]) < land.sea + 3.0))
        .count();
    assert!(shores >= 2, "{shores} roads reach the shore");
}

/// I0, first candidate for the oak recording. The island's own ground fails
/// admission at this shore. Revisit the join check before populating I8.
#[test]
fn the_seed_one_shore_currently_fails_its_own_join_check() {
    let land = Landscape::make(Spec { seed: 1, reach: 32, shape: Shape::Island });
    let at = [19, 12];
    let mut area = ground().instantiate_in(land.spec.seed, &tile_params(at), Some(Arc::new(land.window(at)))).unwrap();
    let breaks = laws::joins_broken(&mut area, &land, at).unwrap();
    let shore = breaks.iter().any(|b| {
        b.why.contains("no river or sea") && b.places.iter().any(|&[x, y, z]| x == 1279.0 && z == 768.0 && (y - land.sea).abs() < 0.001)
    });
    assert!(shore, "{breaks:?}");
}
