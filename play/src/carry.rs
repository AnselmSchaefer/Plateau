//! Interactive carrying, rotating/tilting, drop preview ghost, and felled-object topple animation
//! in `plateau-play` (Step 8c; AGENTS.md §1.3).
//!
//! Controls:
//! - **`K`**: chop/cut aimed un-promoted `Scene` element (splits standing trees into stump + felled log,
//!   or trims a felled log's crown cleanly perpendicular to its trunk)
//! - **`G`**: grab/carry aimed un-promoted `Scene` element (aware of `player.size` weight & rooting);
//!   press **`G`** or **`LMB`** while carrying to place it down as solid walkable geometry
//! - **`H`**: one-tap flip **upright ↔ horizontal** (lay a felled tree flat as a bridge)
//! - **`R` / `T`**: rotate placement yaw (-15° / +15°)
//! - **Mouse wheel** or **`[` / `]`**: tilt pitch (-10° / +10°) to bridge uneven banks or make ramps
//! - **`RMB` or `X`**: cancel carry and return object to where it was picked up
//!
//! What is held by its grip and has an edge (ISLAND_PLAN.md, I5) is worked with first: **`LMB`** makes
//! a stroke, held down one after another, and **`G`** takes it in both hands to be set down as above
//! (`RMB` goes back to working). **`Shift+G`** fits what is in the hand to what is aimed at, or that to
//! it, or takes the last piece off; with an empty hand it takes a single piece off what it is fitted in.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use plateau_engine::compose::{PlacementTransform, euler_quat, quat_rotate};
use plateau_engine::cut::{ObjectPhysics, placement_pos_for_aim};
use plateau_engine::live::{Hold, World};

use crate::surface::SurfaceMaterial;

/// Marker component for the opaque in-hand carried object mesh.
#[derive(Component)]
pub struct HeldVisual;

/// Marker component for the translucent 1:1 drop-location preview ghost while carrying.
#[derive(Component)]
pub struct CarryGhost;

/// How often at most the world is asked whether what is in the hand has room where it is aimed: and
/// no more than a tenth of the time, for among many things it can take 30 ms.
const ASKED_AGAIN: Duration = Duration::from_millis(80);

/// The ghost's colours, its light among them: where there is room, and where there is none.
const ROOM: (Color, LinearRgba) = (Color::srgba(0.95, 0.80, 0.38, 0.38), LinearRgba::rgb(0.32, 0.24, 0.08));
pub const NO_ROOM: (Color, LinearRgba) = (Color::srgba(0.95, 0.22, 0.16, 0.42), LinearRgba::rgb(0.42, 0.05, 0.03));

/// Active object currently carried by the player.
pub struct CarriedItem {
    pub name: String,
    pub scale: f32,
    pub physics: ObjectPhysics,
    pub speed_factor: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub flat: bool,
    pub aim: Option<[f64; 3]>,
    /// What the world says of setting it down where it is aimed (`World::place_to_set_down`): how far
    /// from there it comes to stand, or why it cannot; and what was asked, and when it is asked again.
    pub there: Result<Vec3, String>,
    pub asked: Option<(PlacementTransform, Instant)>,
    /// How it is drawn, if there is anything to draw.
    pub posed: Option<crate::scene::Posed>,
    /// What is fastened to it, as it is drawn.
    pub with: Vec<u32>,
    /// By which hand and which grip it is held, and whether it is being worked with.
    pub hold: Option<Hold>,
    pub working: bool,
}

/// A handle in the hand at `middle`, running `along` out of its thumb side, its front `front`.
pub type Grasp = (Vec3, Vec3, Vec3);

/// Where the element `id`, held so by the hand at `grasp` in the renderer, is drawn, `scale` of the
/// renderer's to a metre.
pub fn in_grasp(world: &World, id: u32, hold: Hold, grasp: Grasp, scale: f32) -> Option<Transform> {
    let (middle, along, front) = grasp;
    let tf = world.in_hand(id, hold, ([0.0; 3], along.to_array(), front.to_array()))?;
    Some(Transform { translation: middle + Vec3::from_array(tf.pos) * scale, rotation: Quat::from_array(tf.rot).normalize(), scale: Vec3::splat(tf.scale * scale) })
}

/// Where the hand is drawn from one's own eyes, `through` a stroke: low at the right, what it holds
/// pointing ahead; drawn back, then down.
fn before_the_eyes(cam: Quat, hand: Hold, through: Option<f32>) -> Grasp {
    let side = if hand.hand == 2 { -1.0 } else { 1.0 };
    let t = through.unwrap_or(1.0);
    let swing = if t < 0.25 { t / 0.25 } else if t < 0.45 { 1.0 - 2.0 * (t - 0.25) / 0.2 } else { -1.0 + (t - 0.45) / 0.55 };
    let tilt = Quat::from_rotation_x(-0.12 + 0.35 * swing);
    let at = Vec3::new(0.30 * side, -0.34 + 0.05 * swing, -0.42 - 0.14 * (-swing).max(0.0));
    let turned = cam * Quat::from_rotation_y(0.10 * side) * tilt;
    (cam * at, turned * Vec3::NEG_Z, turned * (Vec3::X * side))
}

impl CarriedItem {
    /// Current target 3D unit quaternion for placing the carried object.
    pub fn target_rot(&self) -> [f32; 4] {
        let base_pitch = if self.flat { std::f32::consts::FRAC_PI_2 } else { 0.0 };
        euler_quat(self.yaw, base_pitch + self.pitch, 0.0)
    }

    /// Current target world `PlacementTransform` when aimed at `aim_world`.
    pub fn target_transform(&self, aim_world: [f64; 3]) -> PlacementTransform {
        let rot = self.target_rot();
        let aim32 = [aim_world[0] as f32, aim_world[1] as f32, aim_world[2] as f32];
        let pos = placement_pos_for_aim(&self.physics, aim32, rot, self.scale);
        PlacementTransform::with_rot(pos, rot, self.scale)
    }

    /// Asks `world` whether it, the element `id`, has room where it is aimed, if that has not been asked
    /// yet, at most every `ASKED_AGAIN`.
    pub fn ask(&mut self, world: &mut World, id: u32) {
        let Some(tf) = self.aim.map(|aim| self.target_transform(aim)) else { return };
        let now = Instant::now();
        if self.asked.is_some_and(|(of, again)| now < if of == tf { again + 10 * ASKED_AGAIN } else { again }) {
            return;
        }
        self.there = world.place_to_set_down(id, tf).map(|there| Vec3::from_array(there.pos) - Vec3::from_array(tf.pos));
        self.asked = Some((tf, Instant::now() + (10 * now.elapsed()).max(ASKED_AGAIN)));
    }

    /// Detects whether `rot` is already roughly horizontal (local +Y tipped sideways).
    pub fn is_rot_horizontal(rot: [f32; 4]) -> bool {
        let up = quat_rotate(rot, [0.0, 1.0, 0.0]);
        up[1].abs() < 0.5
    }
}

/// The carrying the player is doing: the item in hand, as it is shown and aimed. Where things fall,
/// float, and are piloted is the world's (`plateau_engine::live::World`).
#[derive(Resource, Default)]
pub struct CarryState {
    pub held: Option<CarriedItem>,
    /// One end of a tie in hand (`3`, phase O): the element, and where on it it was taken.
    pub tying: Option<(u32, [f32; 3])>,
    /// The last stroke with what is in the hand was made: held down, the button makes the next.
    pub striking: bool,
}

impl CarryState {
    pub fn is_carrying(&self) -> bool {
        self.held.is_some()
    }
}

#[derive(Resource)]
pub struct CarryAssets {
    pub fallback: Handle<Mesh>,
    ghost: Handle<StandardMaterial>,
    /// Whether the ghost is shown as having no room.
    red: bool,
}

pub fn spawn_visuals(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    surface_mat: Handle<SurfaceMaterial>,
) {
    let fallback = meshes.add(Cuboid::new(0.4, 0.4, 0.4));
    let ghost_mat = materials.add(StandardMaterial {
        base_color: ROOM.0,
        emissive: ROOM.1,
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Mesh3d(fallback.clone()),
        MeshMaterial3d(surface_mat),
        Transform::default(),
        Visibility::Hidden,
        HeldVisual,
    ));
    commands.spawn((
        Mesh3d(fallback.clone()),
        MeshMaterial3d(ghost_mat.clone()),
        Transform::default(),
        Visibility::Hidden,
        CarryGhost,
    ));
    commands.insert_resource(CarryAssets { fallback, ghost: ghost_mat, red: false });
}

/// Positions the in-hand carried mesh and the 1:1 translucent landing ghost each frame.
#[allow(clippy::type_complexity)]
#[allow(clippy::too_many_arguments)]
pub fn sync_visuals(
    mut carry: ResMut<CarryState>,
    mut meshes: ResMut<Assets<Mesh>>,
    player: Res<crate::Player>,
    world: NonSend<crate::Live>,
    sculpt: Res<crate::sculpt::Sculpt>,
    figures: Res<crate::figure::Figures>,
    mut assets: ResMut<CarryAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut held_q: Query<(&mut Transform, &mut Visibility, &mut Mesh3d), (With<HeldVisual>, Without<CarryGhost>)>,
    mut ghost_q: Query<(&mut Transform, &mut Visibility, &mut Mesh3d), (With<CarryGhost>, Without<HeldVisual>)>,
) {
    let Ok((mut held_tf, mut held_vis, mut held_mesh)) = held_q.single_mut() else { return };
    let Ok((mut ghost_tf, mut ghost_vis, mut ghost_mesh)) = ghost_q.single_mut() else { return };

    let Some(item) = &mut carry.bypass_change_detection().held else {
        held_vis.set_if_neq(Visibility::Hidden);
        ghost_vis.set_if_neq(Visibility::Hidden);
        return;
    };

    let player_size = player.body.size;
    // What the world is drawn about (`Player::recentre`).
    let eye = player.origin;
    let draw_scale = (crate::DRAWN_AS / player_size) as f64;
    let target_rot = item.target_rot();
    let q_rot = Quat::from_array(target_rot).normalize();

    // 1. In-hand preview mesh positioned cleanly at lower-right of view without blocking crosshair.
    let mesh = item.posed.as_mut().map_or_else(
        || assets.fallback.clone(),
        |p| {
            p.turn(target_rot, &mut meshes);
            p.mesh.clone()
        },
    );
    if held_mesh.0 != mesh {
        held_mesh.0 = mesh.clone();
    }
    let world_r = item.physics.world_radius(item.scale).max(1e-4);
    let compact = (player_size * 0.34 / world_r).min(1.0);
    let hand_scale = item.scale * compact * draw_scale as f32;
    let cam_rot = crate::look(player.body.yaw, player.pitch);
    let fwd = cam_rot * Vec3::NEG_Z;
    let right = cam_rot * Vec3::X;
    let up = cam_rot * Vec3::Y;
    let anchor = if player.third {
        Vec3::Y * (player.lift - 0.55) + fwd * 1.05 + right * 0.62
    } else {
        fwd * 1.15 + right * 0.58 - up * 0.42
    };
    let lc = Vec3::from_array(item.physics.local_center) * hand_scale;
    // Held before the camera, which is at the eye as drawn (`Player::eye_drawn`).
    held_tf.translation = player.eye_drawn() + anchor - q_rot * lc;
    held_tf.rotation = q_rot;
    held_tf.scale = Vec3::splat(hand_scale);
    held_vis.set_if_neq(Visibility::Visible);
    // Held by its grip, it is in the hand as large as it is.
    if let (Some(hold), Some(held)) = (item.hold.filter(|_| item.working), world.0.held_by(&sculpt.player_id)) {
        let grasp = if player.third {
            figures.own_grasp()
        } else {
            let (at, along, front) = before_the_eyes(cam_rot, hold, world.0.stroke_of(&sculpt.player_id));
            Some((player.eye_drawn() + at, along, front))
        };
        if let Some(tf) = grasp.and_then(|g| in_grasp(&world.0, held.id, hold, g, draw_scale as f32)) {
            *held_tf = tf;
        }
    }

    // 2. Full 1:1 translucent landing ghost at aimed world point.
    if let Some(aim) = item.aim.filter(|_| !item.working) {
        if ghost_mesh.0 != mesh {
            ghost_mesh.0 = mesh;
        }
        let mut tf = item.target_transform(aim);
        // Where it will stand: a little out of what it is held in. Red where it has no room.
        if let Ok(out) = &item.there {
            tf.pos = (Vec3::from_array(tf.pos) + *out).to_array();
        }
        if assets.red != item.there.is_err()
            && let Some(mut mat) = materials.get_mut(&assets.ghost)
        {
            assets.red = !assets.red;
            (mat.base_color, mat.emissive) = if assets.red { NO_ROOM } else { ROOM };
        }
        ghost_tf.translation = Vec3::new(
            ((tf.pos[0] as f64 - eye[0]) * draw_scale) as f32,
            ((tf.pos[1] as f64 - eye[1]) * draw_scale) as f32,
            ((tf.pos[2] as f64 - eye[2]) * draw_scale) as f32,
        );
        ghost_tf.rotation = q_rot;
        ghost_tf.scale = Vec3::splat(tf.scale * draw_scale as f32);
        ghost_vis.set_if_neq(Visibility::Visible);
    } else {
        ghost_vis.set_if_neq(Visibility::Hidden);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carried_item_detects_horizontal_vs_upright_rotation() {
        let upright = euler_quat(0.7, 0.0, 0.0);
        assert!(!CarriedItem::is_rot_horizontal(upright));
        let flat = euler_quat(0.7, std::f32::consts::FRAC_PI_2, 0.0);
        assert!(CarriedItem::is_rot_horizontal(flat));

        let cs = CarryState::default();
        assert!(!cs.is_carrying());
    }
}

