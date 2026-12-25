//! What hands hold and do, in the window (ISLAND_PLAN.md, I5; `plateau_engine::live::hands`).
//!
//! - **`Shift+G`**: takes the thing aimed at (or carried) in a hand, by its grip; with a hand full and
//!   nothing to take, puts down what it holds where one looks.
//! - **Left button**, with nothing else open: the stroke of what is in the hand, or of the machine one
//!   sits in, as long as it is held. Where it lands and what it does the world says.
//! - **`Shift+F`**: puts what is carried where it fits on what is aimed at; carrying nothing, takes off
//!   what is fitted there, or fills its tank with the wood one carries.
//! - **`3`** twice, on two things with a shaft each, joins them (`Shift+3` parts them).
//!
//! What is in a hand is drawn where the engine says that hand holds it (`World::held_pose`), one's own
//! too when seen from behind; through one's own eyes, before them, turned the same way.

use std::collections::BTreeMap;

use bevy::prelude::*;
use plateau_engine::compose::{PlacementTransform, quat_conj, quat_mul, yaw_quat};
use plateau_engine::live::{Action, World};
use plateau_engine::workings::has_material;
use plateau_engine::{Material, body};

use crate::beside::drawn_at;
use crate::sculpt::Sculpt;
use crate::surface::SurfaceMaterial;
use crate::{Asking, DRAWN_AS, EditCtx, Live, Player, aimed_element, scene};

/// How long a stroke is seen (seconds).
const SWING: f32 = 0.28;

/// When this player's last stroke was made, for its swing.
#[derive(Resource, Default)]
pub struct Swing(pub f32);

/// The free hand and the grip that go together best for `id`: the first of each the world takes.
fn holds(world: &World, me: &str, id: u32) -> Vec<Action> {
    let full: Vec<u16> = world.in_hands(me).into_iter().map(|h| h.0).collect();
    let grips: Vec<u16> = world.workings_of(id).map(|w| w.grips.iter().map(|g| g.id).collect()).unwrap_or_default();
    let hands: Vec<u16> = world.hands_of(me).iter().map(|h| h.id).filter(|h| !full.contains(h)).collect();
    // With no hand or no grip the world is asked all the same: it says what is missing.
    let hands = if hands.is_empty() { vec![0] } else { hands };
    let grips = if grips.is_empty() { vec![0] } else { grips };
    hands.iter().flat_map(|&hand| grips.iter().map(move |&grip| Action::Hold { id, hand, grip })).collect()
}

/// The free hand and the grip that go together best for `id`: the first of each the world admits,
/// or the last candidate so the engine reports a refusal when none is allowed.
fn choose_hold(world: &mut World, me: &str, body: &body::Body, id: u32) -> Action {
    let asked = holds(world, me, id);
    asked
        .iter()
        .find(|a| match a {
            Action::Hold { id, hand, grip } => world.hold_refused(me, body, *id, *hand, *grip).is_none(),
            _ => false,
        })
        .cloned()
        .unwrap_or_else(|| asked.into_iter().last().expect("holds returns at least one candidate"))
}

/// `Shift+G`. Whether it was pressed: then `G` alone is not.
fn hold_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let me = ctx.sculpt.player_id.clone();
    let carried = ctx.world.0.held_by(&me).map(|h| h.id);
    let aimed = carried.or_else(|| aimed_element(ctx, a, a.reach * 4.0).map(|(id, _)| id));
    let held = ctx.world.0.in_hands(&me);
    let takes = aimed.filter(|&id| carried.is_some() || held.is_empty() || ctx.world.0.workings_of(id).is_some_and(|w| !w.grips.is_empty()));
    if let Some(id) = takes {
        let action = choose_hold(&mut ctx.world.0, &me, &player.body, id);
        if ctx.apply(player, action).is_done() {
            ctx.carry.held = None;
            (ctx.sculpt.active, ctx.place.active) = (false, false);
        }
        return;
    }
    let Some(&(hand, _, id)) = held.first() else { return player.say("aim at something with a grip to hold it (Shift+G)") };
    let hit = body::look(&mut ctx.world.0.combined(), a.pivot, a.dir, a.psize, a.reach * 4.0).ok().flatten();
    let at = hit.unwrap_or([player.body.feet[0] + 0.5 * f64::from(a.dir[0] * a.psize), player.body.feet[1], player.body.feet[2] + 0.5 * f64::from(a.dir[2] * a.psize)]);
    let low = ctx.world.0.physics_of(id).zip(ctx.world.0.find(id)).map_or(0.0, |(p, pl)| p.local_lo[1] * pl.scale);
    let pos = [at[0] as f32, at[1] as f32 - low, at[2] as f32];
    ctx.apply(player, Action::Release { hand, pos, rot: yaw_quat(player.body.yaw) });
}

/// `Shift+F`: fits, takes off, or fills.
fn fit_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let me = ctx.sculpt.player_id.clone();
    let Some((to, _)) = aimed_element(ctx, a, a.reach * 4.0).or_else(|| ctx.world.0.in_hands(&me).first().map(|h| (h.2, [0.0; 3]))) else {
        return player.say("aim at what it fits on, or what to take something off (Shift+F)");
    };
    let world: &World = &ctx.world.0;
    if let Some(id) = world.held_by(&me).map(|h| h.id) {
        let fits = world.workings_of(id).and_then(|w| w.plug.as_ref()).map(|p| p.fits.clone());
        let sockets = world.workings_of(to).map(|w| w.sockets.clone()).unwrap_or_default();
        let socket = sockets.iter().find(|s| Some(&s.fits) == fits.as_ref()).or(sockets.first()).map_or(0, |s| s.id);
        if ctx.apply(player, Action::Fit { id, to, socket }).is_done() {
            ctx.carry.held = None;
        }
        return;
    }
    if let Some(&(_, on)) = world.fitted_on(to).last() {
        ctx.apply(player, Action::Unfit { id: on });
        return;
    }
    let burns = world.workings_of(to).and_then(|w| w.tank).map(|t| t.burns);
    match burns {
        Some(burns) => {
            let pack = world.inventory(&me);
            let material = Material::ALL.into_iter().filter(|m| has_material(burns, *m)).max_by(|a, b| pack.get(*a).total_cmp(&pack.get(*b)));
            let Some(material) = material else { return player.say("it takes nothing you know of") };
            let kg = if pack.get(material) > 0.0 { pack.get(material) } else { 10.0 };
            ctx.apply(player, Action::Fill { id: to, material, kg });
        }
        None => player.say(format!("nothing is fitted on {}", world.element_name(to))),
    }
}

/// Everything hands do, asked of the keys. Before the carrying and the ties, which leave `Shift+G`,
/// `Shift+F` and two shafts to it.
pub fn hands_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let shift = a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if a.ctrl {
        return;
    }
    if shift && a.keys.just_pressed(KeyCode::KeyG) {
        return hold_input(ctx, player, a);
    }
    if shift && a.keys.just_pressed(KeyCode::KeyF) {
        return fit_input(ctx, player, a);
    }
    if a.tool_active || !a.grabbed || !a.buttons.pressed(MouseButton::Left) {
        return;
    }
    let me = ctx.sculpt.player_id.clone();
    let Some((id, stroke)) = ctx.world.0.strokes_of(&me).into_iter().next() else { return };
    // Held down, it strikes again as soon as it may; before that the world is not asked.
    if ctx.world.0.thing(id).ready > ctx.world.0.clock || ctx.world.0.awaits() {
        return;
    }
    let done = ctx.apply(player, Action::Use { id, stroke: stroke.id, aim: a.dir }).is_done();
    if done {
        ctx.swing.0 = SWING;
    } else if !a.buttons.just_pressed(MouseButton::Left) {
        // Refused, it is not asked again each frame.
        ctx.swing.0 = 0.0;
    }
}

/// The two ends of a tie, if each has a shaft: joined, or parted, instead of tied.
pub fn couples(world: &World, from: u32, to: u32) -> Option<Action> {
    let shaft = |id: u32| world.workings_of(id).is_some_and(|w| w.shaft.is_some());
    let turns = |id: u32| world.workings_of(id).is_some_and(|w| w.water_wheel.is_some() || (w.tank.is_some() && w.mill.is_none()));
    if !shaft(from) || !shaft(to) {
        return None;
    }
    let (from, to) = if turns(from) { (from, to) } else { (to, from) };
    Some(Action::Couple { from, to, on: true })
}

/// What `id` turns, or is turned by, parted.
pub fn uncouples(world: &World, id: u32) -> Option<Action> {
    use plateau_engine::graph::{Kind, Node};
    let node = Node::Element(id);
    let r = world.graph.from_node(Kind::Turns, &node).chain(world.graph.to_node(Kind::Turns, &node)).next()?;
    Some(Action::Couple { from: r.from.element()?, to: r.to.element()?, on: false })
}

/// A line for the HUD: what is in the hands, what it does, how worn and how full it is.
pub fn line(world: &World, me: &str) -> Option<String> {
    let strokes = world.strokes_of(me);
    let mut out: Vec<String> = world
        .in_hands(me)
        .into_iter()
        .map(|(hand, _, id)| {
            let hand = world.hands_of(me).iter().find(|h| h.id == hand).map_or("hand", |h| h.name.as_str());
            let on: Vec<String> = world.assembly_of(id).into_iter().skip(1).map(|e| world.element_name(e)).collect();
            format!("{hand}: {}{}", world.element_name(id), if on.is_empty() { String::new() } else { format!(" with {}", on.join(", ")) })
        })
        .collect();
    for (id, s) in &strokes {
        let left = if s.lasts > 0 { format!(", {} strokes left", s.lasts - world.thing(*id).worn.get(&s.part).copied().unwrap_or(0).min(s.lasts)) } else { String::new() };
        let tank = world.tank_left(*id).map_or_else(String::new, |j| format!(", {:.1} MJ in its tank", j as f32 * 1e-6));
        out.push(format!("LMB {}{left}{tank}", s.name));
    }
    if out.is_empty() {
        return None;
    }
    if !world.in_hands(me).is_empty() {
        out.push("Shift+G put down".into());
    }
    Some(format!("HAND: {}", out.join("  /  ")))
}

#[derive(Component)]
pub struct InHand;

/// What is drawn of each thing held: its entity and its mesh, by the thing.
#[derive(Resource)]
pub struct Held {
    drawn: BTreeMap<u32, (Entity, [u64; 2])>,
    surface: Handle<SurfaceMaterial>,
}

impl Held {
    pub fn new(surface: Handle<SurfaceMaterial>) -> Held {
        Held { drawn: BTreeMap::new(), surface }
    }
}

/// Draws what is in every hand, and what is fitted on it.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    mut commands: Commands,
    time: Res<Time>,
    world: NonSend<Live>,
    player: Res<Player>,
    sculpt: Res<Sculpt>,
    mut swing: ResMut<Swing>,
    mut held: ResMut<Held>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut at: Query<&mut Transform, With<InHand>>,
) {
    swing.0 = (swing.0 - time.delta_secs()).max(0.0);
    let world: &World = &world.0;
    let me = sculpt.player_id.as_str();
    let mut now: Vec<(u32, PlacementTransform, bool)> = Vec::new();
    let mine = (me.to_string(), player.body.clone());
    for (who, b) in world.players.iter().filter(|(p, _)| *p != me).map(|(p, b)| (p, b)).chain([(&mine.0, &mine.1)]) {
        for (hand, grip, root) in world.in_hands(who) {
            let Some(pose) = world.held_pose(who, b, hand, root, grip) else { continue };
            for id in world.assembly_of(root) {
                if let Some(tf) = world.fitted_pose(id, root, pose) {
                    now.push((id, tf, who == me));
                }
            }
        }
    }
    let Held { drawn, surface } = &mut *held;
    drawn.retain(|id, (e, _)| {
        let stays = now.iter().any(|n| n.0 == *id);
        if !stays {
            commands.entity(*e).despawn();
        }
        stays
    });
    let scale = DRAWN_AS / player.body.size;
    for (id, tf, own) in now {
        // Made again when it is another version, or carved.
        let Some(pl) = world.find(id) else { continue };
        let key = [pl.local_edits.len() as u64, pl.module.bytes().fold(0u64, |h, b| h.wrapping_mul(131).wrapping_add(u64::from(b)))];
        if drawn.get(&id).is_none_or(|(_, k)| *k != key) {
            if let Some((e, _)) = drawn.remove(&id) {
                commands.entity(e).despawn();
            }
            let Some((mesh, _)) = world.runtime.drawn_scene_of(id).and_then(|s| scene::build_merged_mesh(s, false)) else { continue };
            let e = commands.spawn((InHand, Mesh3d(meshes.add(mesh)), MeshMaterial3d(surface.clone()), Transform::default())).id();
            drawn.insert(id, (e, key));
        }
        let Some((e, _)) = drawn.get(&id) else { continue };
        let mut t = Transform { translation: drawn_at(&player, tf.pos.map(f64::from)), rotation: Quat::from_array(tf.rot).normalize(), scale: Vec3::splat(tf.scale * scale) };
        if own && !player.third {
            // Through one's own eyes: as the hand has it, turned as the head is, a little nearer the
            // middle, and thrust ahead as a stroke is made.
            let feet = player.body.feet;
            let off = Vec3::from_array([0, 1, 2].map(|k| (f64::from(tf.pos[k]) - feet[k]) as f32));
            let level = Quat::from_rotation_y(player.body.yaw);
            let view = crate::look(player.body.yaw, player.pitch * 0.7);
            let from_eye = level.inverse() * off - Vec3::Y * (player.body.eye()[1] - feet[1]) as f32;
            let thrust = (swing.0 / SWING * std::f32::consts::PI).sin().max(0.0) * 0.16 * player.body.size;
            let local = from_eye * Vec3::new(0.85, 1.0, 1.0) + Vec3::new(0.0, 0.17, -0.10) * player.body.size + Vec3::NEG_Z * thrust;
            t.translation = player.eye_drawn() + view * local * scale;
            t.rotation = view * Quat::from_array(quat_mul(quat_conj(yaw_quat(player.body.yaw)), tf.rot)).normalize();
        }
        if let Ok(mut there) = at.get_mut(*e) {
            *there = t;
        } else {
            commands.entity(*e).insert(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use plateau_engine::edit::{SavedTile, WorldSave};
    use plateau_engine::live::Actor;
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::rules::AreaPolicy;
    use plateau_engine::Limits;

    #[test]
    fn choose_hold_selects_valid_hand_without_mutating_world() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut save = WorldSave::new("Garden", 7, vec![]);
        save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
        save.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
        let (mut world, _) = World::open(save, None, root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap();
        let y = world.ground_height(30.0, 44.0).unwrap();
        let mut b = body::Body { feet: [30.0, f64::from(y), 44.0], ..body::Body::of_size(1.7) };
        world.apply(Actor { id: "ann", body: &mut b }, Action::Join);
        world.apply(Actor { id: "ann", body: &mut b }, Action::Become { module: "characters/modules/digger.wasm".into(), params: vec![1.7], seed: None });
        let out = world.apply(
            Actor { id: "ann", body: &mut b },
            Action::Place { module: "elements/modules/shovel.wasm".into(), pos: [30.0, y + 0.02, 43.4], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: None, params: vec![] },
        );
        let id = match out {
            plateau_engine::live::Outcome::Done(s) => s.added[0],
            other => panic!("place failed: {other:?}"),
        };
        let hash_before = world.hash();
        let chosen = choose_hold(&mut world, "ann", &b, id);
        assert_eq!(world.hash(), hash_before, "choose_hold must not mutate the world");
        assert!(world.in_hands("ann").is_empty());
        assert!(matches!(chosen, Action::Hold { id: got, .. } if got == id));
        assert!(world.apply(Actor { id: "ann", body: &mut b }, chosen).is_done());
    }
}
