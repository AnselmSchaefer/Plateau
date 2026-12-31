//! Building side by side (`WORLD_PLAN.md`, R6), in the window: what the others have in hand, as they
//! aim it (their brush, what they are about to place, what they carry), the plots players hold, and
//! what those near say.
//!
//! - **`4`**: hold a plot about oneself for as long as one builds; in one's own plot, a larger one
//! - **`Shift+4`**: in it, fence it: it is one's own for good, until one lets it go: `Shift+4` in it again,
//!   pressed twice. In another's plot on one's own land, end that; anywhere else, let go of the one
//!   held for a while
//! - **`5`**: let who is looked at (or is nearest) build in one's plot, or no longer
//! - holding a tool, the plots one may not sculpt in at one's size (a tiny's reserve) are drawn as
//!   boxes
//! - **`Enter`**: say something: typed, `Enter` says it, `Esc` does not. Meanwhile no other key does
//!   anything.

use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::picture::COLOURS;
use plateau_engine::{Region, Size, body};
use plateau_engine::edit::{Op, Shape};
use plateau_engine::live::{Action, Land, MOST_STAKE, RuleChange, Stake, World, stake_at};
use plateau_engine::rules::{RolePolicy, tile_of_point};
use plateau_engine::physics::Tool;
use plateau_net::shows::{Doing, MOST_SAID, Showing, TALK_HEARD};

use crate::carry::{self, CarryState};
use crate::figure::{Figures, colour_of};
use crate::place::{PlaceMode, PreviewAssets, preview_mesh_for};
use crate::sculpt::{GhostAssets, Sculpt};
use crate::surface::SurfaceMaterial;
use crate::{Asking, DRAWN_AS, EditCtx, Live, Player, scene};

/// How long what was said is shown over the head of who said it, and in the corner.
const OVER_HEAD: Duration = Duration::from_secs(7);
const IN_CORNER: Duration = Duration::from_secs(25);
/// The most sayings in the corner.
const SAYINGS: usize = 6;
/// How fast what another aims goes where they aim it, a second: shown fifteen times a second, it would
/// jump from each to the next.
const FOLLOWS: f32 = 18.0;
/// How much larger a plot staked again in itself is.
const LARGER: f32 = 1.4;
/// How soon the same key again lets go of a plot held for good.
const SURE_WITHIN: Duration = Duration::from_secs(4);
/// How often at most a plot's rope is laid again over ground that was changed.
const LAID_AGAIN: Duration = Duration::from_secs(2);

// ---- What each has in hand ----

/// What this player has in hand, as the others are to see it.
fn showing(sculpt: &Sculpt, place: &PlaceMode, carry: &CarryState, size: f32, carving: bool) -> Showing {
    let doing = if let Some(item) = &carry.held {
        item.aim.map(|aim| item.target_transform(aim)).map(|tf| Doing::Carries { pos: tf.pos, rot: tf.rot })
    } else if sculpt.active {
        let op = if carving { Op::Carve } else { Op::Add };
        sculpt.aimed(op, size).map(|(shape, at)| Doing::Sculpts { shape, at, material: (!carving).then(|| sculpt.material()) })
    } else if place.active {
        place.aimed(size).map(|(elem, tf)| Doing::Places { module: elem.module.clone(), pos: tf.pos, rot: tf.rot, scale: tf.scale, params: place.params().to_vec() })
    } else {
        None
    };
    Showing { tool: sculpt.tool, doing: doing.unwrap_or(Doing::Nothing) }
}

/// The others are shown what this player has in hand.
pub fn show(sculpt: Res<Sculpt>, place: Res<PlaceMode>, carry: Res<CarryState>, player: Res<Player>, buttons: Res<ButtonInput<MouseButton>>, keys: Res<ButtonInput<KeyCode>>, mut world: NonSendMut<Live>) {
    let Some(shared) = world.0.shared_mut() else { return };
    let carving = buttons.pressed(MouseButton::Right) || keys.pressed(KeyCode::KeyX);
    shared.online.show(&showing(&sculpt, &place, &carry, player.body.size, carving));
}

/// What `who` is at, in words, for over their head.
pub fn at_work(world: &World, who: &str, showing: Option<&Showing>) -> Option<String> {
    if let Some(held) = world.held_by(who) {
        return Some(format!("carrying {}", world.element_name(held.id)));
    }
    let showing = showing?;
    let tool = match showing.tool {
        Tool::Saw => Some("saw"),
        Tool::Pickaxe => Some("pickaxe"),
        Tool::Shovel => Some("shovel"),
        Tool::All | Tool::Hands => None,
    };
    match &showing.doing {
        Doing::Sculpts { material: Some(m), .. } => Some(format!("building with {}", m.name())),
        Doing::Sculpts { material: None, .. } => Some(tool.map_or_else(|| "digging".to_string(), |t| format!("digging, {t} in hand"))),
        Doing::Places { module, .. } => Some(format!("placing {}", world.catalog.get(module).map_or("something", |e| e.name.as_str()))),
        Doing::Carries { .. } | Doing::Nothing => tool.map(|t| format!("{t} in hand")),
    }
}

/// What another has in hand, drawn: where it would go, and, carried, before them.
struct Hands {
    ghost: Entity,
    held: Entity,
    /// What they carry, and its mesh; and what was fastened to it when that was made.
    carried: Option<(u32, scene::Posed)>,
    with: Vec<u32>,
    /// Where the ghost is drawn, on its way to where they aim.
    at: Option<[f64; 3]>,
}

/// A plot, drawn: a rope on posts about it, in its player's colour.
struct Plot {
    rope: Entity,
    stake: Stake,
    /// How many changes the ground had when it was laid, and when that was.
    edits: usize,
    laid: Instant,
}

/// What is drawn of the others beside themselves.
#[derive(Resource)]
pub struct Beside {
    hands: BTreeMap<String, Hands>,
    /// By whose they are, and which of theirs.
    plots: BTreeMap<(String, usize), Plot>,
    /// The reserves drawn, by the rule book's plot id: the box, as drawn, and what draws it.
    reserves: BTreeMap<u32, (Box3, Entity)>,
    /// Shared `(edge, fill)` materials for reserve boxes, created on first use.
    reserve_mats: Option<(Handle<StandardMaterial>, Handle<StandardMaterial>)>,
    surface: Handle<SurfaceMaterial>,
}

impl Beside {
    pub fn new(surface: Handle<SurfaceMaterial>) -> Beside {
        Beside { hands: BTreeMap::new(), plots: BTreeMap::new(), reserves: BTreeMap::new(), reserve_mats: None, surface }
    }
}

/// A point of the world, as it is drawn.
pub(crate) fn drawn_at(player: &Player, p: [f64; 3]) -> Vec3 {
    let scale = f64::from(DRAWN_AS / player.body.size);
    Vec3::from_array([0, 1, 2].map(|k| ((p[k] - player.origin[k]) * scale) as f32))
}

type Drawn = (&'static mut Transform, &'static mut Visibility, &'static mut Mesh3d);

#[derive(Component, Clone)]
pub struct OfAnother;

/// Draws what the others have in hand where they aim it.
#[allow(clippy::too_many_arguments)]
pub fn hands(
    mut commands: Commands,
    time: Res<Time>,
    world: NonSend<Live>,
    player: Res<Player>,
    figures: Res<Figures>,
    place: Res<PlaceMode>,
    brushes: Res<GhostAssets>,
    mut previews: ResMut<PreviewAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut beside: ResMut<Beside>,
    mut drawn: Query<Drawn, With<OfAnother>>,
) {
    let Some(shared) = world.0.shared() else { return };
    let world: &World = &world.0;
    let Beside { hands, surface, .. } = &mut *beside;
    hands.retain(|who, h| {
        let here = world.players.contains_key(who);
        if !here {
            commands.entity(h.ghost).despawn();
            commands.entity(h.held).despawn();
        }
        here
    });
    let scale = DRAWN_AS / player.body.size;
    for (who, _) in shared.others() {
        let h = hands.entry(who.clone()).or_insert_with(|| {
            // Lighter than their shirt: what is drawn in it has its own colours, which it darkens.
            let [r, g, b, _] = colour_of(who).mix(&Color::WHITE, 0.45).to_linear().to_f32_array().map(|c| 1.6 * c);
            let glass = materials.add(StandardMaterial {
                base_color: Color::linear_rgba(r, g, b, 0.45),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            let hidden = (OfAnother, Mesh3d::default(), Transform::default(), Visibility::Hidden, bevy::light::NotShadowCaster);
            Hands {
                ghost: commands.spawn((hidden.clone(), MeshMaterial3d(glass))).id(),
                held: commands.spawn((hidden, MeshMaterial3d(surface.clone()))).id(),
                carried: None,
                with: Vec::new(),
                at: None,
            }
        });
        // What they carry: its mesh made once.
        let holds = world.held_by(who);
        let held = holds.as_ref().map(|held| held.id);
        let with = holds.as_ref().map_or_else(Vec::new, |held| held.with.clone());
        if h.carried.as_ref().map(|(id, _)| *id) != held || h.with != with {
            h.with = with;
            h.carried = held.and_then(|id| {
                Some((id, scene::Posed::new(&world.whole_scene(id)?, [0.0, 0.0, 0.0, 1.0], &mut meshes)?))
            });
        }
        if let (Some((_, posed)), Some(Doing::Carries { rot, .. })) = (&mut h.carried, shared.online.shown(who).map(|s| &s.doing)) {
            posed.turn(*rot, &mut meshes);
        }
        let item = h.carried.as_ref().and_then(|(id, posed)| Some((posed.mesh.clone(), world.find(*id)?.scale, world.physics_of(*id)?)));
        let doing = shared.online.shown(who).map_or(&Doing::Nothing, |s| &s.doing);
        let ghost = match doing {
            Doing::Nothing => None,
            Doing::Sculpts { shape, at, .. } => {
                let (mesh, reach) = brushes.drawn(shape);
                Some((mesh, *at, Quat::IDENTITY, reach))
            }
            // Only what the server lets be placed has been fetched, and is in the palette.
            Doing::Places { module, pos, rot, scale, params } => {
                let elem = place.palette.iter().find(|e| e.module == *module);
                elem.map(|e| (preview_mesh_for(e, params, &mut meshes, &mut previews), *pos, Quat::from_array(*rot).normalize(), Vec3::splat(*scale)))
            }
            Doing::Carries { pos, rot } => item.as_ref().map(|(mesh, s, _)| (mesh.clone(), *pos, Quat::from_array(*rot).normalize(), Vec3::splat(*s))),
        };
        if let Ok((mut t, mut seen, mut mesh)) = drawn.get_mut(h.ghost) {
            match ghost {
                Some((shape, to, rotation, size)) => {
                    let to = to.map(f64::from);
                    let from = h.at.unwrap_or(to);
                    let ease = f64::from(1.0 - (-FOLLOWS * time.delta_secs()).exp());
                    let at = [0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * ease);
                    h.at = Some(at);
                    if mesh.0 != shape {
                        mesh.0 = shape;
                    }
                    *t = Transform { translation: drawn_at(&player, at), rotation, scale: size * scale };
                    seen.set_if_neq(Visibility::Visible);
                }
                None => {
                    h.at = None;
                    seen.set_if_neq(Visibility::Hidden);
                }
            }
        }
        if let Ok((mut t, mut seen, mut mesh)) = drawn.get_mut(h.held) {
            match item.zip(figures.arms_of(who)) {
                Some(((shape, size, physics), (arms, facing, tall))) => {
                    if mesh.0 != shape {
                        mesh.0 = shape;
                    }
                    // No larger than is seen past, as one's own is (`carry::sync_visuals`).
                    let size = size * scale;
                    let shown = size * (0.34 * tall / (physics.world_radius(1.0) * size).max(1e-4)).min(1.0);
                    let rotation = match doing {
                        Doing::Carries { rot, .. } => Quat::from_array(*rot).normalize(),
                        _ => facing,
                    };
                    let by_grip = holds.as_ref().filter(|_| !matches!(doing, Doing::Carries { .. })).and_then(|held| carry::in_grasp(world, held.id, held.hold?, figures.grasp_of(who)?, scale));
                    *t = by_grip.unwrap_or(Transform { translation: arms - rotation * (Vec3::from_array(physics.local_center) * shown), rotation, scale: Vec3::splat(shown) });
                    seen.set_if_neq(Visibility::Visible);
                }
                None => {
                    seen.set_if_neq(Visibility::Hidden);
                }
            }
        }
    }
}

// ---- Plots ----

/// Draws the plots players hold.
pub fn plots(mut commands: Commands, mut world: NonSendMut<Live>, player: Res<Player>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut beside: ResMut<Beside>, mut ropes: Query<(&mut Transform, &mut Mesh3d), With<Rope>>) {
    let world: &mut World = &mut world.0;
    let mut held: Vec<((String, usize), Stake)> = Vec::new();
    for (who, stake) in world.stakes() {
        let which = held.iter().filter(|((p, _), _)| p == who).count();
        held.push(((who.to_string(), which), stake.clone()));
    }
    beside.plots.retain(|who, p| {
        let stays = held.iter().any(|(h, _)| h == who);
        if !stays {
            commands.entity(p.rope).despawn();
        }
        stays
    });
    let edits = world.edits.len();
    for (who, stake) in held {
        let middle = stake.middle().map(f64::from);
        let placed = Transform { translation: drawn_at(&player, middle), scale: Vec3::splat(DRAWN_AS / player.body.size), ..default() };
        match beside.plots.get_mut(&who) {
            None => {
                let [r, g, b, _] = colour_of(&who.0).to_linear().to_f32_array();
                let paint = materials.add(StandardMaterial { base_color: colour_of(&who.0), emissive: LinearRgba::rgb(r * 0.5, g * 0.5, b * 0.5), double_sided: true, cull_mode: None, ..default() });
                let mesh = meshes.add(rope_about(&mut world.combined(), &stake));
                let rope = commands.spawn((Rope, Mesh3d(mesh), MeshMaterial3d(paint), placed)).id();
                beside.plots.insert(who, Plot { rope, stake, edits, laid: Instant::now() });
            }
            Some(plot) => {
                let Ok((mut t, mut mesh)) = ropes.get_mut(plot.rope) else { continue };
                let moved = (plot.stake.lo, plot.stake.hi, plot.stake.is_for_good()) != (stake.lo, stake.hi, stake.is_for_good());
                if moved || (plot.edits != edits && plot.laid.elapsed() > LAID_AGAIN) {
                    mesh.0 = meshes.add(rope_about(&mut world.combined(), &stake));
                    (plot.edits, plot.laid) = (edits, Instant::now());
                }
                plot.stake = stake;
                *t = placed;
            }
        }
    }
}

#[derive(Component)]
pub struct Rope;

// ---- Reserves ----

/// A box's least and greatest corners.
type Box3 = ([f32; 3], [f32; 3]);

#[derive(Component)]
pub struct Reserve;

/// The plots of the rule book where the player may not sculpt at their size (a tiny's reserve, to a
/// person), drawn as boxes while they hold a tool (`WORLD_PLAN.md`, V): what is too small to see
/// is seen before a brush reaches it. A brush from outside carves about one (`Edit::spare`).
#[allow(clippy::too_many_arguments)]
pub fn reserves(
    mut commands: Commands,
    world: NonSend<Live>,
    player: Res<Player>,
    sculpt: Res<Sculpt>,
    place: Res<PlaceMode>,
    carry: Res<CarryState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut beside: ResMut<Beside>,
    mut drawn: Query<(&mut Transform, &mut Visibility), With<Reserve>>,
) {
    let held = sculpt.active || place.active || carry.is_carrying();
    if !held {
        for &(_, e) in beside.reserves.values() {
            if let Ok((_, mut v)) = drawn.get_mut(e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
        return;
    }
    let world: &World = &world.0;
    let size = player.body.size;
    let me = sculpt.player_id.as_str();
    let kept: BTreeMap<u32, Box3> = world
        .rules
        .plots
        .iter()
        .filter(|p| world.rules.plot_refuses_sculpt(me, p, size))
        .map(|p| (p.id, (p.lo, p.hi)))
        .collect();
    beside.reserves.retain(|id, (b, e)| {
        let stays = kept.get(id) == Some(b);
        if !stays {
            commands.entity(*e).despawn();
        }
        stays
    });
    for (id, b) in kept {
        let middle = [0, 1, 2].map(|k| f64::from(0.5 * (b.0[k] + b.1[k])));
        let placed = Transform { translation: drawn_at(&player, middle), scale: Vec3::splat(DRAWN_AS / size), ..default() };
        match beside.reserves.get(&id) {
            Some((_, e)) => {
                if let Ok((mut t, mut v)) = drawn.get_mut(*e) {
                    *t = placed;
                    v.set_if_neq(Visibility::Visible);
                }
            }
            None => {
                let (edge, fill) = beside
                    .reserve_mats
                    .get_or_insert_with(|| {
                        let [r, g, bl] = COLOURS[Size::Tiny as usize].map(|c| c as f32 / 255.0);
                        let edge = materials.add(StandardMaterial {
                            base_color: Color::srgb(r, g, bl),
                            emissive: LinearRgba::rgb(r * 0.8, g * 0.8, bl * 0.8),
                            unlit: true,
                            ..default()
                        });
                        let fill = materials.add(StandardMaterial {
                            base_color: Color::srgba(r, g, bl, 0.18),
                            alpha_mode: AlphaMode::Blend,
                            unlit: true,
                            double_sided: true,
                            cull_mode: None,
                            ..default()
                        });
                        (edge, fill)
                    })
                    .clone();
                let half = Vec3::from_array([0, 1, 2].map(|k| 0.5 * (b.1[k] - b.0[k])));
                let e = commands
                    .spawn((Reserve, placed, Visibility::Visible))
                    .with_children(|r| {
                        r.spawn((Mesh3d(meshes.add(edges_of(half, (0.03 * half.max_element()).max(0.006)))), MeshMaterial3d(edge), bevy::light::NotShadowCaster));
                        r.spawn((Mesh3d(meshes.add(Cuboid::from_size(2.0 * half))), MeshMaterial3d(fill), bevy::light::NotShadowCaster));
                    })
                    .id();
                beside.reserves.insert(id, (b, e));
            }
        }
    }
}

/// The twelve edges of a box of half-size `half` about its middle, as bars `thick` to each side.
pub(crate) fn edges_of(half: Vec3, thick: f32) -> Mesh {
    let mut bars = Bars::default();
    let corner = |i: u32| Vec3::new(if i & 1 == 0 { -half.x } else { half.x }, if i & 2 == 0 { -half.y } else { half.y }, if i & 4 == 0 { -half.z } else { half.z });
    for i in 0..8u32 {
        for bit in [1, 2, 4] {
            if i & bit == 0 {
                bars.add(corner(i), corner(i | bit), thick);
            }
        }
    }
    bars.mesh()
}

/// Posts about `stake`, each on the ground there is, and a rope from each to the next: in metres about
/// its middle. About one held for good, a fence: thicker posts, twice as many, and two rails.
fn rope_about(area: &mut dyn Region, stake: &Stake) -> Mesh {
    let fence = stake.is_for_good();
    let a_side: usize = if fence { 8 } else { 4 };
    let (half, middle) = (stake.half(), stake.middle());
    let (tall, thick) = (0.13 * half, if fence { 0.012 } else { 0.008 } * half);
    let mut tops = Vec::with_capacity(4 * a_side);
    let mut bars = Bars::default();
    for k in 0..4 * a_side {
        let along = 2.0 * half * (k % a_side) as f32 / a_side as f32 - half;
        let (x, z) = [(along, -half), (half, along), (-along, half), (-half, -along)][k / a_side];
        // Looked for from knee height first, so that it runs under a bench or a bough and not over it;
        // up a slope, from higher. In a rock there is no telling: it stands as high as the middle.
        let y = [0.15, 1.0].into_iter().find_map(|up| {
            let from = [middle[0] + x, middle[1] + up * half, middle[2] + z].map(f64::from);
            let hit = body::look(area, from, [0.0, -1.0, 0.0], (0.4 * half).min(DRAWN_AS), 2.0 * half).ok().flatten()?;
            (from[1] - hit[1] > 0.01 * f64::from(half)).then_some((hit[1] - f64::from(middle[1])) as f32)
        });
        let y = y.unwrap_or(0.0);
        bars.add(Vec3::new(x, y - 0.3 * tall, z), Vec3::new(x, y + tall, z), 1.6 * thick);
        tops.push(Vec3::new(x, y + 0.9 * tall, z));
    }
    for (k, a) in tops.iter().enumerate() {
        let b = tops[(k + 1) % tops.len()];
        bars.add(*a, b, 0.7 * thick);
        if fence {
            let down = Vec3::Y * (0.45 * tall);
            bars.add(*a - down, b - down, 0.7 * thick);
        }
    }
    bars.mesh()
}

/// Square bars, gathered into one mesh.
#[derive(Default)]
struct Bars {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl Bars {
    fn add(&mut self, a: Vec3, b: Vec3, thick: f32) {
        let along = (b - a).normalize_or(Vec3::Y);
        let side = along.any_orthonormal_vector();
        let other = along.cross(side);
        for n in [side, other, -side, -other] {
            let across = along.cross(n) * thick;
            let base = self.positions.len() as u32;
            self.positions.extend([a - across, a + across, b + across, b - across].map(|p| (p + n * thick).to_array()));
            self.normals.extend([n.to_array(); 4]);
            self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        }
    }

    fn mesh(self) -> Mesh {
        let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        out.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        out.insert_indices(Indices::U32(self.indices));
        out
    }
}

/// `4`, `Shift+4` and `5`: a plot held, let go, and shared.
pub(crate) fn plot_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let [plot, guest] = [KeyCode::Digit4, KeyCode::Digit5].map(|k| !a.ctrl && a.keys.just_pressed(k));
    if !plot && !guest {
        return;
    }
    let Some(shared) = ctx.world.0.shared() else { return player.say("a plot is held in a world shared with others: here all is yours") };
    let me = ctx.sculpt.player_id.clone();
    let feet = player.body.feet.map(|c| c as f32);
    let world: &World = &shared.online.replica.world;
    let own = world.stake_meant(&me, player.body.feet);
    let action = if guest {
        let looked_at = looked_at(shared.others().map(|(who, b)| (who.as_str(), b.eye())), a.pivot, a.dir);
        let Some(who) = looked_at else { return player.say("no one is near to let build here (5)") };
        Action::Welcome { who: who.to_string(), may: !own.is_some_and(|s| s.guests.contains(who)) }
    } else if a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        let here = world.stakes().find(|(_, s)| s.contains(feet));
        match here {
            Some((who, s)) if who == me && !s.is_for_good() => Action::Fence,
            // Held for good, it is not let go by one press too many.
            Some((who, _)) if who == me => {
                if player.lets_go.take().is_none_or(|asked| asked.elapsed() > SURE_WITHIN) {
                    player.lets_go = Some(Instant::now());
                    return player.say("this plot is yours for good: Shift+4 again lets it go");
                }
                Action::Unstake { whose: None }
            }
            Some((who, _)) => Action::Unstake { whose: Some(who.to_string()) },
            None => Action::Unstake { whose: None },
        }
    } else {
        match own.filter(|s| s.contains(feet)) {
            Some(s) if s.half() >= 0.999 * MOST_STAKE * player.body.size => return player.say("your plot is as large as one may be"),
            Some(s) => Action::Stake { at: s.middle(), half: (LARGER * s.half()).min(MOST_STAKE * player.body.size) },
            None => stake_at(&player.body, None),
        }
    };
    ctx.apply(player, action);
}

/// The role `7` gives.
const BUILDER: &str = "builder";

/// `7`: the player looked at given building on the tile one stands on (its `builder` role, named
/// if it is not), or no longer; `Shift+7`: the tile opened to everyone, or closed again (V: what
/// others get, the owner says). The tile's owner's alone.
pub(crate) fn role_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    if a.ctrl || !a.keys.just_pressed(KeyCode::Digit7) {
        return;
    }
    let feet = player.body.feet.map(|c| c as f32);
    let land = Land::Tile(tile_of_point(feet));
    let world: &World = &ctx.world.0;
    if a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        let open = world.visitors_of(land) == Some(RolePolicy::builder());
        let to = if open { RolePolicy::floor() } else { RolePolicy::builder() };
        ctx.apply(player, Action::Rule { land, change: RuleChange::Visitors(to) });
        return;
    }
    let Some(shared) = ctx.world.0.shared() else { return player.say("a role is given in a world shared with others: here all is yours") };
    let looked = looked_at(shared.others().map(|(who, b)| (who.as_str(), b.eye())), a.pivot, a.dir).map(str::to_string);
    let Some(who) = looked else { return player.say("no one is near to give building to (7)") };
    let roles = ctx.world.0.roles_of(land);
    let named = roles.is_some_and(|r| r.contains_key(BUILDER));
    let has = roles.and_then(|r| r.get(BUILDER)).is_some_and(|r| r.members.contains(&who));
    if !named {
        let change = RuleChange::Role { name: BUILDER.into(), policy: Some(RolePolicy::builder()) };
        if !ctx.apply(player, Action::Rule { land, change }).is_done() {
            return;
        }
    }
    ctx.apply(player, Action::Rule { land, change: RuleChange::Member { role: BUILDER.into(), who, may: !has } });
}

/// Who of `others` (by name, and where their eyes are) is looked at from `from` along `dir`, or else
/// is nearest: as near as one is heard.
pub(crate) fn looked_at<'a>(others: impl Iterator<Item = (&'a str, [f64; 3])>, from: [f64; 3], dir: [f32; 3]) -> Option<&'a str> {
    let near = others.filter_map(|(who, at)| {
        let to = [0, 1, 2].map(|k| at[k] - from[k]);
        let far = to.iter().map(|c| c * c).sum::<f64>().sqrt();
        let along = (0..3).map(|k| to[k] * f64::from(dir[k])).sum::<f64>() / far.max(1e-6);
        (far <= TALK_HEARD).then_some((who, along < 0.96, far))
    });
    near.min_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2))).map(|(who, ..)| who)
}

/// The plots near `feet`, in words for the HUD, a line each.
pub fn plots_near(world: &World, me: &str, feet: [f64; 3]) -> String {
    let at = feet.map(|c| c as f32);
    let mut s = String::new();
    for (who, stake) in world.stakes() {
        let left = world.stake_left(stake).map(|left| (left / 60.0).ceil());
        let middle = stake.middle();
        let far = (middle[0] - at[0]).hypot(middle[2] - at[2]);
        if who == me {
            let here = stake.contains(at);
            // One held for good far off is no news.
            if left.is_none() && !here && far > 4.0 * stake.half() {
                continue;
            }
            let with = if stake.guests.is_empty() { String::new() } else { format!(" with {}", stake.guests.iter().map(String::as_str).collect::<Vec<_>>().join(", ")) };
            let wide = plateau_engine::laws::length(2.0 * stake.half());
            s += &match left {
                Some(left) if here => format!("\nyour plot{with}: {wide} wide, {left:.0} min more unless you build  (4 larger, Shift+4 yours for good, 5 let someone build)"),
                Some(left) => format!("\nyour plot{with}: {wide} wide, {left:.0} min more unless you build  (Shift+4 lets it go)"),
                None if here => format!("\nyour plot{with}, for good: {wide} wide  (4 larger, Shift+4 twice lets it go, 5 let someone build)"),
                None => format!("\nyour plot{with}, for good: {far:.0} m {}", crate::flags::compass(feet, middle.map(f64::from))),
            };
            continue;
        }
        if far > 4.0 * stake.half() {
            continue;
        }
        let may = if stake.guests.contains(me) { "you may build in it" } else { "only they build in it" };
        let place = if stake.contains(at) { "here".to_string() } else { format!("{far:.0} m {}", crate::flags::compass(feet, middle.map(f64::from))) };
        s += &format!("\n{who}'s plot, {place}: {may}, {}", left.map_or("theirs for good".to_string(), |left| format!("{left:.0} min more")));
    }
    s
}

// ---- Talk ----

struct Saying {
    who: String,
    text: String,
    at: Instant,
}

/// What is being typed, and what was said lately.
#[derive(Resource, Default)]
pub struct Talk {
    typing: Option<String>,
    said: VecDeque<Saying>,
}

impl Talk {
    /// One owner per key, even when a whole search arrives in a single frame.
    /// Returns whether the key was consumed and any finished chat message.
    pub(crate) fn route(&mut self, place: &mut PlaceMode, online: bool, key: &Key, text: Option<&str>, repeat: bool) -> (bool, Option<String>) {
        if self.typing.is_none() && place.active && place.press(key, text, repeat) {
            return (true, None);
        }
        if online && (self.typing.is_some() || *key == Key::Enter) {
            return (true, self.press(key, text, repeat));
        }
        (false, None)
    }

    /// What `who` said just now.
    pub fn over(&self, who: &str) -> Option<&str> {
        self.said.iter().rev().find(|s| s.who == who && s.at.elapsed() < OVER_HEAD).map(|s| s.text.as_str())
    }

    fn add(&mut self, who: &str, text: &str) {
        self.said.push_back(Saying { who: who.into(), text: plain(text), at: Instant::now() });
        while self.said.len() > SAYINGS {
            self.said.pop_front();
        }
    }

    /// A key pressed: what is to be said, if it was the last of it.
    fn press(&mut self, key: &Key, text: Option<&str>, again: bool) -> Option<String> {
        match (&mut self.typing, key) {
            (None, Key::Enter) if !again => self.typing = Some(String::new()),
            (None, _) => {}
            (Some(_), Key::Enter) if !again => return self.typing.take().filter(|t| !t.trim().is_empty()),
            (Some(_), Key::Escape) => self.typing = None,
            (Some(line), Key::Backspace) => drop(line.pop()),
            (Some(line), _) => {
                let room = MOST_SAID.saturating_sub(line.chars().count());
                line.extend(text.unwrap_or_default().chars().filter(|c| !c.is_control()).take(room));
            }
        }
        None
    }
}

/// What the window's font, which has no letters but the plain ones, can show of `text`.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            ' '..='~' => out.push(c),
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'Ä' => out.push_str("Ae"),
            'Ö' => out.push_str("Oe"),
            'Ü' => out.push_str("Ue"),
            'ß' => out.push_str("ss"),
            'à'..='å' => out.push('a'),
            'è'..='ë' => out.push('e'),
            'ì'..='ï' => out.push('i'),
            'ò'..='õ' => out.push('o'),
            'ù'..='û' => out.push('u'),
            'ç' => out.push('c'),
            'ñ' => out.push('n'),
            '‘' | '’' => out.push('\''),
            '“' | '”' | '„' => out.push('"'),
            '°' => out.push_str(" deg"),
            '×' => out.push('x'),
            '→' => out.push_str("->"),
            '²' => out.push('2'),
            '³' => out.push('3'),
            '–' | '—' | '−' | '·' => out.push('-'),
            '…' => out.push_str("..."),
            _ => out.push('?'),
        }
    }
    out
}

/// Route text input before movement or tools see it. Search also works offline.
pub fn type_words(
    mut typed: MessageReader<KeyboardInput>, mut keys: ResMut<ButtonInput<KeyCode>>,
    mut talk: ResMut<Talk>, mut place: ResMut<PlaceMode>, refine: Res<crate::refine::Refine>, mut build: ResMut<crate::build::Build>, mut world: NonSendMut<Live>,
) {
    if !place.active {
        place.typing = None;
    }
    let mut shared = world.0.shared_mut();
    let mut mine = talk.typing.is_some() || place.typing.is_some() || build.is_typing();
    for k in typed.read().filter(|k| k.state.is_pressed()) {
        // What is said of what is built by a design (`F2`).
        if talk.typing.is_none() && !place.active && build.bypass_change_detection().press(&k.logical_key, k.text.as_deref(), k.repeat) {
            mine = true;
            continue;
        }
        // While a version of something is looked at, `Enter` takes it: it begins no talk.
        let talks = shared.is_some() && (talk.typing.is_some() || !refine.is_showing());
        let (used, said) = talk.route(&mut place, talks, &k.logical_key, k.text.as_deref(), k.repeat);
        mine |= used;
        if let (Some(text), Some(shared)) = (said, shared.as_mut()) {
            match shared.online.say(&text) {
                Ok(near) => {
                    talk.add("you", &text);
                    if near.is_empty() {
                        talk.add("", &format!("no one is within {TALK_HEARD:.0} m to hear it"));
                    }
                }
                Err(why) => talk.add("", why),
            }
        }
    }
    if mine {
        keys.reset_all();
    }
}

#[derive(Component)]
pub struct Sayings;

/// The corner's lines, above what else is in it.
pub fn sayings_text() -> impl Bundle {
    (
        Sayings,
        Text::new(""),
        TextFont { font_size: bevy::text::FontSize::Px(17.0), ..default() },
        TextColor(Color::WHITE),
        TextShadow { offset: Vec2::splat(1.0), ..default() },
        Node { max_width: px(760.0), ..default() },
    )
}

/// What was said lately, and what is being typed, in the corner.
pub fn sayings(mut talk: ResMut<Talk>, mut world: NonSendMut<Live>, mut text: Query<&mut Text, With<Sayings>>) {
    let Some(shared) = world.0.shared_mut() else { return };
    for (who, said) in shared.online.take_heard() {
        talk.add(&who, &said);
    }
    let Ok(mut text) = text.single_mut() else { return };
    let mut lines: Vec<String> = talk.said.iter().filter(|s| s.at.elapsed() < IN_CORNER).map(|s| if s.who.is_empty() { format!("({})", s.text) } else { format!("{}: {}", s.who, s.text) }).collect();
    if let Some(line) = &talk.typing {
        lines.push(format!("say: {}_   (Enter says it, Esc does not)", plain(line)));
    }
    let says = lines.join("\n");
    if text.0 != says {
        text.0 = says;
    }
}

impl GhostAssets {
    /// The mesh a brush of `shape` is drawn with, and how far that reaches each way.
    pub fn drawn(&self, shape: &Shape) -> (Handle<Mesh>, Vec3) {
        match *shape {
            Shape::Sphere { radius } => (self.sphere.clone(), Vec3::splat(radius)),
            Shape::Box { half, .. } => (self.cube.clone(), Vec3::from_array(half)),
            Shape::Cylinder { radius, half_height, .. } => (self.cylinder.clone(), Vec3::new(radius, half_height, radius)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_is_said_once_and_whole() {
        let mut talk = Talk::default();
        let letter = |talk: &mut Talk, c: &str| talk.press(&Key::Character(c.into()), Some(c), false);
        assert!(letter(&mut talk, "w").is_none() && talk.typing.is_none(), "not talking, a key is a key");
        talk.press(&Key::Enter, Some("\r"), false);
        for c in ["h", "a", "x"] {
            letter(&mut talk, c);
        }
        talk.press(&Key::Backspace, Some("\u{8}"), false);
        talk.press(&Key::Space, Some(" "), false);
        letter(&mut talk, "ß");
        assert_eq!(talk.press(&Key::Enter, Some("\r"), true), None, "Enter held is not Enter pressed");
        assert_eq!(talk.press(&Key::Enter, Some("\r"), false).as_deref(), Some("ha ß"));
        assert!(talk.typing.is_none());
        // Nothing typed, or thought better of, is not said.
        talk.press(&Key::Enter, None, false);
        assert_eq!(talk.press(&Key::Enter, None, false), None);
        talk.press(&Key::Enter, None, false);
        letter(&mut talk, "no");
        talk.press(&Key::Escape, None, false);
        assert!(talk.typing.is_none());
        // No more than may be said.
        talk.press(&Key::Enter, None, false);
        letter(&mut talk, &"a".repeat(MOST_SAID + 50));
        assert_eq!(talk.press(&Key::Enter, None, false).unwrap().len(), MOST_SAID);
    }

    #[test]
    fn every_letter_is_shown_somehow() {
        assert_eq!(plain("Größe, “très” bien… 木"), "Groesse, \"tres\" bien... ?");
        assert!(plain("é—ñ\u{7}").chars().all(|c| (' '..='~').contains(&c)));
    }

    #[test]
    fn who_is_looked_at_comes_before_who_is_near() {
        let others = [("near", [1.0, 0.0, 1.0]), ("ahead", [0.2, 0.0, -9.0]), ("far", [0.0, 0.0, -90.0])];
        let who = |dir| looked_at(others.into_iter(), [0.0; 3], dir);
        assert_eq!(who([0.0, 0.0, -1.0]), Some("ahead"));
        assert_eq!(who([0.0, 1.0, 0.0]), Some("near"), "no one looked at: the nearest");
        assert_eq!(looked_at([("far", [0.0, 0.0, -90.0])].into_iter(), [0.0; 3], [0.0, 0.0, -1.0]), None);
    }
}
