//! The player, seen: a figure of a person drawn where the body is, walking, running, jumping,
//! falling, sitting and standing as the body does, and turning to face the way it goes.
//!
//! It is made once, a person's 1.7 m tall, and never scaled: the world is drawn scaled so the
//! player is always that tall (`DRAWN_AS`), so the same figure works at every size.
//! Its parts hang from joints (hips, chest, neck, shoulders, elbows, hips, knees), each turned every
//! frame from the body's motion alone: how fast it goes across the ground in its own heights a
//! second (walking at `WALK`, running at `RUN`), whether it is on the ground, whether it sits.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use plateau_engine::MeshData;
use plateau_engine::gait;
use plateau_engine::character::{Joint as CharJoint, Part};

use crate::scene::to_bevy_mesh;
use crate::sculpt::Sculpt;
use crate::surface::SurfaceMaterial;
use crate::{DRAWN_AS, Live, Player};

/// The figure's root: its feet, on the ground, facing -z.
#[derive(Component)]
pub struct Figure;

/// Custom procedural character mesh (`plateau:character@0.1.0`) shown in place of `Figure` when
/// the player adopts a character via `Action::Become`. Its mesh parts hang from `CustomJoint`
/// child entities, turned every frame exactly like the built-in figure's `Joint`s.
#[derive(Component)]
pub struct CustomFigure;

/// One joint of a custom character's articulated mesh: an entity whose rotation is driven every
/// frame from the same pose as the built-in figure's joints.
#[derive(Component, Clone, Copy)]
pub struct CustomJoint(pub CharJoint);

/// One mesh part of a custom character, a child of its `CustomJoint` entity, its vertices given
/// relative to the part's pivot.
#[derive(Component)]
pub struct CustomPart;

/// The most limbs a side a character may have (a quadruped has 4 legs).
const LIMBS: usize = 4;

/// Tracks which character mesh is currently uploaded to `CustomFigure`.
#[derive(Resource, Default)]
pub struct CustomCharacterMesh {
    key: Option<(String, String, u64, Vec<u32>)>,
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
}

/// A joint, turned every frame.
#[derive(Component, Clone, Copy)]
pub enum Joint {
    Chest,
    Neck,
    Shoulder(Side),
    Elbow(Side),
    Hip(Side),
    Knee(Side),
}

/// How the figure is moving, eased from frame to frame so nothing snaps.
#[derive(Resource, Default)]
pub struct Gait {
    /// Through the stride: a whole turn is two steps.
    phase: f32,
    /// Which way it faces, as the body's yaw is reckoned.
    facing: f32,
    /// How much it walks (0 to 1), how much of that is running, how much it is in the air, how much
    /// it sits.
    moving: f32,
    running: f32,
    air: f32,
    sitting: f32,
    /// Since the figure was made, for breathing.
    time: f32,
    /// Where the body's feet were last frame: a body moved without moving (placed anew) faces the
    /// way the player looks.
    placed: Option<[f64; 3]>,
}

/// Each joint's turn: about x (forward, for a limb hanging down, is positive) and about z.
/// Limb slots are indexed 0 left, 1 right (a quadruped uses 0..=3); a figure with fewer limbs
/// simply leaves the rest at zero.
#[derive(Clone, Copy, Default)]
struct Pose {
    chest: f32,
    neck: f32,
    shoulder: [(f32, f32); LIMBS],
    elbow: [f32; LIMBS],
    hip: [f32; LIMBS],
    knee: [f32; LIMBS],
    /// The whole figure up or down, as a fraction of its height.
    lift: f32,
}

impl Pose {
    fn mix(self, o: Pose, t: f32) -> Pose {
        let m = |a: f32, b: f32| a + (b - a) * t;
        let m2 = |a: [f32; LIMBS], b: [f32; LIMBS]| [0, 1, 2, 3].map(|i| m(a[i], b[i]));
        Pose {
            chest: m(self.chest, o.chest),
            neck: m(self.neck, o.neck),
            shoulder: [0, 1, 2, 3].map(|i| (m(self.shoulder[i].0, o.shoulder[i].0), m(self.shoulder[i].1, o.shoulder[i].1))),
            elbow: m2(self.elbow, o.elbow),
            hip: m2(self.hip, o.hip),
            knee: m2(self.knee, o.knee),
            lift: m(self.lift, o.lift),
        }
    }
}

/// The figure made, standing at the origin, hidden until placed.
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    surface_opaque: Handle<SurfaceMaterial>,
) {
    commands.spawn((
        CustomFigure,
        Mesh3d(meshes.add(Cuboid::new(0.01, 0.01, 0.01))),
        MeshMaterial3d(surface_opaque),
        Transform::default(),
        Visibility::Hidden,
    ));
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
    let shin = shape(Capsule3d::new(0.064, 0.30).into());
    let foot = shape(Cuboid::new(0.11, 0.07, 0.25).into());
    let part = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, at: Vec3| (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), Transform::from_translation(at));

    commands.spawn((Figure, Transform::default(), Visibility::Hidden)).with_children(|root| {
        // The hips, 0.95 up: everything hangs from them.
        root.spawn((Transform::from_xyz(0.0, 0.95, 0.0), Visibility::Inherited)).with_children(|hips| {
            hips.spawn(part(&pelvis, &trousers, Vec3::new(0.0, -0.01, 0.0)));
            hips.spawn((Joint::Chest, Transform::from_xyz(0.0, 0.02, 0.0), Visibility::Inherited)).with_children(|chest| {
                chest.spawn(part(&torso, &shirt, Vec3::new(0.0, 0.27, 0.0))).insert(Transform::from_xyz(0.0, 0.27, 0.0).with_scale(Vec3::new(1.15, 1.0, 0.75)));
                chest.spawn((Joint::Neck, Transform::from_xyz(0.0, 0.53, 0.0), Visibility::Inherited)).with_children(|neck| {
                    neck.spawn(part(&head, &skin, Vec3::new(0.0, 0.10, 0.0)));
                    // Hair over the top and back; the face is to -z.
                    neck.spawn(part(&cap, &hair, Vec3::new(0.0, 0.13, 0.02))).insert(Transform::from_xyz(0.0, 0.13, 0.02).with_scale(Vec3::new(1.0, 0.86, 1.0)));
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
            for side in [Side::Left, Side::Right] {
                hips.spawn((Joint::Hip(side), Transform::from_xyz(0.1 * side.x(), -0.04, 0.0), Visibility::Inherited)).with_children(|hip| {
                    hip.spawn(part(&thigh, &trousers, Vec3::new(0.0, -0.21, 0.0)));
                    hip.spawn((Joint::Knee(side), Transform::from_xyz(0.0, -0.43, 0.0), Visibility::Inherited)).with_children(|knee| {
                        knee.spawn(part(&shin, &trousers, Vec3::new(0.0, -0.2, 0.0)));
                        knee.spawn(part(&foot, &shoes, Vec3::new(0.0, -0.445, -0.04)));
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

/// The figure's root, to place and show or hide.
type Root = (&'static mut Transform, &'static mut Visibility);

/// The figure placed where the body is, turned and posed as it moves; hidden in first person, or
/// when the camera is too close behind to see past it. When a player-made character is active,
/// renders its procedural mesh parts (`spec.body.parts`) in place of the default jointed figure,
/// each part hanging from a `CustomJoint` turned by the same pose.
#[allow(clippy::too_many_arguments)]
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
    mut custom: Query<
        (Entity, &mut Mesh3d, &mut Transform, &mut Visibility, &MeshMaterial3d<SurfaceMaterial>),
        (With<CustomFigure>, Without<Figure>, Without<Joint>),
    >,
    mut joints: Query<(&Joint, &mut Transform), (Without<Figure>, Without<CustomFigure>)>,
    mut custom_joints: Query<(&CustomJoint, &mut Transform), (Without<Figure>, Without<CustomFigure>, Without<Joint>)>,
    custom_joint_ents: Query<(Entity, &CustomJoint)>,
) {
    let Ok((mut root, mut visibility)) = figure.single_mut() else { return };
    let shown = player.third && player.back > 0.6;
    let active_char = world.0.active_character(&sculpt.player_id);
    let has_custom = active_char.is_some();
    // How many legs and arms the active character has (the built-in figure: two of each).
    let mut n_legs = 2usize;
    let mut n_arms = 2usize;
    if let Some(active) = active_char {
        for p in &active.spec.body.parts {
            match p.joint {
                CharJoint::Hip(i) | CharJoint::Knee(i) => n_legs = n_legs.max(i as usize + 1),
                CharJoint::Shoulder(i) | CharJoint::Elbow(i) => n_arms = n_arms.max(i as usize + 1),
                _ => {}
            }
        }
    }
    let n_legs = n_legs.min(LIMBS);
    let n_arms = n_arms.min(LIMBS);
    visibility.set_if_neq(if shown && !has_custom { Visibility::Visible } else { Visibility::Hidden });
    let dt = time.delta_secs().min(0.1);
    let b = &player.body;
    let h = b.size;
    // Across the ground, in its own heights a second.
    let speed = (b.velocity[0].hypot(b.velocity[2])) / h;
    let sitting = b.seat.is_some();
    let ease = |rate: f32| 1.0 - (-rate * dt).exp();
    let g = &mut *gait;
    // Walking and running are the body's own paces (metres a second), so a badger walking at its
    // walk pace is walking, not half-running as a person's constants would have it.
    let (walk, run) = (b.walk_speed(), b.run_speed());
    let metres = b.velocity[0].hypot(b.velocity[2]);
    g.moving += (if sitting { 0.0 } else { (metres / walk).min(1.0) } - g.moving) * ease(10.0);
    g.running += (((metres - walk) / (run - walk).max(1e-4)).clamp(0.0, 1.0) - g.running) * ease(6.0);
    g.air += ((b.on.is_none() && !sitting) as i32 as f32 - g.air) * ease(12.0);
    g.sitting += (sitting as i32 as f32 - g.sitting) * ease(8.0);
    g.time += dt;
    // Facing the way it goes; sat down, the way the player looks (the seat says nothing of which
    // way it faces); placed anew, the way the player looks.
    let jumped = g.placed.is_none_or(|p| (0..3).map(|a| (p[a] - b.feet[a]).powi(2)).sum::<f64>().sqrt() > 0.5 * h as f64);
    if jumped && speed == 0.0 {
        g.facing = b.yaw;
    }
    g.placed = Some(b.feet);
    if sitting {
        g.facing += turn(g.facing, b.yaw) * ease(8.0);
    } else if speed > 0.05 {
        let heading = (-b.velocity[0]).atan2(-b.velocity[2]);
        g.facing += turn(g.facing, heading) * ease(12.0);
    }
    let (m, r) = (g.moving, g.running);
    // The legs' bones in the body's own heights, from the rig: the thigh from hip to knee and the
    // shin from the knee down to the ground. The built-in person's are about 0.27 and 0.26.
    let (thigh, shin) = active_char
        .and_then(|a| {
            let hh = a.spec.body.height.max(1e-4);
            let part = |j: CharJoint| a.spec.body.parts.iter().find(|p| p.joint == j).map(|p| p.pivot);
            let (hip, knee) = (part(CharJoint::Hip(0))?, part(CharJoint::Knee(0))?);
            let d = (0..3).map(|k| (hip[k] - knee[k]).powi(2)).sum::<f32>().sqrt();
            Some((d / hh, knee[1] / hh))
        })
        .unwrap_or((0.27, 0.26));
    // One stride is the body's travel over a full left-and-right cycle, and the feet share it
    // (see `gait`). A stride is about a height long walking, nearly two running, for a person.
    let st = gait::stride(thigh + shin, r);
    if b.on.is_some() {
        g.phase = (g.phase + TAU * dt * speed / st.cycle).rem_euclid(TAU);
    }
    // Each stance foot is planted and each swinging foot lifts on its own path through the stride
    // (`gait::foot`), and inverse kinematics turns those into hip and knee turns. The hip drops only
    // as far as the farthest-reaching leg needs, so no leg is asked for more than it can reach.
    // A biped alternates legs; a quadruped trots in diagonal pairs (0 with 3, 1 with 2).
    let leg_off = |i: usize| if n_legs == 4 { [0.0, PI, PI, 0.0][i] } else if i % 2 == 0 { 0.0 } else { PI };
    let reach = st.reach * m;
    let clear = 0.2 * (thigh + shin) * m;
    let mut feet = [(0.0_f32, 0.0_f32); LIMBS];
    for i in 0..n_legs {
        feet[i] = gait::foot(g.phase + leg_off(i), st.duty, reach, clear);
    }
    let leg = thigh + shin;
    let hip_h = feet[..n_legs].iter().fold(leg, |h, &(fwd, _)| h.min((leg * leg - fwd * fwd).max(0.0).sqrt()));
    let dip = hip_h - leg;
    let arm = (0.32 + 0.45 * r) * m;
    let breath = (g.time * 1.7).sin() * 0.012;
    let mut walking = Pose {
        chest: -(0.04 * m + 0.2 * r * m) + breath,
        neck: 0.03 * m + 0.15 * r * m,
        shoulder: [(0.0, 0.0); LIMBS],
        elbow: [0.0; LIMBS],
        hip: [0.0; LIMBS],
        knee: [0.0; LIMBS],
        // The hip drops as the stance legs reach out to their limit.
        lift: dip,
    };
    for i in 0..n_legs {
        let (fwd, lift) = feet[i];
        let (hip, knee) = gait::leg_ik(fwd, hip_h - lift, thigh, shin);
        walking.hip[i] = hip;
        walking.knee[i] = knee;
    }
    for i in 0..n_arms {
        // The arm swings against its same-side leg.
        walking.shoulder[i] = (-(g.phase + leg_off(i)).sin() * arm, if i % 2 == 0 { -0.06 } else { 0.06 });
        walking.elbow[i] = 0.15 + 0.15 * m + 1.1 * r * m;
    }
    // Jumping or falling: knees drawn up, arms out.
    let up = b.velocity[1] > 0.0;
    let mut air = Pose {
        chest: -0.12,
        neck: 0.1,
        shoulder: [(0.0, 0.0); LIMBS],
        elbow: [0.5; LIMBS],
        hip: [0.0; LIMBS],
        knee: [0.0; LIMBS],
        lift: 0.0,
    };
    for i in 0..n_legs {
        air.hip[i] = if up { if i % 2 == 0 { 0.9 } else { 0.2 } } else if i % 2 == 0 { 0.4 } else { 0.5 };
        air.knee[i] = if up { if i % 2 == 0 { -1.3 } else { -0.4 } } else if i % 2 == 0 { -0.6 } else { -0.7 };
    }
    for i in 0..n_arms {
        air.shoulder[i] = (if i % 2 == 0 { 0.35 } else if up { 0.6 } else { 0.2 }, if i % 2 == 0 { -0.55 } else { 0.55 });
    }
    // Sitting: thighs forward along the seat, shins down, hands on the knees, the hips on the seat.
    let mut seated = Pose {
        chest: 0.05 + breath,
        neck: -0.05,
        shoulder: [(0.0, 0.0); LIMBS],
        elbow: [0.0; LIMBS],
        hip: [0.0; LIMBS],
        knee: [0.0; LIMBS],
        lift: -0.5,
    };
    for i in 0..n_legs {
        seated.hip[i] = 1.5;
        seated.knee[i] = -1.45;
    }
    for i in 0..n_arms {
        seated.shoulder[i] = (0.45, if i % 2 == 0 { -0.05 } else { 0.05 });
        seated.elbow[i] = 0.7;
    }
    let pose = walking.mix(air, g.air).mix(seated, g.sitting);

    // Where: the body's feet (or the seat) from where the world is drawn about, in the renderer's
    // units, the figure always a person's height.
    let eye = player.origin;
    let scale = (DRAWN_AS / h) as f64;
    let feet = b.seat.map_or(b.feet, |s| s.at);
    let at = Vec3::new(((feet[0] - eye[0]) * scale) as f32, ((feet[1] - eye[1]) * scale) as f32, ((feet[2] - eye[2]) * scale) as f32);
    root.translation = at + Vec3::Y * pose.lift * DRAWN_AS;
    root.rotation = Quat::from_rotation_y(g.facing);

    if let Ok((root_ent, mut custom_mesh, mut custom_tf, mut custom_vis, custom_mat)) = custom.single_mut() {
        if let Some(active) = active_char {
            let key = (
                active.module.clone(),
                active.sha256.clone(),
                active.seed,
                active.params.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            );
            if custom_state.key.as_ref() != Some(&key) {
                despawn_custom_parts(&mut commands, &custom_joint_ents);
                rebuild_custom_parts(&mut commands, root_ent, &mut custom_mesh, &mut meshes, &custom_mat.0, &active.spec.body.parts);
                custom_state.key = Some(key);
            }
            custom_vis.set_if_neq(if shown { Visibility::Visible } else { Visibility::Hidden });
            let lean = -0.06 * m - 0.10 * r * m + if g.air > 0.1 { if up { 0.12 } else { -0.10 } } else { 0.0 };
            let waddle = g.phase.sin() * (0.04 + 0.04 * r) * m;
            custom_tf.translation = at + Vec3::Y * dip * DRAWN_AS;
            custom_tf.rotation = Quat::from_rotation_y(g.facing) * Quat::from_rotation_x(lean) * Quat::from_rotation_z(waddle);
            custom_tf.scale = Vec3::splat(DRAWN_AS / active.spec.body.height.max(1e-4));
        } else {
            if custom_state.key.take().is_some() {
                despawn_custom_parts(&mut commands, &custom_joint_ents);
            }
            custom_vis.set_if_neq(Visibility::Hidden);
        }
    }

    let side = |s: Side| if s == Side::Left { 0 } else { 1 };
    for (joint, mut t) in &mut joints {
        t.rotation = match *joint {
            Joint::Chest => Quat::from_rotation_x(pose.chest),
            Joint::Neck => Quat::from_rotation_x(pose.neck),
            Joint::Shoulder(s) => {
                let (x, z) = pose.shoulder[side(s)];
                Quat::from_rotation_z(z) * Quat::from_rotation_x(x)
            }
            Joint::Elbow(s) => Quat::from_rotation_x(pose.elbow[side(s)]),
            Joint::Hip(s) => Quat::from_rotation_x(pose.hip[side(s)]),
            Joint::Knee(s) => Quat::from_rotation_x(pose.knee[side(s)]),
        };
    }
    // The custom character's joints turn by the same pose, so its legs and hands move for real.
    let limb = |i: u32| (i as usize).min(LIMBS - 1);
    for (cj, mut t) in &mut custom_joints {
        t.rotation = match cj.0 {
            CharJoint::Root => Quat::IDENTITY,
            CharJoint::Chest => Quat::from_rotation_x(pose.chest),
            CharJoint::Neck => Quat::from_rotation_x(pose.neck),
            CharJoint::Shoulder(i) => {
                let (x, z) = pose.shoulder[limb(i)];
                Quat::from_rotation_z(z) * Quat::from_rotation_x(x)
            }
            CharJoint::Elbow(i) => Quat::from_rotation_x(pose.elbow[limb(i)]),
            CharJoint::Hip(i) => Quat::from_rotation_x(pose.hip[limb(i)]),
            CharJoint::Knee(i) => Quat::from_rotation_x(pose.knee[limb(i)]),
            CharJoint::Tail => Quat::from_rotation_x(0.3 * (2.0 * g.phase).sin() * m),
        };
    }
}

/// Despawns a custom character's part hierarchy: only the top-level joint entities (those whose
/// `parent()` is `None`, hanging directly off the `CustomFigure` root), since `despawn()` takes
/// their descendants (neck/elbow/knee joints and part meshes) with them.
fn despawn_custom_parts(commands: &mut Commands, ents: &Query<(Entity, &CustomJoint)>) {
    for (e, cj) in ents {
        if cj.0.parent().is_none() {
            commands.entity(e).despawn();
        }
    }
}

/// How deep a custom joint sits in the part hierarchy (parents are spawned first).
fn joint_depth(j: CharJoint) -> u8 {
    match j {
        CharJoint::Root => 0,
        CharJoint::Neck | CharJoint::Elbow(_) | CharJoint::Knee(_) => 2,
        _ => 1,
    }
}

/// Rebuilds a custom character's articulated mesh under the `CustomFigure` root: one entity per
/// joint (parents first, each hanging from its parent joint's entity, `root` aside), and one mesh
/// child per part with its vertices relative to the part's pivot. `root`-joint parts merge onto
/// the root entity's mesh, in place.
fn rebuild_custom_parts(
    commands: &mut Commands,
    root: Entity,
    custom_mesh: &mut Mesh3d,
    meshes: &mut Assets<Mesh>,
    material: &Handle<SurfaceMaterial>,
    parts: &[Part],
) {
    let mut pivots: HashMap<CharJoint, [f32; 3]> = HashMap::new();
    let mut needed: Vec<CharJoint> = Vec::new();
    for p in parts {
        if !needed.contains(&p.joint) {
            needed.push(p.joint);
        }
        pivots.entry(p.joint).or_insert(p.pivot);
        let mut j = p.joint;
        while let Some(parent) = j.parent() {
            if !needed.contains(&parent) {
                needed.push(parent);
            }
            j = parent;
        }
    }
    needed.sort_by_key(|j| joint_depth(*j));
    let mut ents: HashMap<CharJoint, Entity> = HashMap::new();
    for j in &needed {
        if *j == CharJoint::Root {
            continue;
        }
        let parent_ent = j.parent().and_then(|p| ents.get(&p).copied()).unwrap_or(root);
        let pp = j.parent().and_then(|p| pivots.get(&p).copied()).unwrap_or([0.0; 3]);
        let jp = pivots.get(j).copied().unwrap_or(pp);
        let rel = Vec3::new(jp[0] - pp[0], jp[1] - pp[1], jp[2] - pp[2]);
        let e = commands
            .spawn((CustomJoint(*j), Transform::from_translation(rel), Visibility::Inherited))
            .insert(ChildOf(parent_ent))
            .id();
        ents.insert(*j, e);
    }
    // Root parts merge onto the root entity's mesh, in place.
    let mut root_mesh = MeshData::default();
    for p in parts.iter().filter(|p| p.joint == CharJoint::Root) {
        let off = root_mesh.vertices.len() as u32;
        root_mesh.vertices.extend_from_slice(&p.mesh.vertices);
        root_mesh.indices.extend(p.mesh.indices.iter().map(|i| i + off));
    }
    if let Some(mesh) = to_bevy_mesh(&root_mesh) {
        custom_mesh.0 = meshes.add(mesh);
    }
    // Every other part becomes a mesh child of its joint entity, vertices relative to its pivot.
    for p in parts.iter().filter(|p| p.joint != CharJoint::Root) {
        let mut local = p.mesh.clone();
        for v in &mut local.vertices {
            v.pos = [v.pos[0] - p.pivot[0], v.pos[1] - p.pivot[1], v.pos[2] - p.pivot[2]];
        }
        let Some(mesh) = to_bevy_mesh(&local) else { continue };
        let jp = pivots.get(&p.joint).copied().unwrap_or([0.0; 3]);
        let rel = Vec3::new(p.pivot[0] - jp[0], p.pivot[1] - jp[1], p.pivot[2] - jp[2]);
        if let Some(&base) = ents.get(&p.joint) {
            commands
                .spawn((
                    CustomPart,
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(material.clone()),
                    Transform::from_translation(rel),
                    Visibility::Inherited,
                ))
                .insert(ChildOf(base));
        }
    }
}
