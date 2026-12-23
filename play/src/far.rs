//! The landscape drawn far off (WORLD_PLAN.md, phase T) and the atmospheric sky dome:
//!
//! - Past what the rings of chunks draw (about 700 m about the viewer), the landscape's own heights
//!   (`plateau_engine::landscape`), as 512 m squares at 8 m resolution, coloured as tiles cover it,
//!   with smooth terrain-intersecting lake sheets, continuous rivers, and terrain-hugging roads and
//!   paths; and the sea plane to the horizon.
//! - An unlit sky dome rendered through the same tonemapping pass as `DistanceFog`, so distant
//!   fogged mountains and sea melt seamlessly into the horizon without a tonemapping step.

use std::collections::HashSet;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::landscape::{LAKE_EDGE, Landscape, WayKind};
use plateau_engine::Material;
use plateau_engine::picture::colour;

use crate::chunks::Chunks;
use crate::surface::{SurfaceMaterial, properties};
use crate::{Player, SKY};

/// How wide each far terrain square is, and how far apart its height samples, in metres.
/// 512 m squares cut draw calls 4× vs 256 m while 8 m step doubles geometric & shoreline accuracy.
const SQUARE: f32 = 512.0;
const STEP: f32 = 8.0;
/// Slight recess below the landscape so chunks always sit cleanly over partially covered squares
/// without opening visible cliff gaps or white sky cracks at the chunk ring boundary.
const DROP: f32 = 0.55;
/// Sea plane recess in metres (capped in renderer units at tiny scale so shore water never drops
/// tens of player heights below the beach).
const SEA_DROP: f32 = 0.15;
const SEA_OUT: f32 = 60_000.0;
/// Drawn widths and lifts for far roads, paths, and rivers.
const FAR_ROAD: f32 = 5.5;
const FAR_PATH: f32 = 3.2;
const WAY_LIFT: f32 = 0.35;
const WAY_PIECE: f32 = 8.0;
const RIVER_PIECE: f32 = 12.0;
const RIVER_MIN_WIDTH: f32 = 7.0;
const RIVER_LIFT: f32 = 0.25;

/// One square of the far landscape, in world metres. The chunk rings follow the viewer
/// vertically too, so their footprint alone cannot tell us whether they draw this surface.
#[derive(Component)]
pub struct FarSquare {
    corner: [f32; 2],
    heights: [f32; 2],
}

impl FarSquare {
    fn new(corner: [f32; 2], positions: &[[f32; 3]]) -> Self {
        let mut heights = [f32::INFINITY, f32::NEG_INFINITY];
        for &[_, y, _] in positions {
            heights = [heights[0].min(y), heights[1].max(y)];
        }
        Self { corner, heights }
    }

    fn covered(&self, (lo, hi): ([f64; 3], [f64; 3])) -> bool {
        let [x, z] = self.corner.map(f64::from);
        let [bottom, top] = self.heights.map(f64::from);
        x >= lo[0] && x + SQUARE as f64 <= hi[0]
            && z >= lo[2] && z + SQUARE as f64 <= hi[2]
            && bottom >= lo[1] && top <= hi[1]
    }
}

/// The sea's plane.
#[derive(Component)]
pub struct FarSea {
    level: f32,
}

/// Atmospheric sky dome kept centered on the camera so fogged horizons match the sky exactly.
#[derive(Component)]
pub struct SkyDome;

/// Cached placement state to skip rewriting hundreds of `FarSquare` transforms when unchanged.
#[derive(Default)]
pub struct FarPlaceCache {
    origin: [f64; 3],
    scale: f64,
    reach: Option<([f64; 3], [f64; 3])>,
}

/// Spawns an unlit atmospheric sky dome whose horizon matches `DistanceFog::color` (`SKY`)
/// through the exact same tonemapping pass, fading smoothly upward into a rich daylight zenith.
pub fn spawn_sky(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let horizon = SKY.to_linear();
    let mid_sky = Color::srgb(0.46, 0.64, 0.86).to_linear();
    let zenith = Color::srgb(0.30, 0.50, 0.78).to_linear();
    let below = horizon;

    let rings: usize = 16;
    let segs: usize = 32;
    let mut positions = Vec::with_capacity((rings + 1) * (segs + 1));
    let mut normals = Vec::with_capacity((rings + 1) * (segs + 1));
    let mut colors = Vec::with_capacity((rings + 1) * (segs + 1));
    let mut indices = Vec::with_capacity(rings * segs * 6);

    for r in 0..=rings {
        // Elevation from -pi/2 (nadir) to +pi/2 (zenith).
        let t = r as f32 / rings as f32;
        let elev = (t - 0.5) * std::f32::consts::PI;
        let y = elev.sin();
        let rad = elev.cos();
        let col = if y <= 0.02 {
            below
        } else {
            let h = ((y - 0.02) / 0.98).clamp(0.0, 1.0);
            let k1 = h.powf(0.55);
            let k2 = h.powf(1.35);
            let lerp = |a: f32, b: f32, u: f32| a + (b - a) * u;
            let mr = lerp(horizon.red, mid_sky.red, k1);
            let mg = lerp(horizon.green, mid_sky.green, k1);
            let mb = lerp(horizon.blue, mid_sky.blue, k1);
            LinearRgba::rgb(lerp(mr, zenith.red, k2), lerp(mg, zenith.green, k2), lerp(mb, zenith.blue, k2))
        };
        for s in 0..=segs {
            let phi = s as f32 / segs as f32 * std::f32::consts::TAU;
            let (x, z) = (rad * phi.cos(), rad * phi.sin());
            positions.push([x, y, z]);
            normals.push([-x, -y, -z]);
            colors.push([col.red, col.green, col.blue, 1.0]);
        }
    }

    for r in 0..rings {
        for s in 0..segs {
            let a = (r * (segs + 1) + s) as u32;
            let b = a + 1;
            let c = a + (segs + 1) as u32;
            let d = c + 1;
            // Inward-facing winding (viewed from inside the sphere).
            indices.extend([a, b, c, b, d, c]);
        }
    }

    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices));
    let mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        fog_enabled: false,
        ..default()
    });
    commands.spawn((
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(mat),
        Transform::from_scale(Vec3::splat(250_000.0)),
        Visibility::Visible,
        bevy::light::NotShadowCaster,
        bevy::light::NotShadowReceiver,
        SkyDome,
    ));
}

/// Evaluates the bilinearly interpolated height of a square's terrain grid at local `(lx, lz)`,
/// so roads, paths, and rivers always clear the exact rendered triangles (never dipping under
/// hills and breaking into dashes).
fn grid_height(heights: &[f32], across: usize, lx: f32, lz: f32) -> f32 {
    let max_i = (across - 1) as f32;
    let fx = (lx / STEP).clamp(0.0, max_i);
    let fz = (lz / STEP).clamp(0.0, max_i);
    let ix = (fx.floor() as usize).min(across - 2);
    let iz = (fz.floor() as usize).min(across - 2);
    let tx = fx - ix as f32;
    let tz = fz - iz as f32;
    let h00 = heights[iz * across + ix];
    let h10 = heights[iz * across + ix + 1];
    let h01 = heights[(iz + 1) * across + ix];
    let h11 = heights[(iz + 1) * across + ix + 1];
    // Match triangle split `(k, down, right)` & `(right, down, down+1)` (diagonal from right to down).
    if tx + tz <= 1.0 {
        h00 + (h10 - h00) * tx + (h01 - h00) * tz
    } else {
        h11 + (h01 - h11) * (1.0 - tx) + (h10 - h11) * (1.0 - tz)
    }
}

/// Water far off, drawn with the chunks' own material, so where the two meet neither the water nor
/// the sky in it changes.
fn water(positions: Vec<[f32; 3]>, normals: Vec<[f32; 3]>, indices: Vec<u32>) -> Mesh {
    let n = positions.len();
    let [r, g, b] = colour(Material::Water);
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[r, g, b, 1.0]; n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![properties(Material::Water); n])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[Material::Water as u8 as f32, STEP]; n])
        .with_inserted_indices(Indices::U32(indices))
}

/// Makes the far landscape's squares (terrain + smooth lake sheets + rivers + roads/paths) and
/// the sea plane, once.
pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>, water_mat: Handle<SurfaceMaterial>, land: &Landscape) {
    let terrain_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: 0.90,
        reflectance: 0.25,
        ..default()
    });
    let (lo, hi) = land.extent();
    let n = ((hi - lo) / SQUARE).ceil().max(1.0) as i32;
    let across = (SQUARE / STEP) as usize + 1;

    for j in 0..n {
        for i in 0..n {
            let corner = [lo + i as f32 * SQUARE, lo + j as f32 * SQUARE];
            let mut positions = Vec::with_capacity(across * across);
            let mut normals = Vec::with_capacity(across * across);
            let mut colours = Vec::with_capacity(across * across);
            let mut grid_h = Vec::with_capacity(across * across);

            // Track lakes overlapping this square so we draw smooth water planes that intersect
            // the terrain slope cleanly (no blocky 16 m staircase lake pixels!).
            let mut sq_lakes: HashSet<usize> = HashSet::new();
            let mut lake_water_y: Vec<Option<f32>> = vec![None; across * across];

            for b in 0..across {
                for a in 0..across {
                    let (x, z) = (corner[0] + a as f32 * STEP, corner[1] + b as f32 * STEP);
                    let h = land.height(x, z);
                    let hx = land.height(x + 2.0, z) - land.height(x - 2.0, z);
                    let hz = land.height(x, z + 2.0) - land.height(x, z - 2.0);
                    grid_h.push(h);
                    positions.push([a as f32 * STEP, h - DROP, b as f32 * STEP]);
                    normals.push(Vec3::new(-hx, 4.0, -hz).normalize().to_array());

                    // Underwater bed gets sand colour so the shoreline transitions cleanly into the
                    // intersecting flat lake water plane without staircase blue pixels on land.
                    let mut cover = land.cover(x, z);
                    if let Some((lake_idx, level, within)) = land.lake_at(x, z) {
                        if within > LAKE_EDGE * 0.25 {
                            sq_lakes.insert(lake_idx);
                            lake_water_y[b * across + a] = Some(level);
                        }
                        if cover == Material::Water {
                            cover = Material::Sand;
                        }
                    }
                    let [r, g, b_col] = colour(cover);
                    colours.push([r, g, b_col, 1.0]);
                }
            }

            let mut indices = Vec::with_capacity((across - 1) * (across - 1) * 6);
            for b in 0..across - 1 {
                for a in 0..across - 1 {
                    let k = (b * across + a) as u32;
                    let (right, down) = (k + 1, k + across as u32);
                    indices.extend([k, down, right, right, down, down + 1]);
                }
            }

            // Roads and paths: sample actual terrain grid height + normal at every piece so they
            // hug hills continuously without ever dipping below triangles and dashing.
            for w in &land.ways {
                let (half, kind) = (0.5 * if w.kind == WayKind::Road { FAR_ROAD } else { FAR_PATH }, w.kind);
                let [r, g, b_col] = colour(kind.material());
                for st in w.points.windows(2) {
                    let (a, e) = (st[0], st[1]);
                    let mid = [(a[0] + e[0]) * 0.5, (a[1] + e[1]) * 0.5];
                    if mid[0] < corner[0] || mid[0] >= corner[0] + SQUARE || mid[1] < corner[1] || mid[1] >= corner[1] + SQUARE {
                        continue;
                    }
                    let (dx, dz) = (e[0] - a[0], e[1] - a[1]);
                    let len = (dx * dx + dz * dz).sqrt();
                    if len < 1e-3 {
                        continue;
                    }
                    let (nx, nz) = (-dz / len * half, dx / len * half);
                    let pieces = (len / WAY_PIECE).ceil().max(1.0) as usize;
                    for k in 0..pieces {
                        let base = positions.len() as u32;
                        for t in [k as f32 / pieces as f32, (k + 1) as f32 / pieces as f32] {
                            let (x, z) = (a[0] + dx * t, a[1] + dz * t);
                            let h_way = a[2] + (e[2] - a[2]) * t;
                            let hx = land.height(x + 2.0, z) - land.height(x - 2.0, z);
                            let hz = land.height(x, z + 2.0) - land.height(x, z - 2.0);
                            let norm = Vec3::new(-hx, 4.0, -hz).normalize().to_array();
                            for side in [-1.0, 1.0] {
                                let (sx, sz) = (x + nx * side, z + nz * side);
                                let (lx, lz) = (sx - corner[0], sz - corner[1]);
                                let gh = grid_height(&grid_h, across, lx, lz);
                                let y = h_way.max(gh) - DROP + WAY_LIFT;
                                positions.push([lx, y, lz]);
                                normals.push(norm);
                                colours.push([r, g, b_col, 1.0]);
                            }
                        }
                        indices.extend([base, base + 1, base + 2, base + 2, base + 1, base + 3]);
                    }
                }
            }

            let terrain = FarSquare::new(corner, &positions);
            let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
                .with_inserted_indices(Indices::U32(indices));
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(terrain_mat.clone()),
                Transform::default(),
                Visibility::Hidden,
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
                terrain,
            ));

            // Water mesh for this square: smooth intersecting lake planes + continuous rivers.
            let mut w_pos: Vec<[f32; 3]> = Vec::new();
            let mut w_nrm: Vec<[f32; 3]> = Vec::new();
            let mut w_idx: Vec<u32> = Vec::new();

            // Smooth flat lake water planes: emit a quad for every grid cell where at least one
            // corner is in or adjacent to a lake basin below lake level. The GPU Z-buffer clips
            // the flat sheet cleanly against the sloping terrain, producing smooth curved shores!
            if !sq_lakes.is_empty() {
                for b in 0..across - 1 {
                    for a in 0..across - 1 {
                        let c00 = b * across + a;
                        let c10 = c00 + 1;
                        let c01 = c00 + across;
                        let c11 = c01 + 1;
                        let level = lake_water_y[c00]
                            .or(lake_water_y[c10])
                            .or(lake_water_y[c01])
                            .or(lake_water_y[c11]);
                        let Some(level) = level else { continue };
                        let min_bed = grid_h[c00].min(grid_h[c10]).min(grid_h[c01]).min(grid_h[c11]);
                        if min_bed >= level + 0.1 {
                            continue;
                        }
                        let y = level - DROP + 0.02;
                        let (x0, z0) = (a as f32 * STEP, b as f32 * STEP);
                        let (x1, z1) = (x0 + STEP, z0 + STEP);
                        let base = w_pos.len() as u32;
                        w_pos.extend([[x0, y, z0], [x1, y, z0], [x0, y, z1], [x1, y, z1]]);
                        w_nrm.extend([[0.0, 1.0, 0.0]; 4]);
                        w_idx.extend([base, base + 2, base + 1, base + 1, base + 2, base + 3]);
                    }
                }
            }

            // Rivers: continuous water ribbons following `land.courses` across far terrain!
            for c in &land.courses {
                let half = 0.5 * (c.width * 1.15).max(RIVER_MIN_WIDTH);
                for st in c.points.windows(2) {
                    let (a, e) = (st[0], st[1]);
                    let mid = [(a[0] + e[0]) * 0.5, (a[1] + e[1]) * 0.5];
                    if mid[0] < corner[0] || mid[0] >= corner[0] + SQUARE || mid[1] < corner[1] || mid[1] >= corner[1] + SQUARE {
                        continue;
                    }
                    let (dx, dz) = (e[0] - a[0], e[1] - a[1]);
                    let len = (dx * dx + dz * dz).sqrt();
                    if len < 1e-3 {
                        continue;
                    }
                    let (nx, nz) = (-dz / len * half, dx / len * half);
                    let pieces = (len / RIVER_PIECE).ceil().max(1.0) as usize;
                    for k in 0..pieces {
                        let base = w_pos.len() as u32;
                        for t in [k as f32 / pieces as f32, (k + 1) as f32 / pieces as f32] {
                            let (x, z) = (a[0] + dx * t, a[1] + dz * t);
                            let r_lvl = a[2] + (e[2] - a[2]) * t;
                            // Keep river visible over the coarse far grid without floating high above banks.
                            let c_gh = grid_height(&grid_h, across, x - corner[0], z - corner[1]);
                            let y = r_lvl.max(c_gh - 0.15) - DROP + RIVER_LIFT;
                            for side in [-1.0, 1.0] {
                                let (sx, sz) = (x + nx * side, z + nz * side);
                                w_pos.push([sx - corner[0], y, sz - corner[1]]);
                                w_nrm.push([0.0, 1.0, 0.0]);
                            }
                        }
                        w_idx.extend([base, base + 1, base + 2, base + 2, base + 1, base + 3]);
                    }
                }
            }

            if !w_idx.is_empty() {
                commands.spawn((
                    FarSquare::new(corner, &w_pos),
                    Mesh3d(meshes.add(water(w_pos, w_nrm, w_idx))),
                    MeshMaterial3d(water_mat.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                    bevy::light::NotShadowCaster,
                    bevy::light::NotShadowReceiver,
                ));
            }
        }
    }

    let corners = vec![[-1.0, 0.0, -1.0], [-1.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, -1.0]];
    let plane = water(corners, vec![[0.0, 1.0, 0.0]; 4], vec![0, 1, 2, 0, 2, 3]);
    commands.spawn((
        Mesh3d(meshes.add(plane)),
        MeshMaterial3d(water_mat),
        Transform::default(),
        Visibility::Visible,
        bevy::light::NotShadowCaster,
        bevy::light::NotShadowReceiver,
        FarSea { level: land.sea },
    ));
}

/// Places the far landscape, sea plane, and sky dome about what the world is drawn about, at the
/// viewer's scale; hides the squares the rings' chunks wholly cover.
#[allow(clippy::type_complexity)]
pub fn place(
    chunks: Res<Chunks>,
    player: Res<Player>,
    mut cache: Local<FarPlaceCache>,
    mut squares: Query<(&FarSquare, &mut Transform, &mut Visibility), (Without<FarSea>, Without<SkyDome>)>,
    mut sea: Query<(&FarSea, &mut Transform), (Without<FarSquare>, Without<SkyDome>)>,
    mut sky: Query<&mut Transform, (With<SkyDome>, Without<FarSquare>, Without<FarSea>)>,
) {
    let (origin, scale) = (player.origin, player.origin_scale);
    if scale <= 0.0 {
        return;
    }
    // Keep the sky dome centered on the rendered camera and well inside the far clip plane.
    let cam_pos = player.eye_drawn() + Vec3::Y * player.lift - player.looking() * player.back;
    let sky_radius = 250_000.0 * (scale as f32).max(1.0);
    for mut tf in &mut sky {
        tf.translation = cam_pos;
        tf.scale = Vec3::splat(sky_radius);
    }

    let reach = chunks.reach();
    if origin == cache.origin && scale == cache.scale && reach == cache.reach {
        return;
    }
    cache.origin = origin;
    cache.scale = scale;
    cache.reach = reach;

    for (square, mut transform, mut visibility) in &mut squares {
        let [x0, z0] = square.corner.map(|c| c as f64);
        let covered = reach.is_some_and(|bounds| square.covered(bounds));
        visibility.set_if_neq(if covered { Visibility::Hidden } else { Visibility::Visible });
        if !covered {
            transform.translation = Vec3::new(((x0 - origin[0]) * scale) as f32, ((0.0 - origin[1]) * scale) as f32, ((z0 - origin[2]) * scale) as f32);
            transform.scale = Vec3::splat(scale as f32);
        }
    }
    // Cap sea drop in renderer units so at tiny scale (`scale = 100`) the far sea doesn't plunge
    // 15-30 player heights below the shore, and keep sea radius inside the sky dome / far plane.
    let sea_drop = (SEA_DROP as f64).min(1.5 / scale);
    let sea_radius = (SEA_OUT as f64 * scale).min((sky_radius * 0.92) as f64) as f32;
    for (s, mut transform) in &mut sea {
        transform.translation = Vec3::new(cam_pos.x, ((s.level as f64 - sea_drop - origin[1]) * scale) as f32, cam_pos.z);
        transform.scale = Vec3::new(sea_radius, 1.0, sea_radius);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plateau_engine::rings::Rings;

    #[test]
    fn flying_above_the_land_keeps_the_far_surface_below_the_rings() {
        let tiles = (-32..32).flat_map(|x| (-32..32).map(move |z| [x, z])).collect();
        let mut rings = Rings::with_tiles(tiles);
        let mut at_height = |y| {
            rings.wanted([32.0, y, 32.0], 1.7);
            rings.reach().unwrap()
        };
        let land = FarSquare::new([0.0, 0.0], &[[0.0, 30.0, 0.0], [SQUARE, -12.0, SQUARE]]);
        let lake = FarSquare::new([0.0, 0.0], &[[0.0, 10.0, 0.0]]);

        assert!(land.covered(at_height(2.0)));
        let partial = at_height(400.0);
        assert!(!land.covered(partial));
        assert!(lake.covered(partial));
        let high = at_height(850.0);
        assert!(!land.covered(high));
        assert!(!lake.covered(high));
        assert!(land.covered(at_height(2.0)));
    }
}
