//! Posts where a tile does not meet the landscape (WORLD_PLAN.md, phase T;
//! `World::broken_joins`): a post on the tile's surface at each place along its edge where the law
//! finds it breaks (a step in the ground, water the landscape has not, a river not carried, a cover
//! not the landscape's), so a join is seen where it is, not only read of in the HUD. Red for a tile
//! made on the landscape; amber for one made before it (the garden), which is blended with its
//! neighbours.
//!
//! Drawn as the flags are (`flags.rs`): the same size on the screen whatever the player's size. Shown
//! from the start (on a tour too), and hidden or shown with the flags (M).

use bevy::prelude::*;
use plateau_engine::live::TileJoins;

use crate::{DRAWN_AS, Player};

/// How tall a post is drawn, in the renderer's units.
const TALL: f32 = 1.2;

/// A post: where its foot stands, in the area's metres.
#[derive(Component)]
pub struct JoinPost {
    foot: [f64; 3],
}

/// A post for each place each tile's joins break.
pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>, joins: &[TileJoins]) {
    let pole = meshes.add(Cylinder::new(0.035, TALL));
    let glowing = |r: f32, g: f32, b: f32| StandardMaterial {
        base_color: Color::srgb(r, g, b),
        // A little light of its own, so it shows in shadow and far off.
        emissive: LinearRgba::rgb(r * 0.7, g * 0.7, b * 0.7),
        ..default()
    };
    let made_on = materials.add(glowing(0.9, 0.12, 0.1));
    let made_before = materials.add(glowing(0.95, 0.6, 0.1));
    for tile in joins {
        let colour = if tile.reads_landscape { made_on.clone() } else { made_before.clone() };
        for place in tile.broken.iter().flat_map(|b| &b.places) {
            let foot = place.map(|c| c as f64);
            commands.spawn((JoinPost { foot }, Transform::default(), Visibility::Hidden)).with_children(|post| {
                post.spawn((Mesh3d(pole.clone()), MeshMaterial3d(colour.clone()), Transform::from_xyz(0.0, TALL * 0.5, 0.0), bevy::light::NotShadowCaster));
            });
        }
    }
}

/// The posts placed about the eye the world is drawn from; shown unless hidden with the flags.
pub fn place(player: Res<Player>, mut posts: Query<(&JoinPost, &mut Transform, &mut Visibility)>) {
    let eye = player.origin;
    let scale = (DRAWN_AS / player.body.size) as f64;
    for (post, mut t, mut visibility) in &mut posts {
        visibility.set_if_neq(if player.posts { Visibility::Visible } else { Visibility::Hidden });
        let f = post.foot;
        t.translation = Vec3::new(((f[0] - eye[0]) * scale) as f32, ((f[1] - eye[1]) * scale) as f32, ((f[2] - eye[2]) * scale) as f32);
    }
}
