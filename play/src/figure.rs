//! The player, seen: a figure of a person drawn where the body is, walking, running, jumping,
//! falling, sitting and standing as the body does, and turning to face the way it goes.
//!
//! It is a person made in Blender (`play/figure/`: a 17-year-old in a t-shirt, jeans and sneakers),
//! 1.72 m to the top of his hair, and never scaled: the world is drawn scaled so the player is always
//! that tall (`DRAWN_AS`), so the same figure works at every size. His skin hangs from a skeleton
//! whose chest, neck, arms, wrists, legs, ankles and toes are turned every frame as
//! `plateau_engine::pose` says from the ground and the body's motion: how fast it goes
//! against its own walking and running paces, whether it is on the ground, whether it sits. In a
//! shared world his t-shirt is the player's colour, so each is told apart. A made character is drawn in its place from its own parts, turned by the same pose, each
//! vertex the colour of its tint (as `plateau_engine::look` draws its sheet).
//!
//! In a shared world (`shared`) every other player is drawn the same way, as tall as they are to this
//! one, between where the server last told of them, their name over them.

use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::gltf::{GltfAssetLabel, GltfMaterialName};
use bevy::mesh::morph::MorphWeights;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use plateau_engine::MeshData;
use plateau_engine::character::{BodySpec, Joint as CharJoint};
use plateau_engine::pose::{self, Build, Motion, Moving, Pose};

use plateau_engine::body::Body;
use plateau_engine::live::{ActiveCharacter, World};

use crate::beside::{self, Talk};
use crate::carry::Grasp;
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

/// How far off, in heights, where another's feet rest as they sit is looked for.
const FEET_SEEN: f32 = 20.0;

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

/// Custom procedural character mesh (`plateau:character@0.3.0`) shown in place of `Figure` when
/// the player adopts a character via `Action::Become`. Its mesh parts hang from `CustomJoint`
/// child entities, turned every frame by the same pose as the figure's `Bone`s.
#[derive(Component)]
pub struct CustomFigure;

/// One joint of a custom character's articulated mesh: an entity whose rotation is driven every
/// frame from the same pose as the figure's bones.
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

/// The figure as made in Blender (`play/figure/make_figure.py`), its textures inside it.
const FIGURE: &str = "embedded://plateau_play/figure.glb";

/// The skinned rig also articulates fingers, wrists and toes beyond the character module's contract.
#[derive(Clone, Copy)]
enum RigJoint {
    Body(CharJoint),
    Wrist(usize),
    Finger(f32),
    Toe(usize),
}

/// How far a thigh is turned forward in each of the t-shirt's shapes, but as it hangs (0): the figure
/// has two of each, its left side's and its right side's (`play/figure/hem.py`, which has the same).
const HEMS: [f32; 7] = [-0.6, 0.4, 0.8, 1.2, 1.6, 2.0, 2.4];

/// The figure's t-shirt, shown in its shapes as the thighs are turned.
#[derive(Component)]
pub struct Hem;

/// How much of each of its shapes the t-shirt shows with the thighs in `pose`: on each side the two
/// next to how the thigh is turned. So the hem gathers at the waist as one sits, and lies off the jeans.
fn hem(pose: &Pose) -> [f32; 2 * HEMS.len()] {
    let mut shown = [0.0; 2 * HEMS.len()];
    for i in 0..2 {
        let turned = pose.hip[i] + THIGH_REST * bend(pose, i);
        // As it hangs is between the first and the others.
        let at = |k: usize| if k == 1 { 0.0 } else { HEMS[k - (k > 1) as usize] };
        let turned = turned.clamp(at(0), at(HEMS.len()));
        let k = (0..HEMS.len() - 1).find(|&k| turned < at(k + 1)).unwrap_or(HEMS.len() - 1);
        let over = (turned - at(k)) / (at(k + 1) - at(k));
        for (k, share) in [(k, 1.0 - over), (k + 1, over)] {
            if k != 1 {
                shown[2 * (k - (k > 1) as usize) + i] = share;
            }
        }
    }
    shown
}

/// What of the thigh's bend at rest is undone for a bent leg.
const THIGH_REST: f32 = -0.090;

/// How far a leg is bent, for undoing what its bones are bent at rest.
fn bend(pose: &Pose, leg: usize) -> f32 {
    (-pose.knee[leg] / 0.25).clamp(0.0, 1.0)
}

impl RigJoint {
    fn rotation(self, pose: &Pose, leg_roll: [f32; 2]) -> Quat {
        match self {
            // The forearm takes part of the hand's roll, so the wrist is not wrung.
            Self::Wrist(i) => Quat::from_rotation_y(0.6 * pose.roll[i]) * Quat::from_rotation_x(pose.wrist[i]),
            Self::Finger(side) => Quat::from_rotation_z(side * pose.curl),
            Self::Toe(i) => Quat::from_rotation_x(pose.toe[i]),
            Self::Body(joint) => {
                // In the .glb the thigh already points 0.090 rad forward and the
                // calf 0.075 back. IK starts straight. Undo the rest bend down the
                // chain, keeping the sole angle and a little give when standing.
                let offset = match joint {
                    CharJoint::Hip(_) => THIGH_REST,
                    CharJoint::Knee(_) => 0.165,
                    CharJoint::Ankle(_) => -0.075,
                    _ => 0.0,
                };
                let bend = joint.limb_index().map_or(0.0, |i| bend(pose, i as usize));
                let rotation = Quat::from_rotation_x(offset * bend) * quat(pose::turn(joint, pose));
                match joint {
                    CharJoint::Hip(i) => Quat::from_rotation_z(leg_roll[i as usize]) * rotation,
                    CharJoint::Elbow(i) => rotation * Quat::from_rotation_y(0.4 * pose.roll[i as usize]),
                    CharJoint::Ankle(i) => {
                        // Undo the hip roll in the pitched shin's frame. The sole
                        // keeps its own heel-to-toe and terrain angles.
                        let i = i as usize;
                        let shin = Quat::from_rotation_x(pose.hip[i] + pose.knee[i] + 0.075 * bend);
                        shin.inverse() * Quat::from_rotation_z(-leg_roll[i]) * shin * rotation
                    }
                    _ => rotation,
                }
            }
        }
    }
}

/// The engine's joint a bone of the figure's skeleton (MPFB's game-engine rig) is turned as, its
/// `_l` side the figure's left (limb 0).
fn joint_of(bone: &str) -> Option<RigJoint> {
    let (name, limb) = match bone.rsplit_once('_') {
        Some((name, "l")) => (name, Some(0)),
        Some((name, "r")) => (name, Some(1)),
        _ => (bone, None),
    };
    Some(RigJoint::Body(match (name, limb) {
        ("hand", Some(i)) => return Some(RigJoint::Wrist(i as usize)),
        (name, Some(i)) if matches!(name.split_once('_'), Some(("index" | "middle" | "ring" | "pinky", "01" | "02" | "03"))) => {
            return Some(RigJoint::Finger(if i == 0 { 1.0 } else { -1.0 }));
        }
        ("ball", Some(i)) => return Some(RigJoint::Toe(i as usize)),
        ("spine_01", None) => CharJoint::Chest,
        ("neck_01", None) => CharJoint::Neck,
        ("upperarm", Some(i)) => CharJoint::Shoulder(i),
        ("lowerarm", Some(i)) => CharJoint::Elbow(i),
        ("thigh", Some(i)) => CharJoint::Hip(i),
        ("calf", Some(i)) => CharJoint::Knee(i),
        ("foot", Some(i)) => CharJoint::Ankle(i),
        _ => return None,
    }))
}

/// A bone of the figure turned every frame as the engine's joint of the same name.
///
/// The pose's turns are about the figure's own axes, for a figure whose joints rest unturned; a
/// bone rests turned (`rest`, from its parent) inside parents that are turned (`about`: all of them
/// together, from the figure's root). Turned by `q` about the figure's axes, the bone is then
/// `about⁻¹ · q · about · rest` from its parent.
#[derive(Component, Clone, Copy)]
pub struct Bone {
    joint: RigJoint,
    about: Quat,
    rest: Quat,
}

impl Bone {
    fn turned(&self, q: Quat) -> Quat {
        self.about.inverse() * q * self.about * self.rest
    }
}

/// The figure's scene, put in a figure's root: whose it is, and the colour of its t-shirt (as made
/// when `None`).
#[derive(Component, Clone, Copy)]
struct Dressed {
    of: Of,
    shirt: Option<Color>,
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
    figure: Handle<WorldAsset>,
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
    /// Where the hand is that holds something by its grip.
    grasp: Option<Grasp>,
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
pub fn spawn(commands: &mut Commands, assets: &AssetServer, materials: &mut Assets<StandardMaterial>, me: Option<&str>) {
    let parts = Parts::new(assets, materials);
    let own = parts.figure(commands, OWN, shirt_of(me));
    commands.insert_resource(Figures { parts, own, others: BTreeMap::new(), trails: Trails::default(), made: 0 });
}

impl Figures {
    /// Where another holds what they carry, which way they are turned, and how tall they are drawn.
    pub fn arms_of(&self, who: &str) -> Option<(Vec3, Quat, f32)> {
        self.others.get(who).map(|f| f.arms)
    }

    /// Where the hand is another holds something with by its grip.
    pub fn grasp_of(&self, who: &str) -> Option<Grasp> {
        self.others.get(who)?.grasp
    }

    /// The same of the player's own figure.
    pub fn own_grasp(&self) -> Option<Grasp> {
        self.own.grasp
    }
}

impl Parts {
    fn new(assets: &AssetServer, materials: &mut Assets<StandardMaterial>) -> Parts {
        // A made character is drawn with it: its vertices' colours, lit, seen from both sides (a cape or an
        // ear may be a single sheet).
        let look = materials.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.82, double_sided: true, cull_mode: None, ..default() });
        let figure = assets.load(GltfAssetLabel::Scene(0).from_asset(FIGURE));
        Parts { look, figure }
    }

    /// A figure made, in a t-shirt of its own colour, standing at the origin, hidden until placed.
    fn figure(&self, commands: &mut Commands, of: Of, shirt: Option<Color>) -> Figured {
        // No mesh of its own: a made character's parts are its children, drawn with this.
        let custom = commands.spawn((CustomFigure, of, Transform::default(), Visibility::Hidden)).id();
        let root = commands.spawn((Figure, of, Transform::default(), Visibility::Hidden)).id();
        // Made facing +z (glTF's front), turned to face -z as the figure does.
        commands
            .spawn((WorldAssetRoot(self.figure.clone()), Dressed { of, shirt }, Transform::from_rotation(Quat::from_rotation_y(PI)), Visibility::Inherited, ChildOf(root)))
            .observe(dress);
        Figured { of, entities: vec![root, custom], custom, gait: Gait::default(), mesh: CustomCharacterMesh::default(), head: Vec3::ZERO, arms: (Vec3::ZERO, Quat::IDENTITY, DRAWN_AS), grasp: None }
    }
}

/// A figure's scene, once spawned: each bone the pose turns told how it rests, its t-shirt dyed,
/// and its hair, brows and lashes cut out where they are clear (made blended, they would be sorted
/// against each other, and cast no shadow).
#[allow(clippy::type_complexity)]
fn dress(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    dressed: Query<(&Dressed, &Transform)>,
    children: Query<&Children>,
    shaped: Query<(), With<MorphWeights>>,
    nodes: Query<(Option<&Name>, &Transform, Option<&GltfMaterialName>, Option<&MeshMaterial3d<StandardMaterial>>)>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok((&Dressed { of, shirt }, turned)) = dressed.get(ready.entity) else { return };
    let mut dyed = None;
    // Down from the scene's root, each node's parents' turns all together.
    let mut stack: Vec<(Entity, Quat)> = children.get(ready.entity).map(|c| c.iter().map(|e| (e, turned.rotation)).collect()).unwrap_or_default();
    while let Some((e, about)) = stack.pop() {
        let Ok((name, t, material_name, material)) = nodes.get(e) else { continue };
        if let Some(joint) = name.and_then(|n| joint_of(n.as_str())) {
            commands.entity(e).insert((Bone { joint, about, rest: t.rotation }, of));
        }
        if shaped.contains(e) {
            commands.entity(e).insert((Hem, of));
        }
        if let (Some(material_name), Some(material)) = (material_name, material) {
            match material_name.0.as_str() {
                "shirt" => {
                    if let Some(colour) = shirt {
                        let dye = dyed.get_or_insert_with(|| {
                            let made = materials.get(&material.0).cloned().unwrap_or_default();
                            materials.add(StandardMaterial { base_color: colour, ..made })
                        });
                        commands.entity(e).insert(MeshMaterial3d(dye.clone()));
                    }
                }
                "hair" | "brows" | "lashes" => {
                    if let Some(mut m) = materials.get_mut(&material.0).filter(|m| !matches!(m.alpha_mode, AlphaMode::Mask(_))) {
                        m.alpha_mode = AlphaMode::Mask(0.5);
                    }
                }
                _ => {}
            }
        }
        if let Ok(c) = children.get(e) {
            stack.extend(c.iter().map(|c| (c, about * t.rotation)));
        }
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
    leg_roll: [f32; 2],
}

/// What a figure is drawn from.
struct Seen<'a> {
    who: &'a str,
    body: &'a Body,
    /// Where its feet are drawn, and its seat if it sits.
    feet: [f64; 3],
    seat: [f64; 3],
    /// What it goes with is drawn moved so.
    riding: Option<Shift>,
}

static PERSON: std::sync::LazyLock<Build> = std::sync::LazyLock::new(Build::person);

impl Figured {
    fn advance(&mut self, world: &World, seen: &Seen, dt: f32) {
        let Seen { who, body: b, feet: drawn, .. } = *seen;
        let build = self.mesh.build.as_ref().unwrap_or(&PERSON);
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
        if jumped || sitting || self.mesh.build.is_some() {
            g.motion.ground = default();
        }
        let previous = g.facing;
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
        let rate = if jumped || sitting || dt <= 0.0 { 0.0 } else { turn(previous, g.facing) / dt };
        g.motion.turning += (rate.clamp(-4.0, 4.0) - g.motion.turning) * ease(8.0);
    }

    /// Find the floor under the feet of one who sits, in the frame its seat leans in.
    fn sits(&mut self, world: &mut World, b: &Body, dt: f32) {
        let leaning = self.leaning(world, b);
        let build = self.mesh.build.as_ref().unwrap_or(&PERSON);
        let turned = leaning * Quat::from_rotation_y(self.gait.facing);
        self.gait.motion.follow_floor(&mut world.combined(), build, b, turned.to_array(), dt);
    }

    /// How what it sits in leans.
    fn leaning(&self, world: &World, b: &Body) -> Quat {
        b.seat.and_then(|s| s.element).and_then(|(id, _)| world.find(id)).map_or(Quat::IDENTITY, |pl| {
            let q = Quat::from_array(pl.transform().rot).normalize();
            let leaning = Quat::from_rotation_arc(Vec3::Y, (q * Vec3::Y).normalize());
            if leaning.is_finite() { leaning } else { Quat::IDENTITY }
        })
    }

    /// Pose the figure after finding the ground under this frame's stride.
    fn stands(&mut self, world: &World, seen: &Seen, player: &Player) -> Stands {
        let Seen { body: b, seat, riding, .. } = *seen;
        let h = b.size;
        let g = &self.gait;
        let build = self.mesh.build.as_ref().unwrap_or(&PERSON);
        let mut pose = pose::pose(build, &g.motion);
        // What it holds by a grip it holds before it, and moves the arm as it works with it.
        let with = world.held_by(seen.who).and_then(|h| h.hold).filter(|_| world.seat_of(seen.who).is_none());
        let with = with.and_then(|hold| world.hands_of(seen.who, b.size).into_iter().find(|x| x.id == hold.hand));
        if let Some(hand) = &with {
            pose::holding(&mut pose, hand.limb as usize, world.stroke_of(seen.who));
        }

        // Where: the body's feet (or the seat) from where the world is drawn about, in the renderer's
        // units, the player's own figure always a person's height.
        let eye = player.origin;
        let scale = (DRAWN_AS / player.body.size) as f64;
        let size = h / player.body.size;
        let at = Vec3::new(((seat[0] - eye[0]) * scale) as f32, ((seat[1] - eye[1]) * scale) as f32, ((seat[2] - eye[2]) * scale) as f32);
        // Sat in an element, it leans as its seat does, about its seat (drawn upright, its legs went
        // through a quadcopter's floor as it pitched).
        let leaning = self.leaning(world, b);
        let leaning = if b.seat.is_some_and(|s| s.element.is_some()) { riding.map_or(leaning, |s| s.rotation(leaning)) } else { leaning };
        // The sneaker soles extend 18 mm below the exported rig's origin.
        let sole = if self.mesh.build.is_none() { 0.018 * (1.0 - g.motion.sitting) } else { 0.0 };
        let at = at + leaning * (Vec3::Y * (pose.lift * DRAWN_AS + sole) * size);
        self.head = at + leaning * (Vec3::Y * DRAWN_AS * size * 1.12);
        let (turned, tall) = (leaning * Quat::from_rotation_y(g.facing), DRAWN_AS * size);
        self.arms = (at + turned * (Vec3::new(0.0, 0.62, -0.36) * tall), turned, tall);
        let rotation = turned * quat(pose::turn(CharJoint::Root, &pose));
        self.grasp = with.map(|hand| {
            // The built-in figure's as in a body as tall as it is made.
            let (rig, hand, height) = match world.active_character(seen.who) {
                Some(c) => (c.spec.body.rig(), hand, c.spec.body.height),
                None => (pose::person_rig(), plateau_engine::character::Hand::standard(DRAWN_AS)[usize::from(hand.id == 2)].clone(), DRAWN_AS),
            };
            let (middle, along, front) = pose::hand(&rig, &pose, &hand);
            let per = size * DRAWN_AS / height.max(1e-4);
            (at + rotation * (Vec3::from_array(middle) * per), rotation * Vec3::from_array(along), rotation * Vec3::from_array(front))
        });
        let leg_roll = if self.mesh.build.is_none() { g.motion.person_leg_roll(&pose) } else { [0.0; 2] };
        Stands { at, rotation, size, pose, leg_roll }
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

/// A player's t-shirt: in a shared world of their name's colour, so it is the same in every window;
/// alone, as it was made.
fn shirt_of(who: Option<&str>) -> Option<Color> {
    who.map(colour_of)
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
    mut world: NonSendMut<Live>,
    visuals: Res<SceneVisuals>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut figures: ResMut<Figures>,
    mut figure: Query<Root, (With<Figure>, Without<Bone>, Without<CustomFigure>)>,
    mut custom: Query<Root, (With<CustomFigure>, Without<Figure>, Without<Bone>)>,
    mut bones: Query<(&Bone, &Of, &mut Transform), (Without<Figure>, Without<CustomFigure>)>,
    mut custom_joints: Query<(&CustomJoint, &Of, &mut Transform), (Without<Figure>, Without<CustomFigure>, Without<Bone>)>,
    mut hems: Query<(&Of, &mut MorphWeights), With<Hem>>,
) {
    let dt = time.delta_secs().min(0.1);
    let figures = &mut *figures;
    let look = figures.parts.look.clone();
    // How each figure stands, whether it is shown, and how tall the character it is of is made.
    let mut all: HashMap<Of, (Stands, bool, Option<f32>)> = HashMap::new();

    let me = sculpt.player_id.as_str();
    let active = world.0.active_character(me);
    figures.own.rebuild(&mut commands, &mut meshes, &look, active);
    let made = active.map(|a| a.spec.body.height);
    let b = &player.body;
    // Going with what the world's clock moves, drawn where it is drawn (`scene::Motion`).
    let drawn = |p: [f64; 3]| player.riding.map_or(p, |s| s.point(p));
    let feet = drawn(b.feet);
    let seat = drawn(b.seat.map_or(b.feet, |s| s.at));
    let shown = player.third && player.back > 0.6;
    let own = Seen { who: me, body: b, feet, seat, riding: player.riding };
    figures.own.advance(&world.0, &own, dt);
    if shown && made.is_none() && b.on.is_some() && b.seat.is_none() {
        let g = &mut figures.own.gait;
        g.motion.follow_ground(&mut world.0.combined(), b, g.facing, dt);
    } else if shown && b.seat.is_some() {
        figures.own.sits(&mut world.0, b, dt);
    } else if !shown {
        figures.own.gait.motion.ground = default();
    }
    let stands = figures.own.stands(&world.0, &own, &player);
    all.insert(OWN, (stands, shown, made));

    // The floor under the feet of the others who sit near enough for it to be seen.
    let near = f64::from(FEET_SEEN * b.size);
    let seated: Vec<(String, Body)> = world.0.shared().map_or_else(Vec::new, |s| {
        s.others().filter(|(_, o)| o.seat.is_some_and(|s| (0..3).all(|a| (s.at[a] - b.feet[a]).abs() < near.max(f64::from(FEET_SEEN * o.size))))).map(|(who, o)| (who.clone(), o.clone())).collect()
    });
    for (who, b) in &seated {
        if let Some(f) = figures.others.get_mut(who) {
            f.sits(&mut world.0, b, dt);
        }
    }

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
                let mut f = figures.parts.figure(&mut commands, Of(figures.made), shirt_of(Some(who)));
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
            let seen = Seen { who, body: b, feet: at, seat: at, riding };
            f.advance(&world.0, &seen, dt);
            let stands = f.stands(&world.0, &seen, &player);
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
    for (bone, of, mut t) in &mut bones {
        if let Some((s, ..)) = all.get(of) {
            t.rotation = bone.turned(bone.joint.rotation(&s.pose, s.leg_roll));
        }
    }
    for (of, mut shapes) in &mut hems {
        if let Some((s, ..)) = all.get(of) {
            shapes.weights_mut().copy_from_slice(&hem(&s.pose));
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The findings G10 and G70: the thighs came through the t-shirt as one sat, then its hem lay out
    /// along them. It has a shape for how each thigh is turned.
    #[test]
    fn the_hem_goes_from_shape_to_shape_as_the_thighs_turn() {
        let shown = |left: f32, right: f32| {
            let mut pose = Pose::default();
            (pose.hip[0], pose.hip[1]) = (left, right);
            hem(&pose)
        };
        assert_eq!(shown(0.0, 0.0), [0.0; 2 * HEMS.len()], "standing it hangs");
        for (k, by) in HEMS.into_iter().enumerate() {
            let mut one = [0.0; 2 * HEMS.len()];
            one[2 * k] = 1.0;
            assert_eq!(shown(by, 0.0), one, "the left thigh turned {by}");
            one.swap(2 * k, 2 * k + 1);
            assert_eq!(shown(0.0, by), one, "the right thigh turned {by}");
        }
        assert_eq!(shown(-2.0, 3.0), { let mut s = [0.0; 2 * HEMS.len()]; (s[0], s[2 * HEMS.len() - 1]) = (1.0, 1.0); s }, "no further than the last");
        // Between two it is as much of both as it is near them: how far it is said to be turned is how far it is.
        for k in -12..=48 {
            let by = k as f32 * 0.05;
            let is: f32 = shown(by, 0.0).iter().step_by(2).zip(HEMS).map(|(s, at)| s * at).sum();
            assert!((is - by).abs() < 1e-5, "{by}: {is}");
        }
    }

    /// The t-shirt in `figure.glb` has the shapes `hem` shows of it.
    #[test]
    fn the_figure_has_every_shape_of_the_hem() {
        let glb = include_bytes!("figure.glb");
        let long = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + long]).unwrap();
        let shaped: Vec<_> = doc["meshes"].as_array().unwrap().iter().filter(|m| m.get("weights").is_some()).collect();
        assert_eq!(shaped.len(), 1, "play/figure/hem.py has not been run on it");
        assert_eq!(shaped[0]["weights"].as_array().unwrap().len(), 2 * HEMS.len());
        assert_eq!(shaped[0]["extras"]["keys"].as_array().unwrap().iter().map(|k| k.as_f64().unwrap() as f32).collect::<Vec<_>>(), HEMS);
    }

    #[test]
    fn bringing_the_legs_in_keeps_the_soles_on_their_ground_planes() {
        for k in 0..60 {
            for r in [0.0, 0.5, 1.0] {
                let motion = Motion::going(TAU * k as f32 / 60.0, r);
                let mut pose = pose::pose(&PERSON, &motion);
                pose.bank = [0.12, -0.07, 0.0, 0.0];
                let roll = motion.person_leg_roll(&pose);
                for i in [0, 1] {
                    let foot = |angles| {
                        let turn = |joint| RigJoint::Body(joint).rotation(&pose, angles);
                        turn(CharJoint::Hip(i)) * turn(CharJoint::Knee(i)) * turn(CharJoint::Ankle(i))
                    };
                    assert!(foot(roll).abs_diff_eq(foot([0.0; 2]), 1e-5));
                }
            }
        }
    }
}
