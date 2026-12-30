//! Boxes drawn in the world.
//!
//! How far what grows may ever reach (ISLAND_PLAN.md, I4: "Preview the enforced bounds"): of the element
//! about to be planted (`P`), where it is aimed, before it is planted; and of everything set out in a
//! trial (`trial`). It is the room the engine holds it to (`plateau_engine::live::room`), whatever its
//! module asks for later. What limits it is told in the corner. A room reserves nothing: what stands in
//! it when the thing would grow there stops it.
//!
//! And what a design digs, puts down and sets down where it is shown (`build`), and the frame about
//! another version of a thing that is only looked at (`refine`).
use bevy::prelude::*;
use plateau_engine::live::World;
use plateau_engine::live::room::Room;

use crate::beside::{drawn_at, edges_of};
use crate::build::Build;
use crate::place::PlaceMode;
use crate::refine::Refine;
use crate::trial::Trial;
use crate::{DRAWN_AS, Live, Player};

/// A box to be drawn: its middle in the world, its half-size, and how it looks.
pub type Boxed = ([f64; 3], Vec3, Tint);

/// The colour of a box, and how much of it is seen within.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub color: [f32; 3],
    pub fill: f32,
}

/// How far something may grow.
const ROOM: Tint = Tint { color: [0.98, 0.80, 0.30], fill: 0.07 };

#[derive(Component)]
pub struct DrawnBox;

/// The boxes drawn, each as it was made, and what they are drawn with: edges and within.
#[derive(Default)]
pub struct Drawn {
    boxes: Vec<(Vec3, Tint, Entity)>,
    paints: Vec<(Tint, [Handle<StandardMaterial>; 2])>,
}

/// How far what is about to be planted may grow, in words, if it grows.
pub fn told(world: &World, place: &PlaceMode, size: f32) -> Option<String> {
    let (el, tf) = place.aimed(size).filter(|_| place.active)?;
    world.bounds_if_planted(el, tf).map(|b| format!("{} {}", el.name, b.told()))
}

/// The rooms to be drawn.
fn rooms(world: &World, place: &PlaceMode, trial: Option<&Trial>, size: f32) -> Vec<Boxed> {
    let about = |pos: [f32; 3], [lo, hi]: Room| {
        let middle = [0, 1, 2].map(|k| f64::from(pos[k]) + 0.5 * f64::from(lo[k] + hi[k]));
        (middle, Vec3::from_array([0, 1, 2].map(|k| 0.5 * (hi[k] - lo[k]))), ROOM)
    };
    let aimed = place.aimed(size).filter(|_| place.active).and_then(|(el, tf)| Some(about(tf.pos, world.bounds_if_planted(el, tf)?.room)));
    let tried = trial.into_iter().flat_map(Trial::ids).filter_map(|id| Some(about(world.find(id)?.pos, world.bounds(id)?.room)));
    aimed.into_iter().chain(tried).collect()
}

/// Draws every box there is to be drawn, and no other.
#[allow(clippy::too_many_arguments)]
pub fn show(
    mut commands: Commands,
    world: NonSend<Live>,
    player: Res<Player>,
    place: Res<PlaceMode>,
    build: Res<Build>,
    refine: Res<Refine>,
    trial: Option<Res<Trial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut drawn: Local<Drawn>,
    mut boxes: Query<&mut Transform, With<DrawnBox>>,
) {
    let size = player.body.size;
    let mut wanted = rooms(&world.0, &place, trial.as_deref(), size);
    wanted.extend(build.boxes(&world.0));
    wanted.extend(refine.frame());
    let Drawn { boxes: there, paints } = &mut *drawn;
    for (_, _, e) in there.drain(wanted.len().min(there.len())..) {
        commands.entity(e).despawn();
    }
    for (i, (middle, half, tint)) in wanted.into_iter().enumerate() {
        let placed = Transform { translation: drawn_at(&player, middle), scale: Vec3::splat(DRAWN_AS / size), ..default() };
        if let Some((was, of, e)) = there.get(i)
            && *of == tint
            && was.abs_diff_eq(half, 1e-4 * half.max_element())
        {
            if let Ok(mut t) = boxes.get_mut(*e) {
                *t = placed;
            }
            continue;
        }
        let [edge, fill] = match paints.iter().find(|(of, _)| *of == tint) {
            Some((_, paint)) => paint.clone(),
            None => {
                let [r, g, b] = tint.color;
                let paint = [0.85, tint.fill].map(|alpha| {
                    materials.add(StandardMaterial { base_color: Color::srgba(r, g, b, alpha), alpha_mode: AlphaMode::Blend, unlit: true, double_sided: true, cull_mode: None, ..default() })
                });
                paints.push((tint, paint.clone()));
                paint
            }
        };
        let e = commands
            .spawn((DrawnBox, placed, Visibility::Visible))
            .with_children(|r| {
                r.spawn((Mesh3d(meshes.add(edges_of(half, 0.006 * half.max_element()))), MeshMaterial3d(edge), bevy::light::NotShadowCaster));
                r.spawn((Mesh3d(meshes.add(Cuboid::from_size(2.0 * half))), MeshMaterial3d(fill), bevy::light::NotShadowCaster));
            })
            .id();
        match there.get_mut(i) {
            Some(old) => {
                commands.entity(old.2).despawn();
                *old = (half, tint, e);
            }
            None => there.push((half, tint, e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plateau_engine::edit::{SavedTile, WorldSave};
    use plateau_engine::live::{Action, Actor};
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::{Limits, SIZES};
    use std::path::Path;

    #[test]
    fn what_grows_is_shown_its_room_where_it_is_aimed_and_nothing_else_is() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut save = WorldSave::new("Bounds", 1, vec![]);
        save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 1 });
        save.rules.growth_room = Some(300);
        let mut world = World::open(save, None, here, Limits::default(), ModuleCheck::Strict, SIZES[1].1).unwrap().0;
        let mut place = PlaceMode::new(Vec::new(), &mut world);
        let size = SIZES[1].1;
        let aim_at = |place: &mut PlaceMode, module: &str| {
            while !place.current().unwrap().module.ends_with(module) {
                place.next_element();
            }
            place.active = true;
            place.aim = Some(([20.0, 0.1, 24.0], [0.0, 1.0, 0.0]));
        };
        aim_at(&mut place, "growing-oak.wasm");
        let rooms = rooms(&world, &place, None, size);
        let [(middle, half, ROOM)] = rooms[..] else { panic!("{rooms:?}") };
        assert!((middle[1] - (0.1 + 1.4)).abs() < 1e-6 && (half.y - 1.6).abs() < 1e-6, "{middle:?} {half:?}");
        assert_eq!(told(&world, &place, size).unwrap(), "Growing oak may grow to 3 m tall (as far as this world lets a thing grow), 1.56 m out (the size its author gave it) and 0.2 m deep (the size its author gave it)");
        // One too large at the size asked for to be planted anywhere is offered at one it can be (G62).
        aim_at(&mut place, "spreading-oak.wasm");
        assert_eq!(place.placement_scale(size), 1.0);
        place.ask_most(&world);
        let (el, tf) = place.aimed(size).map(|(e, tf)| (e.clone(), tf)).unwrap();
        assert!(place.is_most(size) && (0.4..0.6).contains(&tf.scale), "{}", tf.scale);
        let plant = |world: &mut World, scale: f32| {
            let mut body = plateau_engine::body::Body::of_size(size);
            body.feet = [30.0, 0.0, 24.0];
            let plant = Action::Place { module: el.module.clone(), pos: tf.pos, yaw: place.yaw, rot: None, scale, fitted: false, opening: None, seed: None, params: vec![] };
            world.apply(Actor { id: "ann", body: &mut body }, plant)
        };
        assert!(!plant(&mut world, 1.01 * tf.scale).is_done());
        let planted = plant(&mut world, tf.scale);
        assert!(planted.is_done(), "{planted:?}");
        place.adjust_scale(0.9, size);
        assert!((place.placement_scale(size) - 0.9 * tf.scale).abs() < 1e-4, "smaller goes on from what is shown");
        aim_at(&mut place, "lantern.wasm");
        assert_eq!(place.placement_scale(size), 1.0, "each at its own size, whatever the one before was given (G88)");
        place.adjust_scale(100.0, size);
        assert_eq!(place.placement_scale(size), 4.0, "what does not grow is as large as asked for");
        assert!(super::rooms(&world, &place, None, size).is_empty() && told(&world, &place, size).is_none());
        aim_at(&mut place, "growing-oak.wasm");
        place.active = false;
        assert!(super::rooms(&world, &place, None, size).is_empty());
    }
}
