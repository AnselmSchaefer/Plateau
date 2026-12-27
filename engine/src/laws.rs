//! The laws an area, and a live world's graph, must keep (CONCEPT.md, "Laws"; POC_PLAN.md, step 3;
//! WORLD_PLAN.md, phase F), searched for rather than proved. Each search is seeded, so a failure
//! plays again exactly, and says what broke in words, for whoever made the area (Claude, from step
//! 5): where, at what size, by how much, and what the law asks. Each needs no right answer to
//! compare with: it relates the area to itself, at two sizes, along a ray, or from the start.
//!
//! | Law | Holds |
//! |---|---|
//! | `sizes_agree` | What a smaller viewer sees is the larger's world with more in it: seen from the larger's air, the two find the same surfaces within the larger's detail |
//! | `rings_agree` | What a viewer sees about itself, the next rings of chunks it sees show too, within their voxels: nothing thin and repeated is answered in `sample` that stands only about the viewer |
//! | `nothing_floats_far` | What the coarse rings far off draw (voxels of 1 to 8 m, the area asked as the viewer each is for) stands on the ground: nothing is drawn floating where its trunk fell between their corners |
//! | `gates_are_real` | Each place the area describes is reached by the size it names, and by nobody who is never that size |
//! | `no_traps` | From everywhere a body reaches, it can get back to the start, at some size |
//! | `same_everywhere` | The answers of a fixed set of chunks hash as they are kept in the repo |
//! | `nans_unseen` | The same answers with every NaN made one and with the machine's own |
//! | `never_too_long` | No distance is longer than the way to the surface |
//! | `surfaces_have_an_inside` | Wherever the distance comes to nought, something is solid right by it |
//! | `materials_go_down` | Below every solid surface reached, thin surface coats (grass, moss, leaf) give way to subsoil or core material (soil, mud, sand, stone, wood) |
//! | `sketch_materials` | Blue is water, grey is stone rock/cliff, brown is land (not water), within a tolerance |
//! | `sketch_places` | Every orange mark is reached by the tiny alone |
//! | `fastened` | Every part of an element that is not its body is fastened at a point inside its body, or inside the moving part it goes with, as it is made, and, what moves or hangs, as its script moves it; what hangs hangs below that point |
//! | `foot_in_the_ground` | Whatever a growing element stands on, at every stage of its life, goes down into the ground: no trunk begins above it, to show its underside |
//! | `borders_match` | Ground height, water level, and surface material are continuous along a shared edge with a neighbouring area |
//!
//! And those a live world's graph keeps (`WORLD_PLAN.md`, phase F; `world_graph` asks them all):
//!
//! | Law | Holds |
//! |---|---|
//! | `relations_are_whole` | Every relation joins things that are there (or, for history, were): elements, edits, water bodies; whatever fills an opening is attached to what it is in |
//! | `rests_are_contacts` | Every `rests_on` is a real contact, within a tolerance of the smaller object's size, between things in the world |
//! | `none_unsupported` | Every element is ground, rooted, afloat, carried, or rests on or is attached to something |
//! | `nothing_falls_further` | Asked again how it stands, no loose element that has settled moves |
//! | `cuts_are_derived` | Every piece made by a cut is `derived_from` what it was cut from, along the cut it carries |
//! | `graph_round_trips` | The graph written to a save and read back is the same graph |

use crate::atlas::{BorderSample, Side, sample_edge, sample_edge_within};
use crate::chunk::{CELLS, Key};
use crate::reach::{HIGHEST, LOWEST, Reach, Stand, World};
use crate::sketch::{Pen, Sketch};
use crate::wasm::{Compiled, Limits};
use crate::{Answer, Description, Material, Region, Result, SIZES, START, Size, WIDTH, chunk, hash, numbers, rings};
use crate::math::Exact;

/// A law kept, or broken and why.
pub type Verdict = std::result::Result<(), String>;

/// Sizes from the tiny to a person, each about three times the one before: the two sizes and
/// those between, which a player passes through growing and shrinking.
pub const LADDER: [f32; 5] = [0.017, 0.054, 0.17, 0.54, 1.7];

/// A length in words: in metres, centimetres or millimetres, as suits it.
pub fn length(m: f32) -> String {
    let a = m.abs();
    if a >= 1.0 {
        format!("{m:.2} m")
    } else if a >= 0.01 {
        format!("{:.1} cm", m * 100.0)
    } else {
        format!("{:.2} mm", m * 1000.0)
    }
}

/// A point in words, to a precision that suits a viewer `size` tall.
pub fn at(p: [f32; 3], size: f32) -> String {
    let digits = if size < 0.1 { 4 } else if size < 5.0 { 2 } else { 1 };
    // Nought without a sign, however near it was on either side.
    let c = p.map(|c| {
        let s = format!("{c:.digits$}");
        if s.trim_start_matches('-').chars().all(|ch| ch == '0' || ch == '.') { s.trim_start_matches('-').to_string() } else { s }
    });
    format!("({}, {}, {})", c[0], c[1], c[2])
}

/// Where the laws look closely: the start, on the ground the south border says is there, and every
/// place the area describes.
pub fn spots(d: &Description) -> Vec<[f32; 3]> {
    let ground = d.borders.south.ground.get(START[0] as usize).copied().unwrap_or(0.0);
    std::iter::once([START[0] as f32, ground, START[1] as f32]).chain(d.places.iter().map(|p| p.at)).collect()
}

/// Rays for looking at an area as a viewer `size` tall sees it: half from about the spots, half
/// from anywhere over the area, up to three heights above the ground; looking every way but mostly
/// down. Each its origin and its direction.
fn rays(spots: &[[f32; 3]], size: f32, n: usize, next: &mut impl FnMut() -> f32) -> Vec<([f32; 3], [f32; 3])> {
    (0..n)
        .map(|k| {
            let o = if k % 2 == 0 {
                let s = spots[(k / 2) % spots.len()];
                [s[0] + (next() * 2.0 - 1.0) * 3.0 * size, s[1] + next() * 2.0 * size, s[2] + (next() * 2.0 - 1.0) * 3.0 * size]
            } else {
                [next() * WIDTH, next() * (3.0 * size + 3.0) - 1.0, next() * WIDTH]
            };
            let mut d = [next() * 2.0 - 1.0, next() * 1.3 - 1.0, next() * 2.0 - 1.0];
            let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().most(1e-6);
            d = d.map(|c| c / l);
            (o, d)
        })
        .collect()
}

fn along(ray: &([f32; 3], [f32; 3]), t: f32) -> [f32; 3] {
    [0, 1, 2].map(|a| ray.0[a] + ray.1[a] * t)
}

fn answers(area: &mut dyn Region, points: &[[f32; 3]], size: f32) -> Result<Vec<Answer>> {
    let mut out = Vec::new();
    chunk::sample(area, points, size, &mut out)?;
    Ok(out)
}

/// How far along each ray a ball of radius `r` goes before it touches a surface, as a viewer `size`
/// tall sees it, within `far`: a look that cannot see through gaps narrower than the ball.
fn thick(area: &mut dyn Region, rays: &[([f32; 3], [f32; 3])], size: f32, r: f32, far: f32) -> Result<Vec<Option<f32>>> {
    let mut t = vec![0.0f32; rays.len()];
    let mut hit = vec![None; rays.len()];
    let mut active: Vec<usize> = (0..rays.len()).collect();
    for _ in 0..400 {
        if active.is_empty() {
            break;
        }
        let points: Vec<_> = active.iter().map(|&k| along(&rays[k], t[k])).collect();
        let out = answers(area, &points, size)?;
        let mut still = Vec::new();
        for (j, &k) in active.iter().enumerate() {
            let d = out[j].distance;
            if d < r * 1.02 {
                hit[k] = Some(t[k]);
            } else {
                t[k] += d - r;
                if t[k] <= far {
                    still.push(k);
                }
            }
        }
        active = still;
    }
    // A ray still going after so many steps is creeping along a surface: it touches it.
    for k in active {
        hit[k] = Some(t[k]);
    }
    Ok(hit)
}

/// **Sizes agree**: what a smaller viewer sees is the larger one's world with more in it, never
/// another world (CONCEPT.md: "the crack a person sees is where the tiny find the cave").
///
/// For each size of `LADDER` and the next one up, `rays` looks from the larger's open air, each a
/// ball as wide as the larger's detail (a twentieth of its height, so neither sees into gaps the
/// larger cannot), as each of the two sees the area. Where one stops at a surface, the other must
/// see a surface there too, within a tenth of the larger's height. So detail may roughen what the
/// larger sees, and open cracks and caves into it behind openings too small for the larger, but not
/// move it, raise it, or take it away. On failure, says the worst case and how many there were.
pub fn sizes_agree(area: &mut dyn Region, description: &Description, seed: u32, rays_a_pair: usize) -> Result<Verdict> {
    let spots = spots(description);
    let mut next = numbers(seed);
    let (mut worst, mut broken, mut looked): (Option<(f32, String)>, usize, usize) = (None, 0, 0);
    for pair in LADDER.windows(2) {
        let (small, large) = (pair[0], pair[1]);
        let (r, tolerance) = (large / 20.0, large / 10.0);
        // From where the larger sees open air.
        let all = rays(&spots, large, rays_a_pair, &mut next);
        let origins: Vec<_> = all.iter().map(|r| r.0).collect();
        let clear = answers(area, &origins, large)?;
        let rays: Vec<_> = all.into_iter().zip(&clear).filter(|(_, a)| a.distance > 2.0 * r).map(|(r, _)| r).collect();
        looked += rays.len();
        let far = 6.0 * large;
        let (by_small, by_large) = (thick(area, &rays, small, r, far)?, thick(area, &rays, large, r, far)?);
        // Each stop, asked of the other size.
        let mut stops = [Vec::new(), Vec::new()];
        for (k, (s, l)) in by_small.iter().zip(&by_large).enumerate() {
            if let Some(t) = s {
                stops[0].push((k, along(&rays[k], *t)));
            }
            if let Some(t) = l {
                stops[1].push((k, along(&rays[k], *t)));
            }
        }
        let mut bad = std::collections::HashSet::new();
        for (which, (seen_by, asked)) in [(small, large), (large, small)].into_iter().enumerate() {
            let points: Vec<_> = stops[which].iter().map(|s| s.1).collect();
            let other = answers(area, &points, asked)?;
            for (&(k, p), a) in stops[which].iter().zip(&other) {
                let over = a.distance - (r + tolerance);
                if over <= 0.0 {
                    continue;
                }
                bad.insert(k);
                let why = if which == 0 {
                    format!(
                        "at {} a {} viewer sees a surface that a {} viewer does not: to the larger, the nearest surface there is at \
                         least {} away",
                        at(p, small),
                        length(seen_by),
                        length(asked),
                        length(a.distance - r)
                    )
                } else {
                    format!(
                        "at {} a {} viewer sees a surface that is not there for a {} viewer: to the smaller, the nearest surface \
                         there is at least {} away",
                        at(p, small),
                        length(seen_by),
                        length(asked),
                        length(a.distance - r)
                    )
                };
                if worst.as_ref().is_none_or(|(w, _)| over / large > *w) {
                    worst = Some((over / large, format!("{why}, more than the {} allowed", length(tolerance))));
                }
            }
        }
        broken += bad.len();
    }
    Ok(match worst {
        None => Ok(()),
        Some((_, why)) => Err(format!(
            "sizes do not agree: {why} ({broken} of {looked} looks found such a place; seed {seed}). What a smaller viewer sees must \
             be the larger's world with more in it: detail may roughen a surface by up to a tenth of the larger's height, and open \
             cracks and caves behind openings too small for the larger to see, but never move, raise or take away what the larger \
             sees. Give a detail only where `View::sees` says it is seen, faded in by it, and work out the shapes the larger sees \
             the same way at every size."
        )),
    })
}

/// How many rings past a viewer's own `rings_agree` asks: about eight of their heights.
pub const RINGS_ASKED: i32 = 3;

/// Points on the ground all over the area, a grid of `n` a side, as a viewer `size` tall finds it
/// looking straight down from high above: where `rings_agree` looks.
fn ground_spots(area: &mut dyn Region, description: &Description, n: usize, size: f32) -> Result<Vec<[f32; 3]>> {
    let mut top = HIGHEST;
    let mut bot = LOWEST;
    for p in &description.places {
        top = top.most(p.at[1] + 32.0);
        bot = bot.least(p.at[1] - 32.0);
    }
    // If any column is still inside solid at `top` (e.g., a high mountain tile with no places),
    // raise `top` until above the terrain.
    let coords: Vec<[f32; 2]> = (0..n * n)
        .map(|k| [(k % n) as f32 * WIDTH / n as f32 + 0.5 * WIDTH / n as f32, (k / n) as f32 * WIDTH / n as f32 + 0.5 * WIDTH / n as f32])
        .collect();
    for _ in 0..8 {
        let probes: Vec<[f32; 3]> = coords.iter().map(|&[x, z]| [x, top, z]).collect();
        let out = answers(area, &probes, size)?;
        if out.iter().all(|a| a.distance > 0.0) {
            break;
        }
        top += 64.0;
    }
    let far = (top - bot).most(60.0);
    let rays: Vec<([f32; 3], [f32; 3])> = coords.iter().map(|&[x, z]| ([x, top, z], [0.0, -1.0, 0.0])).collect();
    let hits = thick(area, &rays, size, 0.0, far)?;
    Ok(rays.iter().zip(hits).filter_map(|(r, t)| t.map(|t| along(r, t))).collect())
}

/// **Rings agree** (`WORLD_PLAN.md`, phase Q): what a viewer sees about itself, the rings of chunks
/// it sees further off show too, within those rings' own voxels.
///
/// A viewer's own chunks are asked for their size, the next ring's for twice it, and so on
/// (`chunk::Key::size`). Detail that a viewer's own level holds but the next rings' do not is seen
/// only about them: a meadow's blades of grass answered in `sample` stood at the tiny's feet and
/// were stumps a little further off, rising out of the ground as they walked. For each size a
/// player is, and each of its next `RINGS_ASKED` rings, `rays` look from just above the ground all
/// over the area, each a ball as wide as the ring's voxel, as the viewer's own level and the ring's
/// see it; where one stops at a surface, the other must see one there too, within two of the
/// ring's voxels. Thin, repeated things belong to `Area::scatter`, placed at the viewer's own size
/// in every ring; `sample` keeps what can be carved.
pub fn rings_agree(area: &mut dyn Region, description: &Description, seed: u32, rays_a_ring: usize) -> Result<Verdict> {
    let mut next = numbers(seed);
    let (mut worst, mut broken, mut looked): (Option<(f32, String)>, usize, usize) = (None, 0, 0);
    for &(_, played) in &SIZES {
        let own = rings::finest(played);
        let small = chunk::level_size(own);
        let spots = ground_spots(area, description, 16, small)?;
        if spots.is_empty() {
            continue;
        }
        for ring in 1..=RINGS_ASKED {
            let level = own + ring;
            if level > rings::COARSEST {
                break;
            }
            let large = chunk::level_size(level);
            let voxel = 2f32.powi(level);
            let (r, tolerance) = (voxel, 2.0 * voxel);
            // From just above the ground, looking down and about.
            let all: Vec<([f32; 3], [f32; 3])> = (0..rays_a_ring)
                .map(|k| {
                    let s = spots[k % spots.len()];
                    let o = [s[0] + (next() * 2.0 - 1.0) * 3.0 * played, s[1] + (0.3 + 1.7 * next()) * played, s[2] + (next() * 2.0 - 1.0) * 3.0 * played];
                    let d = [next() * 2.0 - 1.0, next() * 1.3 - 1.0, next() * 2.0 - 1.0];
                    let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().most(1e-6);
                    (o, d.map(|c| c / l))
                })
                .collect();
            let origins: Vec<_> = all.iter().map(|r| r.0).collect();
            let (clear_large, clear_small) = (answers(area, &origins, large)?, answers(area, &origins, small)?);
            let rays: Vec<_> = all.into_iter().zip(clear_large.iter().zip(&clear_small)).filter(|(_, (a, b))| a.distance > 2.0 * r && b.distance > 2.0 * r).map(|(r, _)| r).collect();
            looked += rays.len();
            let far = 6.0 * played;
            let (by_own, by_ring) = (thick(area, &rays, small, r, far)?, thick(area, &rays, large, r, far)?);
            let mut bad = std::collections::HashSet::new();
            for (which, (stops, asked)) in [(&by_own, large), (&by_ring, small)].into_iter().enumerate() {
                let found: Vec<(usize, [f32; 3])> = stops.iter().enumerate().filter_map(|(k, t)| t.map(|t| (k, along(&rays[k], t)))).collect();
                let points: Vec<_> = found.iter().map(|f| f.1).collect();
                let other = answers(area, &points, asked)?;
                for (&(k, p), a) in found.iter().zip(&other) {
                    let over = a.distance - (r + tolerance);
                    if over <= 0.0 {
                        continue;
                    }
                    bad.insert(k);
                    let why = if which == 0 {
                        format!(
                            "at {} {} sees, at their own level (asked as {} sees), a surface that the ring of chunks {ring} out from them (asked as {} sees) does not: to it the nearest surface there is {} away",
                            at(p, played),
                            a_size_of(played),
                            length(small),
                            length(large),
                            length(a.distance - r)
                        )
                    } else {
                        format!(
                            "at {} the ring of chunks {ring} out from {} (asked as {} sees) shows a surface that their own level (asked as {} sees) does not: to it the nearest surface there is {} away",
                            at(p, played),
                            a_size_of(played),
                            length(large),
                            length(small),
                            length(a.distance - r)
                        )
                    };
                    if worst.as_ref().is_none_or(|(w, _)| over / voxel > *w) {
                        worst = Some((over / voxel, format!("{why}, more than the {} allowed", length(tolerance))));
                    }
                }
            }
            broken += bad.len();
        }
    }
    Ok(match worst {
        None => Ok(()),
        Some((_, why)) => Err(format!(
            "rings do not agree: {why} ({broken} of {looked} looks found such a place; seed {seed}). A viewer sees chunks further off \
             made for larger viewers; detail their own level holds and those rings do not is seen only about them, and rises out of \
             the ground as they walk. What is thin and repeated (blades of grass, reeds, flowers) is scattered, not answered: give it \
             in `Area::scatter` (`Scatter::of`), which the engine places at the viewer's own size however far off; keep `sample` for \
             what can be carved."
        )),
    })
}

/// The levels `nothing_floats_far` asks: the rings Y added far off, voxels of 1 to 8 m.
pub const FAR_LEVELS: std::ops::RangeInclusive<i32> = 0..=rings::COARSEST;

/// **Nothing floats far off** (`WORLD_PLAN.md`, R2, from Y): what the coarse rings draw stands on
/// something. Each ring far off is drawn in voxels of 1 to 8 m, the area asked as the viewer that
/// ring is for (`chunk::level_size`); a trunk thinner than a voxel falls between its corners, and
/// the crown it holds up is drawn floating in the sky. For each of those levels, the area's corners
/// are asked over the whole tile, as the engine asks them, from below its lowest ground to well
/// above its highest; what is drawn there (`Answer::drawn`: solid or water, not cloud or mist) is
/// joined corner to corner as the mesh joins it (across faces, edges and corners of a cell), and
/// every piece must reach the bottom of what was asked, or the tile's edge (a neighbour may hold
/// it up). On failure, says the largest piece that floats, where, and in which ring.
pub fn nothing_floats_far(area: &mut dyn Region, description: &Description) -> Result<Verdict> {
    // From below the lowest ground found to well above the highest: a person's look down from
    // high over the tile, at the finest of these levels.
    let spots = ground_spots(area, description, 16, chunk::level_size(*FAR_LEVELS.start()))?;
    let (low, high) = spots.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), s| (l.least(s[1]), h.most(s[1])));
    let (low, high) = if spots.is_empty() { (-16.0, 16.0) } else { (low, high) };
    let mut worst: Option<(usize, String)> = None;
    let mut floating = 0usize;
    // Where the others are, the largest first: so a maker finds every one at once.
    let mut others: Vec<(usize, [f32; 3], f32)> = Vec::new();
    for level in FAR_LEVELS {
        let voxel = 2f32.powi(level);
        let size = chunk::level_size(level);
        let across = (WIDTH / voxel) as usize + 1;
        let y0 = ((low / voxel).floor() - 3.0) * voxel;
        let up = (((high + 40.0 - y0) / voxel).ceil() as usize).max(4);
        let index = |x: usize, y: usize, z: usize| (x * up + y) * across + z;
        let mut points = Vec::with_capacity(across * across * up);
        for x in 0..across {
            for y in 0..up {
                for z in 0..across {
                    points.push([x as f32 * voxel, y0 + y as f32 * voxel, z as f32 * voxel]);
                }
            }
        }
        let mut drawn = Vec::with_capacity(points.len());
        for batch in points.chunks(crate::wasm::MOST_POINTS) {
            drawn.extend(answers(area, batch, size)?.into_iter().map(|a| a.drawn() < 0.0 && !matches!(a.material, Material::Cloud | Material::Mist)));
        }
        // Each piece found from its first corner, its corners joined as the mesh joins them.
        let mut seen = vec![false; drawn.len()];
        for x0 in 0..across {
            for y0i in 0..up {
                for z0 in 0..across {
                    let start = index(x0, y0i, z0);
                    if !drawn[start] || seen[start] {
                        continue;
                    }
                    seen[start] = true;
                    let mut stack = vec![(x0, y0i, z0)];
                    let (mut count, mut held, mut lowest) = (0usize, false, (x0, y0i, z0));
                    let (mut lo, mut hi) = ([x0, y0i, z0], [x0, y0i, z0]);
                    while let Some((x, y, z)) = stack.pop() {
                        count += 1;
                        lo = [lo[0].min(x), lo[1].min(y), lo[2].min(z)];
                        hi = [hi[0].max(x), hi[1].max(y), hi[2].max(z)];
                        held |= y == 0 || x == 0 || z == 0 || x + 1 == across || z + 1 == across;
                        if y < lowest.1 {
                            lowest = (x, y, z);
                        }
                        for dx in -1i32..=1 {
                            for dy in -1i32..=1 {
                                for dz in -1i32..=1 {
                                    let (nx, ny, nz) = (x as i32 + dx, y as i32 + dy, z as i32 + dz);
                                    if nx < 0 || ny < 0 || nz < 0 || nx as usize >= across || ny as usize >= up || nz as usize >= across {
                                        continue;
                                    }
                                    let k = index(nx as usize, ny as usize, nz as usize);
                                    if drawn[k] && !seen[k] {
                                        seen[k] = true;
                                        stack.push((nx as usize, ny as usize, nz as usize));
                                    }
                                }
                            }
                        }
                    }
                    if held {
                        continue;
                    }
                    // What floats as finer rings see it too (stood on what `sample` does not
                    // answer: a heron on legs of the `Scene` layer) is not this law's.
                    let corner = |i: [usize; 3]| [i[0] as f32 * voxel, y0 + i[1] as f32 * voxel, i[2] as f32 * voxel];
                    let (plo, phi) = (corner(lo), corner(hi));
                    // From a little below the lowest ground, or the piece itself in a shaft below that.
                    let fine_low = y0.most((low - 2.0).least(plo[1] - voxel));
                    if !stands_finer(area, [plo[0] - voxel, fine_low, plo[2] - voxel], [phi[0] + voxel, phi[1] + voxel, phi[2] + voxel], (plo, phi))? {
                        continue;
                    }
                    floating += 1;
                    let p = [lowest.0 as f32 * voxel, y0 + lowest.1 as f32 * voxel, lowest.2 as f32 * voxel];
                    others.push((count, p, voxel));
                    if worst.as_ref().is_none_or(|(w, _)| count > *w) {
                        worst = Some((
                            count,
                            format!(
                                "the ring drawn in voxels of {} (the area asked as {} sees) draws {count} of its corners floating, the lowest at {}, joined to nothing below",
                                length(voxel),
                                length(size),
                                at(p, size)
                            ),
                        ));
                    }
                }
            }
        }
    }
    others.sort_by_key(|a| std::cmp::Reverse(a.0));
    let more: Vec<String> = others.iter().skip(1).take(6).map(|(n, p, v)| format!("{n} at {} in voxels of {}", at(*p, 20.0 * v), length(*v))).collect();
    let more = if more.is_empty() { String::new() } else { format!("; the next: {}", more.join(", ")) };
    Ok(match worst {
        None => Ok(()),
        Some((_, why)) => Err(format!(
            "something far off floats: {why} ({floating} such pieces in all{more}). Far off, the engine draws the land in voxels of 1 to 8 m \
             and asks the area as the viewer those are for (twenty voxels tall); what is thinner than a voxel (a trunk, a post, a \
             stem) falls between their corners, and what it holds up is drawn in the sky. Draw it at least as thick as the viewer's \
             voxel (`View::drawn_at_least`), and keep what it holds up no wider than the viewer sees it."
        )),
    })
}

/// The level `nothing_floats_far` asks whether what floats far off stands when seen nearer:
/// voxels of a quarter of a metre (a ring a person sees about 50 m off).
const FINER_LEVEL: i32 = -2;

/// Whether what a coarse ring drew floating in `piece` (its lowest and highest corners) stands on
/// something as the ring of `FINER_LEVEL` sees it, within the box `lo` to `hi`: whether what that
/// ring draws within the piece reaches the box's bottom or its sides (what reaches past the box
/// is taken to stand). Samples lazily along the BFS frontier so large coarse-ring boxes do not
/// sample empty air around a small floating prop.
fn stands_finer(area: &mut dyn Region, lo: [f32; 3], hi: [f32; 3], piece: ([f32; 3], [f32; 3])) -> Result<bool> {
    let voxel = 2f32.powi(FINER_LEVEL);
    let size = chunk::level_size(FINER_LEVEL);
    let n = [0, 1, 2].map(|a| ((hi[a] - lo[a]) / voxel).ceil().most(0.0) as usize + 1);
    let index = |i: [usize; 3]| (i[0] * n[1] + i[1]) * n[2] + i[2];
    let at = |i: [usize; 3]| [0, 1, 2].map(|a| lo[a] + i[a] as f32 * voxel);
    let on_edge = |i: [usize; 3]| i[1] == 0 || i[0] == 0 || i[2] == 0 || i[0] + 1 == n[0] || i[1] + 1 == n[1] || i[2] + 1 == n[2];
    let (plo, phi) = piece;
    let mut visited = vec![false; n[0] * n[1] * n[2]];
    let mut pending: Vec<[usize; 3]> = Vec::new();
    let i_lo = [0, 1, 2].map(|a| (((plo[a] - lo[a]) / voxel).ceil().most(0.0) as usize).min(n[a]));
    let i_hi = [0, 1, 2].map(|a| (((phi[a] - lo[a]) / voxel).floor().most(-1.0) as isize + 1).max(0) as usize);
    for x in i_lo[0]..i_hi[0].min(n[0]) {
        for y in i_lo[1]..i_hi[1].min(n[1]) {
            for z in i_lo[2]..i_hi[2].min(n[2]) {
                let i = [x, y, z];
                let p = at(i);
                if (0..3).all(|a| p[a] >= plo[a] && p[a] <= phi[a]) {
                    visited[index(i)] = true;
                    pending.push(i);
                }
            }
        }
    }
    let mut frontier: Vec<[usize; 3]> = Vec::new();
    while !pending.is_empty() {
        frontier.clear();
        for batch in pending.chunks(crate::wasm::MOST_POINTS) {
            let pts: Vec<[f32; 3]> = batch.iter().map(|&i| at(i)).collect();
            for (&i, a) in batch.iter().zip(answers(area, &pts, size)?) {
                if a.drawn() < 0.0 && !matches!(a.material, Material::Cloud | Material::Mist) {
                    if on_edge(i) {
                        return Ok(true);
                    }
                    frontier.push(i);
                }
            }
        }
        pending.clear();
        for &i in &frontier {
            for dx in 0..3 {
                for dy in 0..3 {
                    for dz in 0..3 {
                        let j = [i[0] + dx - 1, i[1] + dy - 1, i[2] + dz - 1];
                        let k = index(j);
                        if !visited[k] {
                            visited[k] = true;
                            pending.push(j);
                        }
                    }
                }
            }
        }
    }
    Ok(false)
}

/// A size in words, with an article: `a tiny (1.7 cm)`.
fn a_size_of(size: f32) -> String {
    if size < 0.1 {
        format!("a tiny ({})", length(size))
    } else {
        format!("a person ({})", length(size))
    }
}

/// **Distances never too long** (found in step 2): no answer's distance is longer than the way to
/// the surface, at any size of `LADDER`, so the engine can step as far as it says. Searched two
/// ways: `rays` marched as the engine marches them, each step checked for landing on the far side
/// of a surface; and about every surface they find, points asked how far it is, against the way to
/// it. A distance may be up to `TOO_LONG` over, for rounding.
pub fn never_too_long(area: &mut dyn Region, description: &Description, seed: u32, rays_a_size: usize) -> Result<Verdict> {
    const TOO_LONG: f32 = 0.01;
    let spots = spots(description);
    let mut next = numbers(seed);
    let (mut worst, mut broken, mut looked): (Option<(f32, String)>, usize, usize) = (None, 0, 0);
    let report = |ratio: f32, size: f32, p: [f32; 3], said: f32, way: f32, worst: &mut Option<(f32, String)>| {
        if worst.as_ref().is_none_or(|(w, _)| ratio > *w) {
            *worst = Some((
                ratio,
                format!(
                    "at {}, for a {} viewer, the area answers a distance of {}, but a surface is at most {} away: {:.2} times too long",
                    at(p, size),
                    length(size),
                    length(said),
                    length(way),
                    ratio
                ),
            ));
        }
    };
    for &size in &LADDER {
        let (close, slack) = (0.001 * size, 1e-4 * size);
        let rays = rays(&spots, size, rays_a_size, &mut next);
        looked += rays.len();
        let far = 6.0 * size;
        let mut t = vec![0.0f32; rays.len()];
        let mut last: Vec<Option<(f32, f32)>> = vec![None; rays.len()];
        let mut surfaces = Vec::new();
        let mut active: Vec<usize> = (0..rays.len()).collect();
        let mut bad = std::collections::HashSet::new();
        // The rays, each stepped by the distance it is told; a step landing beyond a surface
        // (further than rounding) is a distance too long, by as much as the surface is nearer.
        let mut overshot = Vec::new();
        for _ in 0..200 {
            if active.is_empty() {
                break;
            }
            let points: Vec<_> = active.iter().map(|&k| along(&rays[k], t[k])).collect();
            let out = answers(area, &points, size)?;
            let mut still = Vec::new();
            for (j, &k) in active.iter().enumerate() {
                let d = out[j].distance;
                if let Some((t0, d0)) = last[k]
                    && d0.signum() != d.signum()
                    && d.abs() > slack + close
                {
                    overshot.push((k, t0, d0, t[k]));
                    continue;
                }
                if d.abs() < close {
                    surfaces.push((k, t[k], d));
                    continue;
                }
                last[k] = Some((t[k], d));
                t[k] += d.abs();
                if t[k] <= far {
                    still.push(k);
                }
            }
            active = still;
        }
        // Each overshoot narrowed to where the surface is crossed.
        for (k, t0, d0, mut t1) in overshot {
            let mut t_in = t0;
            for _ in 0..16 {
                let mid = (t_in + t1) * 0.5;
                let d = answers(area, &[along(&rays[k], mid)], size)?[0].distance;
                if d.signum() == d0.signum() { t_in = mid } else { t1 = mid }
            }
            let way = t1 - t0;
            let ratio = d0.abs() / way.most(1e-9);
            if d0.abs() > way * (1.0 + TOO_LONG) + slack {
                bad.insert(k);
                report(ratio, size, along(&rays[k], t0), d0.abs(), way, &mut worst);
            }
        }
        // About each surface found (a surface for certain: the answer's sign changes across it),
        // points asked how far it is.
        let confirm: Vec<_> = surfaces.iter().map(|&(k, t, _)| along(&rays[k], t + 3.0 * close)).collect();
        let beyond = answers(area, &confirm, size)?;
        let mut near = Vec::new();
        for (&(k, t, d), b) in surfaces.iter().zip(&beyond) {
            let approach = last[k].map_or(d, |l| l.1);
            if b.distance.signum() != approach.signum() {
                let q = along(&rays[k], t + 1.5 * close);
                for _ in 0..4 {
                    let reach = next() * 0.3 * size;
                    let v = [next() * 2.0 - 1.0, next() * 2.0 - 1.0, next() * 2.0 - 1.0];
                    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().most(1e-6);
                    near.push((k, [0, 1, 2].map(|a| q[a] + v[a] / l * reach), reach + 1.5 * close));
                }
            }
        }
        let points: Vec<_> = near.iter().map(|n| n.1).collect();
        let out = answers(area, &points, size)?;
        for (&(k, p, way), a) in near.iter().zip(&out) {
            if a.distance.abs() > way * (1.0 + TOO_LONG) + slack {
                bad.insert(k);
                report(a.distance.abs() / way, size, p, a.distance.abs(), way, &mut worst);
            }
        }
        broken += bad.len();
    }
    Ok(match worst {
        None => Ok(()),
        Some((ratio, why)) => Err(format!(
            "distances are too long: {why} ({broken} of {looked} rays found such a place; seed {seed}). A distance may be less than \
             the true one, never more: the engine steps that far without looking, so it would step through the surface. Scaling a \
             distance never moves its surface: multiply the part that is too long by {:.2} or less (steep detail, sums that are not \
             distances, a bound answered close to what it bounds).",
            (1.0 / ratio * 0.95).least(0.95)
        )),
    })
}

/// **Surfaces have an inside** (found in step 3): wherever the area's distance comes to nought,
/// there is solid right by it. Where a shape cut out ends exactly at the surface it is cut from (a
/// pit cut down from the ground's very surface, a door cut flush with a wall's face), the distance
/// is nought across its mouth: a surface with nothing inside it, which a ray stops at and a body
/// stands on or walks into. Rays at each size of `LADDER` stop wherever the distance says they
/// touch; about each stop, points a little way off each way are asked whether one is inside.
pub fn surfaces_have_an_inside(area: &mut dyn Region, description: &Description, seed: u32, rays_a_size: usize) -> Result<Verdict> {
    let spots = spots(description);
    let mut next = numbers(seed);
    let (mut worst, mut broken, mut looked): (Option<(f32, String)>, usize, usize) = (None, 0, 0);
    for &size in &LADDER {
        let close = 0.001 * size;
        let rays = rays(&spots, size, rays_a_size, &mut next);
        looked += rays.len();
        let far = 6.0 * size;
        let mut t = vec![0.0f32; rays.len()];
        let mut stops = Vec::new();
        let mut active: Vec<usize> = (0..rays.len()).collect();
        for _ in 0..200 {
            if active.is_empty() {
                break;
            }
            let points: Vec<_> = active.iter().map(|&k| along(&rays[k], t[k])).collect();
            let out = answers(area, &points, size)?;
            let mut still = Vec::new();
            for (j, &k) in active.iter().enumerate() {
                let d = out[j].distance;
                if d < close {
                    // Started inside, or came to a surface.
                    if t[k] > 0.0 && d > -close {
                        stops.push(k);
                    }
                    continue;
                }
                t[k] += d;
                if t[k] <= far {
                    still.push(k);
                }
            }
            active = still;
        }
        // About each stop, fifteen points three times as far off as touching is: on along the ray,
        // each way along the axes, and to the corners of a cube about it (at an edge, the points
        // along the axes lie on its faces).
        let off = 3.0 * close;
        let mut probes = Vec::new();
        for &k in &stops {
            let q = along(&rays[k], t[k]);
            probes.push(along(&rays[k], t[k] + off));
            for a in 0..3 {
                for sign in [-1.0, 1.0] {
                    let mut p = q;
                    p[a] += sign * off;
                    probes.push(p);
                }
            }
            for c in 0..8 {
                probes.push([0, 1, 2].map(|a| q[a] + if c >> a & 1 == 1 { off } else { -off }));
            }
        }
        let out = answers(area, &probes, size)?;
        for (n, &k) in stops.iter().enumerate() {
            let nearest = out[n * 15..n * 15 + 15].iter().map(|a| a.distance).fold(f32::INFINITY, f32::least);
            if nearest >= 0.0 {
                broken += 1;
                let q = along(&rays[k], t[k]);
                if worst.as_ref().is_none_or(|(w, _)| nearest / size > *w) {
                    worst = Some((
                        nearest / size,
                        format!(
                            "at {}, for a {} viewer, the distance comes to nought, but nothing within {} of it is inside anything",
                            at(q, size),
                            length(size),
                            length(off)
                        ),
                    ));
                }
            }
        }
    }
    Ok(match worst {
        None => Ok(()),
        Some((_, why)) => Err(format!(
            "a surface has no inside: {why} ({broken} of {looked} rays stopped at such a place; seed {seed}). A ray stops there and a \
             body stands on it or walks into it, though nothing is there. It is where a shape cut out ends exactly at the surface of \
             what it is cut from: make what is cut out reach a little beyond it (a pit from above the ground, a door through more \
             than the wall's thickness), and answer a bound only well away from what it bounds."
        )),
    })
}

/// **Materials go down** (`WORLD_PLAN.md`, phase H): below every solid surface reached, at a few
/// depths inside the solid (30 cm, 60 cm, 1.2 m), the material is plausible — thin surface coats
/// (`Grass`, `Moss`, `Leaf`) do not persist deep inside solid ground, rock or walls, giving way to
/// subsoil or core material (`Soil`, `Mud`, `Sand`, `Stone`, `Wood`).
pub fn materials_go_down(area: &mut dyn Region, description: &Description, seed: u32, rays_a_size: usize) -> Result<Verdict> {
    const DEPTHS: [f32; 3] = [0.30, 0.60, 1.20];
    const GRID: usize = 16;
    let size = Size::Person.height();
    let close = 0.01f32;
    let spots = spots(description);
    let mut next = numbers(seed);

    // Combine a 16×16 downward grid (covering all terrain) with seeded rays around `spots` and the
    // area (hitting vertical walls, mossy rock faces, and overhangs).
    let mut all_rays: Vec<([f32; 3], [f32; 3])> = Vec::with_capacity(GRID * GRID + rays_a_size);
    for gz in 0..GRID {
        for gx in 0..GRID {
            let x = (gx as f32 + 0.5) * (WIDTH / GRID as f32);
            let z = (gz as f32 + 0.5) * (WIDTH / GRID as f32);
            all_rays.push(([x, HIGHEST, z], [0.0, -1.0, 0.0]));
        }
    }
    all_rays.extend(rays(&spots, size, rays_a_size, &mut next));

    let far_grid = HIGHEST - LOWEST;
    let far_ray = 6.0 * size;
    let mut t = vec![0.0f32; all_rays.len()];
    let mut active: Vec<usize> = (0..all_rays.len()).collect();
    let mut hits: Vec<([f32; 3], Material)> = Vec::new();

    for _ in 0..240 {
        if active.is_empty() {
            break;
        }
        let points: Vec<_> = active.iter().map(|&k| along(&all_rays[k], t[k])).collect();
        let out = answers(area, &points, size)?;
        let mut still = Vec::new();
        for (j, &k) in active.iter().enumerate() {
            let a = out[j];
            if a.distance < close {
                if t[k] > 0.0 && a.material.is_solid() {
                    hits.push((along(&all_rays[k], t[k]), a.material));
                }
                continue;
            }
            let max_t = if k < GRID * GRID { far_grid } else { far_ray };
            t[k] += a.distance.most(0.02);
            if t[k] <= max_t {
                still.push(k);
            }
        }
        active = still;
    }

    if hits.is_empty() {
        return Ok(Ok(()));
    }

    // Batch-estimate outward surface normals at all solid hits via 4 tetrahedral SDF probes.
    let eps = 0.025f32;
    let offs = [[1.0f32, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, 1.0]];
    let mut norm_pts = Vec::with_capacity(hits.len() * 4);
    for &(q, _) in &hits {
        for o in &offs {
            norm_pts.push([q[0] + o[0] * eps, q[1] + o[1] * eps, q[2] + o[2] * eps]);
        }
    }
    let norm_out = answers(area, &norm_pts, size)?;

    let mut probes: Vec<(usize, f32, [f32; 3])> = Vec::with_capacity(hits.len() * DEPTHS.len());
    for (hi, &(q, _)) in hits.iter().enumerate() {
        let mut g = [0.0f32; 3];
        for (oi, o) in offs.iter().enumerate() {
            let d = norm_out[hi * 4 + oi].distance;
            for a in 0..3 {
                g[a] += o[a] * d;
            }
        }
        let len = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
        let n = if len > 1e-6 { [g[0] / len, g[1] / len, g[2] / len] } else { [0.0, 1.0, 0.0] };
        for &depth in &DEPTHS {
            probes.push((hi, depth, [q[0] - n[0] * depth, q[1] - n[1] * depth, q[2] - n[2] * depth]));
        }
    }

    let probe_pts: Vec<[f32; 3]> = probes.iter().map(|p| p.2).collect();
    let probe_out = answers(area, &probe_pts, size)?;

    let mut worst: Option<(f32, String)> = None;
    let mut bad_hits = std::collections::HashSet::new();
    for (&(hi, depth, p), ans) in probes.iter().zip(&probe_out) {
        // Only judge points genuinely deep inside a solid body (not air, water, or thin leaves/pads).
        if ans.distance > -0.10 || !ans.material.is_solid() {
            continue;
        }
        if matches!(ans.material, Material::Grass | Material::Moss | Material::Leaf) {
            bad_hits.insert(hi);
            let (surf_p, surf_mat) = hits[hi];
            let score = depth + (-ans.distance);
            if worst.as_ref().is_none_or(|(w, _)| score > *w) {
                worst = Some((
                    score,
                    format!(
                        "at {} ({} inside the {} surface at {}), the material is still {}",
                        at(p, size),
                        length(depth),
                        surf_mat.name(),
                        at(surf_p, size),
                        ans.material.name()
                    ),
                ));
            }
        }
    }

    Ok(match worst {
        None => Ok(()),
        Some((_, why)) => Err(format!(
            "materials do not go down: {why} ({} of {} solid surfaces failed; seed {seed}). Thin surface coats (grass, moss, leaf) \
             must give way to subsoil or core material (soil, mud, sand, stone, wood) with depth; layer materials with \
             `strata(depth, &[(Material::Grass, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)])`.",
            bad_hits.len(),
            hits.len()
        )),
    })
}

/// A way in words: where it starts, where it changes size, and a few points between, up to the
/// stand at its end.
fn way(world: &World, way: &[Stand]) -> String {
    let mut marks = vec![0];
    for i in 1..way.len() {
        if way[i].size != way[i - 1].size {
            marks.push(i - 1);
            marks.push(i);
        }
    }
    let n = way.len().saturating_sub(1);
    marks.extend((1..4).map(|k| n * k / 4));
    marks.push(n);
    marks.sort();
    marks.dedup();
    let mut words = Vec::new();
    let mut size = None;
    for i in marks {
        let s = way[i];
        let p = world.point(s);
        if size != Some(s.size) {
            words.push(format!("as {} {}", a_size(s.size), at(p, s.size.height())));
            size = Some(s.size);
        } else {
            words.push(at(p, s.size.height()));
        }
    }
    words.join(", ")
}

fn a_size(size: Size) -> &'static str {
    ["a tiny person", "a person"][size as usize]
}

fn never(size: Size) -> &'static str {
    ["never tiny", "never a person"][size as usize]
}

fn nobody_who_is_never(size: Size) -> String {
    format!("nobody who is {}", never(size))
}

/// The nearest a search came to a point as `size`: the stand and how far it is from the point.
fn nearest(world: &World, reach: &Reach, size: Size, p: [f32; 3]) -> Option<(Stand, f32)> {
    reach
        .stands
        .iter()
        .filter(|s| s.size == size)
        .map(|&s| {
            let q = world.point(s);
            (s, ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)).sqrt())
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// **Gates are real**: each place the area describes is reached by the size it names (changing size
/// on the way as the player may), and by nobody who is never that size (`reach`, whose rulings
/// these are: the tiny are searched about their own places, and elsewhere go where a person goes).
/// On failure, says the first place that fails and the shortest way that shows it.
/// `all` is what `world` reaches being any size.
pub fn gates_are_real(world: &mut World, all: &Reach, description: &Description) -> Result<Verdict> {
    let mut without = std::collections::HashMap::new();
    for place in &description.places {
        let (name, size) = (&place.name, place.size);
        let Some(own) = world.at_place(place, size)? else {
            return Ok(Err(format!(
                "a gate is not real: \"{name}\", meant for {}, is not somewhere they can stand: at {} there is no floor within {} \
                 of it with room for them. A place is a point on a floor, with room above it for the size it is meant for.",
                a_size(size),
                at(place.at, size.height()),
                length(crate::reach::AT_PLACE * size.height())
            )));
        };
        if !all.has(own) {
            let near = match nearest(world, all, size, place.at) {
                Some((s, far)) => format!(
                    "the nearest {} gets is {}, {} from it, by: {}",
                    a_size(size),
                    at(world.point(s), size.height()),
                    length(far),
                    way(world, &all.way(s))
                ),
                None => match all.about.iter().find(|a| &a.0 == name) {
                    Some((_, stands, 0)) => format!(
                        "out from it, there are {stands} places {} can stand, and none of them is one a person can come to, \
                         shrink and walk from: the way in is shut",
                        a_size(size)
                    ),
                    _ => format!("{} gets nowhere near it", a_size(size)),
                },
            };
            let unsettled = if all.unsettled.contains(name) { " (there was too much about it to search all of)" } else { "" };
            return Ok(Err(format!(
                "a gate is not real: \"{name}\", meant for {}, is not reached by them from the start, even changing size on the \
                 way{unsettled}: {near}.",
                a_size(size)
            )));
        }
        if let std::collections::hash_map::Entry::Vacant(e) = without.entry(size) {
            let others: Vec<Size> = Size::ALL.into_iter().filter(|&s| s != size).collect();
            e.insert(world.reach(&others)?);
        }
        let reach = &without[&size];
        for other in Size::ALL.into_iter().filter(|&s| s != size) {
            if let Some(s) = world.at_place(place, other)?
                && reach.has(s)
            {
                return Ok(Err(format!(
                    "a gate is not real: \"{name}\", meant for {} alone, is reached by {} who is {}: {}. It must be reached by \
                     {}: a way in only {} fits through or climbs.",
                    a_size(size),
                    a_size(other),
                    never(size),
                    way(world, &reach.way(s)),
                    nobody_who_is_never(size),
                    a_size(size)
                )));
            }
        }
    }
    Ok(Ok(()))
}

/// **No traps**: from everywhere a body reaches from the start, it can get back to the start, at
/// some size (growing where there is room, shrinking anywhere). On failure, says the trap nearest
/// the start and the way into it.
/// `reach` is what `world` reaches being any size.
pub fn no_traps(world: &World, reach: &Reach) -> Result<Verdict> {
    let back = reach.back();
    let trapped: Vec<_> = (0..reach.stands.len()).filter(|&i| !back[i]).collect();
    let Some(&first) = trapped.iter().min_by_key(|&&i| reach.way(reach.stands[i]).len()) else { return Ok(Ok(())) };
    let s = reach.stands[first];
    Ok(Err(format!(
        "a trap: {} who comes to {} cannot get back to the start, at any size ({} places like it). They come there by: {}. \
         Every place a body can get to, it must be able to leave: a way out it can climb (a step of a quarter of its height, a \
         jump of a third), or room to grow.",
        a_size(s.size),
        at(world.point(s), s.size.height()),
        trapped.len(),
        way(world, &reach.way(s))
    )))
}

/// The chunks whose answers are kept (`same_everywhere`): at each size's finest level, the chunk
/// about each spot.
pub fn kept_chunks(description: &Description) -> Vec<Key> {
    let mut keys = Vec::new();
    for spot in spots(description) {
        for &(_, size) in &SIZES {
            let level = rings::finest(size);
            let side = 2f64.powi(level) * CELLS as f64;
            let key = Key::new(level, spot.map(|c| (c as f64 / side).floor() as i32));
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

/// The hash of each chunk's answers at its corners (33 a side), asked for the viewer it is made for.
pub fn chunk_hashes(area: &mut dyn Region, keys: &[Key]) -> Result<Vec<(Key, u64)>> {
    let mut hashes = Vec::new();
    for &key in keys {
        let (o, v) = (key.origin(), key.voxel());
        let n = CELLS + 1;
        let points: Vec<[f32; 3]> =
            (0..n * n * n).map(|i| [i % n, i / n % n, i / (n * n)]).map(|c| [0, 1, 2].map(|a| (o[a] + c[a] as f64 * v) as f32)).collect();
        hashes.push((key, hash(&answers(area, &points, key.size())?)));
    }
    Ok(hashes)
}

/// The kept hashes in words, one chunk a line: its level, its place on the level's grid, its hash.
pub fn hashes_text(hashes: &[(Key, u64)]) -> String {
    hashes.iter().map(|(k, h)| format!("{} {} {} {} {h:016x}\n", k.level, k.at[0], k.at[1], k.at[2])).collect()
}

/// **The same everywhere**: the area's chunks hash as `kept` (`hashes_text`, lines starting `#`
/// left out) says they did. A change to the area, the SDK, the toolchain or the engine that changes
/// what the area answers is a change of its world, and is to be made on purpose, writing the hashes
/// again.
pub fn same_everywhere(area: &mut dyn Region, kept: &str) -> Result<Verdict> {
    let mut keys = Vec::new();
    let mut wanted = Vec::new();
    for line in kept.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let w: Vec<&str> = line.split_whitespace().collect();
        let n = |i: usize| w.get(i).and_then(|s| s.parse::<i32>().ok());
        let (Some(level), Some(x), Some(y), Some(z), Some(h)) = (n(0), n(1), n(2), n(3), w.get(4).and_then(|s| u64::from_str_radix(s, 16).ok()))
        else {
            return Ok(Err(format!("the kept hashes cannot be read: \"{line}\"")));
        };
        keys.push(Key::new(level, [x, y, z]));
        wanted.push(h);
    }
    if keys.is_empty() {
        return Ok(Err("no hashes are kept".into()));
    }
    let hashes = chunk_hashes(area, &keys)?;
    for ((key, h), want) in hashes.iter().zip(wanted) {
        if *h != want {
            let o = key.origin().map(|c| c as f32);
            return Ok(Err(format!(
                "the world is not the same: the chunk at {} ({} voxels, for a {} viewer) hashes {h:016x}, not {want:016x} as kept",
                at(o, key.size()),
                length(key.voxel() as f32),
                length(key.size())
            )));
        }
    }
    Ok(Ok(()))
}

/// **NaNs unseen**, the law that stands in for NaN canonicalization (spike/RESULTS.md): the area
/// gives the same answers, bit for bit, with every NaN made the one NaN and with the machine's own.
/// A NaN's bits differ from one processor to the next (on x86 the machine's NaN is not the one NaN,
/// so the difference shows here); an area whose answers depend on them would make a different world
/// on another machine. On failure, says the first point and size where the answers differ.
pub fn nans_unseen(module: &[u8], seed: u64, points: &[[f32; 3]]) -> Result<Verdict> {
    let mut one = Compiled::new(module, Limits { canonical_nans: true, ..Limits::default() })?.instantiate(seed)?;
    let mut own = Compiled::new(module, Limits::default())?.instantiate(seed)?;
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for &(size, height) in &SIZES {
        for batch in points.chunks(4096) {
            one.sample(batch, height, &mut a)?;
            own.sample(batch, height, &mut b)?;
            if let Some(i) = (0..batch.len()).find(|&i| !same(a[i], b[i])) {
                let [x, y, z] = batch[i];
                return Ok(Err(format!(
                    "the area looks at a NaN's bits: at ({x}, {y}, {z}) for a {} ({height} m) it answers {:?} with every NaN made \
                     one and {:?} with this machine's own",
                    size.name(),
                    a[i],
                    b[i]
                )));
            }
        }
    }
    if one.scene()? != own.scene()? {
        return Ok(Err("the area's procedural scene differs between canonical NaNs and this machine's own".into()));
    }
    Ok(Ok(()))
}

/// The same answer, bit for bit.
pub fn same(a: Answer, b: Answer) -> bool {
    a.distance.to_bits() == b.distance.to_bits() && a.material == b.material && a.water.to_bits() == b.water.to_bits()
}

/// How far in metres a feature or place in an area may lie from where the sketch drew it.
pub const SKETCH_TOLERANCE: f32 = 3.0;

/// **Sketch materials** (POC_PLAN.md, step 6): where the sketch draws blue (water), grey (rock,
/// cliff) or brown (land, ground), the area's surface seen from above matches within
/// `SKETCH_TOLERANCE` metres (so coastlines may curve naturally and small details like lily pads
/// on water are allowed, while missing ponds, misplaced seas or grassy cliffs are caught).
pub fn sketch_materials(area: &mut dyn Region, sketch: &Sketch) -> Result<Verdict> {
    if sketch.regions.is_empty() {
        return Ok(Ok(()));
    }
    const N: usize = 64;
    let size = Size::Person.height();
    let close = 0.05f32;
    let least = 0.05f32;

    // March 64 × 64 columns straight down from above (as `picture::plan`), stopping at the first
    // surface (including water).
    let mut y = vec![HIGHEST; N * N];
    let mut hit: Vec<Option<(f32, Material)>> = vec![None; N * N];
    let mut active: Vec<usize> = (0..N * N).collect();
    for _ in 0..300 {
        if active.is_empty() {
            break;
        }
        let pts: Vec<[f32; 3]> = active.iter().map(|&k| [(k % N) as f32 + 0.5, y[k], (k / N) as f32 + 0.5]).collect();
        let out = answers(area, &pts, size)?;
        let mut still = Vec::with_capacity(active.len());
        for (j, &k) in active.iter().enumerate() {
            let a = out[j];
            if a.distance < close {
                hit[k] = Some((y[k], a.material));
            } else {
                y[k] -= a.distance.most(least);
                if y[k] >= LOWEST {
                    still.push(k);
                }
            }
        }
        active = still;
    }

    // For grey (rock, cliff): a column counts as stone if its top surface is Stone, OR if it sits
    // on a cliff drop (>= 1.5 m steeper than a neighbour) whose solid face halfway down is Stone.
    let mut is_stone: Vec<bool> = hit.iter().map(|h| matches!(h, Some((_, Material::Stone)))).collect();
    let mut cliff_probes: Vec<(usize, [f32; 3])> = Vec::new();
    for j in 0..N {
        for i in 0..N {
            let k = j * N + i;
            if is_stone[k] {
                continue;
            }
            let Some((h_here, _)) = hit[k] else { continue };
            let mut min_nb = h_here;
            for (di, dj) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                let (ni, nj) = (i as isize + di, j as isize + dj);
                if ni >= 0
                    && nj >= 0
                    && ni < N as isize
                    && nj < N as isize
                    && let Some((h_nb, _)) = hit[nj as usize * N + ni as usize]
                {
                    min_nb = min_nb.least(h_nb);
                }
            }
            if h_here - min_nb >= 1.5 {
                cliff_probes.push((k, [i as f32 + 0.5, (h_here + min_nb) * 0.5, j as f32 + 0.5]));
            }
        }
    }
    if !cliff_probes.is_empty() {
        let pts: Vec<[f32; 3]> = cliff_probes.iter().map(|p| p.1).collect();
        let out = answers(area, &pts, size)?;
        for (&(k, _), a) in cliff_probes.iter().zip(&out) {
            if a.distance <= 0.5 && a.material == Material::Stone {
                is_stone[k] = true;
            }
        }
    }

    // For brown checks, precompute which grid cells are within SKETCH_TOLERANCE of any Blue cell.
    let r = SKETCH_TOLERANCE.ceil() as isize;
    let r2 = SKETCH_TOLERANCE * SKETCH_TOLERANCE;
    let grid_pen: Vec<Pen> = (0..N * N).map(|k| sketch.pen_at((k % N) as f32 + 0.5, (k / N) as f32 + 0.5)).collect();
    let near_blue = |i: usize, j: usize| -> bool {
        for dj in -r..=r {
            for di in -r..=r {
                if (di * di + dj * dj) as f32 > r2 {
                    continue;
                }
                let (ni, nj) = (i as isize + di, j as isize + dj);
                if ni >= 0 && nj >= 0 && ni < N as isize && nj < N as isize && grid_pen[nj as usize * N + ni as usize] == Pen::Blue {
                    return true;
                }
            }
        }
        false
    };

    let has_nearby = |i: usize, j: usize, pred: &dyn Fn(usize) -> bool| -> bool {
        for dj in -r..=r {
            for di in -r..=r {
                if (di * di + dj * dj) as f32 > r2 {
                    continue;
                }
                let (ni, nj) = (i as isize + di, j as isize + dj);
                if ni >= 0 && nj >= 0 && ni < N as isize && nj < N as isize && pred(nj as usize * N + ni as usize) {
                    return true;
                }
            }
        }
        false
    };

    let nearest_matching = |i: usize, j: usize, pred: &dyn Fn(usize) -> bool| -> Option<f32> {
        let mut best = f32::INFINITY;
        for nj in 0..N {
            for ni in 0..N {
                if pred(nj * N + ni) {
                    let d = ((ni as f32 - i as f32).powi(2) + (nj as f32 - j as f32).powi(2)).sqrt();
                    if d < best {
                        best = d;
                    }
                }
            }
        }
        best.is_finite().then_some(best)
    };

    for (ridx, region) in sketch.regions.iter().enumerate() {
        let mut cells: Vec<(usize, usize)> = Vec::new();
        for j in 0..N {
            for i in 0..N {
                if sketch.region_at(i as f32 + 0.5, j as f32 + 0.5) == Some(ridx) {
                    cells.push((i, j));
                }
            }
        }
        if cells.is_empty() {
            let ci = region.centre[0].floor().clamp(0.0, (N - 1) as f32) as usize;
            let cj = region.centre[1].floor().clamp(0.0, (N - 1) as f32) as usize;
            cells.push((ci, cj));
        }

        let mut misses: Vec<(usize, usize)> = Vec::new();
        let check_material = |pred: &dyn Fn(usize) -> bool, label: &str, mat_name: &str, advice: &str| -> Option<String> {
            let mut m = Vec::new();
            for &(i, j) in &cells {
                if !has_nearby(i, j, pred) {
                    m.push((i, j));
                }
            }
            let allowed = (cells.len() / 20).max(1);
            if m.len() > allowed && m.len() * 100 >= cells.len() * 5 {
                let &(wi, wj) = m
                    .iter()
                    .max_by(|&&(a, b), &&(c, d)| {
                        nearest_matching(a, b, pred).unwrap_or(999.0).total_cmp(&nearest_matching(c, d, pred).unwrap_or(999.0))
                    })
                    .unwrap();
                let found = hit[wj * N + wi].map_or("empty air", |(_, mat)| mat.name());
                let far = match nearest_matching(wi, wj, pred) {
                    Some(d) => format!("{d:.1} m from the nearest {mat_name}"),
                    None => format!("there is no {mat_name} anywhere in the area"),
                };
                let pct = (m.len() * 100) / cells.len().max(1);
                return Some(format!(
                    "the sketch's materials do not match: where the sketch has {label} around ({:.1}, {:.1}), {pct}% of it has \
                     no {mat_name} within {SKETCH_TOLERANCE:.1} m (at ({:.1}, {:.1}) the surface is {found}; {far}). {advice}",
                    region.centre[0],
                    region.centre[1],
                    wi as f32 + 0.5,
                    wj as f32 + 0.5
                ));
            }
            None
        };
        match region.pen {
            Pen::Blue => {
                let is_water = |k: usize| matches!(hit[k], Some((_, Material::Water)));
                if let Some(err) = check_material(
                    &is_water,
                    "water (blue)",
                    "water",
                    &format!("Put water where the sketch is blue, within {SKETCH_TOLERANCE:.1} m."),
                ) {
                    return Ok(Err(err));
                }
            }
            Pen::Grey => {
                let is_rock = |k: usize| is_stone[k];
                if let Some(err) = check_material(
                    &is_rock,
                    "rock or cliff (grey)",
                    "stone",
                    &format!("Make the surface (or cliff face) stone where the sketch is grey, within {SKETCH_TOLERANCE:.1} m."),
                ) {
                    return Ok(Err(err));
                }
            }
            Pen::Brown => {
                let is_land = |k: usize| matches!(hit[k], Some((_, m)) if m != Material::Water);
                // A brown cell fails if it has no land within tolerance, OR if it is water well
                // away from any blue water drawn on the sketch.
                let mut flooded: Vec<(usize, usize)> = Vec::new();
                for &(i, j) in &cells {
                    if !has_nearby(i, j, &is_land) {
                        misses.push((i, j));
                    } else if matches!(hit[j * N + i], Some((_, Material::Water))) && !near_blue(i, j) {
                        flooded.push((i, j));
                    }
                }
                let allowed = (cells.len() / 20).max(1);
                if misses.len() > allowed || (flooded.len() > 20 && flooded.len() * 100 >= cells.len() * 3) {
                    let bad = if misses.len() > allowed { &misses } else { &flooded };
                    let &(wi, wj) = bad
                        .iter()
                        .max_by(|&&(a, b), &&(c, d)| {
                            nearest_matching(a, b, &is_land)
                                .unwrap_or(999.0)
                                .total_cmp(&nearest_matching(c, d, &is_land).unwrap_or(999.0))
                        })
                        .unwrap();
                    let found = hit[wj * N + wi].map_or("empty air", |(_, m)| m.name());
                    let pct = (bad.len() * 100) / cells.len().max(1);
                    return Ok(Err(format!(
                        "the sketch's materials do not match: where the sketch has land (brown) around ({:.1}, {:.1}), {pct}% of it is \
                         not land (at ({:.1}, {:.1}) the surface is {found}). Keep dry land (not water) where the sketch is brown, \
                         within {SKETCH_TOLERANCE:.1} m.",
                        region.centre[0],
                        region.centre[1],
                        wi as f32 + 0.5,
                        wj as f32 + 0.5
                    )));
                }
            }
            _ => {}
        }
    }
    Ok(Ok(()))
}

/// **Sketch places** (POC_PLAN.md, step 6): every orange mark on the sketch has a place for the
/// tiny within `SKETCH_TOLERANCE` metres reached by the tiny and by nobody who is never tiny.
pub fn sketch_places(world: &mut World, all: &Reach, description: &Description, sketch: &Sketch) -> Result<Verdict> {
    if sketch.places.is_empty() {
        return Ok(Ok(()));
    }
    let mut without = std::collections::HashMap::new();
    for mark in &sketch.places {
        let size = mark.size;
        let pen = "orange";
        let matching: Vec<_> = description
            .places
            .iter()
            .filter(|p| p.size == size && mark.distance_to(sketch, p.at[0], p.at[2]) <= SKETCH_TOLERANCE)
            .collect();
        if matching.is_empty() {
            let nearest = description
                .places
                .iter()
                .filter(|p| p.size == size)
                .map(|p| (p, mark.distance_to(sketch, p.at[0], p.at[2])))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(p, d)| format!(" (the nearest place for {} is \"{}\" at {}, {:.1} m away)", a_size(size), p.name, at(p.at, size.height()), d))
                .unwrap_or_default();
            return Ok(Err(format!(
                "the sketch's places do not match: the sketch has an {pen} mark (for {} alone) at ({:.1}, {:.1}), but the area \
                 describes no place for {} within {SKETCH_TOLERANCE:.1} m of it{nearest}. Describe a place for {} there (in \
                 `describe().places`), reached by {} and by {}.",
                a_size(size),
                mark.centre[0],
                mark.centre[1],
                a_size(size),
                a_size(size),
                a_size(size),
                nobody_who_is_never(size)
            )));
        }
        if let std::collections::hash_map::Entry::Vacant(e) = without.entry(size) {
            let others: Vec<Size> = Size::ALL.into_iter().filter(|&s| s != size).collect();
            e.insert(world.reach(&others)?);
        }
        let reach_without = &without[&size];
        let mut last_why = String::new();
        let mut ok = false;
        for place in matching {
            let Some(own) = world.at_place(place, size)? else {
                last_why = format!(
                    "\"{}\" at {} has no floor with room for {}",
                    place.name,
                    at(place.at, size.height()),
                    a_size(size)
                );
                continue;
            };
            if !all.has(own) {
                last_why = format!("\"{}\" at {} is not reached by {} from the start", place.name, at(place.at, size.height()), a_size(size));
                continue;
            }
            let mut intruded = None;
            for other in Size::ALL.into_iter().filter(|&s| s != size) {
                if let Some(s) = world.at_place(place, other)?
                    && reach_without.has(s)
                {
                    intruded = Some((other, s));
                    break;
                }
            }
            if let Some((other, s)) = intruded {
                last_why = format!(
                    "\"{}\" is reached by {} who is {}: {}",
                    place.name,
                    a_size(other),
                    never(size),
                    way(world, &reach_without.way(s))
                );
                continue;
            }
            ok = true;
            break;
        }
        if !ok {
            return Ok(Err(format!(
                "the sketch's places do not match: the sketch's {pen} mark (for {} alone) at ({:.1}, {:.1}) is not kept: {last_why}. \
                 Make it reached by {} and by {}.",
                a_size(size),
                mark.centre[0],
                mark.centre[1],
                a_size(size),
                nobody_who_is_never(size)
            )));
        }
    }
    Ok(Ok(()))
}

/// Maximum vertical ground height difference allowed along a shared edge between two areas (metres).
pub const BORDER_HEIGHT_TOL: f32 = 0.15;
/// Maximum vertical water level difference allowed where water crosses a shared edge (metres).
pub const BORDER_WATER_TOL: f32 = 0.05;
/// Horizontal tolerance along a shared edge for shoreline and material transitions (metres).
pub const BORDER_EDGE_TOL: f32 = 1.5;
/// Maximum discrepancy allowed between an area's own `describe().borders` and its sampled ground
/// along a shared edge (metres; generous enough for natural terrain roughness `detail()`).
pub const BORDER_DECLARED_TOL: f32 = 0.45;

/// **Borders match** (POC_PLAN.md, step 9): `area`'s edge on `my_side` matches `neighbour`'s
/// opposite edge in ground height (within `BORDER_HEIGHT_TOL`), water presence & level (within
/// `BORDER_WATER_TOL` / `BORDER_EDGE_TOL`), and surface material (within `BORDER_EDGE_TOL`), and
/// `area`'s declared `describe().borders` agrees with its actual edge.
pub fn borders_match(area: &mut dyn Region, my_side: Side, neighbour: &mut dyn Region) -> Result<Verdict> {
    const STEPS: usize = 128; // 0.5 m spacing along the 64 m shared edge
    let my_desc = area.describe()?;
    let nb_desc = neighbour.describe()?;
    let mine = sample_edge(area, my_side, STEPS)?;
    let theirs = sample_edge(neighbour, my_side.opposite(), STEPS)?;
    Ok(check_border_samples(&my_desc, my_side, &mine, &nb_desc.name, &theirs))
}

fn check_border_samples(
    my_desc: &Description,
    my_side: Side,
    mine: &[BorderSample],
    neighbour_name: &str,
    theirs: &[BorderSample],
) -> Verdict {
    let axis = my_side.along_axis();
    let side_name = my_side.name();
    let eq = my_side.equation();
    let step_m = WIDTH / (mine.len().saturating_sub(1).max(1) as f32);
    let edge_radius = (BORDER_EDGE_TOL / step_m).ceil() as isize;

    // 1. Ground height continuity: solid ground (including underwater beds) matches within BORDER_HEIGHT_TOL.
    let mut worst_h: Option<(f32, String)> = None;
    let mut bad_h = 0usize;
    for (a, b) in mine.iter().zip(theirs) {
        let diff = (a.solid_y - b.solid_y).abs();
        if diff > BORDER_HEIGHT_TOL {
            bad_h += 1;
            if worst_h.as_ref().is_none_or(|(w, _)| diff > *w) {
                worst_h = Some((
                    diff,
                    format!(
                        "at {axis} = {:.1} m, \"{neighbour_name}\"'s ground is at y = {:.2} m ({}), but this area's ground is at y = {:.2} m ({}) — \
                         {} apart (at most {} allowed)",
                        b.s,
                        b.solid_y,
                        b.solid_material.name(),
                        a.solid_y,
                        a.solid_material.name(),
                        length(diff),
                        length(BORDER_HEIGHT_TOL)
                    ),
                ));
            }
        }
    }
    if let Some((_, why)) = worst_h {
        return Err(format!(
            "borders do not match along the {side_name} edge ({eq}): {why} ({bad_h} of {} edge samples differ). Match \"{neighbour_name}\"'s \
             ground height table along `{eq}` (using `edge_height`) and blend smoothly into your interior over 4–8 m; keep walls, cliffs, or \
             boulders clear of the seam.",
            mine.len()
        ));
    }

    // 2. Water continuity: where either side has water, the other must have water within
    //    BORDER_EDGE_TOL along the edge, at a level within BORDER_WATER_TOL.
    let mut worst_water: Option<(f32, String)> = None;
    for (i, (a, b)) in mine.iter().zip(theirs).enumerate() {
        let lo = (i as isize - edge_radius).max(0) as usize;
        let hi = (i as isize + edge_radius).min(mine.len() as isize - 1) as usize;
        if let Some(wb) = b.water {
            let near_a = mine[lo..=hi].iter().filter_map(|s| s.water).min_by(|x, y| (x - wb).abs().total_cmp(&(y - wb).abs()));
            match near_a {
                None => {
                    let score = 10.0 + (a.surface_y - wb).abs();
                    if worst_water.as_ref().is_none_or(|(w, _)| score > *w) {
                        worst_water = Some((
                            score,
                            format!(
                                "at {axis} = {:.1} m, \"{neighbour_name}\" has water at y = {wb:.2} m, but this area has dry {} at y = {:.2} m \
                                 (no water within {BORDER_EDGE_TOL:.1} m along the edge)",
                                b.s,
                                a.material.name(),
                                a.surface_y
                            ),
                        ));
                    }
                }
                Some(wa) if (wa - wb).abs() > BORDER_WATER_TOL => {
                    let diff = (wa - wb).abs();
                    if worst_water.as_ref().is_none_or(|(w, _)| diff > *w) {
                        worst_water = Some((
                            diff,
                            format!(
                                "at {axis} = {:.1} m, \"{neighbour_name}\" has water at y = {wb:.2} m, but this area's water is at y = {wa:.2} m — \
                                 {} apart (at most {} allowed)",
                                b.s,
                                length(diff),
                                length(BORDER_WATER_TOL)
                            ),
                        ));
                    }
                }
                _ => {}
            }
        }
        if let Some(wa) = a.water {
            let has_nb_water = theirs[lo..=hi].iter().any(|s| s.water.is_some());
            if !has_nb_water {
                let score = 10.0 + (b.surface_y - wa).abs();
                if worst_water.as_ref().is_none_or(|(w, _)| score > *w) {
                    worst_water = Some((
                        score,
                        format!(
                            "at {axis} = {:.1} m, this area has water at y = {wa:.2} m, but \"{neighbour_name}\" has dry {} at y = {:.2} m \
                             (no water within {BORDER_EDGE_TOL:.1} m along the edge)",
                            a.s,
                            b.material.name(),
                            b.surface_y
                        ),
                    ));
                }
            }
        }
    }
    if let Some((_, why)) = worst_water {
        return Err(format!(
            "borders do not match along the {side_name} edge ({eq}): {why}. Match \"{neighbour_name}\"'s water level (within {}) and shoreline \
             along `{eq}`.",
            length(BORDER_WATER_TOL)
        ));
    }

    // 3. Surface material continuity on dry land (at least BORDER_EDGE_TOL from any water shoreline):
    //    each dry station must match a material present on the neighbour within ±BORDER_EDGE_TOL.
    let mut dry_total = 0usize;
    let mut mat_misses: Vec<(usize, Material, Material)> = Vec::new();
    for (i, (a, b)) in mine.iter().zip(theirs).enumerate() {
        let lo = (i as isize - edge_radius).max(0) as usize;
        let hi = (i as isize + edge_radius).min(mine.len() as isize - 1) as usize;
        let near_water = mine[lo..=hi].iter().any(|s| s.water.is_some()) || theirs[lo..=hi].iter().any(|s| s.water.is_some());
        if near_water {
            continue;
        }
        dry_total += 1;
        let matched = theirs[lo..=hi].iter().any(|s| s.material == a.material);
        if !matched {
            mat_misses.push((i, a.material, b.material));
        }
    }
    let allowed_misses = (dry_total / 20).max(2); // allow up to ~5% scattered detail spots
    if mat_misses.len() > allowed_misses {
        let (first_i, got_m, want_m) = mat_misses[mat_misses.len() / 2];
        let pct = (mat_misses.len() * 100) / dry_total.max(1);
        return Err(format!(
            "borders do not match along the {side_name} edge ({eq}): {pct}% of the dry edge has the wrong material (at {axis} = {:.1} m, \
             \"{neighbour_name}\" has {}, but this area has {} with no {} within {BORDER_EDGE_TOL:.1} m). Match \"{neighbour_name}\"'s materials \
             along `{eq}` and transition cleanly into your interior.",
            mine[first_i].s,
            want_m.name(),
            got_m.name(),
            got_m.name()
        ));
    }

    // 4. Declared `describe().borders` sanity along the shared edge.
    let decl = my_side.edge(&my_desc.borders);
    let mut worst_decl: Option<(f32, f32, f32, f32)> = None;
    for (m, &decl_y) in decl.ground.iter().enumerate() {
        let idx = (m * (mine.len() - 1) / (decl.ground.len() - 1).max(1)).min(mine.len() - 1);
        let actual_y = mine[idx].solid_y;
        let diff = (decl_y - actual_y).abs();
        if diff > BORDER_DECLARED_TOL && worst_decl.as_ref().is_none_or(|w| diff > w.0) {
            worst_decl = Some((diff, m as f32, decl_y, actual_y));
        }
    }
    if let Some((diff, s, decl_y, actual_y)) = worst_decl {
        return Err(format!(
            "declared {side_name} border disagrees with the area's surface: at {axis} = {s:.0} m, `describe().borders.{side_name}` says \
             y = {decl_y:.2} m, but the surface is at y = {actual_y:.2} m ({} off). Return the real ground height from `describe().borders`.",
            length(diff)
        ));
    }

    Ok(())
}

/// How far a tile's ground at its edge may stand from the landscape's (the swell and roughness a
/// tile adds on it, about half a metre, and a little more).
pub const JOIN_HEIGHT_TOL: f32 = 1.0;
/// How far the water where a course crosses an edge may stand from the course's level there.
pub const JOIN_WATER_TOL: f32 = 0.35;
/// Of a tile's dry edge, how much may be of another cover than the landscape's (scattered spots).
pub const JOIN_COVER_MISSES: f32 = 0.05;
/// How far a tile's ground across the middle of a way of the landscape may stand from the way's
/// surface, where the way crosses its edge.
pub const JOIN_WAY_TOL: f32 = 0.15;

/// What the landscape puts at one point of an edge: its height (with its ways, for a tile told of
/// them), the course nearest (how far across from it, its half width, its level there, how far
/// out its banks are cut), whether the sea is over it, the level of a lake whose region it is
/// in, and the way whose middle it is on (its kind, and its surface's height there).
struct Landed {
    height: f32,
    course: Option<(f32, f32, f32, f32)>,
    sea: bool,
    lake: Option<f32>,
    way: Option<(crate::landscape::WayKind, f32)>,
    /// On a bridge's deck (between its parapets), its top.
    deck: Option<f32>,
}

fn landed(land: &crate::landscape::Landscape, x: f32, z: f32) -> Landed {
    let bare = land.height(x, z);
    let height = land.ground(x, z);
    let way = land.way_middle(x, z);
    let deck = land.deck(x, z);
    let mut course: Option<(f32, f32, f32, f32)> = None;
    for c in &land.courses {
        for w in c.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (abx, abz) = (b[0] - a[0], b[1] - a[1]);
            let (apx, apz) = (x - a[0], z - a[1]);
            let len2 = abx * abx + abz * abz;
            let t = if len2 > 1e-8 { ((apx * abx + apz * abz) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let across = ((apx - abx * t).powi(2) + (apz - abz * t).powi(2)).sqrt();
            if course.is_none_or(|n| across < n.0) {
                let level = a[2] + (b[2] - a[2]) * t;
                let hw = c.width / 2.0;
                let cut = hw + crate::landscape::BANK_SLOPE * (height - level).clamp(0.0, c.bank) + 4.0;
                course = Some((across, hw, level, cut));
            }
        }
    }
    // Within a lake's region, where its water may be: a tile's swell may dip under its level by
    // the shore, as its neighbour's does there.
    let lake = land.lake_at(x, z).filter(|&(_, _, within)| within > crate::landscape::LAKE_EDGE).map(|l| l.1);
    Landed { height, course, sea: bare < land.sea, lake, way, deck }
}

/// **Meets the landscape** (WORLD_PLAN.md, phase T): every edge of the tile at `at`, made on
/// `land`, is the landscape's, so two tiles meet without being told each other's borders. Along
/// each edge, every half metre: the ground within `JOIN_HEIGHT_TOL` of the landscape's height (away
/// from its rivers, which cut it); each river of the landscape that crosses the edge met by water
/// across its middle, within `JOIN_WATER_TOL` of its level; the sea where the landscape is under
/// it; each of its lakes met by water at its level where the landscape is under it; no other water
/// (a brook or pond must end inside the tile, or follow a course of the landscape); and the
/// ground's coat the landscape's cover. The ground is the landscape's with its paths and roads:
/// across the middle of each that crosses the edge, the way's surface at its height
/// (`JOIN_WAY_TOL`) and of its material; on a bridge's deck, the deck at the road's height, of
/// stone, and across the river's middle its water under it with open air between. The first of
/// `joins_broken`.
pub fn meets_the_landscape(area: &mut dyn Region, land: &crate::landscape::Landscape, at: [i32; 2]) -> Result<Verdict> {
    Ok(match joins_broken(area, land, at)?.into_iter().next() {
        Some(b) => Err(b.why),
        None => Ok(()),
    })
}

/// Where a tile's edge does not meet the landscape (`joins_broken`), and why.
#[derive(Clone, Debug, PartialEq)]
pub struct BrokenJoin {
    pub why: String,
    /// The places along the edge it breaks at, in the world's metres, each on the tile's surface
    /// there: one, or for a cover not the landscape's, each spot of another cover.
    pub places: Vec<[f32; 3]>,
}

/// Everywhere the tile at `at` does not meet `land` at its edges (`meets_the_landscape`'s law),
/// edge by edge (north, east, south, west), each edge's spots in order along it and then its cover:
/// none when it meets it.
pub fn joins_broken(area: &mut dyn Region, land: &crate::landscape::Landscape, at: [i32; 2]) -> Result<Vec<BrokenJoin>> {
    let cover = |x: f32, z: f32| land.ground_cover(x, z);
    const STEPS: usize = 128;
    let (west, north) = (WIDTH * at[0] as f32, WIDTH * at[1] as f32);
    let mut broken = Vec::new();
    for side in Side::ALL {
        let span = |p: [f32; 2]| {
            let (x, z) = (p[0] + west, p[1] + north);
            let h = land.ground(x, z).most(land.sea);
            (h + 40.0, h - 60.0)
        };
        let samples = sample_edge_within(area, side, STEPS, &span)?;
        let at_edge: Vec<([f32; 2], Landed)> = samples
            .iter()
            .map(|s| {
                let p = side.edge_point(s.s);
                let w = [p[0] + west, p[1] + north];
                (w, landed(land, w[0], w[1]))
            })
            .collect();
        let (axis, eq, name) = (side.along_axis(), side.equation(), side.name());
        let near_any_water = |i: usize| {
            let r = (BORDER_EDGE_TOL / (WIDTH / STEPS as f32)).ceil() as usize;
            samples[i.saturating_sub(r)..(i + r + 1).min(samples.len())].iter().any(|s| s.water.is_some())
        };
        let (mut dry, mut misses) = (0usize, Vec::new());
        for (i, (s, (w, l))) in samples.iter().zip(&at_edge).enumerate() {
            let place = format!("at {axis} = {:.1} m of the {name} edge ({eq}; the world's ({:.1}, {:.1}))", s.s, w[0], w[1]);
            let here = vec![[w[0], s.surface_y, w[1]]];
            let in_course = l.course.filter(|c| c.0 < c.1 + BORDER_EDGE_TOL);
            let in_cut = l.course.is_some_and(|c| c.0 < c.3);
            // On a bridge: its deck at the road's surface, of stone, and across the river's middle
            // its water under it (no lower than `JOIN_WATER_TOL` under its level).
            if let Some(top) = l.deck {
                if (s.solid_y - top).abs() > JOIN_WAY_TOL || s.material != Material::Stone {
                    broken.push(BrokenJoin {
                        why: format!(
                            "{place}: the landscape's road crosses a river here on a bridge, its deck's top at y = {top:.2} m, but this tile has {} at y = {:.2} m. Lay each bridge `land()` gives (`Land::bridges_at`, stone) over the river, the road's ground left its own under it (`Land::ways_at`).",
                            s.material.name(),
                            s.solid_y
                        ),
                        places: here,
                    });
                    continue;
                }
                if let Some((across, hw, level, _)) = in_course
                    && across < hw * 0.5
                {
                    // Its water, and open air between it and the deck.
                    let (p, n) = (side.edge_point(s.s), side.inward_normal());
                    let (x, z) = (p[0] + n[0] * 0.05, p[1] + n[1] * 0.05);
                    let under = level + 0.5 * (top - crate::landscape::DECK_DEPTH - level);
                    let probes = [[x, level - (JOIN_WATER_TOL - 0.05), z], [x, under, z]];
                    let a = answers(area, &probes, SIZES[1].1)?;
                    let found = |a: &Answer| if a.distance > 0.0 { "air" } else { a.material.name() };
                    let why = if a[0].distance > 0.0 || a[0].material != Material::Water {
                        Some((probes[0][1], format!("{} at y = {:.2} m", found(&a[0]), probes[0][1])))
                    } else if a[1].distance <= 0.0 {
                        Some((under, format!("{} at y = {under:.2} m, where it should be open over the water", found(&a[1]))))
                    } else {
                        None
                    };
                    if let Some((y, what)) = why {
                        broken.push(BrokenJoin {
                            why: format!(
                                "{place}: the landscape's river runs under a bridge here, its water at y = {level:.2} m, but under this tile's deck there is {what}. Carry each course `land()` gives where it puts it, under its bridges too (`Channel`), and leave your ground its own under them (`Land::ways_at`)."
                            ),
                            places: vec![[w[0], y, w[1]]],
                        });
                    }
                }
                continue;
            }
            let why = match (s.water, in_course) {
                (Some(water), Some((_, _, level, _))) if (water - level).abs() > JOIN_WATER_TOL => Some(format!(
                    "{place}: the landscape's river crosses here with its water at y = {level:.2} m, but this tile's water is at y = {water:.2} m ({} off, at most {} allowed). Carry the course `land()` gives where it puts it, at its level (`Channel`).",
                    length((water - level).abs()),
                    length(JOIN_WATER_TOL)
                )),
                (Some(water), _) if in_course.is_none() && l.lake.is_some_and(|level| (water - level).abs() > JOIN_WATER_TOL) => Some(format!(
                    "{place}: the landscape's lake is here with its water at y = {:.2} m, but this tile's water is at y = {water:.2} m. Fill each lake `land()` gives to its level (`Land::lakes_at`).",
                    l.lake.unwrap_or(0.0)
                )),
                (None, _) if l.lake.is_some_and(|level| l.height < level - 0.5) => Some(format!(
                    "{place}: the landscape's lake is here with its water at y = {:.2} m, but this tile has dry {} at y = {:.2} m. Fill each lake `land()` gives to its level (`Land::lakes_at`).",
                    l.lake.unwrap_or(0.0),
                    s.material.name(),
                    s.surface_y
                )),
                (Some(water), None) if !l.sea && l.lake.is_none() => Some(format!(
                    "{place}: this tile has water at y = {water:.2} m at its edge, where the landscape has no river or sea: the tile beside it will not. End a brook or pond inside the tile, or carry it along a course of the landscape."
                )),
                (None, Some((across, hw, level, _))) if across < hw * 0.5 => Some(format!(
                    "{place}: the landscape's river crosses here, {} wide with its water at y = {level:.2} m, but this tile has dry {} at y = {:.2} m. Carry each course `land()` gives where it puts it (`Channel`).",
                    length(2.0 * hw),
                    s.material.name(),
                    s.surface_y
                )),
                (None, _) if l.sea && l.height < land.sea - 1.0 => {
                    Some(format!("{place}: the landscape is under the sea here (at y = {:.2} m), but this tile has dry {} at y = {:.2} m.", land.sea, s.material.name(), s.surface_y))
                }
                _ => None,
            };
            if let Some(why) = why {
                broken.push(BrokenJoin { why, places: here });
                continue;
            }
            if s.water.is_some() || in_cut || l.height < land.sea + 1.0 || l.lake.is_some_and(|level| l.height < level + 1.0) {
                continue;
            }
            if let Some((kind, y)) = l.way {
                let want = kind.material();
                let (what, wide) = match kind {
                    crate::landscape::WayKind::Path => ("path", crate::landscape::PATH_WIDTH),
                    crate::landscape::WayKind::Road => ("road", crate::landscape::ROAD_WIDTH),
                };
                if (s.solid_y - y).abs() > JOIN_WAY_TOL || s.material != want {
                    broken.push(BrokenJoin {
                        why: format!(
                            "{place}: the landscape's {what} crosses here, {} wide, its surface {} at y = {y:.2} m, but this tile has {} at y = {:.2} m. Carry each way `land()` gives where it puts it: bring the ground to it with `Land::ways_at`, and coat it as `Land::cover` says.",
                            length(wide),
                            want.name(),
                            s.material.name(),
                            s.solid_y
                        ),
                        places: here,
                    });
                    continue;
                }
            }
            let off = (s.solid_y - l.height).abs();
            if off > JOIN_HEIGHT_TOL {
                broken.push(BrokenJoin {
                    why: format!(
                        "{place}: the landscape's ground is at y = {:.2} m, but this tile's is at y = {:.2} m ({} off, at most {} allowed). Stand the ground on `land().height` at every edge: add swell and roughness on it, small at the edges.",
                        l.height,
                        s.solid_y,
                        length(off),
                        length(JOIN_HEIGHT_TOL)
                    ),
                    places: here,
                });
                continue;
            }
            if near_any_water(i) {
                continue;
            }
            dry += 1;
            let want = cover(w[0], w[1]);
            let r = (BORDER_EDGE_TOL / (WIDTH / STEPS as f32)).ceil() as usize;
            let covered = at_edge[i.saturating_sub(r)..(i + r + 1).min(at_edge.len())].iter().any(|(w, _)| cover(w[0], w[1]) == s.material);
            if !covered {
                misses.push((s.s, want, s.material, here[0]));
            }
        }
        if misses.len() as f32 > JOIN_COVER_MISSES * dry as f32 + 2.0 {
            let (at_s, want, got, _) = misses[misses.len() / 2];
            broken.push(BrokenJoin {
                why: format!(
                    "along the {name} edge ({eq}), {} of {dry} dry stations are not of the landscape's cover (at {axis} = {at_s:.1} m, the landscape covers it with {}, this tile with {}). Coat the ground as `land().cover` says.",
                    misses.len(),
                    want.name(),
                    got.name()
                ),
                places: misses.iter().map(|m| m.3).collect(),
            });
        }
    }
    Ok(broken)
}

/// Every relation joins what is there: elements in the world (but the original a piece was cut from,
/// or an element an edit once carved, which are history), edits in the edit log, water bodies the
/// world has; and whatever fills an opening is attached to what the opening is in.
pub fn relations_are_whole(world: &crate::live::World) -> Verdict {
    use crate::graph::{Kind, Node};
    for r in world.graph.relations() {
        let history = matches!(r.kind, Kind::DerivedFrom | Kind::CarvedInto);
        // A declared kind that stays when an end is taken away keeps either end as history.
        let kept = world.graph.declaration(r.kind).is_some_and(|d| d.on_remove == crate::graph::Lasting::Stays);
        for (end, is_to) in [(&r.from, false), (&r.to, true)] {
            let there = match *end {
                Node::Element(id) => (is_to && history) || kept || world.find(id).is_some(),
                Node::Edit(i) => (i as usize) < world.edits.len(),
                Node::Water(id) => world.water.bodies().iter().any(|b| b.id == id),
                Node::Object(o, i) => world.scene.dynamic.contains_key(&(o, i)),
                Node::Terrain | Node::Player(_) | Node::Character(_) => true,
            };
            if !there {
                return Err(format!("`{}`: {end} is not in the world", r.to_record()));
            }
        }
        if r.kind == Kind::Fills && !world.graph.contains(&crate::graph::Relation::attached_to(r.from.clone().element().unwrap_or(0), r.to.clone())) {
            return Err(format!("{r}, but is not attached to it"));
        }
    }
    Ok(())
}

/// Every `rests_on` is a real contact where both ends now are (`live::World::contacts_at`).
/// Carried elements, and what rests on them, are left until they are set down. (A fall still
/// shown is ended first: the element is already where it came to rest.)
pub fn rests_are_contacts(world: &mut crate::live::World) -> Verdict {
    use crate::graph::Kind;
    world.finish_all_falls(None);
    let held = world.held_ids();
    let rests: Vec<_> = world.graph.relations().filter(|r| r.kind == Kind::RestsOn).collect();
    for r in rests {
        let Some(a) = r.from.clone().element() else { return Err(format!("`{}`: only elements rest on things", r.to_record())) };
        if world.find(a).is_none() {
            return Err(format!("`{}`: element #{a} is not in the world", r.to_record()));
        }
        if held.contains(&a) || r.to.clone().element().is_some_and(|t| held.contains(&t)) {
            continue;
        }
        let tf = world.find(a).unwrap().transform();
        // Wedged between faces too steep to lie on, it rests on them all the same.
        if !world.contacts_at(a, tf).contains(&r.to) && !world.touched_steeply(a).contains(&r.to) {
            return Err(format!("{r}, but {} does not touch it from above where it is ({}): it moved, or what held it up did", world.element_name(a), at(tf.pos, 1.7)));
        }
    }
    Ok(())
}

/// No element is unsupported: each is ground (an SDF landform), rooted, afloat, carried, or rests
/// on or is attached to something that is, or to the terrain, however many steps away
/// (`live::World::grounded`): two pieces resting only on each other are not held up.
pub fn none_unsupported(world: &crate::live::World) -> Verdict {
    use crate::live::Footing;
    let grounded = world.grounded();
    for pl in &world.placed {
        if world.footing(pl.id) == Some(Footing::Loose) && !grounded.contains(&pl.id) {
            let on: Vec<String> = world.graph.supports_of(pl.id).iter().map(|n| n.to_string()).collect();
            return Err(if on.is_empty() {
                format!("{} (#{}) at {} is loose and rests on nothing", world.element_name(pl.id), pl.id, at(pl.pos, 1.7))
            } else {
                format!("{} (#{}) at {} rests on {}, but nothing it rests on reaches the ground", world.element_name(pl.id), pl.id, at(pl.pos, 1.7), on.join(", "))
            });
        }
    }
    Ok(())
}

/// What settled is at rest: every loose element asked again how it stands, wherever it is, stays
/// where it is. (What was only ever placed is not asked as it is placed, and may yet go down.)
pub fn nothing_falls_further(world: &mut crate::live::World) -> Verdict {
    let was = world.state();
    let went = world.ask_all_again();
    world.restore(&was).map_err(|e| e.to_string())?;
    match went.first() {
        Some(&(id, d)) => Err(format!("{} (#{id}) asked again goes on by {d} m, and {} others", world.element_name(id), went.len() - 1)),
        None => Ok(()),
    }
}

/// Every piece made by a cut (an element carrying clips) is `derived_from` the element it was cut
/// from, along its last clip (or by a non-planar component mask `split` if it was split that way
/// afterwards), and every `derived_from` joins a piece in the world to an element that was.
pub fn cuts_are_derived(world: &crate::live::World) -> Verdict {
    use crate::graph::{Data, Kind};
    for pl in &world.placed {
        let Some(&last) = pl.clips.last() else { continue };
        match world.graph.parent_of(pl.id) {
            Some((_, Data::Cut(cut))) if cut == last => {}
            Some((_, Data::Split)) if pl.is_promoted() && !pl.local_edits.is_empty() => {}
            Some((orig, Data::Cut(cut))) => return Err(format!("#{} was cut from #{orig} along {cut:?}, but carries {last:?} last", pl.id)),
            Some((orig, _)) => return Err(format!("#{} was split from #{orig}, but carries no mask edits", pl.id)),
            None => return Err(format!("#{} ({}) was cut, but is derived from nothing", pl.id, world.element_name(pl.id))),
        }
    }
    for r in world.graph.relations().filter(|r| r.kind == Kind::DerivedFrom) {
        let Some(p) = r.from.clone().element() else {
            return Err(format!("`{}`: the piece is not an element", r.to_record()));
        };
        let Some(pl) = world.find(p) else {
            return Err(format!("`{}`: the piece is not in the world", r.to_record()));
        };
        if r.data == Data::Split && (!pl.is_promoted() || pl.local_edits.is_empty()) {
            return Err(format!("`{}`: split piece #{p} is not promoted with mask edits", r.to_record()));
        }
    }
    Ok(())
}

/// The graph written to the world's save and read back is the same graph, and writes the same text.
pub fn graph_round_trips(world: &crate::live::World) -> Result<Verdict> {
    let text = world.to_save().to_text();
    let again = crate::edit::WorldSave::from_text(&text)?;
    let graph = crate::graph::Graph::from_save(again.kinds.iter().copied(), again.relations.iter().cloned())?;
    if graph != world.graph {
        return Ok(Err(format!("the save's graph has {} relations, the world's {}", graph.len(), world.graph.len())));
    }
    if again.to_text() != text {
        return Ok(Err("the save read back does not write the same text".into()));
    }
    Ok(Ok(()))
}

/// What moves left is not inside a solid (`WORLD_PLAN.md`, phase P): each solid `moved` says moved
/// (an element, an area's object) and every element it carried, no further into anything than
/// `live::MOVE_TOLERANCE` of its size.
pub fn moves_keep_clear(world: &mut crate::live::World, moved: &[crate::live::Moved]) -> Verdict {
    use crate::graph::Node;
    use crate::live::Mover;
    let mover = |n: &Node| match *n {
        Node::Element(id) => Some(Mover::Element(id)),
        Node::Object(owner, id) => Some(Mover::Object { owner, id }),
        _ => None,
    };
    for m in moved {
        for what in std::iter::once(&m.what).chain(&m.carried).filter_map(mover) {
            let span = world.span_of(what);
            let Some((into, of)) = world.depth_in_solids(what) else { continue };
            if into > crate::live::MOVE_TOLERANCE * span {
                let of = of.map_or("something".to_string(), |n| n.to_string());
                return Err(format!("{what:?}, moved to {}, is {} into {of}", at(m.to, 1.7), length(into)));
            }
        }
    }
    Ok(())
}

/// Every area object moved from where its scene put it rests clear of solids (phase P).
pub fn objects_clear(world: &mut crate::live::World) -> Verdict {
    use crate::live::Mover;
    for (owner, id, p) in world.moved_objects() {
        let what = Mover::Object { owner, id };
        let span = world.span_of(what);
        if let Some((into, of)) = world.depth_in_solids(what)
            && into > crate::live::MOVE_TOLERANCE * span
        {
            let of = of.map_or("something".to_string(), |n| n.to_string());
            return Err(format!("the area's object {id} rests at {}, {} into {of}", at(p.pos, 1.7), length(into)));
        }
    }
    Ok(())
}

/// Phase N: nothing moves itself without a part working in its medium. Each body of parts a
/// `Drive` stepped (`driven`) gained no more energy (moving, turning, and its height) than its parts
/// gave it and what it is in gave it (buoyancy, lift, drag, the wind), but for what its contacts'
/// springs held (a fiftieth of its weight times its size): with no part working, it only falls,
/// floats, slows and settles.
pub fn moved_by_parts(world: &crate::live::World, driven: &[crate::live::Driven]) -> Verdict {
    for d in driven {
        let g = world.find(d.id).map_or(world.rules.strengths, |p| world.rules.strengths_at(p.pos)).gravity.most(1.0);
        let span = world.physics_of(d.id).map_or(1.0, |p| p.world_span);
        let slack = 0.02 * d.mass * g * span + 1.0;
        if !(d.gained.is_finite() && d.parts.is_finite() && d.medium.is_finite()) || d.gained > d.parts + d.medium + slack {
            return Err(format!(
                "{} (#{}) gained {:.0} J in {} ticks, but its parts gave it {:.0} J and what it is in ({}) {:.0} J",
                world.element_name(d.id),
                d.id,
                d.gained,
                d.ticks,
                d.parts,
                d.within,
                d.medium
            ));
        }
    }
    Ok(())
}

/// Phase N: nothing enters a solid. Every body of parts rests no further into anything solid than
/// `live::MOVE_TOLERANCE` of its size (its wheels pressed into the ground as far as they hold it).
pub fn bodies_clear(world: &mut crate::live::World) -> Verdict {
    let first = body_penetrations(world).next();
    if let Some((id, into, of)) = first {
        let of = of.map_or("something".to_string(), |n| n.to_string());
        let at_ = world.find(id).map_or([0.0; 3], |p| p.pos);
        return Err(format!("{} (#{id}) is at {}, {} into {of}", world.element_name(id), at(at_, 1.7), length(into)));
    }
    Ok(())
}

/// Each vehicle breaking `bodies_clear`, how far in metres, and into what. A recording
/// with one known collision must still report a second one at the same instant.
pub fn body_penetrations(world: &mut crate::live::World) -> impl Iterator<Item = (u32, f32, Option<crate::graph::Node>)> + '_ {
    use crate::live::Mover;
    world.runtime.with_parts().into_iter().filter_map(|id| {
        if !world.is_vehicle(id) {
            return None;
        }
        let what = Mover::Element(id);
        let span = world.span_of(what);
        let (into, of) = world.depth_in_solids(what)?;
        (into > crate::live::MOVE_TOLERANCE * span).then_some((id, into, of))
    })
}

/// Every law of the world graph, the first broken said.
pub fn world_graph(world: &mut crate::live::World) -> Result<Verdict> {
    Ok(graph_and_contacts(world)?.and_then(|_| bodies_clear(world)))
}

/// All the graph laws apart from vehicle clearance, which can be checked separately
/// with `body_penetrations` to identify every collision.
pub fn graph_and_contacts(world: &mut crate::live::World) -> Result<Verdict> {
    let verdict =
        relations_are_whole(world)
            .and_then(|_| rests_are_contacts(world))
            .and_then(|_| none_unsupported(world))
            .and_then(|_| cuts_are_derived(world))
            .and_then(|_| objects_clear(world))
            .and_then(|_| characters_within_caps(world))
            .and_then(|_| seats_hold(world))
            .and_then(|_| declared_relations_hold(world));
    if verdict.is_err() {
        return Ok(verdict);
    }
    graph_round_trips(world)
}

/// Phase O law, kept by every world: every declared relation keeps its kind's declaration (its
/// ends of the sorts it says, as many numbers as it says, its cardinality, no cycle if acyclic); no
/// declared kind is one of the engine's; and the caps hold (per end, and for the world). Whoever
/// wrote them, by whatever action.
pub fn declared_relations_hold(world: &crate::live::World) -> Verdict {
    use crate::graph::{Kind, MOST_DECLARED, MOST_DECLARED_AN_END, Node};
    use std::collections::BTreeMap;
    for d in world.graph.kinds() {
        let bare = d.name.as_str().split_once('/').map_or("", |(_, b)| b);
        if Kind::is_engine_name(d.name.as_str()) || Kind::is_engine_name(bare) {
            return Err(format!("`{}` is declared, but is one of the engine's own kinds", d.name));
        }
        if let Err(e) = d.check() {
            return Err(e.to_string());
        }
    }
    let mut per_end: BTreeMap<Node, usize> = BTreeMap::new();
    let mut count = 0;
    for r in world.graph.relations().filter(|r| matches!(r.kind, Kind::Declared(_))) {
        count += 1;
        if let Err(e) = r.validate().and_then(|_| world.graph.admits(&r)) {
            return Err(format!("`{}`: {e}", r.to_record()));
        }
        for end in [&r.from, &r.to].into_iter().filter(|n| !matches!(n, Node::Terrain)) {
            let n = per_end.entry(end.clone()).or_default();
            *n += 1;
            if *n > MOST_DECLARED_AN_END {
                return Err(format!("{end} is in more than {MOST_DECLARED_AN_END} declared relations"));
            }
        }
    }
    if count > MOST_DECLARED {
        return Err(format!("the world holds {count} declared relations, more than {MOST_DECLARED}"));
    }
    Ok(())
}

/// Phase M law, kept by every world: each `seated_in` is a seat its element offers (the element
/// here, not carried, not cut apart), one sitter to a seat and one seat to a sitter; each `works`
/// is a control it offers, one worker to an element, and a control worked from a seat is worked by
/// whoever sits in that seat. (That the sitter fits the seat is `seated_fits`: the world keeps no
/// bodies.)
pub fn seats_hold(world: &crate::live::World) -> Verdict {
    use crate::graph::{Data, Kind, Node};
    use std::collections::BTreeSet;
    let (mut seats, mut sitters, mut worked) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for r in world.graph.relations() {
        let (Node::Player(p), Node::Element(id)) = (&r.from, &r.to) else { continue };
        match (r.kind, r.data) {
            (Kind::SeatedIn, Data::Seat(k)) => {
                if world.is_held(*id) {
                    return Err(format!("{p} sits in #{id}, which is being carried"));
                }
                if world.seat_place(*id, k).is_none() {
                    return Err(format!("{p} sits in seat {k} of #{id}, which it does not offer (gone, carried, or cut apart)"));
                }
                if !seats.insert((*id, k)) {
                    return Err(format!("two sit in seat {k} of #{id}"));
                }
                if !sitters.insert(p.clone()) {
                    return Err(format!("{p} sits in two seats"));
                }
            }
            (Kind::Works, Data::Control(k)) => {
                let Some(c) = world.control_place(*id, k) else { return Err(format!("{p} works control {k} of #{id}, which it does not offer")) };
                if !worked.insert(*id) {
                    return Err(format!("#{id} is worked by two at once"));
                }
                if let Some(s) = c.offer.seat
                    && world.seat_of(p) != Some((*id, s))
                {
                    return Err(format!("{p} works #{id}'s {} without sitting in its seat {s}", c.offer.name));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Phase M law: whoever `body` is sits only in a seat it fits (its height and weight within the
/// seat's, at the element's size).
pub fn seated_fits(world: &crate::live::World, player: &str, body: &crate::body::Body) -> Verdict {
    let Some((id, k)) = world.seat_of(player) else { return Ok(()) };
    let Some(p) = world.seat_place(id, k) else { return Err(format!("{player} sits in a seat that is gone")) };
    let mass = world.player_mass_kg(player, body.size);
    if body.size < p.offer.shortest - 1e-4 || body.size > p.offer.tallest + 1e-4 || mass > p.offer.heaviest + 1e-3 {
        return Err(format!("{player} ({:.3} m, {mass:.1} kg) sits in #{id}'s {}, which fits {:.3} to {:.3} m and {:.1} kg", body.size, p.offer.name, p.offer.shortest, p.offer.tallest, p.offer.heaviest));
    }
    Ok(())
}

/// Phase L law, kept by every world: each player's character is what its module asked, held to the
/// caps of the tile it was last held in, and within them.
pub fn characters_within_caps(world: &crate::live::World) -> Verdict {
    for (player, c) in &world.characters {
        let Some(tile) = c.tile else { continue };
        let caps = world.rules.capability_caps(tile);
        caps.check_spec(&c.spec).map_err(|why| format!("@{player}'s character {}: {why}", c.spec.body.name))?;
        if *c.spec != caps.clamp_spec(&c.raw) {
            return Err(format!("@{player}'s character {} is not its module's held to the caps of tile {tile:?}", c.spec.body.name));
        }
    }
    Ok(())
}

/// Phase L law: a character's effective spec stays within the area's `CapabilityCaps`.
pub fn character_within_caps(spec: &crate::character::CharacterSpec, caps: &crate::character::CapabilityCaps) -> Verdict {
    caps.check_spec(spec)
}

/// Phase L law: a body stands clear of solids (for example after `Action::Become` or growth).
pub fn body_clear(area: &mut dyn Region, body: &crate::body::Body) -> Result<Verdict> {
    if body.is_clear(area)? {
        Ok(Ok(()))
    } else {
        Ok(Err(format!("body of height {:.3} m at {} is inside a solid", body.size, at(body.feet.map(|c| c as f32), body.size))))
    }
}

/// How far inside a solid a fastening's point is to be, at least: more than a rounding.
pub const FASTENED_WITHIN: f32 = 1e-4;

/// Whatever stands over the point a growing element is planted at goes down into the ground at every
/// stage of its life, at least half as deep as it is wide to one side, or 18 cm, so that on a slope too
/// nothing shows under it and whoever is small meets its wood (hand test, G31). What begins inside older wood
/// is that wood's to bear. What does not grow is not asked.
pub fn foot_in_the_ground(element: &crate::compose::CompiledElement, seed: u64, params: &[f32]) -> Result<Verdict> {
    use crate::mesh_sdf::MeshSdf;
    if !element.definition.staged {
        return Ok(Ok(()));
    }
    let mut params = element.definition.parameters(params)?;
    for (revision, form) in element.definition.forms.iter().enumerate() {
        params[0] = revision as f32;
        let scene = element.compiled.instantiate_with(seed, &params)?.scene()?;
        let solids: Vec<usize> = (0..scene.instances.len()).filter(|&k| scene.instances[k].solid).collect();
        for &k in &solids {
            let inst = &scene.instances[k];
            let mesh = &scene.meshes[inst.mesh as usize];
            // Of each of its pieces, what is lowest: the end of a trunk, the pole of a knob.
            let points: Vec<[f32; 3]> = mesh.indices.iter().map(|&i| crate::scene::instance_local_to_world(mesh.vertices[i as usize].pos, inst)).collect();
            let low = points.iter().fold(f32::INFINITY, |y, p| y.least(p[1]));
            let end: Vec<[f32; 3]> = points.into_iter().filter(|p| p[1] < low + 0.01).collect();
            let over = (0..3).step_by(2).all(|a| end.iter().any(|p| p[a] <= 0.0) && end.iter().any(|p| p[a] >= 0.0));
            let wide = end.iter().fold(0.0f32, |r, p| r.most((p[0] * p[0] + p[2] * p[2]).sqrt()));
            let deep = (0.5 * wide).least(0.18);
            if !over || low <= -deep {
                continue;
            }
            let others = crate::Scene { instances: solids.iter().filter(|&&o| o != k).map(|&o| scene.instances[o]).collect(), ..scene.clone() };
            let borne = MeshSdf::from_all_solids(&others)
                .is_some_and(|sdf| end.iter().all(|&p| sdf.sample(p, f32::INFINITY).is_some_and(|a| a.distance <= 0.001)));
            if !borne {
                return Ok(Err(format!(
                    "as {}: the wood it stands on, {} wide, ends at y = {low:.3}, and on a slope its underside shows. Begin it in the ground, at y = {:.2} or lower: a growing body may grow into the solid ground under it",
                    form.name, length(2.0 * wide), -deep
                )));
            }
        }
    }
    Ok(Ok(()))
}

/// Every part of an element that is not its body is fastened inside what it says it is fastened to
/// (`fastened`), given `params`, at every stage of its life if it has one, as it is made and after its
/// script has moved it about, used and left alone; and what hangs is made hanging down.
pub fn fastened(element: &crate::compose::CompiledElement, seed: u64, params: &[f32]) -> Result<Verdict> {
    if !element.definition.staged {
        return fastened_at(element, seed, params);
    }
    let given = element.definition.parameters(params)?;
    for revision in 0..element.definition.forms.len() {
        let mut params = given.clone();
        params[0] = revision as f32;
        if let Err(why) = fastened_at(element, seed, &params)? {
            return Ok(Err(format!("as {}: {why}", element.definition.forms[revision].name)));
        }
    }
    Ok(Ok(()))
}

fn fastened_at(element: &crate::compose::CompiledElement, seed: u64, params: &[f32]) -> Result<Verdict> {
    let mut guest = element.compiled.instantiate_with(seed, params)?;
    let mut scene = guest.scene()?;
    if let Err(e) = scene.check_fastened() {
        return Ok(Err(format!("{e:#}")));
    }
    let bounds = element.sdf_bounds_for(params);
    if let Err(why) = fastened_in(&scene, bounds.is_some(), &mut guest, false)? {
        return Ok(Err(why));
    }
    // Used by someone before it, then left to itself for two seconds.
    let mut who = crate::PlayerState { feet: [0.0, 0.0, 2.0], eye: [0.0, 1.5, 2.0], look: [0.0, 0.0, -1.0], size: 1.7, grounded: true, aim: [0.0, 1.0, 0.0], ..Default::default() };
    who.target = scene.instances.iter().map(|i| i.id).find(|&id| id > 0).unwrap_or(0);
    let mut told = guest.interact(1.0, &who, &[who])?;
    for k in 0..120 {
        told.extend(guest.tick(1.0 / 60.0, 1.0 + k as f32 / 60.0, &[who])?);
        if k % 30 != 29 {
            continue;
        }
        for c in told.drain(..) {
            if let crate::Command::SetTransform(to) = c {
                for i in scene.instances.iter_mut().filter(|i| i.id == to.id) {
                    *i = crate::Instance { mesh: i.mesh, solid: i.solid, ..to };
                }
            }
        }
        if let Err(why) = fastened_in(&scene, bounds.is_some(), &mut guest, true)? {
            return Ok(Err(format!("once used, after {:.1} s: {why}", (k + 1) as f32 / 60.0)));
        }
    }
    Ok(Ok(()))
}

/// Of a scene its script has `moved`, only what moves or hangs is asked: that is moved about its point,
/// while what is stiff may shiver (a crown of leaves in the wind).
fn fastened_in(scene: &crate::Scene, is_sdf: bool, guest: &mut crate::wasm::Wasm, moved: bool) -> Result<Verdict> {
    use crate::mesh_sdf::MeshSdf;
    let body = MeshSdf::from_solid_scene(scene);
    let mut moving = std::collections::BTreeMap::new();
    let mut answers = Vec::new();
    for (k, inst) in scene.instances.iter().enumerate() {
        let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
        for (n, (f, range)) in mesh.parts().enumerate() {
            if moved && f.how == crate::Fixing::Stiff {
                continue;
            }
            let at = crate::scene::instance_local_to_world(f.at, inst);
            let solid = if f.to == 0 { body.as_ref() } else { moving.get(&f.to) };
            let mut far = solid.and_then(|s: &MeshSdf| s.sample(at, f32::INFINITY)).map_or(f32::INFINITY, |a| a.distance);
            if f.to == 0 && is_sdf {
                guest.sample(&[at], crate::Size::Person.height(), &mut answers)?;
                far = far.least(answers[0].distance);
            }
            let part = || format!("part {n} of mesh {} (instance {k}, id {})", inst.mesh, inst.id);
            if far > -FASTENED_WITHIN {
                let to = if f.to == 0 { "the element's body".to_string() } else { format!("the moving part {}", f.to) };
                let off = if far.is_finite() { format!("{} outside it, or on its surface", length(far.most(0.0))) } else { "there is none".to_string() };
                return Ok(Err(format!("{} is fastened at ({:.3}, {:.3}, {:.3}), which is not inside {to}: {off}. Name a point inside the solid it sits on, and put a solid there if there is none", part(), at[0], at[1], at[2])));
            }
            if f.how == crate::Fixing::Hanging {
                let ys = mesh.indices[range].iter().map(|&i| mesh.vertices[i as usize].pos[1]);
                let (sum, count) = ys.fold((0.0f32, 0u32), |(s, c), y| (s + y, c + 1));
                if count > 0 && sum / count as f32 > f.at[1] {
                    return Ok(Err(format!("{} hangs from ({:.3}, {:.3}, {:.3}) but is made above it: what hangs is made pointing down", part(), at[0], at[1], at[2])));
                }
            }
        }
        if scene.is_moving_solid(inst) {
            let alone = crate::Scene { meshes: scene.meshes.clone(), instances: vec![*inst], lights: Vec::new() };
            if let Some(s) = MeshSdf::from_all_solids(&alone) {
                moving.insert(inst.id, s);
            }
        }
    }
    Ok(Ok(()))
}

/// Phase L law: a character module evaluates bit-identically with and without NaN canonicalization.
pub fn character_nans_unseen(bytes: &[u8], seed: u64, params: &[f32]) -> Result<Verdict> {
    let a = crate::character::CompiledCharacter::load("a", bytes, crate::Limits { canonical_nans: false, ..crate::Limits::default() })?.eval(seed, params)?;
    let b = crate::character::CompiledCharacter::load("b", bytes, crate::Limits { canonical_nans: true, ..crate::Limits::default() })?.eval(seed, params)?;
    let same_shape = match (&a.body.shape, &b.body.shape) {
        (crate::character::BodyShape::Capsule(x), crate::character::BodyShape::Capsule(y)) => x.to_bits() == y.to_bits(),
        (crate::character::BodyShape::Balls(xs), crate::character::BodyShape::Balls(ys)) => {
            xs.len() == ys.len()
                && xs.iter().zip(ys).all(|(x, y)| x.center.map(f32::to_bits) == y.center.map(f32::to_bits) && x.radius.to_bits() == y.radius.to_bits())
        }
        _ => false,
    };
    let same_abilities = a.abilities.len() == b.abilities.len()
        && a.abilities.iter().zip(&b.abilities).all(|(x, y)| {
            x.name == y.name
                && match (x.verb, y.verb) {
                    (crate::character::AbilityVerb::Climb(u), crate::character::AbilityVerb::Climb(v))
                    | (crate::character::AbilityVerb::Shove(u), crate::character::AbilityVerb::Shove(v))
                    | (crate::character::AbilityVerb::Leap(u), crate::character::AbilityVerb::Leap(v)) => u.to_bits() == v.to_bits(),
                    _ => false,
                }
        });
    let same = a.body.name == b.body.name
        && a.body.height.to_bits() == b.body.height.to_bits()
        && a.body.mass.to_bits() == b.body.mass.to_bits()
        && a.body.eye.to_bits() == b.body.eye.to_bits()
        && same_shape
        && a.body.parts.len() == b.body.parts.len()
        && a.body.parts.iter().zip(&b.body.parts).all(|(x, y)| {
            x.joint == y.joint
                && x.pivot.map(f32::to_bits) == y.pivot.map(f32::to_bits)
                && x.mesh.indices == y.mesh.indices
                && x.mesh.vertices.len() == y.mesh.vertices.len()
                && x.mesh.vertices.iter().zip(&y.mesh.vertices).all(|(u, v)| {
                    u.pos.map(f32::to_bits) == v.pos.map(f32::to_bits)
                        && u.normal.map(f32::to_bits) == v.normal.map(f32::to_bits)
                        && u.material == v.material
                        && u.tint == v.tint
                })
        })
        && a.capabilities.walk.to_bits() == b.capabilities.walk.to_bits()
        && a.capabilities.run.to_bits() == b.capabilities.run.to_bits()
        && a.capabilities.swim.to_bits() == b.capabilities.swim.to_bits()
        && a.capabilities.jump.to_bits() == b.capabilities.jump.to_bits()
        && a.capabilities.strength.to_bits() == b.capabilities.strength.to_bits()
        && a.capabilities.reach.to_bits() == b.capabilities.reach.to_bits()
        && a.capabilities.grip.to_bits() == b.capabilities.grip.to_bits()
        && same_abilities;
    if same {
        Ok(Ok(()))
    } else {
        Ok(Err("character output depends on NaN bit patterns (differs with canonical_nans)".into()))
    }
}
