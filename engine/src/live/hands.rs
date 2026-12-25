//! Hands and what they do (ISLAND_PLAN.md, I5): a character's hand closes about a thing's grip, and
//! what the thing does held is then the player's to do. The character's module says what hands it
//! has, the thing's what grips and strokes; neither knows of the other, and the world joins them.
//!
//! - **Holding** (`Action::Hold`, `Release`) is a relation, `holds`: which hand, which grip, which
//!   placement. It is saved, and a thing keeps its id, its wear and its owner in the hand and out of
//!   it. Carrying (`Grab`) is another thing: it needs no hand, and gives no stroke.
//! - **A stroke** (`Action::Use`) says only which and where one looks. The world looks where that
//!   meets something, and makes the change a player's own `Sculpt` or `Cut` makes, by the same rules,
//!   the same tools' limits, the same guards. Only a stroke that was made costs anything: a tick to
//!   wait for, wear of the part and the grip, and what it draws from a tank.
//! - **Machines** strike too, from a control: the one who works it asks, and the tank pays.
//! - **Fitting** (`Action::Fit`, `Unfit`): what has a plug goes on what has a socket that fits. Each
//!   stays a thing of its own, with its own id, wear and tank; fitted, it is carried by what it is on
//!   and does there what it does. Taking a blade off its handle leaves both.
//! - **Shafts** (`Action::Couple`) join a wheel to a machine, and `Action::Fill` fills a tank.

use super::action::{Action, Actor, Outcome, SculptTarget};
use super::{Held, World, WorldAction};
use crate::Material;
use crate::body::Body;
use crate::compose::{PlacementTransform, quat_mul, quat_normalize, quat_rotate, yaw_quat};
use crate::cut::format_mass;
use crate::edit::{Edit, Shape};
use crate::graph::{Kind, Node, Relation};
use crate::laws::length;
use crate::math::{Exact, dot3};
use crate::rules::Action as Rule;
use crate::workings::{Deed, Stroke, Workings, has_material};

/// Which way a held thing's working end is, for one facing forward: ahead and down.
const HELD_ALONG: [f32; 3] = [0.0, -0.8, -0.6];
/// Two things fit only if made at the same scale, within this share.
const SAME_SCALE: f32 = 0.02;

/// A stroke found to be possible, and what the world does for it.
pub(super) struct Struck {
    pub id: u32,
    pub stroke: Stroke,
    /// The grip it is held by, and the thing that grip is on.
    pub grip: Option<(u32, u16)>,
    /// The ordinary change it makes; none if it holds fire to something.
    pub action: Option<Action>,
    /// What fire is held to.
    pub kindles: Option<u32>,
    /// The tank it is paid from.
    pub pays: Option<u32>,
}

/// The least turn that takes the way `a` to the way `b`.
fn turn_onto(a: [f32; 3], b: [f32; 3]) -> [f32; 4] {
    let unit = |v: [f32; 3]| {
        let l = dot3(v, v).sqrt().most(1e-9);
        v.map(|c| c / l)
    };
    let (a, b) = (unit(a), unit(b));
    let d = dot3(a, b);
    if d < -0.9999 {
        // Straight back: about any axis across.
        let across = if a[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let axis = unit([a[1] * across[2] - a[2] * across[1], a[2] * across[0] - a[0] * across[2], a[0] * across[1] - a[1] * across[0]]);
        return [axis[0], axis[1], axis[2], 0.0];
    }
    let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    quat_normalize([c[0], c[1], c[2], 1.0 + d])
}

fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [0, 1, 2].map(|k| a[k] - b[k]);
    dot3(d, d).sqrt()
}

impl World {
    /// The hands `player` has, as the character they are.
    pub fn hands_of(&self, player: &str) -> &[crate::character::Hand] {
        self.characters.get(player).map_or(&[], |c| &c.spec.hands)
    }

    /// Where the palm of `hand` of `player`, whose body is `body`, is.
    fn palm(&self, player: &str, body: &Body, hand: u16) -> Option<[f32; 3]> {
        let spec = &self.characters.get(player)?.spec;
        let at = spec.hand(hand)?.at;
        let s = body.size / spec.body.height.most(1e-6);
        let turned = quat_rotate(yaw_quat(body.yaw), at.map(|c| c * s));
        Some([0, 1, 2].map(|a| body.feet[a] as f32 + turned[a]))
    }

    /// Where the thing `id` is, held in `hand` by its `grip`: the grip in the palm, its working end
    /// ahead and down.
    pub fn held_pose(&self, player: &str, body: &Body, hand: u16, id: u32, grip: u16) -> Option<PlacementTransform> {
        let palm = self.palm(player, body, hand)?;
        let g = self.workings_of(id)?.grip(grip)?;
        let scale = self.find(id)?.scale;
        let rot = quat_normalize(quat_mul(yaw_quat(body.yaw), turn_onto(g.along, HELD_ALONG)));
        let off = quat_rotate(rot, g.at.map(|c| c * scale));
        Some(PlacementTransform::with_rot([0, 1, 2].map(|a| palm[a] - off[a]), rot, scale))
    }

    /// The strokes `player` can ask for now, in order: of what is in their hands and fitted to it, and
    /// of what they work. Asked again each time: what is dropped, worn out or taken off is not in it.
    pub fn strokes_of(&self, player: &str) -> Vec<(u32, Stroke)> {
        let mut out = Vec::new();
        for (_, grip, root) in self.in_hands(player) {
            if self.is_worn_out(root, grip) {
                continue;
            }
            for id in self.assembly_of(root) {
                let strokes = self.workings_of(id).map(|w| w.strokes.clone()).unwrap_or_default();
                out.extend(strokes.into_iter().filter(|s| s.control.is_none() && !self.is_worn_out(id, s.part)).map(|s| (id, s)));
            }
        }
        if let Some((id, control)) = self.work_of(player) {
            let strokes = self.workings_of(id).map(|w| w.strokes.clone()).unwrap_or_default();
            out.extend(strokes.into_iter().filter(|s| s.control == Some(control) && !self.is_worn_out(id, s.part)).map(|s| (id, s)));
        }
        out
    }

    /// Why `player` (whose body is `body`) may not hold `id` by `grip` in `hand`, if they may not.
    /// Returns `None` if holding would succeed or is already held in that hand.
    pub fn hold_refused(&mut self, player: &str, body: &Body, id: u32, hand: u16, grip: u16) -> Option<String> {
        let Some(pl) = self.find(id).cloned() else { return Some("aim at a thing within reach to hold it".into()) };
        let name = self.element_name(id);
        let Some(h) = self.hands_of(player).iter().find(|h| h.id == hand).cloned() else {
            return Some(if self.hands_of(player).is_empty() {
                format!("you have no hand to hold {name} with: carry it (G), or be a character with hands")
            } else {
                "you have no such hand".into()
            });
        };
        if let Some((_, _, other)) = self.in_hands(player).into_iter().find(|(k, ..)| *k == hand) {
            return (other != id).then(|| format!("your {} holds {}: put it down first", h.name, self.element_name(other)));
        }
        let Some(g) = self.workings_of(id).and_then(|w| w.grip(grip)).cloned() else {
            return Some(format!("{name} has no grip to hold it by"));
        };
        let carried = self.held_by(player).is_some_and(|c| c.id == id);
        if !carried && self.is_held(id) {
            return Some(match self.fitted_to(id) {
                Some((host, _)) => format!("{name} is fitted to {}: hold that, or take it off", self.element_name(host)),
                None => format!("{name} is in someone's hand already"),
            });
        }
        let s = pl.scale;
        if g.across * s > h.opening {
            return Some(format!("the {} of {name} is {} thick, and your {} closes about {}", g.name, length(g.across * s), h.name, length(h.opening)));
        }
        let kg = self.loaded_kg(id);
        // What is in the pack is on their back: a full one leaves a hand for the shovel that filled it.
        let strength = self.player_strength_kg(player, body.size);
        if kg > h.load.least(strength) {
            return Some(format!("{name} weighs {}, and your {} holds {}", format_mass(kg), h.name, format_mass(h.load.least(strength).most(0.0))));
        }
        if self.carry_physics(id).is_none_or(|p| p.rooted) {
            return Some(format!("{name} is fast in the ground"));
        }
        if !carried {
            if let Err(denial) = self.check_rule(player, &Rule::CutOrCarry { at: pl.pos, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) }) {
                return Some(denial.reason);
            }
            if let Some(why) = self.staked_off_thing(player, id).or_else(|| self.others_rest_on(player, id)).or_else(|| self.common_crossing(id)).or_else(|| self.seat_in_use(id)) {
                return Some(why);
            }
            let Some(palm) = self.palm(player, body, hand) else { return Some("you have no such hand".into()) };
            let away = far(palm, pl.transform().local_to_world_point(g.at));
            if away > h.reach {
                return Some(format!("{name} is out of reach of your {} ({} away): come closer", h.name, length(away)));
            }
        }
        None
    }

    /// `Hold { id, hand, grip }`: the actor takes `id` by its grip `grip` in their hand `hand`.
    pub(super) fn hold(&mut self, actor: &mut Actor<'_>, id: u32, hand: u16, grip: u16) -> Outcome {
        if let Some(why) = self.hold_refused(actor.id, actor.body, id, hand, grip) {
            return Outcome::Denied(why);
        }
        let name = self.element_name(id);
        if self.in_hands(actor.id).into_iter().any(|(k, _, other)| k == hand && other == id) {
            return Outcome::Unchanged(format!("already holding {name}"));
        }
        let grip_name = self.workings_of(id).and_then(|w| w.grip(grip)).map(|g| g.name.clone()).unwrap_or_default();
        if self.held_by(actor.id).is_some_and(|c| c.id == id) {
            self.held.remove(actor.id);
        }
        self.unseat_from(id);
        self.shaken(id);
        self.relate(Relation::holds(actor.id, id, hand, grip));
        self.sync_held();
        self.dirty = true;
        Outcome::Done(self.summary(format!("holding {name} by its {grip_name}")))
    }

    /// `Release { hand, pos, rot }`: what the actor's hand holds set down at `pos`, turned by `rot`.
    pub(super) fn release(&mut self, actor: &mut Actor<'_>, hand: u16, pos: [f32; 3], rot: [f32; 4]) -> Outcome {
        let Some((_, grip, id)) = self.in_hands(actor.id).into_iter().find(|(k, ..)| *k == hand) else { return Outcome::Denied("that hand holds nothing".into()) };
        if !pos.iter().chain(&rot).all(|c| c.is_finite()) || !(0.95..=1.05).contains(&rot.iter().map(|c| c * c).sum::<f32>()) {
            return Outcome::Denied("cannot set it down there".into());
        }
        let feet = actor.body.feet.map(|c| c as f32);
        if far(pos, feet) > actor.body.reach_distance() + actor.body.size {
            return Outcome::Denied("that is out of reach: come closer".into());
        }
        if let Err(denial) = self.check_rule(actor.id, &Rule::PlaceElement { at: pos, player_size: actor.body.size }) {
            return Outcome::Denied(denial.reason);
        }
        let Some(from) = self.find(id).map(|pl| pl.transform()) else { return Outcome::Denied("that hand holds nothing".into()) };
        let tf = self.lifted_clear(id, PlacementTransform::with_rot(pos, rot, from.scale));
        if let Some(mut pl) = self.find(id).cloned() {
            pl.set_transform(tf);
            if let Some(why) = self.drop_refused(actor.id, &pl, from.pos).or_else(|| self.staked_off_at(actor.id, &pl)) {
                return Outcome::Denied(why);
            }
        }
        self.set_down(actor.id, id, hand, grip, tf, Some(&mut *actor.body));
        let name = self.element_name(id);
        Outcome::Done(self.summary(format!("put {name} down")))
    }

    /// Ends the hold and sets `id` down at `tf`, where it settles as anything set down does.
    pub(super) fn set_down(&mut self, player: &str, id: u32, hand: u16, grip: u16, tf: PlacementTransform, body: Option<&mut Body>) {
        self.unrelate(&Relation::holds(player, id, hand, grip));
        self.let_go(player, id, tf, body);
    }

    /// `id`, out of whatever held it, set down at `tf` by `player`: as `Drop` sets down what is
    /// carried. The move is kept for undo.
    fn let_go(&mut self, player: &str, id: u32, tf: PlacementTransform, body: Option<&mut Body>) {
        let Some(from) = self.find(id).map(|pl| pl.transform()) else { return };
        self.held.insert(player.to_string(), Held { id, from });
        self.release_held(player, tf, true, body);
        self.sync_held();
        self.shaken(id);
        self.unrelate_moved(id);
        self.settle_relations(id);
        self.pending.mend.insert(id);
        self.pending.unsteady.insert(id);
    }

    /// What `player`'s hands hold set down at their feet, or left where it was taken up if it may not
    /// be put here (`Depart`, a character without that hand). What is said of it.
    pub(super) fn empty_hands(&mut self, actor: &mut Actor<'_>, only: impl Fn(u16) -> bool) -> Vec<String> {
        let mut said = Vec::new();
        // What is carried besides stays carried.
        let carried = self.held.remove(actor.id);
        for (hand, grip, id) in self.in_hands(actor.id) {
            if !only(hand) {
                continue;
            }
            let Some(from) = self.find(id).map(|pl| pl.transform()) else { continue };
            let at = actor.body.feet.map(|c| c as f32);
            let tf = self.lifted_clear(id, PlacementTransform::with_rot(at, from.rot, from.scale));
            let may = self.check_rule(actor.id, &Rule::PlaceElement { at: tf.pos, player_size: actor.body.size }).is_ok()
                && self.find(id).cloned().is_some_and(|mut pl| {
                    pl.set_transform(tf);
                    self.drop_refused(actor.id, &pl, from.pos).or_else(|| self.staked_off_at(actor.id, &pl)).is_none()
                });
            self.set_down(actor.id, id, hand, grip, if may { tf } else { from }, None);
            said.push(format!("put {} down", self.element_name(id)));
        }
        if let Some(c) = carried {
            self.held.insert(actor.id.to_string(), c);
        }
        said
    }

    /// Why the stroke `stroke` of `id` cannot be made toward `aim` by the actor, or what the world
    /// does for it. Nothing changes.
    pub(super) fn aim_stroke(&mut self, actor: &Actor<'_>, id: u32, stroke: u16, aim: [f32; 3]) -> Result<Struck, String> {
        let name = self.element_name(id);
        let s = self.workings_of(id).and_then(|w| w.stroke(stroke)).cloned().ok_or_else(|| format!("{name} does nothing of the kind"))?;
        let scale = self.find(id).map_or(1.0, |pl| pl.scale);
        let l = dot3(aim, aim).sqrt();
        if !(l > 1e-6 && l.is_finite()) {
            return Err("aim somewhere".into());
        }
        let aim = aim.map(|c| c / l);
        let size = actor.body.size;
        // Who makes it, from where, and how far it goes.
        let (grip, from, most) = match s.control {
            Some(k) => {
                if self.work_of(actor.id) != Some((id, k)) {
                    return Err(format!("work {name} to {} with it", s.name));
                }
                let at = self.place_of(id).ok_or("it is gone")?.local_to_world_point(s.at);
                (None, at.map(f64::from), s.length * scale)
            }
            None => {
                let holder = self.holder_of(id).filter(|h| h.player == actor.id).ok_or_else(|| format!("hold {name} in a hand to {} with it", s.name))?;
                let hand = self.hands_of(actor.id).iter().find(|h| h.id == holder.hand).cloned().ok_or("you have no such hand")?;
                if self.is_worn_out(holder.root, holder.grip) {
                    return Err(format!("what you hold {} by is worn out", self.element_name(holder.root)));
                }
                // As long as the thing is from the hand to its working end.
                let grip_at = self.workings_of(holder.root).and_then(|w| w.grip(holder.grip)).map(|g| g.at).ok_or("it has no grip")?;
                let root = PlacementTransform::with_rot([0.0; 3], [0.0, 0.0, 0.0, 1.0], self.find(holder.root).map_or(1.0, |pl| pl.scale));
                let end = self.fitted_pose(id, holder.root, root).ok_or("it is gone")?.local_to_world_point(s.at);
                let long = far(end, root.local_to_world_point(grip_at)).least(1.5 * size);
                let reach = (hand.reach + long + s.length * scale).least(actor.body.reach_distance());
                (Some((holder.root, holder.grip)), actor.body.eye(), reach)
            }
        };
        if s.part != 0 && self.is_worn_out(id, s.part) {
            return Err(format!("{name} is worn out: it can still be carried, and what is on it changed"));
        }
        let ready = self.things.get(&id).map_or(0, |t| t.ready);
        if ready > self.clock {
            return Err(format!("not yet: in {:.1} s", (ready - self.clock) as f32 / super::TICK_HZ));
        }
        let pays = (s.spends > 0.0).then_some(id);
        if let Some(tank) = pays
            && self.tank_left(tank).unwrap_or(0) < s.spends as u64
        {
            return Err(format!("{name} has not enough left in its tank: fill it"));
        }
        // Where it lands.
        let hit = crate::body::look(&mut self.combined(), from, aim, size, most).ok().flatten().ok_or_else(|| format!("nothing within reach to {}", s.name))?;
        let hit = hit.map(|c| c as f32);
        let struck = self.scene_element_at(hit, size);
        let mut out = Struck { id, stroke: s.clone(), grip, action: None, kindles: None, pays };
        match s.deed {
            Deed::Dig | Deed::Hew => {
                let most = if s.control.is_some() { Workings::MOST_WORKED_RADIUS } else { Workings::MOST_RADIUS * size / crate::math::PERSON_HEIGHT };
                let radius = (s.radius * scale).least(most);
                let edit = Edit::carve(Shape::Sphere { radius }, hit, 0.0, None, size);
                out.action = Some(Action::Sculpt { edit, hit, tool: s.deed.tool(), target: SculptTarget::Terrain { aimed: struck } });
            }
            Deed::Saw => {
                let target = struck.ok_or_else(|| format!("{name} cuts placed things of wood: aim at one"))?;
                let material = self.physics_of(target).map(|p| p.dominant_material);
                out.action = Some(Action::Cut { id: target, hit, dir: aim, tool: s.deed.tool(), material });
            }
            Deed::Kindle => {
                if !self.gives_heat(id) {
                    return Err(format!("{name} is not alight"));
                }
                out.kindles = Some(struck.ok_or("hold it to something that burns")?);
            }
        }
        Ok(out)
    }

    /// What a stroke that was made cost: the wait, the wear and the work, kept with its undo.
    pub(super) fn pay_stroke(&mut self, struck: &Struck) {
        let Struck { id, stroke, grip, .. } = struck;
        let mut worn = Vec::new();
        if stroke.part != 0 {
            worn.push((*id, stroke.part, 1));
        }
        if let Some((root, g)) = grip
            && self.workings_of(*root).and_then(|w| w.grip(*g)).is_some_and(|g| g.lasts > 0)
        {
            worn.push((*root, *g, 1));
        }
        let ready = self.clock + u64::from(stroke.every);
        self.change_thing(*id, |t| t.ready = ready);
        let spent = struck.pays.map(|tank| (tank, stroke.spends as u64));
        let change = WorldAction::Worked { worn, spent, filled: None };
        self.redo_worked(&change);
        self.history.push(change);
    }

    /// Does (again) what `Worked` says: the wear made, the tank drawn or filled.
    pub(super) fn redo_worked(&mut self, action: &WorldAction) {
        let WorldAction::Worked { worn, spent, filled } = action else { return };
        for (id, part, by) in worn {
            if self.find(*id).is_some() {
                self.change_thing(*id, |t| *t.worn.entry(*part).or_default() += by);
            }
        }
        if let Some((id, j)) = spent {
            let left = self.tank_left(*id).unwrap_or(0);
            if self.find(*id).is_some() {
                self.change_thing(*id, |t| t.left = Some(left.saturating_sub(*j)));
            }
        }
        if let Some((id, j)) = filled {
            let left = self.tank_left(*id).unwrap_or(0);
            if self.find(*id).is_some() {
                self.change_thing(*id, |t| t.left = Some(left + j));
            }
        }
    }

    /// Takes back what `Worked` says. A tank filled gives back no more than it still holds: what ran
    /// on it since is spent.
    pub(super) fn undo_worked(&mut self, action: &WorldAction) -> Result<(), String> {
        let WorldAction::Worked { worn, spent, filled } = action else { return Ok(()) };
        if let Some((id, j)) = filled
            && self.tank_left(*id).unwrap_or(0) < *j
        {
            return Err(format!("{} has run on it since", self.element_name(*id)));
        }
        for (id, part, by) in worn {
            if self.find(*id).is_some() {
                self.change_thing(*id, |t| {
                    if let Some(n) = t.worn.get_mut(part) {
                        *n = n.saturating_sub(*by);
                        if *n == 0 {
                            t.worn.remove(part);
                        }
                    }
                });
            }
        }
        if let Some((id, j)) = spent {
            let left = self.tank_left(*id).unwrap_or(0);
            let holds = self.workings_of(*id).and_then(|w| w.tank).map_or(0, |t| t.holds as u64);
            if self.find(*id).is_some() {
                self.change_thing(*id, |t| t.left = Some((left + j).min(holds)));
            }
        }
        if let Some((id, j)) = filled {
            let left = self.tank_left(*id).unwrap_or(0);
            self.change_thing(*id, |t| t.left = Some(left - j));
        }
        Ok(())
    }

    /// Why `id` may not be fitted in socket `socket` of `to` by `who`, if it may not.
    pub(super) fn fit_refused(&mut self, who: &str, id: u32, to: u32, socket: u16) -> Option<String> {
        let (name, host) = (self.element_name(id), self.element_name(to));
        let (Some(pl), Some(on)) = (self.find(id).cloned(), self.find(to).cloned()) else { return Some("one of them is gone".into()) };
        let Some(plug) = self.workings_of(id).and_then(|w| w.plug.clone()) else { return Some(format!("{name} fits on nothing")) };
        let Some(s) = self.workings_of(to).and_then(|w| w.socket(socket)).cloned() else { return Some(format!("{host} has no place for it")) };
        if plug.fits != s.fits {
            return Some(format!("{name} fits a {}, and the {} of {host} takes a {}", plug.fits, s.name, s.fits));
        }
        if let Some((_, there)) = self.fitted_on(to).into_iter().find(|(k, _)| *k == socket) {
            return Some(format!("{} is on {host}'s {} already: take it off first", self.element_name(there), s.name));
        }
        if self.assembly_of(id).contains(&to) {
            return Some(format!("{host} is on {name}"));
        }
        if (pl.scale / on.scale - 1.0).abs() > SAME_SCALE {
            return Some(format!("{name} is made {:.2} times as large as {host}", pl.scale / on.scale));
        }
        let kg = self.loaded_kg(id);
        let most = s.heaviest * on.scale * on.scale * on.scale;
        if kg > most {
            return Some(format!("{name} weighs {}, and the {} of {host} holds {}", format_mass(kg), s.name, format_mass(most)));
        }
        if self.depth_above(to) + 1 + self.depth_below(id) > Self::MOST_DEEP {
            return Some("too much is fitted on one thing already".into());
        }
        if !on.clips.is_empty() || !pl.clips.is_empty() {
            return Some("a piece cut from something fits nothing any more".into());
        }
        for (e, pl) in [(id, &pl), (to, &on)] {
            if self.is_sdf_element(pl) || self.physics_of(e).is_none_or(|p| p.rooted && !self.graph.contains(&Relation::uprooted(e))) {
                return Some(format!("{} is fast in the ground", self.element_name(e)));
            }
            if let Err(denial) = self.check_rule(who, &Rule::CutOrCarry { at: pl.pos, owner: self.owner_of(e), given: &self.given_of(e), locked: self.is_locked(e) }) {
                return Some(denial.reason);
            }
        }
        self.staked_off_thing(who, id).or_else(|| self.staked_off_thing(who, to)).or_else(|| self.seat_in_use(id)).or_else(|| self.others_rest_on(who, id))
    }

    /// `Fit { id, to, socket }`: what the actor carries, or has within reach, put where it fits.
    pub(super) fn fit(&mut self, actor: &Actor<'_>, id: u32, to: u32, socket: u16) -> Outcome {
        let carried = self.held_by(actor.id).is_some_and(|c| c.id == id);
        if !carried && self.is_held(id) {
            return Outcome::Denied(format!("{} is held or fitted already", self.element_name(id)));
        }
        if self.held.iter().any(|(p, h)| h.id == to && p != actor.id) || self.holder_of(to).is_some_and(|h| h.player != actor.id) {
            return Outcome::Denied(format!("someone else has {}", self.element_name(to)));
        }
        if let Some(why) = self.fit_refused(actor.id, id, to, socket) {
            return Outcome::Denied(why);
        }
        let feet = actor.body.feet.map(|c| c as f32);
        for e in [id, to] {
            if (e == id && carried) || self.holder_of(e).is_some() {
                continue;
            }
            let (Some(pl), Some(phys)) = (self.find(e), self.physics_of(e)) else { continue };
            if far(pl.transform().local_to_world_point(phys.local_center), feet) > actor.body.reach_distance() + 0.5 * phys.world_span {
                return Outcome::Denied(format!("{} is out of reach", self.element_name(e)));
            }
        }
        self.join(id, to, socket);
        let (name, host) = (self.element_name(id), self.element_name(to));
        Outcome::Done(self.summary(format!("{name} is on {host}")))
    }

    /// Puts `id` in socket `socket` of `to`, already found to fit: one change, undone as one.
    pub(super) fn join(&mut self, id: u32, to: u32, socket: u16) {
        let from = self.find(id).map(|pl| pl.transform());
        self.held.retain(|_, h| h.id != id);
        self.unseat_from(id);
        self.shaken(id);
        self.unrelate_moved(id);
        self.rest_on(id, &[]);
        self.relate(Relation::fitted_to(id, to, socket));
        self.sync_held();
        self.wake(self.root_of(to));
        if let (Some(before), Some(after)) = (from, self.find(id).map(|pl| pl.transform())) {
            self.history.push(WorldAction::RelocateElement { id, before, after, dropped: false });
        }
        self.dirty = true;
    }

    /// `Unfit { id }`: `id` taken off what it is on, into the actor's arms if they can carry it, else
    /// set down beside them.
    pub(super) fn unfit(&mut self, actor: &mut Actor<'_>, id: u32) -> Outcome {
        let Some((host, socket)) = self.fitted_to(id) else { return Outcome::Denied(format!("{} is fitted to nothing", self.element_name(id))) };
        if self.held.iter().any(|(p, h)| h.id == self.root_of(id) && p != actor.id) || self.holder_of(id).is_some_and(|h| h.player != actor.id) {
            return Outcome::Denied(format!("someone else has {}", self.element_name(host)));
        }
        let (name, on) = (self.element_name(id), self.element_name(host));
        let at = self.find(host).map_or([0.0; 3], |pl| pl.pos);
        for e in [id, host] {
            if let Err(denial) = self.check_rule(actor.id, &Rule::CutOrCarry { at, owner: self.owner_of(e), given: &self.given_of(e), locked: self.is_locked(e) }) {
                return Outcome::Denied(denial.reason);
            }
        }
        if let Some(why) = self.staked_off_thing(actor.id, host) {
            return Outcome::Denied(why);
        }
        let feet = actor.body.feet.map(|c| c as f32);
        if self.holder_of(id).is_none() && far(at, feet) > actor.body.reach_distance() + self.physics_of(host).map_or(0.0, |p| 0.5 * p.world_span) {
            return Outcome::Denied(format!("{on} is out of reach"));
        }
        let root = self.root_of(host);
        let kg = self.loaded_kg(id);
        let spare = self.player_strength_kg(actor.id, actor.body.size) - self.carried_pack_kg(actor.id);
        let into_arms = self.held_by(actor.id).is_none() && kg <= spare;
        let from = self.find(id).map(|pl| pl.transform()).expect("a fitted thing is in the world");
        let [fx, fz] = actor.body.forward();
        let h = actor.body.size;
        let beside = PlacementTransform::with_rot([feet[0] - fz * 0.6 * h, feet[1], feet[2] + fx * 0.6 * h], from.rot, from.scale);
        let tf = self.lifted_clear(id, beside);
        if !into_arms {
            if let Err(denial) = self.check_rule(actor.id, &Rule::PlaceElement { at: tf.pos, player_size: actor.body.size }) {
                return Outcome::Denied(denial.reason);
            }
            if let Some(mut pl) = self.find(id).cloned() {
                pl.set_transform(tf);
                if let Some(why) = self.drop_refused(actor.id, &pl, from.pos).or_else(|| self.staked_off_at(actor.id, &pl)) {
                    return Outcome::Denied(why);
                }
            }
        }
        self.unrelate(&Relation::fitted_to(id, host, socket));
        self.wake(root);
        if into_arms {
            // Undone, it is back where it was.
            self.history.push(WorldAction::Related);
            self.held.insert(actor.id.to_string(), Held { id, from: tf });
            self.sync_held();
            return Outcome::Done(self.summary(format!("took {name} off {on}: you carry it")));
        }
        self.sync_held();
        self.let_go(actor.id, id, tf, None);
        Outcome::Done(self.summary(format!("took {name} off {on}, and set it down")))
    }

    /// Whether the shafts of `a` and `b` meet: each has one, and their ends are within reach.
    pub(super) fn shafts_meet(&self, a: u32, b: u32) -> bool {
        let end = |id: u32| -> Option<([f32; 3], f32)> {
            let s = self.workings_of(id)?.shaft?;
            let tf = self.find(id).filter(|_| !self.is_held(id))?.transform();
            Some((tf.local_to_world_point(s.at), s.reach * tf.scale))
        };
        matches!((end(a), end(b)), (Some((p, r)), Some((q, s))) if far(p, q) <= r + s)
    }

    /// `Couple { from, to }`: the shaft of `from` joined to turn that of `to`.
    pub(super) fn couple(&mut self, actor: &Actor<'_>, from: u32, to: u32, on: bool) -> Outcome {
        let (a, b) = (self.element_name(from), self.element_name(to));
        let rel = Relation::turns(from, to);
        for e in [from, to] {
            let Some(pl) = self.find(e) else { return Outcome::Denied("one of them is gone".into()) };
            if let Err(denial) = self.check_rule(actor.id, &Rule::CutOrCarry { at: pl.pos, owner: self.owner_of(e), given: &self.given_of(e), locked: self.is_locked(e) }) {
                return Outcome::Denied(denial.reason);
            }
            if let Some(why) = self.staked_off_thing(actor.id, e) {
                return Outcome::Denied(why);
            }
        }
        if !on {
            if !self.graph.contains(&rel) {
                return Outcome::Unchanged(format!("{a} does not turn {b}"));
            }
            self.unrelate(&rel);
            self.history.push(WorldAction::Related);
            return Outcome::Done(self.summary(format!("{a} no longer turns {b}")));
        }
        if from == to || self.workings_of(from).is_none_or(|w| w.water_wheel.is_none() && w.tank.is_none()) {
            return Outcome::Denied(format!("{a} turns nothing"));
        }
        if self.workings_of(to).is_none_or(|w| w.mill.is_none()) {
            return Outcome::Denied(format!("{b} is turned by nothing"));
        }
        if !self.shafts_meet(from, to) {
            return Outcome::Denied(format!("the shafts of {a} and {b} do not meet"));
        }
        if let Some(r) = self.graph.to_node(Kind::Turns, &Node::Element(to)).next() {
            return if r == rel { Outcome::Unchanged(format!("{a} turns {b} already")) } else { Outcome::Denied(format!("{b} is turned by {} already", r.from)) };
        }
        if self.graph.from_node(Kind::Turns, &Node::Element(from)).next().is_some() {
            return Outcome::Denied(format!("{a} turns something else already"));
        }
        self.relate(rel);
        self.history.push(WorldAction::Related);
        self.dirty = true;
        Outcome::Done(self.summary(format!("{a} turns {b}")))
    }

    /// `Fill { id, material, kg }`: at most `kg` of what the actor carries put in the tank of `id`, as
    /// much as it takes. In workshop mode it costs nothing.
    pub(super) fn fill(&mut self, actor: &Actor<'_>, id: u32, material: Material, kg: f32) -> Outcome {
        let name = self.element_name(id);
        let Some(tank) = self.workings_of(id).and_then(|w| w.tank) else { return Outcome::Denied(format!("{name} has no tank")) };
        let per_kg = super::things::fuel_j_per_kg(material);
        if !has_material(tank.burns, material) || per_kg <= 0.0 {
            return Outcome::Denied(format!("{name} does not run on {}", material.name()));
        }
        if !(kg.is_finite() && kg > 0.0) {
            return Outcome::Denied("how much?".into());
        }
        let Some(at) = self.place_of(id).map(|tf| tf.pos) else { return Outcome::Denied(format!("{name} is gone")) };
        let root = self.root_of(id);
        if self.held.iter().any(|(p, h)| (h.id == id || h.id == root) && p != actor.id) || self.holder_of(id).is_some_and(|h| h.player != actor.id) {
            return Outcome::Denied(format!("someone else has {name}"));
        }
        if let Some(why) = self.locked_off(actor.id, id).or_else(|| self.staked_off_thing(actor.id, id)) {
            return Outcome::Denied(why);
        }
        let feet = actor.body.feet.map(|c| c as f32);
        if far(at, feet) > actor.body.reach_distance() + self.physics_of(id).map_or(0.0, |p| 0.5 * p.world_span) {
            return Outcome::Denied(format!("{name} is out of reach"));
        }
        let left = self.tank_left(id).unwrap_or(0);
        let room = (tank.holds as u64).saturating_sub(left);
        if room == 0 {
            return Outcome::Unchanged(format!("{name} is full"));
        }
        let counted = self.counts_material_in(self.mode_where(actor.id, at));
        let kg = kg.least(room as f32 / per_kg);
        let added = ((kg * per_kg) as u64).min(room);
        if added == 0 {
            return Outcome::Denied("too little to add to the tank".into());
        }
        if counted {
            let mut pack = self.inventory(actor.id);
            if let Err(why) = pack.take(material, kg) {
                return Outcome::Denied(why);
            }
            self.record_inventory(actor.id, material, -kg);
        }
        let change = WorldAction::Worked { worn: Vec::new(), spent: None, filled: Some((id, added)) };
        self.redo_worked(&change);
        self.history.push(change);
        Outcome::Done(self.summary(format!("put {} of {} in {name}", format_mass(kg), material.name())))
    }
}
