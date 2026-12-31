//! Player-made characters (`WORLD_PLAN.md`, phase L): a sandboxed `.wasm` module
//! (`plateau:character@0.3.0`) checked on load, run in Wasmtime with zero host capabilities beyond
//! its seed and pure-data params, returning bounded body, capability, and ability data that the
//! engine turns into physics.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use crate::math::Exact;

use serde::{Deserialize, Serialize};
use wasmparser::ValType::{I32, I64};
use wasmparser::{CompositeInnerType, ExternalKind, Parser, Payload, TypeRef, ValType, Validator};
use wasmtime::{Caller, Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc, bail, format_err};

use crate::check::{MOST_BYTES, MOST_MEMORY, MOST_PAGES, features};
use crate::gait::{Leg, MOST_LEGS};
use crate::modules::{ModuleCheck, SavedModule, locate};
use crate::wasm::{FUEL_PER_CALL, FUEL_TO_DESCRIBE, LONGEST_NAME, Limits, MOST_PARAMS};
use crate::{LARGEST, Material, MeshData, Result, SMALLEST, Vertex};

/// The character host interface (`plateau:character/host@0.3.0`).
pub const HOST: &str = "plateau:character/host@0.3.0";
/// The host interface of any version, to say so when a module was made for another.
const ANY_HOST: &str = "plateau:character/host@";

/// Security caps for character outputs.
pub const MOST_CHAR_VERTICES: usize = 16_384;
pub const MOST_CHAR_INDICES: usize = 49_152;
pub const MOST_BALLS: usize = 8;
pub const MOST_ABILITIES: usize = 8;
pub const MOST_HANDS: usize = 4;
/// The most mesh parts a character may declare.
pub const MOST_PARTS: usize = 24;
/// The most limb index a `shoulder`/`elbow`/`hip`/`knee`/`ankle` joint may carry (matches `gait::MOST_LEGS`).
pub const MOST_LIMB_INDEX: u32 = MOST_LEGS as u32;

use crate::math::PERSON_HEIGHT as PERSON_H;

type Signature = (&'static str, &'static [ValType], &'static [ValType]);

const IMPORTS: [Signature; 2] = [("seed", &[], &[I64]), ("params", &[I32], &[])];
const EXPORTS: [Signature; 8] = [
    ("body", &[], &[I32]),
    ("cabi_post_body", &[I32], &[]),
    ("capabilities", &[], &[I32]),
    ("abilities", &[], &[I32]),
    ("cabi_post_abilities", &[I32], &[]),
    ("hands", &[], &[I32]),
    ("cabi_post_hands", &[I32], &[]),
    ("cabi_realloc", &[I32, I32, I32, I32], &[I32]),
];

/// One collision ball in character-local metres (feet at `y = 0`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ball {
    pub center: [f32; 3],
    pub radius: f32,
}

/// Collision shape declared by a character module.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BodyShape {
    Capsule(f32),
    Balls(Vec<Ball>),
}

impl BodyShape {
    /// Effective cross-section radius (metres) used for foot-ray spread and substep sizing.
    pub fn radius(&self) -> f32 {
        match self {
            BodyShape::Capsule(r) => *r,
            BodyShape::Balls(balls) => balls.iter().map(|b| b.radius).fold(0.0f32, f32::most),
        }
    }
}

/// Which joint a character mesh part hangs from (mirrors `plateau:character@0.3.0`'s `joint`).
/// The renderer turns each joint every frame from the body's motion, as it does the built-in
/// figure's joints; child joints hang from their parent (`Knee(i)` from `Hip(i)`,
/// `Elbow(i)` from `Shoulder(i)`, `Neck` and `Shoulder(i)` from `Chest`), if the character has a
/// part there (`BodySpec::rig`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Joint {
    Root,
    Chest,
    Neck,
    Shoulder(u32),
    Elbow(u32),
    Hip(u32),
    Knee(u32),
    Tail,
    /// Where a foot turns on its leg (below `Knee(i)`): kept flat on the ground while planted.
    Ankle(u32),
}

impl Joint {
    /// The limb index of a `Shoulder`/`Elbow`/`Hip`/`Knee` joint, if it is one.
    pub fn limb_index(&self) -> Option<u32> {
        match self {
            Joint::Shoulder(i) | Joint::Elbow(i) | Joint::Hip(i) | Joint::Knee(i) | Joint::Ankle(i) => Some(*i),
            _ => None,
        }
    }

    /// The joint this one hangs from where a character has both, if any (the others hang from the
    /// body itself).
    pub fn parent(&self) -> Option<Joint> {
        match self {
            Joint::Root | Joint::Chest | Joint::Hip(_) | Joint::Tail => None,
            Joint::Neck | Joint::Shoulder(_) => Some(Joint::Chest),
            Joint::Elbow(i) => Some(Joint::Shoulder(*i)),
            Joint::Knee(i) => Some(Joint::Hip(*i)),
            Joint::Ankle(i) => Some(Joint::Knee(*i)),
        }
    }
}

/// One part of a character's visual mesh, hanging from `joint` at `pivot` (character-local
/// metres, feet at y = 0); the renderer rotates the part's vertices about the pivot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub joint: Joint,
    pub pivot: [f32; 3],
    pub mesh: MeshData,
}

/// A character's physical body and mesh.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodySpec {
    pub name: String,
    pub height: f32,
    pub mass: f32,
    pub eye: f32,
    pub shape: BodyShape,
    pub parts: Vec<Part>,
}

/// One joint of a character's rig: where it turns (character-local metres) and the joint it hangs
/// from (`None`: the body).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigJoint {
    pub joint: Joint,
    pub parent: Option<Joint>,
    pub pivot: [f32; 3],
}

impl BodySpec {
    /// The joints the character's parts hang from, parents before their children. A joint hangs
    /// from the nearest joint above it that the character has a part for, else from the body, so
    /// nothing turns about a pivot the character did not give. A joint's pivot is its first part's.
    pub fn rig(&self) -> Vec<RigJoint> {
        let has = |j: Joint| self.parts.iter().any(|p| p.joint == j);
        let mut rig: Vec<RigJoint> = Vec::new();
        for p in &self.parts {
            if p.joint == Joint::Root || rig.iter().any(|r| r.joint == p.joint) {
                continue;
            }
            let mut parent = p.joint.parent();
            while let Some(j) = parent
                && !has(j)
            {
                parent = j.parent();
            }
            rig.push(RigJoint { joint: p.joint, parent, pivot: p.pivot });
        }
        // A joint is deeper than the one it hangs from.
        rig.sort_by_key(|r| std::iter::successors(r.parent, Joint::parent).count());
        rig
    }

    /// The legs the gait moves: none without a hip, else at least two and at most `MOST_LEGS`. An
    /// index without a hip of its own is moved as the first leg there is.
    pub fn legs(&self) -> Vec<Leg> {
        let pivot = |j: Joint| self.parts.iter().find(|p| p.joint == j).map(|p| p.pivot);
        let hips: Vec<u32> = (0..MOST_LEGS as u32).filter(|&i| pivot(Joint::Hip(i)).is_some()).collect();
        let (Some(&first), Some(&last)) = (hips.first(), hips.last()) else { return Vec::new() };
        (0..(last + 1).max(2))
            .filter_map(|i| {
                let j = if hips.contains(&i) { i } else { first };
                Some(Leg::from_pivots_with_ankle(pivot(Joint::Hip(j))?, pivot(Joint::Knee(j)), pivot(Joint::Ankle(j)), self.height))
            })
            .collect()
    }

    /// How far (in heights) a sitting character is lowered, so that the underside of its torso
    /// (its `root` and `chest` parts) rests on the seat, never further than its hips. A character
    /// without legs is not lowered.
    pub fn seat_drop(&self) -> f32 {
        let Some(hip) = self.legs().iter().map(|l| l.hip).reduce(f32::least) else { return 0.0 };
        self.parts
            .iter()
            .filter(|p| matches!(p.joint, Joint::Root | Joint::Chest))
            .flat_map(|p| p.mesh.vertices.iter().map(|v| v.pos[1]))
            .reduce(f32::least)
            .map_or(0.9 * hip, |low| (low / self.height).clamp(0.0, hip))
    }
}

/// Bounded movement, carry strength, reach, and grip capabilities (in engine units).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Capabilities {
    pub walk: f32,
    pub run: f32,
    pub swim: f32,
    pub jump: f32,
    pub strength: f32,
    pub reach: f32,
    pub grip: f32,
}

impl Capabilities {
    /// Standard capabilities for a body `height` metres tall, matching legacy proportions exactly.
    pub fn standard(height: f32) -> Capabilities {
        let r = (height / PERSON_H).most(1e-4);
        Capabilities {
            walk: crate::body::WALK * height,
            run: crate::body::RUN * height,
            swim: 0.6 * height,
            jump: crate::body::JUMP * height,
            strength: 1400.0 * r * r * r,
            reach: 3.0 * height,
            grip: 0.0,
        }
    }
}

/// One of the engine's bounded ability verbs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum AbilityVerb {
    /// Steep-surface / wall climbing grip in `[0, 1]`.
    Climb(f32),
    /// Horizontal shove impulse (m/s).
    Shove(f32),
    /// Jump height multiplier in `[1, 2]`.
    Leap(f32),
}

/// A named ability declared by a character.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ability {
    pub name: String,
    pub verb: AbilityVerb,
}

/// A hand (ISLAND_PLAN.md, I5): where what has a grip is held, in character-local metres as the arm
/// `limb` hangs. Known by its `id` from one version of the character to the next.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hand {
    pub id: u16,
    pub limb: u32,
    pub at: [f32; 3],
    /// The way out of its thumb side, and the way its knuckles look: square to one another.
    pub along: [f32; 3],
    pub front: [f32; 3],
    /// How thick a handle it closes about (metres).
    pub opening: f32,
    /// The heaviest thing it holds to work with (kg).
    pub lifts: f32,
}

impl Hand {
    /// The hands of a body with no character module, `height` metres tall: its right, then its left
    /// (`docs/ISLAND_TOOLS.md` measured what they hold).
    pub fn standard(height: f32) -> [Hand; 2] {
        let r = (height / PERSON_H).most(1e-4);
        let hand = |id: u16, side: f32| Hand {
            id,
            limb: u32::from(id == 1),
            at: [side * 0.135 * height, 0.44 * height, -0.02 * height],
            along: [0.0, 0.0, -1.0],
            front: [side, 0.0, 0.0],
            opening: 0.045 * r,
            lifts: 5.0 * r * r * r,
        };
        [hand(1, 1.0), hand(2, -1.0)]
    }
}

/// Validated character specification loaded from a `plateau:character@0.3.0` `.wasm` module.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CharacterSpec {
    pub body: BodySpec,
    pub capabilities: Capabilities,
    pub abilities: Vec<Ability>,
    #[serde(default)]
    pub hands: Vec<Hand>,
}

impl CharacterSpec {
    /// Effective climbing grip (maximum of base `grip` and any `Climb` ability).
    pub fn effective_climb(&self) -> f32 {
        let mut g = self.capabilities.grip;
        for a in &self.abilities {
            if let AbilityVerb::Climb(v) = a.verb
                && v > g
            {
                g = v;
            }
        }
        g
    }

    /// Effective jump height (metres), applying the largest `Leap` ability if any.
    pub fn effective_jump(&self) -> f32 {
        let mut mult = 1.0f32;
        for a in &self.abilities {
            if let AbilityVerb::Leap(v) = a.verb
                && v > mult
            {
                mult = v;
            }
        }
        self.capabilities.jump * mult
    }

    /// Strongest shove impulse (m/s), if any `Shove` ability is present.
    pub fn effective_shove(&self) -> f32 {
        let mut s = 0.0f32;
        for a in &self.abilities {
            if let AbilityVerb::Shove(v) = a.verb
                && v > s
            {
                s = v;
            }
        }
        s
    }

    /// Validates all numbers and ranges against engine hard bounds.
    pub fn validate(&self) -> Result<()> {
        let b = &self.body;
        if b.name.is_empty() || b.name.len() > LONGEST_NAME {
            bail!("character name must be 1..={LONGEST_NAME} bytes");
        }
        if !b.height.is_finite() || !(SMALLEST..=LARGEST).contains(&b.height) {
            bail!("character height {} must be in [{SMALLEST}, {LARGEST}] m", b.height);
        }
        let h = b.height;
        let r = (h / PERSON_H).most(1e-4);
        let max_mass = 1000.0 * r * r * r;
        if !b.mass.is_finite() || b.mass <= 0.0 || b.mass > max_mass {
            bail!("character mass {} kg must be in (0, {max_mass:.6}] for height {h} m", b.mass);
        }
        if !b.eye.is_finite() || !(0.5..=0.98).contains(&b.eye) {
            bail!("character eye ratio {} must be in [0.5, 0.98]", b.eye);
        }
        match &b.shape {
            BodyShape::Capsule(rad) => {
                if !rad.is_finite() || *rad < 0.05 * h || *rad > 0.45 * h {
                    bail!("character capsule radius {rad} must be in [{}, {}] m", 0.05 * h, 0.45 * h);
                }
            }
            BodyShape::Balls(balls) => {
                if balls.is_empty() || balls.len() > MOST_BALLS {
                    bail!("character balls shape must have 1..={MOST_BALLS} balls, got {}", balls.len());
                }
                for (i, ball) in balls.iter().enumerate() {
                    if !ball.center.iter().all(|c| c.is_finite()) || !ball.radius.is_finite() || ball.radius <= 0.0 || ball.radius > 0.5 * h {
                        bail!("character ball #{i} invalid: {ball:?}");
                    }
                    if ball.center[1] < -0.1 * h || ball.center[1] > h + 0.1 * h {
                        bail!("character ball #{i} center y {} outside [0, {h}]", ball.center[1]);
                    }
                }
            }
        }
        if b.parts.is_empty() || b.parts.len() > MOST_PARTS {
            bail!("character mesh must have 1..={MOST_PARTS} parts, got {}", b.parts.len());
        }
        let mut total_v = 0usize;
        let mut total_i = 0usize;
        for (i, p) in b.parts.iter().enumerate() {
            if let Some(idx) = p.joint.limb_index()
                && idx >= MOST_LIMB_INDEX
            {
                bail!("character mesh part #{i} joint {:?} has limb index {idx}, at most {}", p.joint, MOST_LIMB_INDEX - 1);
            }
            if !p.pivot.iter().all(|c| c.is_finite()) || p.pivot[1] < -0.1 * h || p.pivot[1] > h + 0.1 * h {
                bail!("character mesh part #{i} pivot {:?} invalid for height {h} m", p.pivot);
            }
            if p.mesh.vertices.is_empty() || p.mesh.indices.is_empty() {
                bail!("character mesh part #{i} must not be empty");
            }
            if !p.mesh.indices.len().is_multiple_of(3) {
                bail!("character mesh part #{i} indices must be a multiple of 3");
            }
            let vlen = p.mesh.vertices.len() as u32;
            for &idx in &p.mesh.indices {
                if idx >= vlen {
                    bail!("character mesh part #{i} index {idx} out of range ({vlen} vertices)");
                }
            }
            for (j, v) in p.mesh.vertices.iter().enumerate() {
                if !v.pos.iter().chain(&v.normal).all(|c| c.is_finite()) {
                    bail!("character mesh part #{i} vertex #{j} has non-finite coordinates");
                }
            }
            total_v += p.mesh.vertices.len();
            total_i += p.mesh.indices.len();
        }
        if total_v > MOST_CHAR_VERTICES || total_i > MOST_CHAR_INDICES {
            bail!("character mesh exceeds caps ({total_v} verts / {total_i} indices)");
        }
        let c = self.capabilities;
        let check_range = |label: &str, v: f32, lo: f32, hi: f32| -> Result<()> {
            if !v.is_finite() || v < lo || v > hi {
                bail!("character capability `{label}` = {v} must be in [{lo}, {hi}]");
            }
            Ok(())
        };
        check_range("walk", c.walk, 0.05 * h, 4.0 * h)?;
        check_range("run", c.run, c.walk, 8.0 * h)?;
        check_range("swim", c.swim, 0.0, 4.0 * h)?;
        check_range("jump", c.jump, 0.0, 1.5 * h)?;
        check_range("strength", c.strength, 0.0, 6000.0 * r * r * r)?;
        check_range("reach", c.reach, 0.5 * h, 6.0 * h)?;
        check_range("grip", c.grip, 0.0, 1.0)?;

        if self.abilities.len() > MOST_ABILITIES {
            bail!("character declares {} abilities, at most {MOST_ABILITIES} allowed", self.abilities.len());
        }
        let mut seen = Vec::new();
        for a in &self.abilities {
            if a.name.is_empty() || a.name.len() > 64 || a.name.chars().any(char::is_whitespace) {
                bail!("character ability name `{}` must be 1..=64 non-whitespace chars", a.name);
            }
            if seen.contains(&a.name) {
                bail!("character ability `{}` declared twice", a.name);
            }
            seen.push(a.name.clone());
            match a.verb {
                AbilityVerb::Climb(v) => check_range(&format!("ability {} (climb)", a.name), v, 0.0, 1.0)?,
                AbilityVerb::Shove(v) => check_range(&format!("ability {} (shove)", a.name), v, 0.0, 10.0 * r)?,
                AbilityVerb::Leap(v) => check_range(&format!("ability {} (leap)", a.name), v, 1.0, 2.0)?,
            }
        }
        if self.hands.len() > MOST_HANDS {
            bail!("character has {} hands, at most {MOST_HANDS}", self.hands.len());
        }
        for (i, hand) in self.hands.iter().enumerate() {
            if hand.id == 0 || self.hands[..i].iter().any(|o| o.id == hand.id) {
                bail!("character hand #{i} needs an id of its own, not 0: {}", hand.id);
            }
            if hand.limb >= MOST_LIMB_INDEX {
                bail!("character hand {} is on arm {}, at most {}", hand.id, hand.limb, MOST_LIMB_INDEX - 1);
            }
            let unit = |v: [f32; 3]| v.iter().all(|c| c.is_finite()) && (crate::math::len3(v) - 1.0).abs() <= 0.01;
            if !hand.at.iter().all(|c| c.is_finite() && c.abs() <= 1.5 * h) || !unit(hand.along) || !unit(hand.front) || crate::math::dot3(hand.along, hand.front).abs() > 0.02 {
                bail!("character hand {} is out of place: {hand:?}", hand.id);
            }
            check_range(&format!("hand {} opening", hand.id), hand.opening, 0.0, 0.06 * h)?;
            check_range(&format!("hand {} lifts", hand.id), hand.lifts, 0.0, c.strength)?;
        }
        Ok(())
    }
}

/// Per-area capability caps enforced by `RuleBook` (`WORLD_PLAN.md`, phase L).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CapabilityCaps {
    /// Maximum allowed character height (m).
    pub max_height: Option<f32>,
    /// Maximum allowed movement speed (m/s, caps `walk`, `run`, `swim`).
    pub max_speed: Option<f32>,
    /// Maximum allowed carry strength (kg).
    pub max_strength: Option<f32>,
    /// Disallowed ability names or verb kinds (`"climb"`, `"shove"`, `"leap"`, or an ability name).
    pub deny_abilities: Vec<String>,
}

impl CapabilityCaps {
    pub fn is_empty(&self) -> bool {
        self.max_height.is_none() && self.max_speed.is_none() && self.max_strength.is_none() && self.deny_abilities.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        if let Some(h) = self.max_height
            && (!h.is_finite() || h < SMALLEST || h > LARGEST)
        {
            bail!("capability cap max_height {h} must be in [{SMALLEST}, {LARGEST}]");
        }
        if let Some(s) = self.max_speed
            && (!s.is_finite() || s < 0.0)
        {
            bail!("capability cap max_speed {s} must be finite and >= 0");
        }
        if let Some(k) = self.max_strength
            && (!k.is_finite() || k < 0.0)
        {
            bail!("capability cap max_strength {k} must be finite and >= 0");
        }
        for d in &self.deny_abilities {
            if d.is_empty() || d.chars().any(char::is_whitespace) || d.contains(',') {
                bail!("invalid denied ability token `{d}`");
            }
        }
        Ok(())
    }

    /// Returns whether an ability is allowed under these caps.
    pub fn allows_ability(&self, a: &Ability) -> bool {
        let kind = match a.verb {
            AbilityVerb::Climb(_) => "climb",
            AbilityVerb::Shove(_) => "shove",
            AbilityVerb::Leap(_) => "leap",
        };
        !self.deny_abilities.iter().any(|d| d == &a.name || d == kind)
    }

    /// Clamps `spec`'s height, capabilities, and abilities to these caps.
    pub fn clamp_spec(&self, spec: &CharacterSpec) -> CharacterSpec {
        let mut out = spec.clone();
        if let Some(mh) = self.max_height
            && out.body.height > mh
        {
            let ratio = mh / out.body.height;
            out.body.height = mh;
            out.body.mass *= ratio * ratio * ratio;
            match &mut out.body.shape {
                BodyShape::Capsule(r) => *r *= ratio,
                BodyShape::Balls(balls) => {
                    for b in balls {
                        b.center = b.center.map(|c| c * ratio);
                        b.radius *= ratio;
                    }
                }
            }
            out.capabilities.walk *= ratio;
            out.capabilities.run *= ratio;
            out.capabilities.swim *= ratio;
            out.capabilities.jump *= ratio;
            out.capabilities.reach *= ratio;
            out.capabilities.strength *= ratio * ratio * ratio;
            // Its look and rig shrink with it, so it is drawn and walks at the height it is held to.
            for p in &mut out.body.parts {
                p.pivot = p.pivot.map(|c| c * ratio);
                for v in &mut p.mesh.vertices {
                    v.pos = v.pos.map(|c| c * ratio);
                }
            }
            for a in &mut out.abilities {
                if let AbilityVerb::Shove(v) = &mut a.verb {
                    *v *= ratio;
                }
            }
            for h in &mut out.hands {
                h.at = h.at.map(|c| c * ratio);
                h.opening *= ratio;
                h.lifts *= ratio * ratio * ratio;
            }
        }
        if let Some(ms) = self.max_speed {
            out.capabilities.walk = out.capabilities.walk.least(ms);
            out.capabilities.run = out.capabilities.run.least(ms);
            out.capabilities.swim = out.capabilities.swim.least(ms);
        }
        if let Some(mk) = self.max_strength {
            out.capabilities.strength = out.capabilities.strength.least(mk);
            for h in &mut out.hands {
                h.lifts = h.lifts.least(mk);
            }
        }
        if self.deny_abilities.iter().any(|d| d == "climb") {
            out.capabilities.grip = out.capabilities.grip.least(0.49);
        }
        out.abilities.retain(|a| self.allows_ability(a));
        out
    }

    /// Checks whether `spec` is already within every cap (`laws::character_within_caps`).
    pub fn check_spec(&self, spec: &CharacterSpec) -> std::result::Result<(), String> {
        if let Some(mh) = self.max_height
            && spec.body.height > mh + 1e-4
        {
            return Err(format!("height {:.3} m exceeds cap {:.3} m", spec.body.height, mh));
        }
        if let Some(ms) = self.max_speed {
            let fastest = spec.capabilities.walk.most(spec.capabilities.run).most(spec.capabilities.swim);
            if fastest > ms + 1e-4 {
                return Err(format!("speed {:.3} m/s exceeds cap {:.3} m/s", fastest, ms));
            }
        }
        if let Some(mk) = self.max_strength
            && spec.capabilities.strength > mk + 1e-3
        {
            return Err(format!("strength {:.2} kg exceeds cap {:.2} kg", spec.capabilities.strength, mk));
        }
        if self.deny_abilities.iter().any(|d| d == "climb") && spec.capabilities.grip > 0.49 + 1e-4 {
            return Err(format!("grip {:.2} exceeds cap 0.49 when climb is disallowed", spec.capabilities.grip));
        }
        for a in &spec.abilities {
            if !self.allows_ability(a) {
                return Err(format!("ability `{}` is disallowed here", a.name));
            }
        }
        Ok(())
    }

    /// Encodes as `caps <gx> <gz> ...` record (returns `None` if empty).
    pub fn format_record(&self, tile: [i32; 2]) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let mut s = format!("caps {} {}", tile[0], tile[1]);
        if let Some(h) = self.max_height {
            s.push_str(&format!(" height {h}"));
        }
        if let Some(sp) = self.max_speed {
            s.push_str(&format!(" speed {sp}"));
        }
        if let Some(st) = self.max_strength {
            s.push_str(&format!(" strength {st}"));
        }
        if !self.deny_abilities.is_empty() {
            s.push_str(&format!(" deny {}", self.deny_abilities.join(",")));
        }
        Some(s)
    }

    /// Parses a `caps <gx> <gz> [height H] [speed S] [strength K] [deny a,b]` record.
    pub fn parse_record(line: &str, line_no: usize) -> Result<([i32; 2], CapabilityCaps)> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.len() < 4 || tok[0] != "caps" {
            bail!("line {line_no}: expected `caps <gx> <gz> ...`, got `{line}`");
        }
        let gx: i32 = tok[1].parse().map_err(|e| format_err!("line {line_no}: bad caps gx: {e}"))?;
        let gz: i32 = tok[2].parse().map_err(|e| format_err!("line {line_no}: bad caps gz: {e}"))?;
        let mut caps = CapabilityCaps::default();
        let mut i = 3;
        while i < tok.len() {
            let kw = tok[i];
            let val = tok.get(i + 1).ok_or_else(|| format_err!("line {line_no}: missing value after `{kw}`"))?;
            match kw {
                "height" => caps.max_height = Some(val.parse().map_err(|e| format_err!("line {line_no}: bad height cap: {e}"))?),
                "speed" => caps.max_speed = Some(val.parse().map_err(|e| format_err!("line {line_no}: bad speed cap: {e}"))?),
                "strength" => caps.max_strength = Some(val.parse().map_err(|e| format_err!("line {line_no}: bad strength cap: {e}"))?),
                "deny" => caps.deny_abilities = val.split(',').filter(|s| !s.is_empty()).map(str::to_string).collect(),
                other => bail!("line {line_no}: unknown caps field `{other}`"),
            }
            i += 2;
        }
        caps.validate()?;
        Ok(([gx, gz], caps))
    }
}

/// Strict static sandbox check for a `plateau:character@0.3.0` `.wasm` module.
pub fn check_character(module: &[u8]) -> std::result::Result<(), Vec<String>> {
    if module.len() > MOST_BYTES {
        return Err(vec![format!("it is {} KB, more than the {} KB a character may be", module.len() / 1024, MOST_BYTES / 1024)]);
    }
    if let Err(e) = Validator::new_with_features(features()).validate_all(module) {
        return Err(vec![format!("it is not the WebAssembly a character may use (2.0, without SIMD or threads): {}", e.message())]);
    }
    let mut why = Vec::new();
    let (mut types, mut funcs, mut exported, mut memories) = (Vec::new(), Vec::new(), Vec::new(), 0);
    let signature = |types: &Vec<Option<(Vec<ValType>, Vec<ValType>)>>, t: u32| types.get(t as usize).cloned().flatten();
    for payload in Parser::new(0).parse_all(module) {
        let Ok(payload) = payload else { return Err(vec!["it could not be read".into()]) };
        match payload {
            Payload::TypeSection(r) => {
                for group in r.into_iter().flatten() {
                    for ty in group.into_types() {
                        types.push(match ty.composite_type.inner {
                            CompositeInnerType::Func(f) => Some((f.params().to_vec(), f.results().to_vec())),
                            _ => None,
                        });
                    }
                }
            }
            Payload::ImportSection(r) => {
                for import in r.into_imports().flatten() {
                    let wanted = (import.module == HOST).then(|| IMPORTS.iter().find(|i| i.0 == import.name)).flatten();
                    match (import.ty, wanted) {
                        (TypeRef::Func(t), Some((name, params, results))) => {
                            if signature(&types, t) != Some((params.to_vec(), results.to_vec())) {
                                why.push(format!("it asks the engine for {name} in another way than the engine answers"));
                            }
                            funcs.push(t);
                        }
                        (TypeRef::Func(t), None) if import.module.starts_with(ANY_HOST) && import.module != HOST => {
                            let said = format!(
                                "it was made for {}, and this engine reads {HOST}: build it again from its `character.rs` (`plateau check-character <name>`)",
                                import.module
                            );
                            // Said once, however much it asks of that host.
                            if !why.contains(&said) {
                                why.push(said);
                            }
                            funcs.push(t);
                        }
                        (TypeRef::Func(t), None) => {
                            why.push(format!("it asks for {} of {}, which the character host does not give", import.name, import.module));
                            funcs.push(t);
                        }
                        _ => why.push(format!("it asks for {} of {}, which is not a function", import.name, import.module)),
                    }
                }
            }
            Payload::FunctionSection(r) => funcs.extend(r.into_iter().flatten()),
            Payload::MemorySection(r) => {
                for m in r.into_iter().flatten() {
                    memories += 1;
                    match m.maximum {
                        _ if m.shared || m.memory64 => why.push("its memory is shared or 64-bit".into()),
                        None => why.push("it does not say how much memory it may take".into()),
                        Some(most) if most > MOST_PAGES => {
                            why.push(format!("it may take {} MB of memory, more than the {} MB a character may", most / 16, MOST_PAGES / 16))
                        }
                        _ => {}
                    }
                }
            }
            Payload::ExportSection(r) => {
                for e in r.into_iter().flatten() {
                    exported.push((e.name.to_string(), e.kind, e.index));
                }
            }
            Payload::StartSection { .. } => why.push("it has a start function".into()),
            _ => {}
        }
    }
    if memories != 1 {
        why.push(format!("it has {memories} memories, not one"));
    }
    if !exported.iter().any(|(n, k, _)| n == "memory" && *k == ExternalKind::Memory) {
        why.push("it does not give the engine its memory".into());
    }
    for (name, params, results) in EXPORTS {
        match exported.iter().find(|(n, k, _)| n == name && *k == ExternalKind::Func) {
            None => why.push(format!("it does not provide `{name}`")),
            Some((_, _, i)) => {
                if funcs.get(*i as usize).and_then(|&t| signature(&types, t)) != Some((params.to_vec(), results.to_vec())) {
                    why.push(format!("its `{name}` does not match plateau:character@0.3.0"));
                }
            }
        }
    }
    for (name, kind, _) in &exported {
        if *kind == ExternalKind::Func && !EXPORTS.iter().any(|(n, _, _)| n == name) {
            why.push(format!("it gives `{name}`, which is not part of plateau:character@0.3.0"));
        }
    }
    if why.is_empty() { Ok(()) } else { Err(why) }
}

struct Ctx {
    seed: u64,
    params: Vec<f32>,
    limits: StoreLimits,
}

fn give_params(mut caller: Caller<'_, Ctx>, ret: i32) -> Result<()> {
    let params = caller.data().params.clone();
    let realloc = caller.get_export("cabi_realloc").and_then(|e| e.into_func()).ok_or_else(|| format_err!("character has no cabi_realloc"))?;
    let realloc: TypedFunc<(i32, i32, i32, i32), i32> = realloc.typed(&caller)?;
    let ptr = if params.is_empty() { 4 } else { realloc.call(&mut caller, (0, 0, 4, (params.len() * 4) as i32))? };
    let memory = caller.get_export("memory").and_then(|e| e.into_memory()).ok_or_else(|| format_err!("character has no memory"))?;
    let data = memory.data_mut(&mut caller);
    if !params.is_empty() {
        let at = ptr as u32 as usize;
        let end = at.checked_add(params.len() * 4).ok_or_else(|| format_err!("params pointer overflow"))?;
        if end > data.len() {
            bail!("params pointer out of character memory");
        }
        for (i, &v) in params.iter().enumerate() {
            data[at + i * 4..at + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    let r = ret as u32 as usize;
    let r_end = r.checked_add(8).ok_or_else(|| format_err!("params return pointer overflow"))?;
    if r_end > data.len() {
        bail!("params return pointer out of character memory");
    }
    data[r..r + 4].copy_from_slice(&(ptr as u32).to_le_bytes());
    data[r + 4..r + 8].copy_from_slice(&(params.len() as u32).to_le_bytes());
    Ok(())
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn add(base: u32, off: u32) -> Result<u32> {
        base.checked_add(off).ok_or_else(|| format_err!("character pointer overflow"))
    }
    fn slice(&self, at: u32, count: usize, size: usize) -> Result<&'a [u8]> {
        let len = count.checked_mul(size).ok_or_else(|| format_err!("character list too large"))?;
        let start = at as usize;
        let end = start.checked_add(len).ok_or_else(|| format_err!("character pointer overflow"))?;
        self.0.get(start..end).ok_or_else(|| format_err!("character pointer outside memory"))
    }
    fn u8(&self, at: u32) -> Result<u8> {
        Ok(self.slice(at, 1, 1)?[0])
    }
    fn u32(&self, at: u32) -> Result<u32> {
        Ok(u32::from_le_bytes(self.slice(at, 1, 4)?.try_into().unwrap()))
    }
    fn f32(&self, at: u32) -> Result<f32> {
        Ok(f32::from_le_bytes(self.slice(at, 1, 4)?.try_into().unwrap()))
    }
    fn string(&self, at: u32, max_len: usize) -> Result<String> {
        let (ptr, len) = (self.u32(at)?, self.u32(Self::add(at, 4)?)? as usize);
        if len > max_len {
            bail!("character string is {len} bytes, more than {max_len}");
        }
        Ok(std::str::from_utf8(self.slice(ptr, len, 1)?)?.to_string())
    }
}

/// Compiled `plateau:character@0.3.0` module, checked and ready to evaluate for any seed & params.
pub struct CompiledCharacter {
    engine: Engine,
    module: Module,
    limits: Limits,
    pub path: String,
    pub sha256: String,
}

impl CompiledCharacter {
    pub fn load(path: impl Into<String>, bytes: &[u8], limits: Limits) -> Result<CompiledCharacter> {
        if let Err(why) = check_character(bytes) {
            return Err(format_err!("character module refused: {}", why.join("; ")));
        }
        let mut config = Config::new();
        config.consume_fuel(limits.fuel_per_sample.is_some());
        config.cranelift_nan_canonicalization(limits.canonical_nans);
        config.wasm_relaxed_simd(false);
        config.wasm_simd(false);
        let engine = Engine::new(&config)?;
        let module = Module::new(&engine, bytes)?;
        let sha256 = crate::modules::sha256_hex(bytes);
        Ok(CompiledCharacter { engine, module, limits, path: path.into(), sha256 })
    }

    /// Instantiates the character module with `(seed, params)` and reads & validates its spec.
    pub fn eval(&self, seed: u64, params: &[f32]) -> Result<CharacterSpec> {
        if params.len() > MOST_PARAMS {
            bail!("character given {} params, at most {MOST_PARAMS} allowed", params.len());
        }
        if !params.iter().all(|p| p.is_finite()) {
            bail!("character params must be finite");
        }
        let ctx = Ctx {
            seed,
            params: params.to_vec(),
            limits: StoreLimitsBuilder::new().memory_size(self.limits.memory.min(MOST_MEMORY)).instances(1).build(),
        };
        let mut store = Store::new(&self.engine, ctx);
        store.limiter(|ctx| &mut ctx.limits);
        if self.limits.fuel_per_sample.is_some() {
            store.set_fuel(FUEL_TO_DESCRIBE)?;
        }
        let mut linker = Linker::new(&self.engine);
        linker.func_wrap(HOST, "seed", |caller: Caller<'_, Ctx>| caller.data().seed as i64)?;
        linker.func_wrap(HOST, "params", give_params)?;
        let instance = linker.instantiate(&mut store, &self.module)?;
        let memory: Memory = instance.get_memory(&mut store, "memory").ok_or_else(|| format_err!("character has no memory"))?;
        let f_body: TypedFunc<(), i32> = instance.get_typed_func(&mut store, "body")?;
        let post_body: TypedFunc<i32, ()> = instance.get_typed_func(&mut store, "cabi_post_body")?;
        let f_caps: TypedFunc<(), i32> = instance.get_typed_func(&mut store, "capabilities")?;
        let f_abilities: TypedFunc<(), i32> = instance.get_typed_func(&mut store, "abilities")?;
        let post_abilities: TypedFunc<i32, ()> = instance.get_typed_func(&mut store, "cabi_post_abilities")?;
        let f_hands: TypedFunc<(), i32> = instance.get_typed_func(&mut store, "hands")?;
        let post_hands: TypedFunc<i32, ()> = instance.get_typed_func(&mut store, "cabi_post_hands")?;

        // 1. body()
        let ret = f_body.call(&mut store, ())? as u32;
        let body = {
            let d = Bytes(memory.data(&store));
            let name = d.string(ret, LONGEST_NAME)?;
            let height = d.f32(Bytes::add(ret, 8)?)?;
            let mass = d.f32(Bytes::add(ret, 12)?)?;
            let eye = d.f32(Bytes::add(ret, 16)?)?;
            let shape = match d.u8(Bytes::add(ret, 20)?)? {
                0 => BodyShape::Capsule(d.f32(Bytes::add(ret, 24)?)?),
                1 => {
                    let (bptr, blen) = (d.u32(Bytes::add(ret, 24)?)?, d.u32(Bytes::add(ret, 28)?)? as usize);
                    if blen > MOST_BALLS {
                        bail!("character has {blen} balls, at most {MOST_BALLS}");
                    }
                    let mut balls = Vec::with_capacity(blen);
                    for i in 0..blen as u32 {
                        let base = Bytes::add(bptr, i.checked_mul(16).ok_or_else(|| format_err!("character pointer overflow"))?)?;
                        balls.push(Ball {
                            center: [d.f32(base)?, d.f32(Bytes::add(base, 4)?)?, d.f32(Bytes::add(base, 8)?)?],
                            radius: d.f32(Bytes::add(base, 12)?)?,
                        });
                    }
                    BodyShape::Balls(balls)
                }
                tag => bail!("unknown character shape variant {tag}"),
            };
            let (pptr, plen) = (d.u32(Bytes::add(ret, 32)?)?, d.u32(Bytes::add(ret, 36)?)? as usize);
            if plen > MOST_PARTS {
                bail!("character mesh has {plen} parts, at most {MOST_PARTS}");
            }
            let mut parts = Vec::with_capacity(plen);
            for i in 0..plen as u32 {
                let base = Bytes::add(pptr, i.checked_mul(36).ok_or_else(|| format_err!("character pointer overflow"))?)?;
                let joint = match d.u8(base)? {
                    0 => Joint::Root,
                    1 => Joint::Chest,
                    2 => Joint::Neck,
                    3 => Joint::Shoulder(d.u32(Bytes::add(base, 4)?)?),
                    4 => Joint::Elbow(d.u32(Bytes::add(base, 4)?)?),
                    5 => Joint::Hip(d.u32(Bytes::add(base, 4)?)?),
                    6 => Joint::Knee(d.u32(Bytes::add(base, 4)?)?),
                    7 => Joint::Tail,
                    8 => Joint::Ankle(d.u32(Bytes::add(base, 4)?)?),
                    tag => bail!("unknown character mesh joint variant {tag}"),
                };
                let pivot = [d.f32(Bytes::add(base, 8)?)?, d.f32(Bytes::add(base, 12)?)?, d.f32(Bytes::add(base, 16)?)?];
                let (vptr, vlen) = (d.u32(Bytes::add(base, 20)?)?, d.u32(Bytes::add(base, 24)?)? as usize);
                let (iptr, ilen) = (d.u32(Bytes::add(base, 28)?)?, d.u32(Bytes::add(base, 32)?)? as usize);
                if vlen > MOST_CHAR_VERTICES {
                    bail!("character mesh part {i} has {vlen} vertices, more than {MOST_CHAR_VERTICES}");
                }
                if ilen > MOST_CHAR_INDICES {
                    bail!("character mesh part {i} has {ilen} indices, more than {MOST_CHAR_INDICES}");
                }
                let vbytes = d.slice(vptr, vlen, 28)?;
                let mut vertices = Vec::with_capacity(vlen);
                for chunk in vbytes.as_chunks::<28>().0 {
                    let f = |o: usize| f32::from_le_bytes(chunk[o..o + 4].try_into().unwrap());
                    let material = Material::from_number(chunk[24]).ok_or_else(|| format_err!("unknown material {}", chunk[24]))?;
                    vertices.push(Vertex {
                        pos: [f(0), f(4), f(8)],
                        normal: [f(12), f(16), f(20)],
                        material,
                        tint: [chunk[25], chunk[26], chunk[27]],
                    });
                }
                let ibytes = d.slice(iptr, ilen, 4)?;
                let indices: Vec<u32> = ibytes.as_chunks::<4>().0.iter().map(|&b| u32::from_le_bytes(b)).collect();
                parts.push(Part { joint, pivot, mesh: MeshData { vertices, indices, fastened: Vec::new() } });
            }
            BodySpec { name, height, mass, eye, shape, parts }
        };
        post_body.call(&mut store, ret as i32)?;

        // 2. capabilities()
        if self.limits.fuel_per_sample.is_some() {
            store.set_fuel(FUEL_PER_CALL)?;
        }
        let cret = f_caps.call(&mut store, ())? as u32;
        let capabilities = {
            let d = Bytes(memory.data(&store));
            Capabilities {
                walk: d.f32(cret)?,
                run: d.f32(Bytes::add(cret, 4)?)?,
                swim: d.f32(Bytes::add(cret, 8)?)?,
                jump: d.f32(Bytes::add(cret, 12)?)?,
                strength: d.f32(Bytes::add(cret, 16)?)?,
                reach: d.f32(Bytes::add(cret, 20)?)?,
                grip: d.f32(Bytes::add(cret, 24)?)?,
            }
        };

        // 3. abilities()
        if self.limits.fuel_per_sample.is_some() {
            store.set_fuel(FUEL_PER_CALL)?;
        }
        let aret = f_abilities.call(&mut store, ())? as u32;
        let abilities = {
            let d = Bytes(memory.data(&store));
            let (aptr, alen) = (d.u32(aret)?, d.u32(Bytes::add(aret, 4)?)? as usize);
            if alen > MOST_ABILITIES {
                bail!("character has {alen} abilities, more than {MOST_ABILITIES}");
            }
            let mut out = Vec::with_capacity(alen);
            for i in 0..alen as u32 {
                let base = Bytes::add(aptr, i.checked_mul(16).ok_or_else(|| format_err!("character pointer overflow"))?)?;
                let name = d.string(base, 64)?;
                let verb = match d.u8(Bytes::add(base, 8)?)? {
                    0 => AbilityVerb::Climb(d.f32(Bytes::add(base, 12)?)?),
                    1 => AbilityVerb::Shove(d.f32(Bytes::add(base, 12)?)?),
                    2 => AbilityVerb::Leap(d.f32(Bytes::add(base, 12)?)?),
                    tag => bail!("unknown character ability verb {tag}"),
                };
                out.push(Ability { name, verb });
            }
            out
        };
        post_abilities.call(&mut store, aret as i32)?;

        // 4. hands()
        if self.limits.fuel_per_sample.is_some() {
            store.set_fuel(FUEL_PER_CALL)?;
        }
        let hret = f_hands.call(&mut store, ())? as u32;
        let hands = {
            let d = Bytes(memory.data(&store));
            let (ptr, len) = (d.u32(hret)?, d.u32(Bytes::add(hret, 4)?)? as usize);
            if len > MOST_HANDS {
                bail!("character has {len} hands, at most {MOST_HANDS}");
            }
            // A `hand`: its id (2 bytes, 2 of padding), its limb, three points, two numbers: 52 bytes.
            let rows = d.slice(ptr, len, 52)?;
            rows.as_chunks::<52>().0.iter().map(|row| {
                let f = |o: usize| f32::from_le_bytes(row[o..o + 4].try_into().unwrap());
                let pt = |o: usize| [f(o), f(o + 4), f(o + 8)];
                Hand {
                    id: u16::from_le_bytes([row[0], row[1]]),
                    limb: u32::from_le_bytes(row[4..8].try_into().unwrap()),
                    at: pt(8),
                    along: pt(20),
                    front: pt(32),
                    opening: f(44),
                    lifts: f(48),
                }
            }).collect()
        };
        post_hands.call(&mut store, hret as i32)?;

        let spec = CharacterSpec { body, capabilities, abilities, hands };
        spec.validate()?;
        Ok(spec)
    }
}

/// Cache of compiled character modules, checking saved SHA-256 hashes on load.
pub struct CharacterCatalog {
    root: PathBuf,
    limits: Limits,
    modules: HashMap<String, Arc<CompiledCharacter>>,
    expected_hashes: HashMap<String, String>,
    check: ModuleCheck,
    pub changed: Vec<String>,
}

impl CharacterCatalog {
    pub fn new(root: PathBuf, limits: Limits) -> CharacterCatalog {
        CharacterCatalog {
            root,
            limits,
            modules: HashMap::new(),
            expected_hashes: HashMap::new(),
            check: ModuleCheck::Strict,
            changed: Vec::new(),
        }
    }

    pub fn expect_hashes(&mut self, saved: &[SavedModule], check: ModuleCheck) {
        self.expected_hashes.clear();
        for m in saved {
            self.expected_hashes.insert(m.path.clone(), m.sha256.clone());
        }
        self.check = check;
        self.changed.clear();
        self.modules.clear();
    }

    pub fn get_or_load(&mut self, module_path: &str) -> Result<Arc<CompiledCharacter>> {
        self.get_or_load_expected(module_path, None)
    }

    pub fn get_or_load_expected(&mut self, module_path: &str, recorded_sha: Option<&str>) -> Result<Arc<CompiledCharacter>> {
        let expected = recorded_sha.or_else(|| self.expected_hashes.get(module_path).map(String::as_str));
        if let Some(c) = self.modules.get(module_path) {
            if let Some(exp) = expected
                && c.sha256 != exp
            {
                match self.check {
                    ModuleCheck::AcceptChanged => {
                        if !self.changed.iter().any(|p| p == module_path) {
                            self.changed.push(module_path.to_string());
                        }
                    }
                    ModuleCheck::Strict => bail!(
                        "character module {module_path} has changed since this world was saved (saved sha256 {}…, now {}…)",
                        &exp[..exp.len().min(12)],
                        &c.sha256[..c.sha256.len().min(12)]
                    ),
                }
            }
            return Ok(c.clone());
        }
        let disk = locate(module_path, &self.root).map_err(|_| format_err!("{module_path}: not found"));
        // Its bytes as the save recorded them: from the Gallery, if they are no longer where it names.
        let read = crate::modules::exact_bytes(module_path, disk, &self.root, expected, self.check)?;
        if read.changed && !self.changed.iter().any(|p| p == module_path) {
            self.changed.push(module_path.to_string());
        }
        let bytes = read.bytes;
        let compiled = Arc::new(CompiledCharacter::load(module_path, &bytes, self.limits)?);
        self.modules.insert(module_path.to_string(), compiled.clone());
        Ok(compiled)
    }

    /// The SHA-256 hex digest of an already-loaded character module, if any.
    pub fn sha256_of(&self, module: &str) -> Option<&str> {
        self.modules.get(module).map(|c| c.sha256.as_str())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}
