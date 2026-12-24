//! Multi-scale ownership & permission Rule Book (Phase A).
//!
//! Enforced strictly by the engine / authoritative server (never trusted to `.wasm` modules).
//! Permissions operate across four dimensions:
//! - **Principals**: a tile's or a plot's `owners`, the players given each of its named `roles`,
//!   everyone else (its visitors), plus each object's owner (the world graph's `owned_by`, `graph`)
//!   and whether they locked it.
//! - **Tiers** (`WORLD_PLAN.md`, V): the floor everyone has everywhere and is never asked (walk,
//!   ride, use, handle one's own things); building, as a role or the visitors' policy gives it; and
//!   what only an owner does (change the rule: `live::Action::Rule`). The world's `cap` bounds all.
//! - **Spatial scopes**: 64 m tile policies (`AreaPolicy`), optional claimed sub-volumes (`Plot`,
//!   e.g. a tiny home plot inside a shared forest), and protected `border_guard` / `spawn_guard`
//!   buffers for non-owners.
//! - **Scale caps**: orthogonal `sculpt_max`, `place_max`, and `water_max` (`None` or `Some(Size)`),
//!   allowing e.g. tiny-only building inside a shared area while blocking person-scale terraforming.
//! - **Object ownership**: `CutCarryPolicy::{OwnOnly, Any}` so visitors can relocate or cut
//!   their own placed objects without griefing others'.

use std::collections::{BTreeMap, BTreeSet};
use crate::math::Exact;

use serde::{Deserialize, Serialize};

use wasmtime::bail;

use crate::character::CapabilityCaps;
use crate::physics::WorldMode;
use crate::{Result, START, Size, WIDTH};

/// What a player is on a tile or a plot: one of its owners, one given a role there by them, or a
/// visitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Owner,
    Member,
    Visitor,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Member => "member",
            Role::Visitor => "visitor",
        }
    }
}

/// Whose placed things one may chop (`K`), grab and carry (`G`), or take away: one's own (the
/// floor, everywhere), or anyone's; the lesser first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CutCarryPolicy {
    OwnOnly,
    Any,
}

impl CutCarryPolicy {
    pub fn name(self) -> &'static str {
        match self {
            CutCarryPolicy::OwnOnly => "own",
            CutCarryPolicy::Any => "any",
        }
    }

    pub fn from_name(s: &str) -> Option<CutCarryPolicy> {
        match s {
            "own" => Some(CutCarryPolicy::OwnOnly),
            "any" => Some(CutCarryPolicy::Any),
            _ => None,
        }
    }
}

/// What a role gives on a tile or a plot, above the floor everyone has everywhere (`WORLD_PLAN.md`,
/// V's tier A: walk, fly, swim, drive and ride; work doors, seats and controls; pick up and put down
/// one's own things). No tile gives less: none is walled off, and what is used is not refused. What
/// a role adds is building (tier B): placing, sculpting and changing water, each up to a size, and
/// cutting and carrying as `cut_carry` says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RolePolicy {
    /// Maximum player size allowed to sculpt/carve terrain (`None` = forbidden).
    pub sculpt_max: Option<Size>,
    /// Maximum player size allowed to place standalone `.wasm` elements (`None` = forbidden).
    pub place_max: Option<Size>,
    /// Maximum player size allowed to modify/expand/add water (`None` = forbidden).
    pub water_max: Option<Size>,
    /// Whether chopping, carrying, or removing placed objects is allowed.
    pub cut_carry: CutCarryPolicy,
}

/// The more of two sizes a role may build at (`None`, none at all, the least).
fn larger(a: Option<Size>, b: Option<Size>) -> Option<Size> {
    a.max(b)
}

/// The less of two (`None` the least).
fn smaller(a: Option<Size>, b: Option<Size>) -> Option<Size> {
    a.min(b)
}

impl RolePolicy {
    /// Full permissions at every scale (owners & unclaimed single-player areas).
    pub fn full() -> RolePolicy {
        RolePolicy { sculpt_max: Some(Size::Person), place_max: Some(Size::Person), water_max: Some(Size::Person), cut_carry: CutCarryPolicy::Any }
    }

    /// Building (V's tier B): place, sculpt and change water up to a person's size, cut and carry
    /// others' things. A **public** tile gives it to everyone (its `visitor_policy`).
    pub fn builder() -> RolePolicy {
        RolePolicy::full()
    }

    /// Tiny-friendly community visitor policy: visitors may carve/furnish tiny homes and carry
    /// their own placed items without altering person-scale landmarks or water.
    pub fn tiny_visitor() -> RolePolicy {
        RolePolicy { sculpt_max: Some(Size::Tiny), place_max: Some(Size::Tiny), water_max: None, cut_carry: CutCarryPolicy::OwnOnly }
    }

    /// The wilderness (`WORLD_PLAN.md`, R1; V's tier A and placing): in a world shared by several
    /// players, a tile no one claimed lets everyone place elements (person-sized at most, within a
    /// quota the rule book keeps: `RuleBook::wild_quota`), and pick up, put down, cut or take away their
    /// own; nothing that changes the land (no sculpting, no water changed), nothing of others'.
    pub fn wilderness() -> RolePolicy {
        RolePolicy { sculpt_max: None, place_max: Some(Size::Person), water_max: None, cut_carry: CutCarryPolicy::OwnOnly }
    }

    /// The floor alone (V's tier A): nothing that changes the land, nothing of others'; what is
    /// one's own one still picks up and puts down, cuts and takes away.
    pub fn floor() -> RolePolicy {
        RolePolicy { sculpt_max: None, place_max: None, water_max: None, cut_carry: CutCarryPolicy::OwnOnly }
    }

    /// What either gives: the larger of each (a player with two roles has what both give).
    pub fn join(self, other: RolePolicy) -> RolePolicy {
        RolePolicy {
            sculpt_max: larger(self.sculpt_max, other.sculpt_max),
            place_max: larger(self.place_max, other.place_max),
            water_max: larger(self.water_max, other.water_max),
            cut_carry: self.cut_carry.max(other.cut_carry),
        }
    }

    /// What both give: the smaller of each (a tile's grant under the world's cap).
    pub fn meet(self, other: RolePolicy) -> RolePolicy {
        RolePolicy {
            sculpt_max: smaller(self.sculpt_max, other.sculpt_max),
            place_max: smaller(self.place_max, other.place_max),
            water_max: smaller(self.water_max, other.water_max),
            cut_carry: self.cut_carry.min(other.cut_carry),
        }
    }

    /// Whether it gives nothing `cap` does not.
    pub fn within(self, cap: RolePolicy) -> bool {
        self.meet(cap) == self
    }

    /// Encodes as compact key/value string for `WorldSave` (`sculpt,place,water,cut`).
    pub fn encode(&self) -> String {
        let sz = |o: Option<Size>| o.map_or("none", Size::name);
        format!("{},{},{},{}", sz(self.sculpt_max), sz(self.place_max), sz(self.water_max), self.cut_carry.name())
    }

    pub fn decode(s: &str) -> Result<RolePolicy> {
        let parts: Vec<&str> = s.split(',').collect();
        if parts.len() != 4 {
            bail!("expected 4 comma-separated RolePolicy fields (sculpt,place,water,cut), got `{s}`");
        }
        let ps = |i: usize| -> Result<Option<Size>> {
            match parts[i] {
                "none" => Ok(None),
                "tiny" => Ok(Some(Size::Tiny)),
                "person" => Ok(Some(Size::Person)),
                other => bail!("invalid size `{other}` in RolePolicy"),
            }
        };
        let cut_carry = CutCarryPolicy::from_name(parts[3]).ok_or_else(|| wasmtime::format_err!("invalid cut_carry `{}`", parts[3]))?;
        Ok(RolePolicy { sculpt_max: ps(0)?, place_max: ps(1)?, water_max: ps(2)?, cut_carry })
    }
}

/// The most roles a tile or a plot names.
pub const MOST_ROLES: usize = 16;
/// The most players one role is given to.
pub const MOST_MEMBERS: usize = 256;
/// The longest a role's name is, in characters.
const LONGEST_ROLE_NAME: usize = 32;

/// A role an owner names on their tile or plot (`WORLD_PLAN.md`, V's "what others get, the owner
/// says"): what it gives, and to whom.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedRole {
    pub policy: RolePolicy,
    pub members: BTreeSet<String>,
}

/// The roles of a tile or a plot, by name.
pub type Roles = BTreeMap<String, NamedRole>;

/// One role, `name`, given to `members`, what it gives `policy`.
pub fn one_role(name: &str, policy: RolePolicy, members: &[&str]) -> Roles {
    Roles::from([(name.to_string(), NamedRole { policy, members: members.iter().map(|m| m.to_string()).collect() })])
}

/// Whether `name` may name a role: one word of letters, digits, `-` and `_`, at most 32 long.
pub fn is_role_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= LONGEST_ROLE_NAME && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_')
}

/// Whether `player` is given any of `roles`.
fn is_member(roles: &Roles, player: &str) -> bool {
    roles.values().any(|r| r.members.contains(player))
}

/// What `visitor` and each of `roles` given to `player` give together.
fn given(roles: &Roles, visitor: RolePolicy, player: &str) -> RolePolicy {
    roles.values().filter(|r| r.members.contains(player)).fold(visitor, |p, r| p.join(r.policy))
}

fn validate_roles(roles: &Roles, label: &str) -> Result<()> {
    if roles.len() > MOST_ROLES {
        bail!("{label} names {} roles, and {MOST_ROLES} at most", roles.len());
    }
    for (name, role) in roles {
        if !is_role_name(name) {
            bail!("invalid role name `{name}` in {label}");
        }
        if role.members.len() > MOST_MEMBERS {
            bail!("role `{name}` in {label} is given to {} players, and {MOST_MEMBERS} at most", role.members.len());
        }
        validate_principals(role.members.iter(), &format!("role `{name}` of {label}"))?;
    }
    Ok(())
}

/// ` role <name> <policy> <members>` for each, as the save writes them.
fn write_roles(roles: &Roles, out: &mut String) {
    for (name, r) in roles {
        let members = if r.members.is_empty() { "-".to_string() } else { r.members.iter().cloned().collect::<Vec<_>>().join(",") };
        out.push_str(&format!(" role {name} {} {members}", r.policy.encode()));
    }
}

/// The roles written from `tok[from..]`, each ` role <name> <policy> <members>`.
fn parse_roles(tok: &[&str], line_no: usize) -> Result<Roles> {
    let mut roles = Roles::new();
    for chunk in tok.chunks(4) {
        let [kw, name, policy, members] = chunk else { bail!("line {line_no}: a role is `role <name> <policy> <members>`") };
        if *kw != "role" {
            bail!("line {line_no}: expected `role`, got `{kw}`");
        }
        let role = NamedRole { policy: RolePolicy::decode(policy)?, members: parse_list(members).into_iter().collect() };
        if roles.insert(name.to_string(), role).is_some() {
            bail!("line {line_no}: role `{name}` written twice");
        }
    }
    Ok(roles)
}

/// A claimed 3D sub-volume inside the world (e.g. one tree trunk cavity leased to a tiny builder
/// inside a shared forest tile). Its owners rule it as a tile's rule the tile.
#[derive(Clone, Debug, PartialEq)]
pub struct Plot {
    pub id: u32,
    pub name: String,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub owners: Vec<String>,
    /// The roles its owners name, and whom they give each.
    pub roles: Roles,
    /// What it gives everyone else; `None` for the floor alone.
    pub visitor_policy: Option<RolePolicy>,
}

impl Plot {
    pub fn contains_point(&self, p: [f32; 3]) -> bool {
        (0..3).all(|a| p[a] >= self.lo[a] && p[a] <= self.hi[a])
    }

    pub fn contains_box(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        (0..3).all(|a| lo[a] >= self.lo[a] && hi[a] <= self.hi[a])
    }

    pub fn overlaps_box(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        (0..3).all(|a| hi[a] >= self.lo[a] && lo[a] <= self.hi[a])
    }

    pub fn is_owner(&self, player: &str) -> bool {
        self.owners.iter().any(|o| o == player)
    }

    /// Whether `player` is given one of its roles.
    pub fn is_member(&self, player: &str) -> bool {
        is_member(&self.roles, player)
    }

    /// What it gives `player`, if they are not an owner: what it gives everyone, and their roles.
    pub fn policy_of(&self, player: &str) -> Option<RolePolicy> {
        (!self.is_owner(player)).then(|| given(&self.roles, self.visitor_policy.unwrap_or_else(RolePolicy::floor), player))
    }

    /// `self` with `role` given to `members`, what it gives `policy`.
    pub fn with_role(mut self, role: &str, policy: RolePolicy, members: &[&str]) -> Plot {
        self.roles.extend(one_role(role, policy, members));
        self
    }

    pub fn validate(&self) -> Result<()> {
        if self.id == 0 {
            bail!("plot id must be >= 1");
        }
        if self.name.is_empty() || self.name.chars().any(char::is_whitespace) {
            bail!("plot name must be non-empty without whitespace, got `{}`", self.name);
        }
        for a in 0..3 {
            if !self.lo[a].is_finite() || !self.hi[a].is_finite() || self.lo[a] >= self.hi[a] {
                bail!("plot `{}` has invalid bounds lo={:?} hi={:?}", self.name, self.lo, self.hi);
            }
        }
        validate_principals(self.owners.iter(), "plot owners")?;
        validate_roles(&self.roles, &format!("plot `{}`", self.name))
    }
}

/// Ownership and permission rules for one 64 m × 64 m tile `[gx, gz]`.
///
/// When `owners` is empty, the tile is treated as **unclaimed / open** (full permissions for local
/// single-player play and community sandboxes). Once at least one owner is listed, everyone else
/// has what `visitor_policy` gives and the roles they are given (`roles`), kept out of
/// `border_guard` and `spawn_guard`.
#[derive(Clone, Debug, PartialEq)]
pub struct AreaPolicy {
    pub tile: [i32; 2],
    pub owners: Vec<String>,
    /// The roles its owners name, and whom they give each (`WORLD_PLAN.md`, V: "friend", "builder").
    pub roles: Roles,
    /// What it gives everyone (the floor at least; `RolePolicy::builder` for a public tile).
    pub visitor_policy: RolePolicy,
    /// Non-owners cannot sculpt terrain within this many metres of any tile edge (`0.0` disables).
    pub border_guard: f32,
    /// Non-owners cannot sculpt terrain within this radius of the tile's spawn point `(32, 60)`.
    pub spawn_guard: f32,
    /// The mode its owners set it to, for themselves and the players they give roles
    /// (`WORLD_PLAN.md`, V: mode per tile); everyone else, and anything that reaches beyond it, is
    /// in the world's. `None`: the world's for all.
    pub mode: Option<WorldMode>,
}

impl AreaPolicy {
    /// Open unclaimed policy (default for single-player worlds).
    pub fn open(tile: [i32; 2]) -> AreaPolicy {
        AreaPolicy { tile, owners: Vec::new(), roles: Roles::new(), visitor_policy: RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, mode: None }
    }

    /// Standard owned tile: full rights for `owner`, the floor for everyone else, with `2.0 m`
    /// border guard and `3.0 m` spawn guard.
    pub fn owned(tile: [i32; 2], owner: impl Into<String>) -> AreaPolicy {
        AreaPolicy { tile, owners: vec![owner.into()], roles: Roles::new(), visitor_policy: RolePolicy::floor(), border_guard: 2.0, spawn_guard: 3.0, mode: None }
    }

    /// `self` with `role` given to `members`, what it gives `policy`.
    pub fn with_role(mut self, role: &str, policy: RolePolicy, members: &[&str]) -> AreaPolicy {
        self.roles.extend(one_role(role, policy, members));
        self
    }

    pub fn is_claimed(&self) -> bool {
        !self.owners.is_empty()
    }

    pub fn is_owner(&self, player: &str) -> bool {
        self.owners.iter().any(|o| o == player)
    }

    pub fn role_of(&self, player: &str) -> Role {
        if !self.is_claimed() || self.is_owner(player) {
            Role::Owner
        } else if is_member(&self.roles, player) {
            Role::Member
        } else {
            Role::Visitor
        }
    }

    /// The mode it is in for `player`: its own, if its owners set one and `player` is one of them
    /// or given a role; else `None` (the world's).
    pub fn mode_for(&self, player: &str) -> Option<WorldMode> {
        self.mode.filter(|_| self.is_claimed() && self.role_of(player) != Role::Visitor)
    }

    /// What it gives `player`, if they are not an owner (of a tile no one claimed, everyone is).
    pub fn policy_of(&self, player: &str) -> Option<RolePolicy> {
        (self.role_of(player) != Role::Owner).then(|| given(&self.roles, self.visitor_policy, player))
    }

    pub fn validate(&self) -> Result<()> {
        validate_principals(self.owners.iter(), "area owners")?;
        validate_roles(&self.roles, &format!("area ({}, {})", self.tile[0], self.tile[1]))?;
        if !self.border_guard.is_finite() || self.border_guard < 0.0 || self.border_guard > WIDTH * 0.5 {
            bail!("invalid border_guard {}", self.border_guard);
        }
        if !self.spawn_guard.is_finite() || self.spawn_guard < 0.0 || self.spawn_guard > WIDTH {
            bail!("invalid spawn_guard {}", self.spawn_guard);
        }
        Ok(())
    }
}

/// One player action validated against the `RuleBook`. What the floor gives everyone everywhere
/// (walking, working doors, seats and controls) is never asked.
#[derive(Clone, Debug)]
pub enum Action<'a> {
    Sculpt { lo: [f32; 3], hi: [f32; 3], player_size: f32, is_water: bool },
    PlaceElement { at: [f32; 3], player_size: f32 },
    /// A solid revision needs placement rights throughout its footprint.
    GrowElement { lo: [f32; 3], hi: [f32; 3], player_size: f32 },
    /// `owner`: who owns the element (the world graph's `owned_by`); `given`: the relations of
    /// declared kinds joining it to a player (`Given`), which the rule book's `grants` may count
    /// as owning; `locked`: whether its owner locked it (`WORLD_PLAN.md`, V: then no one else moves,
    /// carries, cuts or takes it away, on any tile).
    RemoveElement { at: [f32; 3], owner: Option<&'a str>, given: &'a [Given], locked: bool },
    CutOrCarry { at: [f32; 3], owner: Option<&'a str>, given: &'a [Given], locked: bool },
    SculptElement { at: [f32; 3], player_size: f32, owner: Option<&'a str>, given: &'a [Given], locked: bool },
    ModifyWater { lo: [f32; 3], hi: [f32; 3], player_size: f32 },
}

/// A relation of a declared kind joining an element to a player, as the rule book asks it: the
/// kind's name (`module/name`) and the player (`WORLD_PLAN.md`, phase O).
pub type Given = (String, String);

impl Action<'_> {
    /// Whether `player` may do to the element what its owner may: they own it, or a kind the rule
    /// book `grants` joins it to them.
    fn as_owner(&self, player: &str, grants: &BTreeSet<String>) -> bool {
        match *self {
            Action::RemoveElement { owner, given, .. } | Action::CutOrCarry { owner, given, .. } | Action::SculptElement { owner, given, .. } => {
                owner == Some(player) || given.iter().any(|(kind, who)| who == player && grants.contains(kind))
            }
            _ => false,
        }
    }

    /// Why no one but its owner may do it, if no one may: the element is locked.
    fn locked_off(&self, player: &str, grants: &BTreeSet<String>) -> Option<String> {
        match *self {
            Action::RemoveElement { owner, locked: true, .. } | Action::CutOrCarry { owner, locked: true, .. } | Action::SculptElement { owner, locked: true, .. }
                if !self.as_owner(player, grants) =>
            {
                let whose = owner.unwrap_or("its owner");
                Some(format!("{whose} has locked it: no one else moves, carries or cuts it"))
            }
            _ => None,
        }
    }

    fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        match *self {
            Action::PlaceElement { at, .. }
            | Action::RemoveElement { at, .. }
            | Action::CutOrCarry { at, .. }
            | Action::SculptElement { at, .. } => (at, at),
            Action::Sculpt { lo, hi, .. } | Action::ModifyWater { lo, hi, .. } | Action::GrowElement { lo, hi, .. } => (lo, hi),
        }
    }
}

/// Explanation returned when the `RuleBook` blocks an action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Denial {
    pub tile: [i32; 2],
    pub reason: String,
}

impl std::fmt::Display for Denial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason)
    }
}

/// The strengths of a world's physics (`WORLD_PLAN.md`, phase N): the rule book sets how strong
/// gravity, the wind, grip and lift are, never what may move how. "No flying here" is lift at
/// nought: a wing or a rotor lifts nothing, and what flew comes down; a car or a boat is no
/// different for it. Saved as `strengths gravity G wind X Y Z grip K lift L` for the world, and
/// `strengths <gx> <gz> …` for a tile of its own, when not the defaults.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strengths {
    /// Metres a second a second, down.
    pub gravity: f32,
    /// The wind, metres a second (what a sail is pushed by, and what moves through the air meets).
    pub wind: [f32; 3],
    /// How well wheels and feet hold the ground, times each material's own grip.
    pub grip: f32,
    /// How much wings and rotors lift, times what they would.
    pub lift: f32,
}

impl Default for Strengths {
    fn default() -> Strengths {
        Strengths { gravity: 9.81, wind: [0.0; 3], grip: 1.0, lift: 1.0 }
    }
}

impl Strengths {
    pub fn is_default(&self) -> bool {
        *self == Strengths::default()
    }

    /// Whether each is finite and within reason: gravity 0 to 50, the wind at most 60 m/s each way,
    /// grip 0 to 4, lift 0 to 4.
    pub fn validate(&self) -> Result<()> {
        let ok = self.gravity.is_finite()
            && (0.0..=50.0).contains(&self.gravity)
            && self.wind.iter().all(|w| w.is_finite() && w.abs() <= 60.0)
            && self.grip.is_finite()
            && (0.0..=4.0).contains(&self.grip)
            && self.lift.is_finite()
            && (0.0..=4.0).contains(&self.lift);
        if !ok {
            bail!("strengths out of range: gravity {} (0 to 50), wind {:?} (60 m/s at most), grip {} and lift {} (0 to 4)", self.gravity, self.wind, self.grip, self.lift);
        }
        Ok(())
    }

    /// The `strengths` record (for the tile `tile`, or the world), if they are not the defaults.
    pub fn format_record(&self, tile: Option<[i32; 2]>) -> Option<String> {
        (!self.is_default()).then(|| {
            let w = self.wind;
            let at = tile.map_or_else(String::new, |t| format!(" {} {}", t[0], t[1]));
            format!("strengths{at} gravity {} wind {} {} {} grip {} lift {}", self.gravity, w[0], w[1], w[2], self.grip, self.lift)
        })
    }

    /// Reads a `strengths [<gx> <gz>] …` record (any of its fields, the rest the defaults): the tile
    /// it is for, if it names one.
    pub fn parse_record(line: &str, line_no: usize) -> Result<(Option<[i32; 2]>, Strengths)> {
        let mut tok: Vec<&str> = line.split_whitespace().collect();
        let tile = match (tok.get(1).and_then(|t| t.parse::<i32>().ok()), tok.get(2).and_then(|t| t.parse::<i32>().ok())) {
            (Some(gx), Some(gz)) => {
                tok.drain(1..3);
                Some([gx, gz])
            }
            _ => None,
        };
        let mut s = Strengths::default();
        let num = |t: Option<&&str>| -> Result<f32> {
            let t = t.ok_or_else(|| wasmtime::format_err!("line {line_no}: a strength is missing its value"))?;
            t.parse::<f32>().map_err(|e| wasmtime::format_err!("line {line_no}: bad strength `{t}`: {e}"))
        };
        let mut i = 1;
        while i < tok.len() {
            match tok[i] {
                "gravity" => s.gravity = num(tok.get(i + 1))?,
                "grip" => s.grip = num(tok.get(i + 1))?,
                "lift" => s.lift = num(tok.get(i + 1))?,
                "wind" => {
                    s.wind = [num(tok.get(i + 1))?, num(tok.get(i + 2))?, num(tok.get(i + 3))?];
                    i += 2;
                }
                other => bail!("line {line_no}: unknown strength `{other}`"),
            }
            i += 2;
        }
        s.validate()?;
        Ok((tile, s))
    }
}

/// Complete multi-area permission table persisted alongside a world manifest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RuleBook {
    pub areas: Vec<AreaPolicy>,
    pub plots: Vec<Plot>,
    /// Per-tile capability caps for player-made characters (`WORLD_PLAN.md`, phase L).
    pub caps: BTreeMap<[i32; 2], CapabilityCaps>,
    /// Whether material is counted in `world` mode (`WORLD_PLAN.md`, phase H): what is dug is
    /// carried (and weighs), and what is built is paid from it. Off unless a world switches it on
    /// (saved as `economy on`): digging then removes material, building makes it, nothing is
    /// counted, while the tools' rules still hold.
    pub economy: bool,
    /// How strong gravity, the wind, grip and lift are (phase N), in the world, and in the tiles
    /// that have their own.
    pub strengths: Strengths,
    pub tile_strengths: BTreeMap<[i32; 2], Strengths>,
    /// Declared kinds (`module/name`) whose relation joining an element to a player lets that
    /// player do to it what its owner may (`WORLD_PLAN.md`, phase O: the rule book asks declared
    /// relations as it asks `owned_by`). Saved as `grant <kind>`; each must be declared, with a
    /// character at one end and an element at the other.
    pub grants: BTreeSet<String>,
    /// The most any tile or plot gives anyone, its owners too (`WORLD_PLAN.md`, V: the world caps
    /// every tile); `None` for no cap. Saved as `cap <policy>`.
    pub cap: Option<RolePolicy>,
    /// How many tiles one player may claim (`WORLD_PLAN.md`, V: making a tile); `None` for
    /// `USUAL_CLAIMS`. Saved as `claims <n>`.
    pub claims: Option<u32>,
    /// How long, in seconds of the world's clock, a claimed tile its owners and role holders do not
    /// build on goes back to the wilderness; `None`: never. Saved as `lapse <seconds>`.
    pub lapse: Option<u32>,
    /// How long, in seconds of the world's clock, a land's owner waits after giving notice before
    /// sending another's thing back to them; `None` for `USUAL_NOTICE`. Saved as `notice-for
    /// <seconds>`.
    pub notice_for: Option<u32>,
    /// How many things one player may have placed in the wilderness at once (R1); `None` for
    /// `USUAL_WILD`. Saved as `wild <n>`.
    pub wild: Option<u32>,
    /// Every this many seconds a player has played (in the world, its clock running), they may
    /// claim one tile more and place a quarter of `wild` more in the wilderness (`WORLD_PLAN.md`,
    /// V: a quota larger with play); `None`: quotas do not grow. Saved as `grow <seconds>`.
    pub grow: Option<u32>,
    /// How far, in centimetres, a growing placement may reach from where it was planted, along
    /// each axis (ISLAND_PLAN.md, bounding autonomous changes). Fixed into each one's room as it
    /// is planted: changing it later moves no room. `None`: the engine's limit alone. Saved as
    /// `growth-room <cm>`.
    pub growth_room: Option<u32>,
    /// How long a year is, in minutes of the world's clock (ISLAND_PLAN.md, I5; `live::weather`);
    /// `None`: 48. Saved as `year <minutes>`.
    pub year: Option<u32>,
    /// Whether what lives may seed others by itself (I5): 1 yes, 0 no; `None`: only in a world played
    /// alone. Saved as `seeding <n>`.
    pub seeding: Option<u32>,
    /// How many things grown from seed may stand on one tile, how many of one family, and what share
    /// of a tile, in hundredths, the rooms of all of them together may cover: the rest is the
    /// players'. `None`: `USUAL_GROVE`, `USUAL_FAMILY`, `USUAL_GROVE_ROOM`. Saved as `grove <n>`,
    /// `family <n>`, `grove-room <percent>`.
    pub grove: Option<u32>,
    pub family: Option<u32>,
    pub grove_room: Option<u32>,
    /// Whether fire takes hold of things and goes from one to another (I5): 0 no; `None` or 1 yes,
    /// where the owner of what burns might cut what it would burn. Saved as `fire <n>`.
    pub fire: Option<u32>,
    /// Whether digging, breaking and sawing need a tool in the hand or a machine (I5): 1 yes; `None`
    /// or 0: the tools of the belt do. Saved as `real-tools <n>`.
    pub real_tools: Option<u32>,
    /// What claiming a tile costs in world mode, where material is counted: so many kilograms of a
    /// material, from the claimer's pack. Saved as `claim-cost <material> <kg>`.
    pub claim_cost: Option<(crate::Material, u32)>,
}

/// How many things one may have placed in the wilderness, if the rule book does not say.
pub const USUAL_WILD: u32 = 32;
/// Things grown from seed on one tile, and of one family, and the share of a tile their rooms may
/// cover (hundredths), if the rule book does not say.
pub const USUAL_GROVE: u32 = 48;
pub const USUAL_FAMILY: u32 = 24;
pub const USUAL_GROVE_ROOM: u32 = 50;
/// How many tiles one may claim, if the rule book does not say.
pub const USUAL_CLAIMS: u32 = 4;
/// How long a notice runs, in seconds of the world's clock, if the rule book does not say: as long
/// as a held plot (`live::STAKED_FOR`).
pub const USUAL_NOTICE: u32 = 600;

impl RuleBook {
    pub fn new() -> RuleBook {
        RuleBook::default()
    }

    pub fn is_empty(&self) -> bool {
        self.areas.is_empty() && self.plots.is_empty() && self.caps.is_empty() && !self.economy && self.strengths.is_default() && self.tile_strengths.is_empty() && self.grants.is_empty() && self.cap.is_none() && self.claims.is_none() && self.lapse.is_none() && self.notice_for.is_none() && self.wild.is_none() && self.grow.is_none() && self.growth_room.is_none() && self.claim_cost.is_none() && self.counts().iter().all(|(_, n)| n.is_none())
    }

    /// I5's counted rules, by the name each is saved under.
    fn counts(&self) -> [(&'static str, Option<u32>); 7] {
        [("year", self.year), ("seeding", self.seeding), ("grove", self.grove), ("family", self.family), ("grove-room", self.grove_room), ("fire", self.fire), ("real-tools", self.real_tools)]
    }

    /// Inserts or replaces capability caps for `tile` (removing the entry if `caps.is_empty()`).
    pub fn set_caps(&mut self, tile: [i32; 2], caps: CapabilityCaps) {
        if caps.is_empty() {
            self.caps.remove(&tile);
        } else {
            self.caps.insert(tile, caps);
        }
    }

    /// Capability caps for `tile`, or unconstrained defaults if none are set.
    pub fn capability_caps(&self, tile: [i32; 2]) -> CapabilityCaps {
        self.caps.get(&tile).cloned().unwrap_or_default()
    }

    /// How strong gravity, the wind, grip and lift are at `pos`: its tile's, or the world's.
    pub fn strengths_at(&self, pos: [f32; 3]) -> Strengths {
        self.tile_strengths.get(&tile_of_point(pos)).copied().unwrap_or(self.strengths)
    }

    /// Sets the strengths of `tile` (as the world's, if they are: the tile has none of its own).
    pub fn set_strengths(&mut self, tile: [i32; 2], s: Strengths) {
        if s == self.strengths {
            self.tile_strengths.remove(&tile);
        } else {
            self.tile_strengths.insert(tile, s);
        }
    }

    /// Inserts or replaces the `AreaPolicy` for `policy.tile`.
    pub fn set_area(&mut self, policy: AreaPolicy) {
        if let Some(existing) = self.areas.iter_mut().find(|a| a.tile == policy.tile) {
            *existing = policy;
        } else {
            self.areas.push(policy);
        }
    }

    /// Inserts or replaces a `Plot` by `plot.id`.
    pub fn set_plot(&mut self, plot: Plot) {
        if let Some(existing) = self.plots.iter_mut().find(|p| p.id == plot.id) {
            *existing = plot;
        } else {
            self.plots.push(plot);
        }
    }

    pub fn area_policy(&self, tile: [i32; 2]) -> Option<&AreaPolicy> {
        self.areas.iter().find(|a| a.tile == tile)
    }

    /// Checks whether `player` is allowed to perform `action` in a world played alone: every tile
    /// no one claimed is theirs (`check_in`).
    pub fn check(&self, player: &str, action: &Action<'_>) -> std::result::Result<(), Denial> {
        self.check_in(player, action, false)
    }

    /// Checks whether `player` is allowed to perform `action`.
    /// Validates every tile overlapped by the action's bounding box, honoring sub-plot grants
    /// when an action lies strictly inside a plot where the player has elevated rights, and
    /// protecting claimed plots from outsiders. In a world `shared` by several players a tile no
    /// one claimed is the wilderness (`RolePolicy::wilderness`); played alone, it is its player's.
    pub fn check_in(&self, player: &str, action: &Action<'_>, shared: bool) -> std::result::Result<(), Denial> {
        self.check_sparing(player, action, shared, None)
    }

    /// Whether `plot` itself refuses sculpting by `player` at `player_size` (ignoring tile-level
    /// policies or guards, so a UI showing protected reserves only highlights plots that actually
    /// restrict `player`).
    pub fn plot_refuses_sculpt(&self, player: &str, plot: &Plot, player_size: f32) -> bool {
        if plot.owners.is_empty() || self.area_policy(tile_of_point(plot.lo)).is_some_and(|a| a.is_owner(player)) {
            return false;
        }
        plot.policy_of(player).is_some_and(|pol| !size_allowed(self.capped(pol).sculpt_max, player_size))
    }

    /// `policy` under the world's cap.
    fn capped(&self, policy: RolePolicy) -> RolePolicy {
        self.cap.map_or(policy, |cap| policy.meet(cap))
    }

    /// `check_in`, for an edit that leaves the box `spare` (with its blend width) as it was
    /// (`Edit::spare`): a plot whose box grown by the blend is wholly in `spare` is not reached
    /// into, whoever's it is (`WORLD_PLAN.md`, V: a brush carves about a tiny's reserve).
    pub fn check_sparing(&self, player: &str, action: &Action<'_>, shared: bool, spare: Option<(&crate::edit::Spare, f32)>) -> std::result::Result<(), Denial> {
        let (lo, hi) = action.bounds();
        let own = action.as_owner(player, &self.grants);
        if let Some(reason) = action.locked_off(player, &self.grants) {
            return Err(Denial { tile: tile_of_point(lo), reason });
        }
        // What the world allows no one, the owner of the land neither.
        if let Some(cap) = self.cap {
            check_policy(tile_of_point(lo), own, &cap, action, "this world")?;
        }

        // 1. Check any overlapping plots first:
        //    - If the action lies entirely inside a plot where `player` is an owner or given a
        //      role, grant what the plot gives them (allowing a tiny builder to furnish their own
        //      cavity plot inside someone else's forest!).
        //    - If the action overlaps a plot owned by someone else where `player` is neither,
        //      enforce what it gives everyone (the floor, unless it says more).
        let mut granted_by_plot: Option<(Role, RolePolicy)> = None;
        for plot in &self.plots {
            if !plot.overlaps_box(lo, hi) || spare.is_some_and(|(sp, g)| sp.holds_grown(plot.lo, plot.hi, g)) {
                continue;
            }
            let is_plot_owner = plot.is_owner(player);
            let is_plot_member = plot.is_member(player);
            if plot.contains_box(lo, hi) && (is_plot_owner || is_plot_member) {
                let candidate = match plot.policy_of(player) {
                    None => (Role::Owner, RolePolicy::full()),
                    Some(pol) => (Role::Member, pol),
                };
                if granted_by_plot.is_none_or(|(prev, _)| candidate.0 == Role::Owner && prev != Role::Owner) {
                    granted_by_plot = Some(candidate);
                }
                continue;
            }
            // Action touches a plot owned by someone else.
            if !plot.owners.is_empty() && !is_plot_owner && !is_plot_member {
                let tile = tile_of_point(lo);
                // Area owners still hold authority over plots inside their own area, unless only
                // plot visitors are restricted.
                let is_area_owner = self.area_policy(tile).is_some_and(|a| a.is_owner(player));
                if !is_area_owner {
                    let pol = plot.visitor_policy.unwrap_or_else(RolePolicy::floor);
                    check_policy(tile, own, &pol, action, &format!("plot \"{}\"", plot.name))?;
                }
            }
        }

        if let Some((role, pol)) = granted_by_plot {
            if role == Role::Owner {
                return Ok(());
            }
            let tile = tile_of_point(lo);
            return check_policy(tile, own, &pol, action, "plot");
        }

        // 2. Check every tile overlapped by `lo..hi`.
        let gx0 = (lo[0] / WIDTH).floor() as i32;
        let gx1 = (hi[0] / WIDTH).floor() as i32;
        let gz0 = (lo[2] / WIDTH).floor() as i32;
        let gz1 = (hi[2] / WIDTH).floor() as i32;

        for gx in gx0..=gx1 {
            for gz in gz0..=gz1 {
                let tile = [gx, gz];
                let area = self.area_policy(tile).filter(|a| a.is_claimed());
                let Some(area) = area else {
                    if shared {
                        check_policy(tile, own, &RolePolicy::wilderness(), action, "the wilderness")?;
                    }
                    continue;
                };
                let Some(pol) = area.policy_of(player) else { continue };
                let label = format!("area ({}, {})", tile[0], tile[1]);
                check_policy(tile, own, &pol, action, &label)?;

                // Border & spawn guards protect shared seams and spawn points from non-owner terrain edits.
                if matches!(action, Action::Sculpt { .. } | Action::ModifyWater { .. }) {
                    let tx0 = gx as f32 * WIDTH;
                    let tz0 = gz as f32 * WIDTH;
                    let tx1 = tx0 + WIDTH;
                    let tz1 = tz0 + WIDTH;
                    if area.border_guard > 0.0 {
                        let g = area.border_guard;
                        let cl_x0 = lo[0].most(tx0);
                        let cl_x1 = hi[0].least(tx1);
                        let cl_z0 = lo[2].most(tz0);
                        let cl_z1 = hi[2].least(tz1);
                        if cl_x0 < tx0 + g || cl_x1 > tx1 - g || cl_z0 < tz0 + g || cl_z1 > tz1 - g {
                            return Err(Denial {
                                tile,
                                reason: format!("border zone of {label} is protected (within {:.1} m of edge)", area.border_guard),
                            });
                        }
                    }
                    if area.spawn_guard > 0.0 {
                        let sx = tx0 + START[0] as f32;
                        let sz = tz0 + START[1] as f32;
                        let dx = (sx - lo[0].most(sx.least(hi[0]))).abs();
                        let dz = (sz - lo[2].most(sz.least(hi[2]))).abs();
                        if dx * dx + dz * dz < area.spawn_guard * area.spawn_guard {
                            return Err(Denial {
                                tile,
                                reason: format!("spawn zone of {label} is protected"),
                            });
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether `player` may change what holds for the whole world at once (its `world` / `workshop`
    /// mode): only one who owns every claimed area in it. A world with no claimed areas (single
    /// player, open sandboxes) lets anyone; one `wild`, shared by several players with wilderness
    /// in it, no one (its wilderness is no one's).
    pub fn check_world_in(&self, player: &str, wild: bool) -> std::result::Result<(), Denial> {
        if wild {
            return Err(Denial { tile: [0, 0], reason: "the world is shared: its wilderness is no one's, and its mode stays as it is".into() });
        }
        self.check_world(player)
    }

    /// `check_world_in` for a world with no wilderness shared.
    pub fn check_world(&self, player: &str) -> std::result::Result<(), Denial> {
        match self.areas.iter().find(|a| a.role_of(player) != Role::Owner) {
            None => Ok(()),
            Some(a) => Err(Denial {
                tile: a.tile,
                reason: format!("only the owners of area ({}, {}) may switch the world's mode", a.tile[0], a.tile[1]),
            }),
        }
    }

    pub fn validate(&self) -> Result<()> {
        for a in &self.areas {
            a.validate()?;
        }
        for p in &self.plots {
            p.validate()?;
        }
        for c in self.caps.values() {
            c.validate()?;
        }
        self.strengths.validate()?;
        for s in self.tile_strengths.values() {
            s.validate()?;
        }
        Ok(())
    }

    /// Whether each of `grants` names a kind of `kinds` that may join a character and an element
    /// (either way round).
    pub fn check_grants<'d>(&self, kinds: impl IntoIterator<Item = &'d crate::graph::Declaration> + Clone) -> Result<()> {
        use crate::graph::Ends;
        for kind in &self.grants {
            let Some(d) = kinds.clone().into_iter().find(|d| d.name.as_str() == kind) else { bail!("`grant {kind}`: no such kind is declared") };
            let joins = |a: u8, b: u8| a & Ends::ELEMENT != 0 && b & Ends::CHARACTER != 0;
            if !joins(d.from, d.to) && !joins(d.to, d.from) {
                bail!("`grant {kind}`: it does not join an element to a character");
            }
        }
        Ok(())
    }

    /// Parses a `grant <kind>` record.
    pub fn parse_grant_line(line: &str, line_no: usize) -> Result<String> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        match tok.as_slice() {
            ["grant", kind] if crate::graph::KindName::new(kind).is_some() => Ok(kind.to_string()),
            _ => bail!("line {line_no}: expected `grant <module/name>`"),
        }
    }

    /// Serializes all `policy`, `plot`, and `caps` records for `WorldSave`.
    pub fn write_records(&self, out: &mut String) {
        if self.economy {
            out.push_str("economy on\n");
        }
        for kind in &self.grants {
            out.push_str(&format!("grant {kind}\n"));
        }
        if let Some(line) = self.strengths.format_record(None) {
            out.push_str(&line);
            out.push('\n');
        }
        for (&tile, s) in &self.tile_strengths {
            if let Some(line) = s.format_record(Some(tile)) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        if let Some(cap) = self.cap {
            out.push_str(&format!("cap {}\n", cap.encode()));
        }
        if let Some(n) = self.claims {
            out.push_str(&format!("claims {n}\n"));
        }
        if let Some(s) = self.lapse {
            out.push_str(&format!("lapse {s}\n"));
        }
        if let Some(s) = self.notice_for {
            out.push_str(&format!("notice-for {s}\n"));
        }
        if let Some(n) = self.wild {
            out.push_str(&format!("wild {n}\n"));
        }
        if let Some(s) = self.grow {
            out.push_str(&format!("grow {s}\n"));
        }
        if let Some(cm) = self.growth_room {
            out.push_str(&format!("growth-room {cm}\n"));
        }
        for (name, n) in self.counts() {
            if let Some(n) = n {
                out.push_str(&format!("{name} {n}\n"));
            }
        }
        if let Some((m, kg)) = self.claim_cost {
            out.push_str(&format!("claim-cost {} {kg}\n", m.name()));
        }
        for a in &self.areas {
            let owners = if a.owners.is_empty() { "-".into() } else { a.owners.join(",") };
            out.push_str(&format!(
                "policy {} {} owners {} visitor {} border {} spawn {}",
                a.tile[0],
                a.tile[1],
                owners,
                a.visitor_policy.encode(),
                a.border_guard,
                a.spawn_guard
            ));
            if let Some(mode) = a.mode {
                out.push_str(&format!(" mode {}", mode.name()));
            }
            write_roles(&a.roles, out);
            out.push('\n');
        }
        for (&tile, caps) in &self.caps {
            if let Some(line) = caps.format_record(tile) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        for p in &self.plots {
            let owners = if p.owners.is_empty() { "-".into() } else { p.owners.join(",") };
            let vis = p.visitor_policy.map_or_else(|| "none".into(), |v| v.encode());
            out.push_str(&format!("plot {} {} lo {} {} {} hi {} {} {} owners {} visitor {}", p.id, p.name, p.lo[0], p.lo[1], p.lo[2], p.hi[0], p.hi[1], p.hi[2], owners, vis));
            write_roles(&p.roles, out);
            out.push('\n');
        }
    }

    /// Reads a `claims <n>`, `lapse <seconds>`, `notice-for <seconds>`, `wild <n>`, `grow
    /// <seconds>`, `growth-room <cm>` or `claim-cost <material> <kg>` record into the rule book.
    pub fn parse_count_line(&mut self, line: &str, line_no: usize) -> Result<()> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if let ["claim-cost", m, kg] = tok.as_slice() {
            let Some(m) = crate::Material::ALL.iter().copied().find(|x| x.name() == *m) else { bail!("line {line_no}: no material `{m}`") };
            let kg: u32 = kg.parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad `claim-cost`: {e}"))?;
            if self.claim_cost.replace((m, kg)).is_some() {
                bail!("line {line_no}: `claim-cost` written twice");
            }
            return Ok(());
        }
        let [kw, n] = tok.as_slice() else { bail!("line {line_no}: expected `{} <n>`", tok.first().unwrap_or(&"")) };
        let n: u32 = n.parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad `{kw}`: {e}"))?;
        let slot = match *kw {
            "claims" => &mut self.claims,
            "lapse" => &mut self.lapse,
            "notice-for" => &mut self.notice_for,
            "wild" => &mut self.wild,
            "grow" => &mut self.grow,
            "growth-room" => &mut self.growth_room,
            "year" => &mut self.year,
            "seeding" => &mut self.seeding,
            "grove" => &mut self.grove,
            "family" => &mut self.family,
            "grove-room" => &mut self.grove_room,
            "fire" => &mut self.fire,
            "real-tools" => &mut self.real_tools,
            other => bail!("line {line_no}: unknown record `{other}`"),
        };
        if slot.replace(n).is_some() {
            bail!("line {line_no}: `{kw}` written twice");
        }
        Ok(())
    }

    /// Whether `keyword` begins a record `parse_count_line` reads.
    pub fn is_count(keyword: &str) -> bool {
        matches!(keyword, "claims" | "lapse" | "notice-for" | "wild" | "grow" | "growth-room" | "claim-cost") || RuleBook::default().counts().iter().any(|(n, _)| *n == keyword)
    }

    /// How many tiles one player may claim, having played `played` seconds.
    pub fn claim_quota(&self, played: u64) -> u32 {
        self.claims.unwrap_or(USUAL_CLAIMS).saturating_add(self.grown(played))
    }

    /// How many things one player may have placed in the wilderness, having played `played`
    /// seconds.
    pub fn wild_quota(&self, played: u64) -> u32 {
        let base = self.wild.unwrap_or(USUAL_WILD);
        base.saturating_add(self.grown(played).saturating_mul(base.div_ceil(4)))
    }

    /// How many times a quota has grown for one who played `played` seconds.
    fn grown(&self, played: u64) -> u32 {
        self.grow.filter(|g| *g > 0).map_or(0, |g| u32::try_from(played / u64::from(g)).unwrap_or(u32::MAX))
    }

    /// How long a notice runs, in seconds of the world's clock.
    pub fn notice_seconds(&self) -> u32 {
        self.notice_for.unwrap_or(USUAL_NOTICE)
    }

    /// Reads a `cap <policy>` record.
    pub fn parse_cap_line(line: &str, line_no: usize) -> Result<RolePolicy> {
        match line.split_whitespace().collect::<Vec<_>>().as_slice() {
            ["cap", policy] => RolePolicy::decode(policy),
            _ => bail!("line {line_no}: expected `cap <sculpt,place,water,cut>`"),
        }
    }

    pub fn parse_policy_line(line: &str, line_no: usize) -> Result<AreaPolicy> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.len() < 11 {
            bail!("line {line_no}: expected at least 11 tokens in policy record, got {}", tok.len());
        }
        let expect = |i: usize, kw: &str| -> Result<()> {
            if tok[i] == kw { Ok(()) } else { bail!("line {line_no}: expected `{kw}`, got `{}`", tok[i]) }
        };
        let gx: i32 = tok[1].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad policy gx: {e}"))?;
        let gz: i32 = tok[2].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad policy gz: {e}"))?;
        expect(3, "owners")?;
        let owners = parse_list(tok[4]);
        expect(5, "visitor")?;
        let visitor_policy = RolePolicy::decode(tok[6])?;
        expect(7, "border")?;
        let border_guard: f32 = tok[8].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad border_guard: {e}"))?;
        expect(9, "spawn")?;
        let spawn_guard: f32 = tok[10].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad spawn_guard: {e}"))?;
        let (mode, rest) = match tok.get(11..13) {
            Some(["mode", m]) => (Some(WorldMode::from_name(m).ok_or_else(|| wasmtime::format_err!("line {line_no}: no mode `{m}`"))?), &tok[13..]),
            _ => (None, &tok[11..]),
        };
        let roles = parse_roles(rest, line_no)?;
        let policy = AreaPolicy { tile: [gx, gz], owners, roles, visitor_policy, border_guard, spawn_guard, mode };
        policy.validate()?;
        Ok(policy)
    }

    pub fn parse_plot_line(line: &str, line_no: usize) -> Result<Plot> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.len() < 15 {
            bail!("line {line_no}: expected at least 15 tokens in plot record, got {}", tok.len());
        }
        let expect = |i: usize, kw: &str| -> Result<()> {
            if tok[i] == kw { Ok(()) } else { bail!("line {line_no}: expected `{kw}`, got `{}`", tok[i]) }
        };
        let pf = |i: usize| -> Result<f32> { tok[i].parse::<f32>().map_err(|e| wasmtime::format_err!("line {line_no}: bad float: {e}")) };
        let id: u32 = tok[1].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad plot id: {e}"))?;
        let name = tok[2].to_string();
        expect(3, "lo")?;
        let lo = [pf(4)?, pf(5)?, pf(6)?];
        expect(7, "hi")?;
        let hi = [pf(8)?, pf(9)?, pf(10)?];
        expect(11, "owners")?;
        let owners = parse_list(tok[12]);
        expect(13, "visitor")?;
        let visitor_policy = if tok[14] == "none" { None } else { Some(RolePolicy::decode(tok[14])?) };
        let roles = parse_roles(&tok[15..], line_no)?;
        let plot = Plot { id, name, lo, hi, owners, roles, visitor_policy };
        plot.validate()?;
        Ok(plot)
    }
}

pub fn tile_of_point(p: [f32; 3]) -> [i32; 2] {
    [(p[0] / WIDTH).floor() as i32, (p[2] / WIDTH).floor() as i32]
}

/// Every tile the box from `lo` to `hi` reaches, in order; at most nine.
pub(crate) fn tiles_touched(lo: [f32; 3], hi: [f32; 3]) -> Vec<[i32; 2]> {
    let (a, b) = (tile_of_point(lo), tile_of_point(hi));
    let mut out = Vec::new();
    for x in a[0]..=b[0].min(a[0] + 2) {
        for z in a[1]..=b[1].min(a[1] + 2) {
            out.push([x, z]);
        }
    }
    out
}

pub(crate) fn size_allowed(max: Option<Size>, player_size: f32) -> bool {
    match max {
        None => false,
        Some(limit) => player_size <= limit.height() * 1.15,
    }
}

/// `own`: whether the player may act on the element as its owner (`Action::as_owner`).
fn check_policy(tile: [i32; 2], own: bool, pol: &RolePolicy, action: &Action<'_>, scope: &str) -> std::result::Result<(), Denial> {
    let deny = |reason: String| Err(Denial { tile, reason });
    match *action {
        Action::Sculpt { player_size, is_water, .. } => {
            let cap = if is_water { pol.water_max } else { pol.sculpt_max };
            if !size_allowed(cap, player_size) {
                return match cap {
                    None => deny(format!("{} in {scope} is not allowed", if is_water { "editing water" } else { "sculpting" })),
                    Some(max) => deny(format!("sculpting in {scope} is limited to {} scale or smaller", max.name())),
                };
            }
        }
        Action::ModifyWater { player_size, .. } => {
            if !size_allowed(pol.water_max, player_size) {
                return match pol.water_max {
                    None => deny(format!("modifying water in {scope} is not allowed")),
                    Some(max) => deny(format!("modifying water in {scope} is limited to {} scale or smaller", max.name())),
                };
            }
        }
        Action::PlaceElement { player_size, .. } | Action::GrowElement { player_size, .. } => {
            if !size_allowed(pol.place_max, player_size) {
                return match pol.place_max {
                    None => deny(format!("placing elements in {scope} is not allowed")),
                    Some(max) => deny(format!("placing elements in {scope} is limited to {} scale or smaller", max.name())),
                };
            }
        }
        Action::RemoveElement { .. } | Action::CutOrCarry { .. } => {
            if pol.cut_carry == CutCarryPolicy::OwnOnly && !own {
                return deny(format!("in {scope} you can only modify objects you own"));
            }
        }
        Action::SculptElement { player_size, .. } => {
            if !size_allowed(pol.sculpt_max, player_size) {
                return match pol.sculpt_max {
                    None => deny(format!("sculpting objects in {scope} is not allowed")),
                    Some(max) => deny(format!("sculpting objects in {scope} is limited to {} scale or smaller", max.name())),
                };
            }
            if pol.cut_carry == CutCarryPolicy::OwnOnly && !own {
                return deny(format!("in {scope} you can only sculpt objects you own"));
            }
        }
    }
    Ok(())
}

fn validate_principals<'a>(list: impl IntoIterator<Item = &'a String>, label: &str) -> Result<()> {
    for id in list {
        if id.is_empty() || id == "-" || id.contains(',') || id.chars().any(char::is_whitespace) {
            bail!("invalid player id `{id}` in {label}");
        }
    }
    Ok(())
}

fn parse_list(s: &str) -> Vec<String> {
    if s == "-" || s.is_empty() {
        Vec::new()
    } else {
        s.split(',').filter(|p| !p.is_empty()).map(String::from).collect()
    }
}
