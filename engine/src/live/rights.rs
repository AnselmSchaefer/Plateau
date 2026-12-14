//! Who may do what, as players set it in play (`WORLD_PLAN.md`, V): an owner's rule over their land
//! (tier C, theirs alone: the roles they name and whom they give them, what everyone else is given),
//! and a thing's lock (its owner's: then no one else moves, carries, cuts or takes it away, on any
//! tile).
//!
//! Both are what the rule book and the elements keep, so a save keeps them and `State` (R3) puts
//! them back with the rest. Neither is a change of the world's to undo: an owner sets the rule
//! again, or unlocks.

use serde::{Deserialize, Serialize};

use super::World;
use super::action::{Actor, Outcome};
use crate::physics::WorldMode;
use crate::rules::{MOST_MEMBERS, MOST_ROLES, NamedRole, RolePolicy, Roles, is_role_name};

/// The land an owner rules: a tile, or a plot of the rule book's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Land {
    Tile([i32; 2]),
    Plot(u32),
}

/// What an owner changes of their land's rule (`Action::Rule`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RuleChange {
    /// What everyone is given there: the floor at least (`RolePolicy::floor`), building for a
    /// public tile (`RolePolicy::builder`).
    Visitors(RolePolicy),
    /// A role named, given anew what it gives; or, with no policy, taken away from all it was given.
    Role {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        policy: Option<RolePolicy>,
    },
    /// `who` given the role `role`, or no longer.
    Member { role: String, who: String, may: bool },
    /// The tile's own mode for its owners and those given a role there (`WORLD_PLAN.md`, V: mode
    /// per tile), or the world's again (`None`). A plot has none of its own.
    Mode(#[serde(default, skip_serializing_if = "Option::is_none")] Option<WorldMode>),
    /// `who` made an owner beside those there are (`WORLD_PLAN.md`, V: co-owning is a second owner,
    /// not a grant), or an owner giving up their share (`may: false`, of themself alone: no owner
    /// puts out another).
    Owner { who: String, may: bool },
}

/// The most owners one land has.
pub const MOST_OWNERS: usize = 16;

impl World {
    /// Whether the element `id` is locked by its owner.
    pub fn is_locked(&self, id: u32) -> bool {
        self.find(id).is_some_and(|pl| pl.locked)
    }

    /// Why `who` may not move the element `id` (paddle it, work its controls), if they may not: it is
    /// another's, and locked. Who a kind the rule book grants joins to it may, as its owner may.
    pub(super) fn locked_off(&self, who: &str, id: u32) -> Option<String> {
        if !self.is_locked(id) {
            return None;
        }
        let owner = self.owner_of(id);
        if owner == Some(who) || self.given_of(id).iter().any(|(kind, p)| p == who && self.rules.grants.contains(kind)) {
            return None;
        }
        let whose = owner.unwrap_or("its owner");
        Some(format!("{whose} has locked {}: no one else moves it", self.element_name(id)))
    }

    /// `Action::Lock`: the actor's own thing locked, or let be.
    pub(super) fn lock(&mut self, actor: &Actor<'_>, id: u32, locked: bool) -> Outcome {
        let Some(pl) = self.find(id) else { return Outcome::Denied(format!("no element #{id}")) };
        let was = pl.locked;
        let name = self.element_name(id);
        match self.owner_of(id) {
            Some(o) if o == actor.id => {}
            Some(o) => return Outcome::Denied(format!("{name} is {o}'s: only they lock it")),
            None => return Outcome::Denied(format!("{name} is no one's: only what is one's own is locked")),
        }
        if was == locked {
            return Outcome::Unchanged(format!("{name} is {} already", if locked { "locked" } else { "unlocked" }));
        }
        if let Some(pl) = self.placed.iter_mut().find(|p| p.id == id) {
            pl.locked = locked;
        }
        self.dirty = true;
        Outcome::Done(self.summary(if locked {
            format!("{name} is locked: no one else moves, carries or cuts it")
        } else {
            format!("{name} is unlocked: others may move it as the land lets them")
        }))
    }

    /// `Action::Rule`: the rule of `land` changed by one of its owners.
    pub(super) fn rule_land(&mut self, actor: &Actor<'_>, land: Land, change: &RuleChange) -> Outcome {
        let (owners, label) = match land {
            Land::Tile(t) => match self.rules.areas.iter().find(|a| a.tile == t && a.is_claimed()) {
                Some(a) => (a.owners.clone(), format!("area ({}, {})", t[0], t[1])),
                None => return Outcome::Denied(format!("no one owns area ({}, {}): it has no rule to change", t[0], t[1])),
            },
            Land::Plot(id) => match self.rules.plots.iter().find(|p| p.id == id && !p.owners.is_empty()) {
                Some(p) => (p.owners.clone(), format!("plot \"{}\"", p.name)),
                None => return Outcome::Denied(format!("no one owns a plot #{id}: it has no rule to change")),
            },
        };
        if !owners.iter().any(|o| o == actor.id) {
            return Outcome::Denied(format!("{label} is not yours: only its owners change its rule"));
        }
        let cap = self.rules.cap;
        if let RuleChange::Visitors(policy) | RuleChange::Role { policy: Some(policy), .. } = change
            && cap.is_some_and(|c| !policy.within(c))
        {
            return Outcome::Denied("the world gives no one so much: its rule book caps every tile".into());
        }
        let said = match change {
            RuleChange::Mode(mode) => {
                let Land::Tile(t) = land else { return Outcome::Denied(format!("{label} has no mode of its own: its tile's holds")) };
                let area = self.rules.areas.iter_mut().find(|a| a.tile == t).expect("land just found");
                if area.mode == *mode {
                    return Outcome::Unchanged(format!("{label} is so already"));
                }
                area.mode = *mode;
                match mode {
                    Some(m) => format!("{label} is in {} mode for you and those you give roles", m.name()),
                    None => format!("{label} is in the world's mode ({})", self.mode.name()),
                }
            }
            RuleChange::Visitors(policy) => {
                if self.visitors_of(land) == Some(*policy) {
                    return Outcome::Unchanged(format!("everyone has that in {label} already"));
                }
                match land {
                    Land::Tile(t) => self.rules.areas.iter_mut().filter(|a| a.tile == t).for_each(|a| a.visitor_policy = *policy),
                    Land::Plot(id) => self.rules.plots.iter_mut().filter(|p| p.id == id).for_each(|p| p.visitor_policy = (*policy != RolePolicy::floor()).then_some(*policy)),
                }
                format!("everyone may now {} in {label}", describe(policy))
            }
            RuleChange::Role { name, policy: Some(policy) } => {
                if !is_role_name(name) {
                    return Outcome::Denied(format!("`{name}` is no role's name: one word of letters, digits, - and _"));
                }
                let roles = self.roles_mut(land).expect("land just found");
                let full = roles.len() >= MOST_ROLES;
                match roles.get_mut(name) {
                    Some(r) if r.policy == *policy => return Outcome::Unchanged(format!("{name} gives that in {label} already")),
                    Some(r) => r.policy = *policy,
                    None if full => return Outcome::Denied(format!("{label} names {MOST_ROLES} roles already")),
                    None => {
                        roles.insert(name.clone(), NamedRole { policy: *policy, members: Default::default() });
                    }
                }
                format!("{name} in {label}: {}", describe(policy))
            }
            RuleChange::Role { name, policy: None } => match self.roles_mut(land).expect("land just found").remove(name) {
                Some(r) => format!("{name} is no role in {label} now ({} had it)", r.members.len()),
                None => return Outcome::Unchanged(format!("{label} names no role {name}")),
            },
            RuleChange::Owner { who, may: true } => {
                if who.is_empty() || who == "-" || who.contains(',') || who.chars().any(char::is_whitespace) {
                    return Outcome::Denied(format!("`{who}` is no player's name"));
                }
                if owners.iter().any(|o| o == who) {
                    return Outcome::Unchanged(format!("{who} owns {label} already"));
                }
                if owners.len() >= MOST_OWNERS {
                    return Outcome::Denied(format!("{label} has {MOST_OWNERS} owners already"));
                }
                let (list, roles) = self.owners_mut(land).expect("land just found");
                list.push(who.clone());
                // An owner has all a role gives: none is theirs as well.
                for r in roles.values_mut() {
                    r.members.remove(who);
                }
                format!("{who} owns {label} with you: they change its rule as you do")
            }
            RuleChange::Owner { who, may: false } => {
                if who != actor.id {
                    return if owners.iter().any(|o| o == who) {
                        Outcome::Denied(format!("{who} owns {label} as you do: only they give up their share"))
                    } else {
                        Outcome::Unchanged(format!("{who} does not own {label}"))
                    };
                }
                if owners.len() == 1 {
                    return Outcome::Denied(format!("you are the only owner of {label}: give it back instead (Shift+9)"));
                }
                let (list, _) = self.owners_mut(land).expect("land just found");
                list.retain(|o| o != who);
                format!("you no longer own {label}; {} do", owners.iter().filter(|o| *o != who).cloned().collect::<Vec<_>>().join(" and "))
            }
            RuleChange::Member { role, who, may } => {
                if owners.iter().any(|o| o == who) {
                    return Outcome::Unchanged(format!("{who} owns {label}: no role gives them more"));
                }
                if who.is_empty() || who == "-" || who.contains(',') || who.chars().any(char::is_whitespace) {
                    return Outcome::Denied(format!("`{who}` is no player's name"));
                }
                let roles = self.roles_mut(land).expect("land just found");
                let Some(r) = roles.get_mut(role) else { return Outcome::Denied(format!("{label} names no role {role}: name it first")) };
                if *may && r.members.len() >= MOST_MEMBERS && !r.members.contains(who) {
                    return Outcome::Denied(format!("{MOST_MEMBERS} have {role} in {label} already"));
                }
                let changed = if *may { r.members.insert(who.clone()) } else { r.members.remove(who) };
                match (changed, may) {
                    (true, true) => format!("{who} is {role} in {label}"),
                    (true, false) => format!("{who} is no longer {role} in {label}"),
                    (false, true) => return Outcome::Unchanged(format!("{who} is {role} in {label} already")),
                    (false, false) => return Outcome::Unchanged(format!("{who} was not {role} in {label}")),
                }
            }
        };
        self.dirty = true;
        Outcome::Done(self.summary(said))
    }

    fn owners_mut(&mut self, land: Land) -> Option<(&mut Vec<String>, &mut Roles)> {
        match land {
            Land::Tile(t) => self.rules.areas.iter_mut().find(|a| a.tile == t).map(|a| (&mut a.owners, &mut a.roles)),
            Land::Plot(id) => self.rules.plots.iter_mut().find(|p| p.id == id).map(|p| (&mut p.owners, &mut p.roles)),
        }
    }

    fn roles_mut(&mut self, land: Land) -> Option<&mut Roles> {
        match land {
            Land::Tile(t) => self.rules.areas.iter_mut().find(|a| a.tile == t).map(|a| &mut a.roles),
            Land::Plot(id) => self.rules.plots.iter_mut().find(|p| p.id == id).map(|p| &mut p.roles),
        }
    }

    /// What everyone is given in `land`.
    pub fn visitors_of(&self, land: Land) -> Option<RolePolicy> {
        match land {
            Land::Tile(t) => self.rules.areas.iter().find(|a| a.tile == t).map(|a| a.visitor_policy),
            Land::Plot(id) => self.rules.plots.iter().find(|p| p.id == id).map(|p| p.visitor_policy.unwrap_or_else(RolePolicy::floor)),
        }
    }

    /// The roles of `land`, if anyone owns it.
    pub fn roles_of(&self, land: Land) -> Option<&Roles> {
        match land {
            Land::Tile(t) => self.rules.areas.iter().find(|a| a.tile == t && a.is_claimed()).map(|a| &a.roles),
            Land::Plot(id) => self.rules.plots.iter().find(|p| p.id == id && !p.owners.is_empty()).map(|p| &p.roles),
        }
    }
}

/// What `policy` lets one do, in a few words.
fn describe(policy: &RolePolicy) -> String {
    use crate::rules::CutCarryPolicy;
    let up_to = |what: &str, s: Option<crate::Size>| s.map(|s| format!("{what} up to {}'s size", s.name()));
    let mut parts: Vec<String> = [up_to("place", policy.place_max), up_to("sculpt", policy.sculpt_max), up_to("change water", policy.water_max)].into_iter().flatten().collect();
    if policy.cut_carry == CutCarryPolicy::Any {
        parts.push("cut and carry anyone's things".into());
    }
    if parts.is_empty() { "walk, ride and use what is there (the floor)".into() } else { parts.join(", ") }
}
