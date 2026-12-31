//! What burns, burning: tongues of flame over it and the light they give. The fire is the engine's
//! (`World::fires`): this only shows it, each by how much of it is left to burn.
use bevy::prelude::*;
use plateau_engine::live::World;

use crate::beside::drawn_at;
use crate::{DRAWN_AS, Live, Player};

/// How far off a fire is still shown, in its viewer's heights, and how many at once, the nearest.
const SEEN: f64 = 40.0;
const FIRES: usize = 16;
/// The most tongues over one thing.
const TONGUES: usize = 7;

/// One tongue: where it stands in the world and how high and wide it is now (m).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tongue {
    pub foot: [f64; 3],
    pub high: f32,
    pub wide: f32,
}

#[derive(Component)]
pub struct Flame;

/// The tongues over a thing that fills the box from `lo` to `hi`, of which `left` (0 to 1) is still to
/// burn, `at` seconds in: along its longer side, each flickering by itself.
fn tongues(id: u32, (lo, hi): ([f32; 3], [f32; 3]), left: f32, at: f64) -> Vec<Tongue> {
    let size = [0, 1, 2].map(|k| (hi[k] - lo[k]).max(0.01));
    let (along, across) = if size[0] >= size[2] { (0, 2) } else { (2, 0) };
    // A fire is about as high as what burns is thick, twice over, and lower as it burns down.
    let thick = size[across].min(size[1]);
    let high = (2.2 * thick).clamp(0.02, 1.6) * (0.35 + 0.65 * left.clamp(0.0, 1.0));
    let many = ((size[along] / (0.7 * thick)).ceil() as usize).clamp(1, TONGUES);
    (0..many)
        .map(|i| {
            let mine = id as f64 * 1.7 + i as f64 * 2.4;
            let flicker = 0.85 + 0.25 * (3.0 * mine).sin() + 0.16 * (at * 9.0 + mine).sin() + 0.1 * (at * 14.3 + 2.0 * mine).sin();
            let mut foot = [0, 1, 2].map(|k| f64::from(0.5 * (lo[k] + hi[k])));
            foot[along] = f64::from(lo[along] + size[along] * (i as f32 + 0.5) / many as f32);
            foot[1] = f64::from(lo[1] + 0.7 * size[1]);
            Tongue { foot, high: high * flicker as f32, wide: 0.55 * high }
        })
        .collect()
}

/// Every tongue to be shown to one at `eye`, `size` tall, by the fire it is of.
fn burning(world: &World, eye: [f64; 3], size: f32, at: f64) -> Vec<Vec<Tongue>> {
    let mut near: Vec<(f64, u32, f32, _)> = world.fires().filter_map(|id| {
        let b = world.world_box(id)?;
        let far = (0..3).map(|k| (f64::from(0.5 * (b.0[k] + b.1[k])) - eye[k]).powi(2)).sum::<f64>().sqrt();
        (far < SEEN * f64::from(size.max(0.5))).then_some((far, id, world.burning(id)?, b))
    }).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.into_iter().take(FIRES).map(|(_, id, left, b)| tongues(id, b, left, at)).collect()
}

/// What they are drawn with: the outer flame and the inner.
#[derive(Default)]
pub struct Drawn {
    paint: Option<(Handle<Mesh>, [Handle<StandardMaterial>; 2])>,
    tongues: Vec<Entity>,
    lights: Vec<Entity>,
}

/// A tongue a metre high and wide: round near its foot, drawn out to a tip that leans over.
fn tongue() -> Mesh {
    let mut mesh = Sphere::new(0.5).mesh().uv(14, 16);
    let mut colors = Vec::new();
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(points)) = mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
        for p in points {
            let up = (p[1] + 0.5).clamp(0.0, 1.0);
            let round = (p[0] * p[0] + p[2] * p[2]).sqrt().max(1e-6);
            let wide = 1.15 * up.sqrt() * (1.0 - up).powf(1.25);
            // Bright at its foot, and red and gone at its tip.
            colors.push([1.0, 1.0 - 0.45 * up, 1.0 - 0.7 * up, (1.0 - up).powf(0.7)]);
            *p = [p[0] / round * wide + 0.12 * up * up, up, p[2] / round * wide];
        }
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh
}

/// Draws every fire there is, and no other.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn show(
    mut commands: Commands,
    world: NonSend<Live>,
    player: Res<Player>,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut drawn: Local<Drawn>,
    mut flames: Query<&mut Transform, (With<Flame>, Without<PointLight>)>,
    mut lights: Query<(&mut Transform, &mut PointLight), With<Flame>>,
) {
    let size = player.body.size;
    let fires = burning(&world.0, player.body.eye(), size, time.elapsed_secs_f64());
    let Drawn { paint, tongues: there, lights: lit } = &mut *drawn;
    let count: usize = fires.iter().map(Vec::len).sum();
    there.drain(count.min(there.len())..).chain(lit.drain(fires.len().min(lit.len())..)).for_each(|e| commands.entity(e).despawn());
    if fires.is_empty() {
        return;
    }
    let (shape, [outer, inner]) = paint.get_or_insert_with(|| {
        let mut of = |r: f32, g: f32, b: f32, a: f32| materials.add(StandardMaterial { base_color: LinearRgba::new(r, g, b, a).into(), alpha_mode: AlphaMode::Blend, unlit: true, cull_mode: None, ..default() });
        (meshes.add(tongue()), [of(1.6, 0.42, 0.05, 0.85), of(2.6, 1.5, 0.35, 1.0)])
    }).clone();
    let scale = DRAWN_AS / size;
    for (i, t) in fires.iter().flatten().enumerate() {
        let placed = Transform { translation: drawn_at(&player, t.foot), scale: Vec3::new(t.wide, t.high, t.wide) * scale, rotation: Quat::from_rotation_y(2.4 * i as f32) };
        match there.get(i) {
            Some(&e) => {
                if let Ok(mut now) = flames.get_mut(e) {
                    *now = placed;
                }
            }
            None => there.push(commands.spawn((Flame, placed, Visibility::Visible, Mesh3d(shape.clone()), MeshMaterial3d(outer.clone()), bevy::light::NotShadowCaster)).with_children(|r| {
                r.spawn((Mesh3d(shape.clone()), MeshMaterial3d(inner.clone()), Transform::from_scale(Vec3::new(0.5, 0.62, 0.5)), bevy::light::NotShadowCaster));
            }).id()),
        }
    }
    for (i, of) in fires.iter().enumerate() {
        let middle = &of[of.len() / 2];
        // As a lamp of the world's own is (`scene::LAMPS`), by how high it burns.
        let light = crate::scene::light_components(
            &plateau_engine::Light { id: 0, pos: [0.0; 3], color: [1.0, 0.55, 0.2], intensity: 900.0 * middle.high, radius: 3.0 + 5.0 * middle.high },
            [0.0; 3], f64::from(scale),
        ).0;
        let at = [middle.foot[0], middle.foot[1] + f64::from(middle.high), middle.foot[2]];
        let placed = Transform::from_translation(drawn_at(&player, at));
        match lit.get(i) {
            Some(&e) => {
                if let Ok((mut now, mut was)) = lights.get_mut(e) {
                    (*now, *was) = (placed, light);
                }
            }
            None => lit.push(commands.spawn((Flame, placed, light)).id()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flames_stand_along_what_burns_and_sink_as_it_burns_down() {
        let log = ([0.0, 0.0, 0.0], [2.0, 0.3, 0.3]);
        let high = tongues(7, log, 1.0, 0.0);
        assert_eq!(high.len(), TONGUES);
        assert!(high.windows(2).all(|w| w[0].foot[0] < w[1].foot[0]));
        assert!(high.iter().all(|t| t.foot[1] < 0.3 && t.foot[1] + f64::from(t.high) > 0.3 && t.high < 1.0));
        let low = tongues(7, log, 0.0, 0.0);
        assert!(low.iter().zip(&high).all(|(l, h)| l.high < 0.5 * h.high));
        assert_eq!(tongues(7, ([0.0; 3], [0.1, 0.1, 0.1]), 1.0, 0.0).len(), 2);
    }
}
