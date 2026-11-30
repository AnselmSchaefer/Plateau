//! Player-made characters in the live world (`WORLD_PLAN.md`, phase L): swapping via
//! `Action::Become`, clamping to area capability caps, checking room before growth, refitting
//! what the character is part of (seats, carried items, boats), and updating the world graph's
//! `plays_as` edge while keeping `owned_by` on the player.

use super::action::{Actor, Outcome};
use super::{World, WorldAction};
use crate::body::{Body, SEAT_HIGHEST, SEAT_LOWEST};
use crate::character::CharacterSpec;
use crate::compose::PlacementTransform;
use crate::cut::{check_carry_with_strength, format_mass};
use crate::graph::{Kind, Node, Relation};
use crate::modules::relative_to_root;
use crate::physics::{BuoyancyState, compute_buoyancy};

/// A player's active character module and its clamped effective specification.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveCharacter {
    pub module: String,
    pub sha256: String,
    pub seed: u64,
    pub params: Vec<f32>,
    /// Effective spec after applying area `CapabilityCaps`.
    pub spec: CharacterSpec,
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

    /// Synchronizes `body.profile` with `player`'s active character (for replay and reload).
    pub fn sync_body_profile(&self, player: &str, body: &mut Body) {
        match self.characters.get(player) {
            Some(c) => body.profile = Some(crate::body::BodyProfile::from_spec(&c.spec)),
            None => body.profile = None,
        }
    }

    /// Applies `Action::Become`: loads and validates the character module, clamps it to the area's
    /// `CapabilityCaps`, refuses growth if there is no room, refits seats / carried objects /
    /// boats, updates `body`, `characters`, and `graph`, and records undo history.
    pub(super) fn become_character(
        &mut self,
        actor: &mut Actor<'_>,
        module: &str,
        params: &[f32],
        seed: Option<u64>,
    ) -> Outcome {
        let rel_module = relative_to_root(module, &self.root);
        let compiled = match self.char_catalog.get_or_load(&rel_module) {
            Ok(c) => c,
            Err(e) => return Outcome::Denied(format!("character refused: {e:#}")),
        };
        let seed = seed.unwrap_or(self.seed);
        let raw = match compiled.eval(seed, params) {
            Ok(s) => s,
            Err(e) => return Outcome::Denied(format!("character invalid: {e:#}")),
        };
        let pos = actor.body.feet.map(|c| c as f32);
        let caps = self.rules.capability_caps_at(pos);
        let spec = caps.clamp_spec(&raw);
        let clamped = spec != raw;

        // If seated, verify room at the standing position in case the new character must stand up.
        let check_feet = actor.body.seat.map_or(actor.body.feet, |s| s.stood);
        let new_radius = spec.body.shape.radius();
        let growing = spec.body.height > actor.body.size + 1e-4
            || new_radius > actor.body.radius() + 1e-4
            || matches!(spec.body.shape, crate::character::BodyShape::Balls(_));
        if growing {
            let mut combined = self.combined();
            match Body::fits_spec(&mut combined, check_feet, actor.body.yaw, &spec) {
                Ok(true) => {}
                Ok(false) => {
                    return Outcome::Denied(format!(
                        "not enough room to become {} ({:.2} m tall) here",
                        spec.body.name, spec.body.height
                    ));
                }
                Err(e) => return Outcome::Denied(format!("room check failed: {e:#}")),
            }
        }

        let mut notes: Vec<String> = Vec::new();

        // Refit seat: stand up if the new body height no longer fits the seat's knee-height band.
        if let Some(seat) = actor.body.seat {
            let seat_h = (seat.at[1] - seat.stood[1]) as f32;
            let lo = SEAT_LOWEST * spec.body.height;
            let hi = SEAT_HIGHEST * spec.body.height;
            if !(lo..=hi).contains(&seat_h) {
                actor.body.feet = seat.stood;
                actor.body.seat = None;
                notes.push("stood up from seat".into());
            }
        }

        // Refit held object: if the new character cannot hold it, set it down cleanly at their feet.
        if let Some(held) = self.held {
            let can_hold = self.carry_physics(held.id).is_some_and(|phys| {
                let is_sdf = self.find(held.id).is_some_and(|pl| self.is_sdf_element(pl));
                check_carry_with_strength(&phys, is_sdf, spec.body.height, spec.capabilities.strength, self.carried_pack_kg(actor.id)).is_allowed()
            });
            if !can_hold {
                let drop_pos = [actor.body.feet[0] as f32, actor.body.feet[1] as f32, actor.body.feet[2] as f32];
                let scale = self.find(held.id).map_or(held.from.scale, |pl| pl.scale);
                let tf = self.lifted_clear(held.id, PlacementTransform::with_rot(drop_pos, held.from.rot, scale));
                let name = self.element_name(held.id);
                self.release_held(tf, true, Some(&mut *actor.body));
                self.shaken(held.id);
                self.unrelate_moved(held.id);
                if self.physics_of(held.id).is_some_and(|p| p.rooted) && !self.graph.contains(&Relation::uprooted(held.id)) {
                    self.relate(Relation::uprooted(held.id));
                }
                self.settle_relations(held.id);
                self.pending.mend.insert(held.id);
                self.pending.unsteady.insert(held.id);
                notes.push(format!("dropped {name} (too heavy for {})", spec.body.name));
            }
        }

        // Refit boat piloting if the new character is too heavy to keep the vessel afloat.
        if let Some(boat_id) = self.piloting
            && let (Some(pl), Some(phys)) = (self.find(boat_id).cloned(), self.runtime.physics_of(boat_id))
        {
            let rider_kg = spec.body.mass + self.carried_pack_kg(actor.id);
            if let Ok(BuoyancyState::Sinking { .. }) = compute_buoyancy(&phys, pl.transform(), &mut self.region, rider_kg) {
                let name = self.element_name(boat_id);
                self.piloting = None;
                notes.push(format!("dismounted {name} (too heavy)"));
            }
        }

        let before = self.characters.get(actor.id).cloned();
        let before_size = actor.body.size;
        let after = ActiveCharacter {
            module: rel_module.clone(),
            sha256: compiled.sha256.clone(),
            seed,
            params: params.to_vec(),
            spec: spec.clone(),
        };

        actor.body.apply_character(&spec);
        self.characters.insert(actor.id.to_string(), after.clone());

        // Replace `plays_as(@player, ...)` in the world graph; `owned_by` stays the player's.
        let old_plays: Vec<Relation> = self.graph.from_node(Kind::PlaysAs, &Node::Player(actor.id.to_string())).collect();
        for r in old_plays {
            self.unrelate(&r);
        }
        self.relate(Relation::plays_as(actor.id, &rel_module));

        self.history.push(WorldAction::Become {
            player: actor.id.to_string(),
            before,
            after,
            before_size,
        });
        self.dirty = true;

        let mut msg = format!(
            "became {} ({:.2} m, carry {})",
            spec.body.name,
            spec.body.height,
            format_mass(spec.capabilities.strength)
        );
        if clamped {
            notes.push("clamped to area caps".into());
        }
        if !notes.is_empty() {
            msg.push_str(" — ");
            msg.push_str(&notes.join("; "));
        }
        Outcome::Done(self.summary(msg))
    }
}
