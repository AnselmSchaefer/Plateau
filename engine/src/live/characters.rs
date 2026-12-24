//! Player-made characters in the live world (`WORLD_PLAN.md`, phase L): becoming one
//! (`Action::Become`) and being oneself again (`Action::Unbecome`), each held to the capability caps
//! of the tile the body stands in (`hold_to_caps`, asked again as it walks into another), refused
//! where the new body has no room, refitting what the character is part of (a seat, what it carries,
//! a boat), and keeping the world graph's `plays_as` edge (ownership stays the player's).

use std::sync::Arc;

use super::action::{Actor, Outcome};
use super::{World, WorldAction};
use crate::body::{Body, RADIUS, SEAT_HIGHEST, SEAT_LOWEST};
use crate::character::{BodyShape, CharacterSpec};
use crate::compose::PlacementTransform;
use crate::cut::{check_carry_with_strength, format_mass};
use crate::edit::SavedCharacter;
use crate::graph::{Kind, Node, Relation};
use crate::math::Exact;
use crate::modules::relative_to_root;
use crate::physics::{BuoyancyState, compute_buoyancy};
use crate::rules::{RuleBook, tile_of_point};
use crate::{LARGEST, Result, SMALLEST};

/// A player's active character module: as the module made it, and as the caps where the body
/// stands hold it. `raw` and `spec` are shared (`Arc`) so snapshotting `World::state` does not
/// deep-clone character meshes.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ActiveCharacter {
    pub module: String,
    pub sha256: String,
    pub seed: u64,
    pub params: Vec<f32>,
    /// What the module asked, before any area's caps.
    pub raw: Arc<CharacterSpec>,
    /// The tile whose caps `spec` keeps (`None`: not yet asked where the body is, as after a load).
    pub tile: Option<[i32; 2]>,
    /// What the player is: `raw` held to the caps of `tile`.
    pub spec: Arc<CharacterSpec>,
    /// The player's own height before they became any character: what `Unbecome` makes them again.
    pub own: f32,
}

impl ActiveCharacter {
    /// A saved character made again from its module: held to the caps of tile `[0, 0]` until the
    /// body is asked where it stands (`World::hold_to_caps`).
    pub(super) fn load(catalog: &mut crate::character::CharacterCatalog, rules: &RuleBook, sc: &SavedCharacter) -> Result<ActiveCharacter> {
        let compiled = catalog.get_or_load_expected(&sc.module, sc.sha256.as_deref())?;
        let raw = Arc::new(compiled.eval(sc.seed, &sc.params)?);
        let spec = Arc::new(rules.capability_caps([0, 0]).clamp_spec(&raw));
        Ok(ActiveCharacter {
            module: sc.module.clone(),
            sha256: compiled.sha256.clone(),
            seed: sc.seed,
            params: sc.params.clone(),
            own: sc.own.unwrap_or(crate::SIZES[1].1).clamp(SMALLEST, LARGEST),
            raw,
            tile: None,
            spec,
        })
    }

    /// As a save records it.
    pub(super) fn saved(&self, player: &str) -> SavedCharacter {
        SavedCharacter {
            player: player.to_string(),
            module: self.module.clone(),
            sha256: Some(self.sha256.clone()),
            seed: self.seed,
            params: self.params.clone(),
            own: Some(self.own),
        }
    }
}

impl World {
    /// Active character for `player`, if they have adopted one.
    pub fn active_character(&self, player: &str) -> Option<&ActiveCharacter> {
        self.characters.get(player)
    }

    /// Carry capacity (kg) for `player`: from their active character, or the default by `size`.
    pub fn player_strength_kg(&self, player: &str, player_size: f32) -> f32 {
        self.characters
            .get(player)
            .map_or_else(|| crate::cut::max_carry_mass_kg(player_size), |c| c.spec.capabilities.strength)
    }

    /// Body mass (kg) for `player`: from their active character, or the default by `size`.
    pub fn player_mass_kg(&self, player: &str, player_size: f32) -> f32 {
        self.characters
            .get(player)
            .map_or_else(|| crate::physics::player_mass_kg(player_size), |c| c.spec.body.mass)
    }

    /// Gives `body` the profile of `player`'s active character as it now is (for replay and
    /// reload), or none.
    pub fn sync_body_profile(&self, player: &str, body: &mut Body) {
        match self.characters.get(player) {
            Some(c) => body.profile = Some(crate::body::BodyProfile::from_spec(&c.spec)),
            None => body.profile = None,
        }
    }

    /// Holds `player`'s character to the caps of the tile `body` stands in, if it walked into
    /// another (`WORLD_PLAN.md`, phase L: "a character beyond a cap is held to it there"). Growing
    /// back needs room, as becoming does: without it, it is asked again later. What the player is
    /// told, if anything changed. `World::apply` asks it of every actor before its action, and the
    /// window every frame, so a replayed log meets the same caps where the body was.
    pub fn hold_to_caps(&mut self, player: &str, body: &mut Body) -> Option<String> {
        let tile = tile_of_point(body.feet.map(|c| c as f32));
        let c = self.characters.get(player)?;
        if c.tile == Some(tile) {
            return None;
        }
        let spec = self.rules.capability_caps(tile).clamp_spec(&c.raw);
        if spec == *c.spec {
            self.characters.get_mut(player)?.tile = Some(tile);
            return None;
        }
        let held = spec != *c.raw;
        if !self.room_for(body, Some(&spec), spec.body.height).unwrap_or(false) {
            return None;
        }
        let name = spec.body.name.clone();
        body.apply_character(&spec);
        let c = self.characters.get_mut(player)?;
        c.spec = Arc::new(spec);
        c.tile = Some(tile);
        self.dirty = true;
        Some(if held { format!("{name}: held to this area's caps") } else { format!("{name}: no longer held by caps here") })
    }

    /// Whether a body as `body` is, made `to` (a character) or plain `size` tall (`None`), has
    /// room where it stands (where it would stand up, if it sits). Asked only if it grows wider or
    /// taller, or takes a shape of balls (a long quadruped is not inside a person's capsule).
    fn room_for(&mut self, body: &Body, to: Option<&CharacterSpec>, size: f32) -> Result<bool> {
        let (h, r, balls) = match to {
            Some(s) => (s.body.height, s.body.shape.radius(), matches!(s.body.shape, BodyShape::Balls(_))),
            None => (size, RADIUS * size, false),
        };
        if h <= body.size + 1e-4 && r <= body.radius() + 1e-4 && !balls {
            return Ok(true);
        }
        let feet = body.seat.map_or(body.feet, |s| s.stood);
        let mut combined = self.combined();
        match to {
            Some(s) => Body::fits_spec(&mut combined, feet, body.yaw, s),
            None => Body::fits_dimensions(&mut combined, feet, h, r),
        }
    }

    /// Makes `player`'s body `to` (a character) or plain `size` tall: for undo and redo, refused
    /// (and kept to do later) where there is no room.
    pub(super) fn switch_character(&mut self, player: &str, body: &mut Body, to: Option<super::ActiveCharacter>, size: f32) -> std::result::Result<(), String> {
        if !self.room_for(body, to.as_ref().map(|c| c.spec.as_ref()), size).unwrap_or(false) {
            return Err("not enough room here".into());
        }
        match to {
            Some(c) => {
                body.apply_character(&c.spec);
                self.characters.insert(player.to_string(), c);
            }
            None => {
                body.reset_to_size(size);
                self.characters.remove(player);
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// What `actor`, about to be `height` tall with `strength` kg of carrying and `mass` kg, can
    /// no longer keep: a seat it no longer fits (it stands), what it carries (set down at its
    /// feet), a boat it would sink (it lets go). What the player is told.
    fn refit_to(&mut self, actor: &mut Actor<'_>, height: f32, strength: f32, mass: f32, name: &str, hands: &[crate::character::Hand]) -> Vec<String> {
        let mut notes = Vec::new();
        // An element's seat it no longer fits, or a control it can no longer work, it leaves.
        if let Some((id, k)) = self.seat_of(actor.id)
            && let Some(p) = self.seat_place(id, k)
        {
            let what = format!("{}'s {}", self.element_name(id), p.offer.name);
            if let Err(why) = Self::fits_seat(height, mass, &p.offer, &what) {
                let _ = self.leave(actor);
                notes.push(format!("stood up ({why})"));
            }
        }
        if let Some((id, k)) = self.work_of(actor.id)
            && let Some(c) = self.control_place(id, k)
            && !(c.offer.shortest..=c.offer.tallest).contains(&height)
        {
            let what = format!("{}'s {}", self.element_name(id), c.offer.name);
            let _ = self.leave(actor);
            notes.push(format!("let go of {what}"));
        }
        if let Some(seat) = actor.body.seat.filter(|s| s.element.is_none()) {
            let seat_h = (seat.at[1] - seat.stood[1]) as f32;
            if !(SEAT_LOWEST * height..=SEAT_HIGHEST * height).contains(&seat_h) {
                actor.body.feet = seat.stood;
                actor.body.seat = None;
                notes.push("stood up from seat".into());
            }
        }
        if let Some(held) = self.held_by(actor.id) {
            let can_hold = self.carry_physics(held.id).is_some_and(|phys| {
                let is_sdf = self.find(held.id).is_some_and(|pl| self.is_sdf_element(pl));
                check_carry_with_strength(&phys, is_sdf, height, strength, self.carried_pack_kg(actor.id)).is_allowed()
            });
            if !can_hold {
                let drop_pos = actor.body.feet.map(|c| c as f32);
                let scale = self.find(held.id).map_or(held.from.scale, |pl| pl.scale);
                let tf = self.lifted_clear(held.id, PlacementTransform::with_rot(drop_pos, held.from.rot, scale));
                let what = self.element_name(held.id);
                self.release_held(actor.id, tf, true, Some(&mut *actor.body));
                self.shaken(held.id);
                self.unrelate_moved(held.id);
                if self.physics_of(held.id).is_some_and(|p| p.rooted) && !self.graph.contains(&Relation::uprooted(held.id)) {
                    self.relate(Relation::uprooted(held.id));
                }
                self.settle_relations(held.id);
                self.pending.mend.insert(held.id);
                self.pending.unsteady.insert(held.id);
                notes.push(format!("dropped {what} (too heavy for {name})"));
            }
        }
        // What their hands will not hold.
        let dropped = self.unfit_hands(actor.id, hands, strength);
        if !dropped.is_empty() {
            let _ = self.empty_hands(actor, |h| dropped.contains(&h));
            notes.push(format!("put down what {name} cannot hold"));
        }
        if let Some(boat_id) = self.piloting.get(actor.id).copied()
            && let (Some(pl), Some(phys)) = (self.find(boat_id).cloned(), self.runtime.physics_of(boat_id))
        {
            let rider_kg = mass + self.carried_pack_kg(actor.id);
            if let Ok(BuoyancyState::Sinking { .. }) = compute_buoyancy(&phys, pl.transform(), &mut self.region, rider_kg) {
                let what = self.element_name(boat_id);
                self.piloting.remove(actor.id);
                notes.push(format!("dismounted {what} (too heavy)"));
            }
        }
        notes
    }

    /// Which of `player`'s hands hold what they could not with `hands` and `strength`.
    pub(super) fn unfit_hands(&self, player: &str, hands: &[crate::character::Hand], strength: f32) -> Vec<u16> {
        let fits = |hand: u16, grip: u16, id: u32| {
            let (Some(h), Some(g), Some(pl)) = (hands.iter().find(|h| h.id == hand), self.workings_of(id).and_then(|w| w.grip(grip)), self.find(id)) else { return false };
            g.across * pl.scale <= h.opening && self.loaded_kg(id) <= h.load.least(strength)
        };
        self.in_hands(player).into_iter().filter(|&(hand, grip, id)| !fits(hand, grip, id)).map(|(hand, ..)| hand).collect()
    }

    /// The character `module` as `actor` would be it where they stand: loaded and checked, held to
    /// the caps of the tile the body stands in, refused where it has no room. Nothing changes.
    pub(super) fn eval_character(&mut self, actor: &Actor<'_>, module: &str, params: &[f32], seed: Option<u64>) -> std::result::Result<ActiveCharacter, String> {
        let rel_module = relative_to_root(module, &self.root);
        let compiled = self.char_catalog.get_or_load(&rel_module).map_err(|e| format!("character refused: {e:#}"))?;
        let seed = seed.unwrap_or(self.seed);
        let raw = compiled.eval(seed, params).map(Arc::new).map_err(|e| format!("character invalid: {e:#}"))?;
        let tile = tile_of_point(actor.body.feet.map(|c| c as f32));
        let spec = Arc::new(self.rules.capability_caps(tile).clamp_spec(&raw));
        match self.room_for(actor.body, Some(&spec), spec.body.height) {
            Ok(true) => {}
            Ok(false) => return Err(format!("not enough room to become {} ({:.2} m tall) here", spec.body.name, spec.body.height)),
            Err(e) => return Err(format!("room check failed: {e:#}")),
        }
        let own = self.characters.get(actor.id).map_or(actor.body.size, |b| b.own);
        Ok(ActiveCharacter { module: rel_module, sha256: compiled.sha256.clone(), seed, params: params.to_vec(), raw, tile: Some(tile), spec, own })
    }

    /// `actor` made `after`: their body, the graph's `plays_as` (`owned_by` stays the player's), and
    /// what undo needs.
    pub(super) fn take_on(&mut self, actor: &mut Actor<'_>, after: ActiveCharacter) {
        let before_size = actor.body.size;
        actor.body.apply_character(&after.spec);
        let before = self.characters.insert(actor.id.to_string(), after.clone());
        self.unrelate_plays_as(actor.id);
        self.relate(Relation::plays_as(actor.id, &after.module));
        let after_size = after.spec.body.height;
        self.history.push(WorldAction::Become { player: actor.id.to_string(), before, after: Some(after), before_size, after_size });
        self.dirty = true;
    }

    /// Applies `Action::Become`: checks the character (`eval_character`), refits seats, what the
    /// player carries and boats, then makes them it.
    pub(super) fn become_character(&mut self, actor: &mut Actor<'_>, module: &str, params: &[f32], seed: Option<u64>) -> Outcome {
        let after = match self.eval_character(actor, module, params, seed) {
            Ok(after) => after,
            Err(why) => return Outcome::Denied(why),
        };
        let spec = after.spec.clone();
        let clamped = *spec != *after.raw;
        let mut notes = self.refit_to(actor, spec.body.height, spec.capabilities.strength, spec.body.mass, &spec.body.name, &spec.hands);
        self.take_on(actor, after);
        let mut msg = format!("became {} ({:.2} m, carry {})", spec.body.name, spec.body.height, format_mass(spec.capabilities.strength));
        if clamped {
            notes.push("held to this area's caps".into());
        }
        if !notes.is_empty() {
            msg.push_str(" — ");
            msg.push_str(&notes.join("; "));
        }
        Outcome::Done(self.summary(msg))
    }

    /// Applies `Action::Unbecome`: the player is themself again, as tall as before they became any
    /// character, if there is room; refitted and kept for undo as `Become` is.
    pub(super) fn unbecome(&mut self, actor: &mut Actor<'_>) -> Outcome {
        let Some(before) = self.characters.get(actor.id).cloned() else { return Outcome::Unchanged("already yourself".into()) };
        let size = before.own;
        match self.room_for(actor.body, None, size) {
            Ok(true) => {}
            Ok(false) => return Outcome::Denied(format!("not enough room to be yourself ({size:.2} m tall) here")),
            Err(e) => return Outcome::Denied(format!("room check failed: {e:#}")),
        }
        let strength = crate::cut::max_carry_mass_kg(size);
        let notes = self.refit_to(actor, size, strength, crate::physics::player_mass_kg(size), "you", &[]);
        let before_size = actor.body.size;
        actor.body.reset_to_size(size);
        self.characters.remove(actor.id);
        self.unrelate_plays_as(actor.id);
        self.history.push(WorldAction::Become { player: actor.id.to_string(), before: Some(before), after: None, before_size, after_size: size });
        self.dirty = true;
        let mut msg = format!("yourself again ({size:.2} m, carry {})", format_mass(strength));
        if !notes.is_empty() {
            msg.push_str(" — ");
            msg.push_str(&notes.join("; "));
        }
        Outcome::Done(self.summary(msg))
    }

    fn unrelate_plays_as(&mut self, player: &str) {
        let old: Vec<Relation> = self.graph.from_node(Kind::PlaysAs, &Node::Player(player.to_string())).collect();
        for r in old {
            self.unrelate(&r);
        }
    }
}
