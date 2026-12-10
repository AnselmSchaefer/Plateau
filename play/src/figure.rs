//! The player, seen: a figure of a person drawn where the body is, walking, running, jumping,
//! falling, sitting and standing as the body does, and turning to face the way it goes.
//!
//! It is made once, a person's 1.7 m tall, and never scaled: the world is drawn scaled so the
//! player is always that tall (`DRAWN_AS`), so the same figure works at every size.
//! Its parts hang from joints (chest, neck, shoulders, elbows, hips, knees, ankles), each turned
//! every frame as `plateau_engine::pose` says from the body's motion alone: how fast it goes across
//! the ground against its own walking and running paces, whether it is on the ground, whether it
//! sits. A made character is drawn in its place from its own parts, turned by the same pose, each
//! vertex the colour of its tint (as `plateau_engine::look` draws its sheet).

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::MeshData;
use plateau_engine::character::{BodySpec, Joint as CharJoint};
use plateau_engine::pose::{self, Build, Motion, Moving, Pose};

use crate::sculpt::Sculpt;
use crate::{DRAWN_AS, Live, Player};

/// The figure's root: its feet, on the ground, facing -z.
#[derive(Component)]
pub struct Figure;

/// Custom procedural character mesh (`plateau:character@0.2.0`) shown in place of `Figure` when
/// the player adopts a character via `Action::Become`. Its mesh parts hang from `CustomJoint`
/// child entities, turned every frame exactly like the built-in figure's `Joint`s.
#[derive(Component)]
pub struct CustomFigure;

/// One joint of a custom character's articulated mesh: an entity whose rotation is driven every
/// frame from the same pose as the built-in figure's joints.
#[derive(Component, Clone, Copy)]
pub struct CustomJoint(pub CharJoint);

/// One mesh part of a custom character, a child of its `CustomJoint` entity (of the
/// `CustomFigure` itself for a `root` part), its vertices given from that joint's pivot.
#[derive(Component)]
pub struct CustomPart;

/// The material a made character is drawn with: its vertices' colours, lit, seen from both sides
/// (a cape or an ear may be a single sheet).
#[derive(Component)]
pub struct CustomLook(Handle<StandardMaterial>);

/// Tracks which character mesh is currently built under `CustomFigure`.
#[derive(Resource, Default)]
pub struct CustomCharacterMesh {
    key: Option<(String, String, u64, Vec<u32>, u32)>,
    /// What the pose needs of that character, read once as its mesh is built.
    build: Option<Build>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// Which way is outward along x for this side, the figure facing -z (its right is +x).
    fn x(self) -> f32 {
        if self == Side::Left { -1.0 } else { 1.0 }
    }

    fn limb(self) -> u32 {
        if self == Side::Left { 0 } else { 1 }
    }
}

/// A joint of the built-in figure, turned every frame as the engine's joint of the same name.
#[derive(Component, Clone, Copy)]
pub enum Joint {
    Chest,
    Neck,
    Shoulder(Side),
    Elbow(Side),
    Hip(Side),
    Knee(Side),
    Ankle(Side),
}

impl Joint {
    fn engine(self) -> CharJoint {
        match self {
            Joint::Chest => CharJoint::Chest,
            Joint::Neck => CharJoint::Neck,
            Joint::Shoulder(s) => CharJoint::Shoulder(s.limb()),
            Joint::Elbow(s) => CharJoint::Elbow(s.limb()),
            Joint::Hip(s) => CharJoint::Hip(s.limb()),
            Joint::Knee(s) => CharJoint::Knee(s.limb()),
            Joint::Ankle(s) => CharJoint::Ankle(s.limb()),
        }
    }
}

/// How the figure is moving (the engine's `Motion`, eased frame to frame) and which way it faces.
#[derive(Resource, Default)]
pub struct Gait {
    motion: Motion,
    /// Which way it faces, as the body's yaw is reckoned.
    facing: f32,
    /// Where the body's feet were last frame: a body moved without moving (placed anew) faces the
    /// way the player looks.
    placed: Option<[f64; 3]>,
}

/// The figure made, standing at the origin, hidden until placed.
pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    // No mesh of its own: a made character's parts are its children, drawn with this.
    let look = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.82, double_sided: true, cull_mode: None, ..default() });
    commands.spawn((CustomFigure, CustomLook(look), Transform::default(), Visibility::Hidden));
    let mut paint = |r: f32, g: f32, b: f32, rough: f32| {
        materials.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: rough, ..default() })
    };
    let shirt = paint(0.78, 0.34, 0.20, 0.8);
    let trousers = paint(0.20, 0.26, 0.40, 0.9);
    let skin = paint(0.88, 0.69, 0.55, 0.6);
    let hair = paint(0.24, 0.15, 0.09, 0.9);
    let shoes = paint(0.22, 0.16, 0.11, 0.7);
    let dark = paint(0.05, 0.05, 0.06, 0.3);
    let mut shape = |m: Mesh| meshes.add(m);
    let torso = shape(Capsule3d::new(0.16, 0.30).into());
    let pelvis = shape(Cuboid::new(0.34, 0.18, 0.21).into());
    let head = shape(Sphere::new(0.115).into());
    let cap = shape(Sphere::new(0.123).into());
    let eye = shape(Sphere::new(0.017).into());
    let nose = shape(Sphere::new(0.022).into());
    let upper_arm = shape(Capsule3d::new(0.056, 0.20).into());
    let forearm = shape(Capsule3d::new(0.048, 0.18).into());
    let hand = shape(Sphere::new(0.054).into());
    let thigh = shape(Capsule3d::new(0.078, 0.28).into());
    let shin = shape(Capsule3d::new(0.064, 0.27).into());
    let foot = shape(Cuboid::new(0.11, 0.07, 0.25).into());
    let part = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, at: Vec3| (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), Transform::from_translation(at));

    commands.spawn((Figure, Transform::default(), Visibility::Hidden)).with_children(|root| {
        // The hips, 0.95 up: everything hangs from them.
        root.spawn((Transform::from_xyz(0.0, 0.95, 0.0), Visibility::Inherited)).with_children(|hips| {
            hips.spawn(part(&pelvis, &trousers, Vec3::new(0.0, -0.01, 0.0)));
            hips.spawn((Joint::Chest, Transform::from_xyz(0.0, 0.02, 0.0), Visibility::Inherited)).with_children(|chest| {
                chest.spawn((Mesh3d(torso.clone()), MeshMaterial3d(shirt.clone()), Transform::from_xyz(0.0, 0.27, 0.0).with_scale(Vec3::new(1.15, 1.0, 0.75))));
                chest.spawn((Joint::Neck, Transform::from_xyz(0.0, 0.53, 0.0), Visibility::Inherited)).with_children(|neck| {
                    neck.spawn(part(&head, &skin, Vec3::new(0.0, 0.10, 0.0)));
                    // Hair over the top and back; the face is to -z.
                    neck.spawn((Mesh3d(cap.clone()), MeshMaterial3d(hair.clone()), Transform::from_xyz(0.0, 0.13, 0.02).with_scale(Vec3::new(1.0, 0.86, 1.0))));
                    for side in [Side::Left, Side::Right] {
                        neck.spawn(part(&eye, &dark, Vec3::new(0.042 * side.x(), 0.115, -0.103)));
                    }
                    neck.spawn(part(&nose, &skin, Vec3::new(0.0, 0.085, -0.115)));
                });
                for side in [Side::Left, Side::Right] {
                    chest.spawn((Joint::Shoulder(side), Transform::from_xyz(0.235 * side.x(), 0.43, 0.0), Visibility::Inherited)).with_children(|shoulder| {
                        shoulder.spawn(part(&upper_arm, &shirt, Vec3::new(0.0, -0.14, 0.0)));
                        shoulder.spawn((Joint::Elbow(side), Transform::from_xyz(0.0, -0.29, 0.0), Visibility::Inherited)).with_children(|elbow| {
                            elbow.spawn(part(&forearm, &skin, Vec3::new(0.0, -0.13, 0.0)));
                            elbow.spawn(part(&hand, &skin, Vec3::new(0.0, -0.27, 0.0)));
                        });
                    });
                }
            });
            // Hip 0.91 up, knee 0.48, ankle 0.08 (`gait::Leg::PERSON`): the foot turns at the
            // ankle, so it lies flat on the ground while planted.
            for side in [Side::Left, Side::Right] {
                hips.spawn((Joint::Hip(side), Transform::from_xyz(0.1 * side.x(), -0.04, 0.0), Visibility::Inherited)).with_children(|hip| {
                    hip.spawn(part(&thigh, &trousers, Vec3::new(0.0, -0.21, 0.0)));
                    hip.spawn((Joint::Knee(side), Transform::from_xyz(0.0, -0.43, 0.0), Visibility::Inherited)).with_children(|knee| {
                        knee.spawn(part(&shin, &trousers, Vec3::new(0.0, -0.19, 0.0)));
                        knee.spawn((Joint::Ankle(side), Transform::from_xyz(0.0, -0.40, 0.0), Visibility::Inherited)).with_children(|ankle| {
                            ankle.spawn(part(&foot, &shoes, Vec3::new(0.0, -0.045, -0.04)));
                        });
                    });
                });
            }
        });
    });
}

/// The way from `a` to `b`, the shorter way round.
fn turn(a: f32, b: f32) -> f32 {
    (b - a + PI).rem_euclid(TAU) - PI
}

fn quat(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3])
}

/// The figure's root, to place and show or hide.
type Root = (&'static mut Transform, &'static mut Visibility);

/// The figure placed where the body is, turned and posed as it moves; hidden in first person, or
/// when the camera is too close behind to see past it. When a player-made character is active,
/// draws its parts (`spec.body.parts`) in place of the built-in figure, each part hanging from a
/// `CustomJoint` turned by the same pose.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
pub fn animate(
    mut commands: Commands,
    time: Res<Time>,
    player: Res<Player>,
    sculpt: Res<Sculpt>,
    world: NonSend<Live>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut gait: ResMut<Gait>,
    mut custom_state: ResMut<CustomCharacterMesh>,
    mut figure: Query<Root, (With<Figure>, Without<Joint>, Without<CustomFigure>)>,
    mut custom: Query<(Entity, &mut Transform, &mut Visibility, &CustomLook), (With<CustomFigure>, Without<Figure>, Without<Joint>)>,
    mut joints: Query<(&Joint, &mut Transform), (Without<Figure>, Without<CustomFigure>)>,
    mut custom_joints: Query<(&CustomJoint, &mut Transform), (Without<Figure>, Without<CustomFigure>, Without<Joint>)>,
) {
    let Ok((mut root, mut visibility)) = figure.single_mut() else { return };
    let shown = player.third && player.back > 0.6;
    let active_char = world.0.active_character(&sculpt.player_id);
    visibility.set_if_neq(if shown && active_char.is_none() { Visibility::Visible } else { Visibility::Hidden });
    let Ok((custom_root, mut custom_tf, mut custom_vis, look)) = custom.single_mut() else { return };
    // The made character's parts, built again whenever the player becomes another (or is held
    // to another height by an area's caps).
    let key = active_char.map(|a| (a.module.clone(), a.sha256.clone(), a.seed, a.params.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), a.spec.body.height.to_bits()));
    if custom_state.key != key {
        commands.entity(custom_root).despawn_related::<Children>();
        if let Some(active) = active_char {
            rebuild_custom_parts(&mut commands, custom_root, &mut meshes, &look.0, &active.spec.body);
        }
        custom_state.build = active_char.map(|a| Build::of(&a.spec.body));
        custom_state.key = key;
    }
    let person = Build::person();
    let build = custom_state.build.as_ref().unwrap_or(&person);
    let dt = time.delta_secs().min(0.1);
    let b = &player.body;
    let h = b.size;
    let sitting = b.seat.is_some();
    let g = &mut *gait;
    // Holding a handle (phase M), the body is brought along by what it pushes: it walks as fast as
    // it goes, facing the way that goes.
    let holding = world.0.seat_of(&sculpt.player_id).is_none().then(|| world.0.work_of(&sculpt.player_id)).flatten();
    let pushed = holding.and_then(|(id, _)| world.0.find(id)).map(|pl| pl.transform().local_to_world_dir([0.0, 0.0, -1.0]));
    // Where its feet are drawn: going with what the world's clock moves, where that is drawn
    // (`scene::Motion`); how fast a handle brings it along is how fast they are drawn going (its
    // feet themselves go a tick at a time, and its gait went with them, a step and a stand).
    let drawn = player.riding.map_or(b.feet, |s| s.point(b.feet));
    let carried = match (g.placed, pushed) {
        (Some(p), Some(_)) if dt > 0.0 => ((drawn[0] - p[0]).hypot(drawn[2] - p[2]) / dt as f64) as f32,
        _ => 0.0,
    };
    let across = b.velocity[0].hypot(b.velocity[2]).max(carried);
    // Walking and running are the body's own paces (metres a second), so a badger walking at its
    // walk pace is walking, not half-running as a person's constants would have it.
    let moving = Moving { height: h, walk: b.walk_speed(), run: b.run_speed(), across, up: b.velocity[1], on_ground: b.on.is_some(), sitting, holding: pushed.is_some() };
    g.motion.advance(build, moving, dt);
    // Facing the way it goes; sat down, the way the player looks (the seat says nothing of which
    // way it faces); placed anew, the way the player looks.
    let ease = |rate: f32| 1.0 - (-rate * dt).exp();
    let speed = across / h;
    let jumped = g.placed.is_none_or(|p| (0..3).map(|a| (p[a] - drawn[a]).powi(2)).sum::<f64>().sqrt() > 0.5 * h as f64);
    if jumped && speed == 0.0 {
        g.facing = b.yaw;
    }
    g.placed = Some(drawn);
    if sitting {
        // An element's seat says which way it faces (the rower faces the stern); else the way the
        // player looks. Sitting down it turns to it; sat, it turns as its seat does (eased, it
        // lagged a turning quadcopter's seat).
        let to = b.seat.and_then(|s| s.facing).unwrap_or(b.yaw);
        let by = turn(g.facing, to);
        g.facing += if b.seat.is_some_and(|s| s.element.is_some()) && by.abs() < 0.5 { by } else { by * ease(8.0) };
    } else if let Some(way) = pushed {
        g.facing += turn(g.facing, (-way[0]).atan2(-way[2])) * ease(10.0);
    } else if speed > 0.05 {
        let heading = (-b.velocity[0]).atan2(-b.velocity[2]);
        g.facing += turn(g.facing, heading) * ease(12.0);
    }
    let pose: Pose = pose::pose(build, &g.motion);

    // Where: the body's feet (or the seat) from where the world is drawn about, in the renderer's
    // units, the figure always a person's height.
    let eye = player.origin;
    let scale = (DRAWN_AS / h) as f64;
    let feet = b.seat.map_or(b.feet, |s| s.at);
    // Going with what the world's clock moves, drawn where it is drawn (`scene::Motion`).
    let feet = player.riding.map_or(feet, |s| s.point(feet));
    let at = Vec3::new(((feet[0] - eye[0]) * scale) as f32, ((feet[1] - eye[1]) * scale) as f32, ((feet[2] - eye[2]) * scale) as f32);
    // Sat in an element, it leans as its seat does, about its seat (drawn upright, its legs went
    // through a quadcopter's floor as it pitched).
    let leaning = b.seat.and_then(|s| s.element).and_then(|(id, _)| world.0.find(id)).map_or(Quat::IDENTITY, |pl| {
        let q = Quat::from_array(pl.transform().rot).normalize();
        let leaning = Quat::from_rotation_arc(Vec3::Y, (q * Vec3::Y).normalize());
        let leaning = player.riding.map_or(leaning, |s| s.rotation(leaning));
        if leaning.is_finite() { leaning } else { Quat::IDENTITY }
    });
    let facing = leaning * Quat::from_rotation_y(g.facing);
    let whole = quat(pose::turn(CharJoint::Root, &pose));
    let lift = leaning * (Vec3::Y * pose.lift * DRAWN_AS);
    root.translation = at + lift;
    root.rotation = facing * whole;

    if let Some(active) = active_char {
        custom_vis.set_if_neq(if shown { Visibility::Visible } else { Visibility::Hidden });
        custom_tf.translation = at + lift;
        custom_tf.rotation = facing * whole;
        custom_tf.scale = Vec3::splat(DRAWN_AS / active.spec.body.height.max(1e-4));
    } else {
        custom_vis.set_if_neq(Visibility::Hidden);
    }
    for (joint, mut t) in &mut joints {
        t.rotation = quat(pose::turn(joint.engine(), &pose));
    }
    // The made character's joints turn by the same pose, so its legs and hands move for real.
    for (cj, mut t) in &mut custom_joints {
        t.rotation = quat(pose::turn(cj.0, &pose));
    }
}

/// A made character's part as Bevy draws it: each vertex the colour of its tint (sRGB), whatever
/// its material.
fn character_mesh(m: &MeshData) -> Option<Mesh> {
    if m.vertices.is_empty() || m.indices.is_empty() {
        return None;
    }
    let positions: Vec<[f32; 3]> = m.vertices.iter().map(|v| v.pos).collect();
    let normals: Vec<[f32; 3]> = m.vertices.iter().map(|v| Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array()).collect();
    let colors: Vec<[f32; 4]> = m.vertices.iter().map(|v| Color::srgb_u8(v.tint[0], v.tint[1], v.tint[2]).to_linear().to_f32_array()).collect();
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    out.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    out.insert_indices(Indices::U32(m.indices.clone()));
    Some(out)
}

/// Builds a made character's mesh under the `CustomFigure` root: an entity for each joint of its
/// rig (`BodySpec::rig`, parents first), and a mesh for each part on its joint's entity (on the
/// root for a `root` part), its vertices given from that joint's pivot.
fn rebuild_custom_parts(commands: &mut Commands, root: Entity, meshes: &mut Assets<Mesh>, material: &Handle<StandardMaterial>, body: &BodySpec) {
    let mut joints: HashMap<CharJoint, (Entity, Vec3)> = HashMap::new();
    for r in body.rig() {
        let (parent, from) = r.parent.and_then(|p| joints.get(&p).copied()).unwrap_or((root, Vec3::ZERO));
        let pivot = Vec3::from_array(r.pivot);
        let joint = commands.spawn((CustomJoint(r.joint), Transform::from_translation(pivot - from), Visibility::Inherited, ChildOf(parent))).id();
        joints.insert(r.joint, (joint, pivot));
    }
    for p in &body.parts {
        let (base, pivot) = joints.get(&p.joint).copied().unwrap_or((root, Vec3::ZERO));
        let mut local = p.mesh.clone();
        for v in &mut local.vertices {
            v.pos = (Vec3::from_array(v.pos) - pivot).to_array();
        }
        let Some(mesh) = character_mesh(&local) else { continue };
        commands.spawn((CustomPart, Mesh3d(meshes.add(mesh)), MeshMaterial3d(material.clone()), Transform::default(), Visibility::Inherited, ChildOf(base)));
    }
}
