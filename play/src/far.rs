//! The landscape drawn far off (WORLD_PLAN.md, phase T): past what the rings of chunks draw (about
//! 700 m about the viewer), the landscape's own heights (`plateau_engine::landscape`), as squares
//! of a coarse mesh, coloured as tiles cover it, out to its edge, its lakes flat at their levels,
//! its paths and roads strips a little above it; and the sea, a plane to the horizon. A square wholly within the rings' reach is hidden; one partly within it is drawn a
//! little lower than the landscape (`DROP`), so the ground the chunks draw stands over it, and
//! only past them is it seen.

use bevy::prelude::*;
use plateau_engine::landscape::{LAKE_EDGE, Landscape, WayKind};
use plateau_engine::picture::colour;

use crate::Player;
use crate::chunks::Chunks;

/// How wide each square is, and how far apart its heights, in metres.
const SQUARE: f32 = 256.0;
const STEP: f32 = 16.0;
/// How far below the landscape it is drawn, so the chunks' ground stands over it where both are.
const DROP: f32 = 2.5;
/// How far the sea is drawn out, every way, and how far below its level (under the chunks' water).
const SEA_OUT: f32 = 60_000.0;
const SEA_DROP: f32 = 0.3;
/// How wide a road and a path are drawn far off (wider than they are, to be seen from afar), how
/// far above the coarse ground, and how long each piece of them.
const FAR_ROAD: f32 = 5.0;
const FAR_PATH: f32 = 3.0;
const WAY_LIFT: f32 = 0.6;
const WAY_PIECE: f32 = 8.0;

/// One square of the far landscape: its corner in the world.
#[derive(Component)]
pub struct FarSquare {
    corner: [f32; 2],
}

/// The sea's plane.
#[derive(Component)]
pub struct FarSea {
    level: f32,
}

/// Makes the far landscape's squares and the sea, once.
pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>, land: &Landscape) {
    let material = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.95, reflectance: 0.2, ..default() });
    let (lo, hi) = land.extent();
    let n = ((hi - lo) / SQUARE).round() as i32;
    let across = (SQUARE / STEP) as usize + 1;
    for j in 0..n {
        for i in 0..n {
            let corner = [lo + i as f32 * SQUARE, lo + j as f32 * SQUARE];
            let mut positions = Vec::with_capacity(across * across);
            let mut normals = Vec::with_capacity(across * across);
            let mut colours = Vec::with_capacity(across * across);
            for b in 0..across {
                for a in 0..across {
                    let (x, z) = (corner[0] + a as f32 * STEP, corner[1] + b as f32 * STEP);
                    let h = land.height(x, z);
                    let (mut hx, mut hz) = (land.height(x + 2.0, z) - land.height(x - 2.0, z), land.height(x, z + 2.0) - land.height(x, z - 2.0));
                    // A lake's water, flat at its level over its bed.
                    let h = match land.lake_at(x, z) {
                        Some((_, level, within)) if within > LAKE_EDGE && h < level => {
                            (hx, hz) = (0.0, 0.0);
                            level
                        }
                        _ => h,
                    };
                    positions.push([a as f32 * STEP, h - DROP, b as f32 * STEP]);
                    normals.push(Vec3::new(-hx, 4.0, -hz).normalize().to_array());
                    let [r, g, b] = colour(land.cover(x, z));
                    colours.push([r, g, b, 1.0]);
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
            // Its ways: each stretch whose middle is in the square, in pieces, a strip across it.
            for w in &land.ways {
                let (half, kind) = (0.5 * if w.kind == WayKind::Road { FAR_ROAD } else { FAR_PATH }, w.kind);
                let [r, g, b] = colour(kind.material());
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
                            let y = a[2] + (e[2] - a[2]) * t - DROP + WAY_LIFT;
                            for side in [-1.0, 1.0] {
                                positions.push([x + nx * side - corner[0], y, z + nz * side - corner[1]]);
                                normals.push([0.0, 1.0, 0.0]);
                                colours.push([r, g, b, 1.0]);
                            }
                        }
                        indices.extend([base, base + 1, base + 2, base + 2, base + 1, base + 3]);
                    }
                }
            }
            let mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD)
                .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
                .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colours)
                .with_inserted_indices(bevy::mesh::Indices::U32(indices));
            commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                Transform::default(),
                Visibility::Hidden,
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
                FarSquare { corner },
            ));
        }
    }
    let [r, g, b] = colour(plateau_engine::Material::Water);
    let sea = materials.add(StandardMaterial { base_color: Color::linear_rgb(r, g, b), perceptual_roughness: 0.08, reflectance: 0.5, ..default() });
    let plane = Mesh::from(Plane3d::new(Vec3::Y, Vec2::splat(SEA_OUT)));
    commands.spawn((Mesh3d(meshes.add(plane)), MeshMaterial3d(sea), Transform::default(), Visibility::Visible, bevy::light::NotShadowCaster, FarSea { level: land.sea - SEA_DROP }));
}

/// Places the far landscape about what the world is drawn about, at the viewer's scale; hides the
/// squares the rings' chunks wholly cover.
pub fn place(chunks: Res<Chunks>, player: Res<Player>, mut squares: Query<(&FarSquare, &mut Transform, &mut Visibility), Without<FarSea>>, mut sea: Query<(&FarSea, &mut Transform), Without<FarSquare>>) {
    let (origin, scale) = (player.origin, player.origin_scale);
    if scale <= 0.0 {
        return;
    }
    let reach = chunks.reach();
    for (square, mut transform, mut visibility) in &mut squares {
        let [x0, z0] = square.corner.map(|c| c as f64);
        let (x1, z1) = (x0 + SQUARE as f64, z0 + SQUARE as f64);
        let covered = reach.is_some_and(|(lo, hi)| x0 >= lo[0] && x1 <= hi[0] && z0 >= lo[2] && z1 <= hi[2]);
        visibility.set_if_neq(if covered { Visibility::Hidden } else { Visibility::Visible });
        if !covered {
            transform.translation = Vec3::new(((x0 - origin[0]) * scale) as f32, ((0.0 - origin[1]) * scale) as f32, ((z0 - origin[2]) * scale) as f32);
            transform.scale = Vec3::splat(scale as f32);
        }
    }
    for (s, mut transform) in &mut sea {
        // About the viewer, so it reaches the horizon every way.
        transform.translation = Vec3::new(0.0, ((s.level as f64 - origin[1]) * scale) as f32, 0.0);
        transform.scale = Vec3::splat(scale as f32);
    }
}
