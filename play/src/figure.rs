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
//!
//! In a shared world (`shared`) every other player is drawn the same way, as tall as they are to this
//! one, between where the server last told of them, their name over them.

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::MeshData;
use plateau_engine::character::{BodySpec, Joint as CharJoint};
use plateau_engine::pose::{self, Build, Motion, Moving, Pose};

use plateau_engine::body::Body;
use plateau_engine::live::{ActiveCharacter, World};

use crate::beside::{self, Talk};
use crate::scene::{SceneVisuals, Shift};
use crate::sculpt::Sculpt;
use crate::shared::Trails;
use crate::{DRAWN_AS, Live, Player};

/// Whose figure something is part of: the player's own (`OWN`), or another's.
#[derive(Component, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Of(u32);

const OWN: Of = Of(0);
/// How far off, in renderer units (metres to a person), another's name is still shown.
const NAMED_TO: f32 = 120.0;

/// The figure's root: its feet, on the ground, facing -z.
#[derive(Component)]
pub struct Figure;

/// Another player's name, over their head.
#[derive(Component)]
pub struct NameTag;

/// A ring about another player much smaller than the viewer (a tiny, to a person), the same size on
/// the screen at any distance, so they are seen where they are (`WORLD_PLAN.md`, V).
#[derive(Component)]
pub struct TinyMark;

/// Another is marked who is smaller than this much of the viewer's size,
const MARKED_BELOW: f32 = 0.25;
/// within this many of the viewer's heights.
const MARKED_WITHIN: f64 = 40.0;
/// Within this many of one's heights of a tiny one is slowed (V: a tiny underfoot is seen before
/// it stops one), down to `SLOWEST` of one's pace beside them.
const SLOWED_WITHIN: f64 = 6.0;
const SLOWEST: f32 = 0.3;

/// How fast one goes beside the tinies near: one's pace's share, `1.0` with none near.
pub fn pace_near_tiny(world: &crate::shared::Held, me: &Body) -> f32 {
    let Some(shared) = world.shared() else { return 1.0 };
    let within = SLOWED_WITHIN * f64::from(me.size);
    let nearest = shared
        .others()
        .filter(|(_, b)| b.size < MARKED_BELOW * me.size)
        .map(|(_, b)| (0..3).map(|k| (b.feet[k] - me.feet[k]).powi(2)).sum::<f64>().sqrt())
        .fold(f64::INFINITY, f64::min);
    if nearest >= within {
        return 1.0;
    }
    SLOWEST + (1.0 - SLOWEST) * (nearest / within) as f32
}

/// How wide the ring is, in pixels.
const MARK_WIDE: f32 = 22.0;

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

/// Tracks which character mesh is currently built under `CustomFigure`.
#[derive(Default)]
struct CustomCharacterMesh {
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
#[derive(Default)]
struct Gait {
    motion: Motion,
    /// Which way it faces, as the body's yaw is reckoned.
    facing: f32,
    /// Where the body's feet were last frame: a body moved without moving (placed anew) faces the
    /// way the player looks.
    placed: Option<[f64; 3]>,
}

/// What every figure is made of.
struct Parts {
    look: Handle<StandardMaterial>,
    trousers: Handle<StandardMaterial>,
    skin: Handle<StandardMaterial>,
    hair: Handle<StandardMaterial>,
    shoes: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    torso: Handle<Mesh>,
    pelvis: Handle<Mesh>,
    head: Handle<Mesh>,
    cap: Handle<Mesh>,
    eye: Handle<Mesh>,
    nose: Handle<Mesh>,
    upper_arm: Handle<Mesh>,
    forearm: Handle<Mesh>,
    hand: Handle<Mesh>,
    thigh: Handle<Mesh>,
    shin: Handle<Mesh>,
    foot: Handle<Mesh>,
}

/// A figure: its entities, how it moves, and the character it is of.
struct Figured {
    of: Of,
    /// The built-in figure's root, the made character's, and (another's) name.
    entities: Vec<Entity>,
    custom: Entity,
    gait: Gait,
    mesh: CustomCharacterMesh,
    /// Where its head is in the renderer, for its name.
    head: Vec3,
    /// Where it holds what it carries, which way it is turned, and how tall it is drawn.
    arms: (Vec3, Quat, f32),
}

/// Every figure there is.
#[derive(Resource)]
pub struct Figures {
    parts: Parts,
    own: Figured,
    others: BTreeMap<String, Figured>,
    trails: Trails,
    made: u32,
}

/// What the figures are made of, and the player's own (`me`: as the others in a shared world see them).
pub fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>, me: Option<&str>) {
    let parts = Parts::new(meshes, materials);
    let shirt = materials.add(shirt_of(me));
    let own = parts.figure(commands, OWN, &shirt);
    commands.insert_resource(Figures { parts, own, others: BTreeMap::new(), trails: Trails::default(), made: 0 });
}

impl Figures {
    /// Where another holds what they carry, which way they are turned, and how tall they are drawn.
    pub fn arms_of(&self, who: &str) -> Option<(Vec3, Quat, f32)> {
        self.others.get(who).map(|f| f.arms)
    }
}

impl Parts {
    fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Parts {
        // A made character is drawn with it: its vertices' colours, lit, seen from both sides (a cape or an
        // ear may be a single sheet).
        let look = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.82, double_sided: true, cull_mode: None, ..default() });
        let mut paint = |r: f32, g: f32, b: f32, rough: f32| {
            materials.add(StandardMaterial { base_color: Color::srgb(r, g, b), perceptual_roughness: rough, ..default() })
        };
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
        Parts { look, trousers, skin, hair, shoes, dark, torso, pelvis, head, cap, eye, nose, upper_arm, forearm, hand, thigh, shin, foot }
    }

    /// A figure made, in a shirt of its own, standing at the origin, hidden until placed.
    fn figure(&self, commands: &mut Commands, of: Of, shirt: &Handle<StandardMaterial>) -> Figured {
        let Parts { trousers, skin, hair, shoes, dark, torso, pelvis, head, cap, eye, nose, upper_arm, forearm, hand, thigh, shin, foot, .. } = self;
        // No mesh of its own: a made character's parts are its children, drawn with this.
        let custom = commands.spawn((CustomFigure, of, Transform::default(), Visibility::Hidden)).id();
        let part = |mesh: &Handle<Mesh>, material: &Handle<StandardMaterial>, at: Vec3| (Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), Transform::from_translation(at));

        let mut root = commands.spawn((Figure, of, Transform::default(), Visibility::Hidden));
        root.with_children(|root| {
            // The hips, 0.95 up: everything hangs from them.
            root.spawn((Transform::from_xyz(0.0, 0.95, 0.0), Visibility::Inherited)).with_children(|hips| {
                hips.spawn(part(pelvis, trousers, Vec3::new(0.0, -0.01, 0.0)));
                hips.spawn((Joint::Chest, of, Transform::from_xyz(0.0, 0.02, 0.0), Visibility::Inherited)).with_children(|chest| {
                    chest.spawn((Mesh3d(torso.clone()), MeshMaterial3d(shirt.clone()), Transform::from_xyz(0.0, 0.27, 0.0).with_scale(Vec3::new(1.15, 1.0, 0.75))));
                    chest.spawn((Joint::Neck, of, Transform::from_xyz(0.0, 0.53, 0.0), Visibility::Inherited)).with_children(|neck| {
                        neck.spawn(part(head, skin, Vec3::new(0.0, 0.10, 0.0)));
                        // Hair over the top and back; the face is to -z.
                        neck.spawn((Mesh3d(cap.clone()), MeshMaterial3d(hair.clone()), Transform::from_xyz(0.0, 0.13, 0.02).with_scale(Vec3::new(1.0, 0.86, 1.0))));
                        for side in [Side::Left, Side::Right] {
                            neck.spawn(part(eye, dark, Vec3::new(0.042 * side.x(), 0.115, -0.103)));
                        }
                        neck.spawn(part(nose, skin, Vec3::new(0.0, 0.085, -0.115)));
                    });
                    for side in [Side::Left, Side::Right] {
                        chest.spawn((Joint::Shoulder(side), of, Transform::from_xyz(0.235 * side.x(), 0.43, 0.0), Visibility::Inherited)).with_children(|shoulder| {
                            shoulder.spawn(part(upper_arm, shirt, Vec3::new(0.0, -0.14, 0.0)));
                            shoulder.spawn((Joint::Elbow(side), of, Transform::from_xyz(0.0, -0.29, 0.0), Visibility::Inherited)).with_children(|elbow| {
                                elbow.spawn(part(forearm, skin, Vec3::new(0.0, -0.13, 0.0)));
                                elbow.spawn(part(hand, skin, Vec3::new(0.0, -0.27, 0.0)));
                            });
                        });
                    }
                });
                // Hip 0.91 up, knee 0.48, ankle 0.08 (`gait::Leg::PERSON`): the foot turns at the
                // ankle, so it lies flat on the ground while planted.
                for side in [Side::Left, Side::Right] {
                    hips.spawn((Joint::Hip(side), of, Transform::from_xyz(0.1 * side.x(), -0.04, 0.0), Visibility::Inherited)).with_children(|hip| {
                        hip.spawn(part(thigh, trousers, Vec3::new(0.0, -0.21, 0.0)));
                        hip.spawn((Joint::Knee(side), of, Transform::from_xyz(0.0, -0.43, 0.0), Visibility::Inherited)).with_children(|knee| {
                            knee.spawn(part(shin, trousers, Vec3::new(0.0, -0.19, 0.0)));
                            knee.spawn((Joint::Ankle(side), of, Transform::from_xyz(0.0, -0.40, 0.0), Visibility::Inherited)).with_children(|ankle| {
                                ankle.spawn(part(foot, shoes, Vec3::new(0.0, -0.045, -0.04)));
                            });
                        });
                    });
                }
            });
        });
        let root = root.id();
        Figured { of, entities: vec![root, custom], custom, gait: Gait::default(), mesh: CustomCharacterMesh::default(), head: Vec3::ZERO, arms: (Vec3::ZERO, Quat::IDENTITY, DRAWN_AS) }
    }
}

/// The way from `a` to `b`, the shorter way round.
fn turn(a: f32, b: f32) -> f32 {
    (b - a + PI).rem_euclid(TAU) - PI
}

fn quat(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3])
}

/// Where a figure is drawn and how it stands.
struct Stands {
    /// Its feet (its seat, sitting) in the renderer, and which way it is turned.
    at: Vec3,
    rotation: Quat,
    /// How tall it is against the player whose window it is.
    size: f32,
    pose: Pose,
}

/// What a figure is drawn from.
struct Seen<'a> {
    world: &'a World,
    who: &'a str,
    body: &'a Body,
    /// Where its feet are drawn, and its seat if it sits.
    feet: [f64; 3],
    seat: [f64; 3],
    /// What it goes with is drawn moved so.
    riding: Option<Shift>,
}

impl Figured {
    /// Poses the figure of who is `seen`, `dt` after it last was, in the window of `player`.
    fn stands(&mut self, seen: &Seen, player: &Player, dt: f32) -> Stands {
        let Seen { world, who, body: b, feet: drawn, seat, riding } = *seen;
        let person = Build::person();
        let build = self.mesh.build.as_ref().unwrap_or(&person);
        let h = b.size;
        let sitting = b.seat.is_some();
        let g = &mut self.gait;
        // Holding a handle (phase M), the body is brought along by what it pushes: it walks as fast as
        // it goes, facing the way that goes.
        let holding = world.seat_of(who).is_none().then(|| world.work_of(who)).flatten();
        let pushed = holding.and_then(|(id, _)| world.find(id)).map(|pl| pl.transform().local_to_world_dir([0.0, 0.0, -1.0]));
        // How fast a handle brings it along is how fast its feet are drawn going (they themselves go
        // a tick at a time, and its gait went with them, a step and a stand).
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
        // units, the player's own figure always a person's height.
        let eye = player.origin;
        let scale = (DRAWN_AS / player.body.size) as f64;
        let size = h / player.body.size;
        let at = Vec3::new(((seat[0] - eye[0]) * scale) as f32, ((seat[1] - eye[1]) * scale) as f32, ((seat[2] - eye[2]) * scale) as f32);
        // Sat in an element, it leans as its seat does, about its seat (drawn upright, its legs went
        // through a quadcopter's floor as it pitched).
        let leaning = b.seat.and_then(|s| s.element).and_then(|(id, _)| world.find(id)).map_or(Quat::IDENTITY, |pl| {
            let q = Quat::from_array(pl.transform().rot).normalize();
            let leaning = Quat::from_rotation_arc(Vec3::Y, (q * Vec3::Y).normalize());
            let leaning = riding.map_or(leaning, |s| s.rotation(leaning));
            if leaning.is_finite() { leaning } else { Quat::IDENTITY }
        });
        let at = at + leaning * (Vec3::Y * pose.lift * DRAWN_AS * size);
        self.head = at + leaning * (Vec3::Y * DRAWN_AS * size * 1.12);
        let (turned, tall) = (leaning * Quat::from_rotation_y(g.facing), DRAWN_AS * size);
        self.arms = (at + turned * (Vec3::new(0.0, 0.62, -0.36) * tall), turned, tall);
        Stands { at, rotation: turned * quat(pose::turn(CharJoint::Root, &pose)), size, pose }
    }

    /// The made character's parts, built again whenever who it is of becomes another (or is held to
    /// another height by an area's caps).
    fn rebuild(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>, look: &Handle<StandardMaterial>, active: Option<&ActiveCharacter>) {
        let same = match (&self.mesh.key, active) {
            (None, None) => true,
            (Some((m, h, s, p, ht)), Some(a)) => {
                m == &a.module
                    && h == &a.sha256
                    && *s == a.seed
                    && *ht == a.spec.body.height.to_bits()
                    && p.len() == a.params.len()
                    && p.iter().zip(&a.params).all(|(x, y)| *x == y.to_bits())
            }
            _ => false,
        };
        if same {
            return;
        }
        let key = active.map(|a| (a.module.clone(), a.sha256.clone(), a.seed, a.params.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), a.spec.body.height.to_bits()));
        commands.entity(self.custom).despawn_related::<Children>();
        if let Some(active) = active {
            rebuild_custom_parts(commands, self.custom, self.of, meshes, look, &active.spec.body);
        }
        self.mesh.build = active.map(|a| Build::of(&a.spec.body));
        self.mesh.key = key;
    }
}

/// A player's colour, the same in every window.
pub fn colour_of(who: &str) -> Color {
    let n = who.bytes().fold(7u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into()));
    Color::hsl((n % 12) as f32 * 30.0, 0.55, 0.45)
}

/// A player's shirt: in a shared world of their name's colour, so it is the same in every window.
fn shirt_of(who: Option<&str>) -> StandardMaterial {
    let base_color = who.map_or(Color::srgb(0.78, 0.34, 0.20), colour_of);
    StandardMaterial { base_color, perceptual_roughness: 0.8, ..default() }
}

/// Another player's name, to be placed by `names`.
fn name_tag(commands: &mut Commands, of: Of) -> Entity {
    commands
        .spawn((
            NameTag,
            of,
            Text::new(""),
            TextFont { font_size: bevy::text::FontSize::Px(15.0), ..default() },
            TextColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
            TextShadow { offset: Vec2::splat(1.0), ..default() },
            TextLayout::justify(Justify::Center),
            Node { position_type: PositionType::Absolute, max_width: px(360.0), ..default() },
            UiTransform::from_translation(Val2::percent(-50.0, -100.0)),
            Visibility::Hidden,
        ))
        .id()
}

/// A figure's root, to place and show or hide.
type Root = (&'static Of, &'static mut Transform, &'static mut Visibility);

/// Every figure placed where its body is, turned and posed as that moves; the player's own hidden in
/// first person, or when the camera is too close behind to see past it. Who has become a player-made
/// character is drawn as its parts (`spec.body.parts`) in place of the built-in figure, each part
/// hanging from a `CustomJoint` turned by the same pose.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::type_complexity)]
pub fn animate(
    mut commands: Commands,
    time: Res<Time>,
    player: Res<Player>,
    sculpt: Res<Sculpt>,
    world: NonSend<Live>,
    visuals: Res<SceneVisuals>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut figures: ResMut<Figures>,
    mut figure: Query<Root, (With<Figure>, Without<Joint>, Without<CustomFigure>)>,
    mut custom: Query<Root, (With<CustomFigure>, Without<Figure>, Without<Joint>)>,
    mut joints: Query<(&Joint, &Of, &mut Transform), (Without<Figure>, Without<CustomFigure>)>,
    mut custom_joints: Query<(&CustomJoint, &Of, &mut Transform), (Without<Figure>, Without<CustomFigure>, Without<Joint>)>,
) {
    let dt = time.delta_secs().min(0.1);
    let figures = &mut *figures;
    let look = figures.parts.look.clone();
    // How each figure stands, whether it is shown, and how tall the character it is of is made.
    let mut all: HashMap<Of, (Stands, bool, Option<f32>)> = HashMap::new();

    let me = sculpt.player_id.as_str();
    let active = world.0.active_character(me);
    figures.own.rebuild(&mut commands, &mut meshes, &look, active);
    let b = &player.body;
    // Going with what the world's clock moves, drawn where it is drawn (`scene::Motion`).
    let drawn = |p: [f64; 3]| player.riding.map_or(p, |s| s.point(p));
    let own = Seen { world: &world.0, who: me, body: b, feet: drawn(b.feet), seat: drawn(b.seat.map_or(b.feet, |s| s.at)), riding: player.riding };
    let stands = figures.own.stands(&own, &player, dt);
    all.insert(OWN, (stands, player.third && player.back > 0.6, active.map(|a| a.spec.body.height)));

    if let Some(shared) = world.0.shared() {
        let here = |who: &str| who != me && world.0.players.contains_key(who);
        figures.others.retain(|who, f| {
            let stays = here(who);
            if !stays {
                f.entities.iter().for_each(|e| commands.entity(*e).despawn());
            }
            stays
        });
        figures.trails.keep(&here);
        for (who, b) in shared.others() {
            let f = figures.others.entry(who.clone()).or_insert_with(|| {
                figures.made += 1;
                let mut f = figures.parts.figure(&mut commands, Of(figures.made), &materials.add(shirt_of(Some(who))));
                f.entities.push(name_tag(&mut commands, f.of));
                f.entities.push(tiny_mark(&mut commands, f.of, colour_of(who)));
                f
            });
            let active = world.0.active_character(who);
            f.rebuild(&mut commands, &mut meshes, &look, active);
            let riding = crate::riding(&world.0, who, b, &visuals);
            let at = b.seat.map_or(b.feet, |s| s.at);
            let at = match riding {
                Some(shift) => {
                    let at = shift.point(at);
                    figures.trails.put(who, at);
                    at
                }
                None => figures.trails.drawn(who, at, b.size, time.elapsed_secs_f64()),
            };
            let stands = f.stands(&Seen { world: &world.0, who, body: b, feet: at, seat: at, riding }, &player, dt);
            all.insert(f.of, (stands, true, active.map(|a| a.spec.body.height)));
        }
    }

    for (of, mut t, mut visibility) in &mut figure {
        let Some((s, shown, made)) = all.get(of) else { continue };
        visibility.set_if_neq(if *shown && made.is_none() { Visibility::Visible } else { Visibility::Hidden });
        *t = Transform { translation: s.at, rotation: s.rotation, scale: Vec3::splat(s.size) };
    }
    for (of, mut t, mut visibility) in &mut custom {
        let Some((s, shown, made)) = all.get(of) else { continue };
        visibility.set_if_neq(if *shown && made.is_some() { Visibility::Visible } else { Visibility::Hidden });
        *t = Transform { translation: s.at, rotation: s.rotation, scale: Vec3::splat(s.size * DRAWN_AS / made.unwrap_or(DRAWN_AS).max(1e-4)) };
    }
    for (joint, of, mut t) in &mut joints {
        if let Some((s, ..)) = all.get(of) {
            t.rotation = quat(pose::turn(joint.engine(), &s.pose));
        }
    }
    // A made character's joints turn by the same pose, so its legs and hands move for real.
    for (cj, of, mut t) in &mut custom_joints {
        if let Some((s, ..)) = all.get(of) {
            t.rotation = quat(pose::turn(cj.0, &s.pose));
        }
    }
}

/// The other players' names over their heads, what they are at, and what they just said.
pub fn names(
    figures: Res<Figures>,
    world: NonSend<Live>,
    talk: Res<Talk>,
    camera: Query<(&Camera, &Transform), With<Camera3d>>,
    mut tags: Query<(&Of, &mut Text, &mut Node, &mut Visibility), With<NameTag>>,
) {
    if figures.others.is_empty() {
        return;
    }
    let Ok((camera, eye)) = camera.single() else { return };
    for (of, mut text, mut node, mut visibility) in &mut tags {
        let Some((who, f)) = figures.others.iter().find(|(_, f)| f.of == *of) else { continue };
        let at = (eye.translation.distance(f.head) < NAMED_TO).then(|| camera.world_to_viewport(&GlobalTransform::from(*eye), f.head).ok()).flatten();
        visibility.set_if_neq(if at.is_some() { Visibility::Visible } else { Visibility::Hidden });
        let Some(at) = at else { continue };
        (node.left, node.top) = (px(at.x), px(at.y));
        let showing = world.0.shared().and_then(|s| s.online.shown(who));
        let name = match beside::at_work(&world.0, who, showing) {
            Some(work) => format!("{who}, {work}"),
            None => who.clone(),
        };
        let says = match talk.over(who) {
            Some(said) => format!("\"{said}\"\n{name}"),
            None => name,
        };
        if text.0 != says {
            text.0 = says;
        }
    }
}

fn tiny_mark(commands: &mut Commands, of: Of, colour: Color) -> Entity {
    let ring = Node {
        position_type: PositionType::Absolute,
        width: px(MARK_WIDE),
        height: px(MARK_WIDE),
        border: UiRect::all(px(3.0)),
        border_radius: BorderRadius::MAX,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    };
    let dot = Node { width: px(4.0), height: px(4.0), border_radius: BorderRadius::MAX, ..default() };
    commands
        .spawn((TinyMark, of, ring, BorderColor::all(colour), UiTransform::from_translation(Val2::percent(-50.0, -50.0)), Visibility::Hidden, children![(dot, BackgroundColor(colour))]))
        .id()
}

/// A ring about each other player much smaller than the viewer, near enough to matter: where their
/// head is drawn, whatever lies between (a person cannot see the tiny otherwise).
pub fn tiny_marks(
    figures: Res<Figures>,
    world: NonSend<Live>,
    player: Res<Player>,
    camera: Query<(&Camera, &Transform), With<Camera3d>>,
    mut marks: Query<(&Of, &mut Node, &mut Visibility), With<TinyMark>>,
) {
    let Some(shared) = world.0.shared() else { return };
    let Ok((camera, eye)) = camera.single() else { return };
    let me = &player.body;
    for (of, mut node, mut visibility) in &mut marks {
        let Some((who, f)) = figures.others.iter().find(|(_, f)| f.of == *of) else { continue };
        let Some((_, b)) = shared.others().find(|(w, _)| *w == who) else { continue };
        let far = (0..3).map(|k| (b.feet[k] - me.feet[k]).powi(2)).sum::<f64>().sqrt();
        let marked = b.size < MARKED_BELOW * me.size && far < MARKED_WITHIN * f64::from(me.size);
        let at = marked.then(|| camera.world_to_viewport(&GlobalTransform::from(*eye), f.head).ok()).flatten();
        visibility.set_if_neq(if at.is_some() { Visibility::Visible } else { Visibility::Hidden });
        if let Some(at) = at {
            (node.left, node.top) = (px(at.x), px(at.y));
        }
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
fn rebuild_custom_parts(commands: &mut Commands, root: Entity, of: Of, meshes: &mut Assets<Mesh>, material: &Handle<StandardMaterial>, body: &BodySpec) {
    let mut joints: HashMap<CharJoint, (Entity, Vec3)> = HashMap::new();
    for r in body.rig() {
        let (parent, from) = r.parent.and_then(|p| joints.get(&p).copied()).unwrap_or((root, Vec3::ZERO));
        let pivot = Vec3::from_array(r.pivot);
        let joint = commands.spawn((CustomJoint(r.joint), of, Transform::from_translation(pivot - from), Visibility::Inherited, ChildOf(parent))).id();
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
