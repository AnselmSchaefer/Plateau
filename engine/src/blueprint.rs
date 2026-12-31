//! Blueprints (ISLAND_PLAN.md, I4): how something is built, declared as steps from a site's origin,
//! and what is asked of the world to build it there. A blueprint is data. It holds no code, no
//! player, no placement and no site: only what to dig, put down, place and fit, in order, and what
//! must be so once that is done.
//!
//! - **The design** (`Blueprint`): whole millimetres from the origin, +Y up, for a builder of one
//!   height. A step may build another blueprint, named by its hash, as one names a module. What is
//!   nested is counted out whole and refused past the limits here before anything is tried
//!   (`Designs::expand`).
//! - **The estimate** (`estimate`): the design built on a copy of the world, each step as the
//!   player's own action there, so that the rules, whoever else has built near by, what would fall
//!   and what each step costs are the world's own answer. What is there already is not made again,
//!   and costs nothing. It ends in the plan (`live::projects::Plan`) that pins every operation, for
//!   the player to approve, and in what is wrong with it. The world itself is not touched.
//! - **The work** (`next`): the next step of a project, as its plan has it, if that is there already,
//!   or is still what its design comes to on the site as it is now. It needs the design from the
//!   Gallery and nothing else: no model, no network.
//! - **The change** (`change`): something built by one design made into what another one is, only what
//!   differs taken down and built. Another design is another version of the first, or that without
//!   some of its steps (`Blueprint::without`).
//! - **Capture** (`capture`): what a player built by hand in a box of the world, as a design of its
//!   own: theirs alone, without who and where they were.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::body::{self, Body, Intent};
use crate::compose::{CompiledElement, euler_quat, quat_mul, quat_rotate};
use crate::edit::{Edit, Op, Shape, WorldSave, surface_normal};
use crate::fit::fit_to_site;
use crate::gallery::{Gallery, Kind};
use crate::graph::Opening;
use crate::laws::length;
use crate::live::projects::{Cost, MAX_STEPS, MAX_TICKS, MAX_UNITS, Missing, NEAR, NO_ONE, Plan, Probe, STONE_KG, Step as Approved, TIMBER_KG, Then, Work as Pinned};
use crate::live::shared::Box3;
use crate::live::{Action, Actor, Outcome, SculptTarget, World};
use crate::math::Exact;
use crate::modules::{ModuleCheck, exact_bytes, locate, relative_to_root, sha256_hex};
use crate::physics::{Tool, WorldMode, material_props};
use crate::scene::{Combined, ray_aabb};
use crate::site::{SiteContext, SiteProbe};
use crate::{LARGEST, Limits, Material, PlayerState, SMALLEST};

/// What this engine reads: a blueprint's contract, as a module's is the interface it was built for.
pub const CONTRACT: &str = "plateau:blueprint@1";
/// The most a blueprint may be, written out.
pub const MOST_BYTES: usize = 64 * 1024;
/// How deep blueprints may build blueprints, the first counted, and how many in all, each time one
/// is built counted.
const MOST_NESTED: usize = 4;
const MOST_DESIGNS: usize = 16;
/// The most ground its strokes may take in, together (cubic millimetres).
const MOST_VOLUME: u64 = 256_000_000_000;
/// How far from its origin anything may be.
const FARTHEST: i32 = 64_000;
const LONGEST_TEXT: usize = 600;
const MOST_CHECKS: usize = 32;

/// A point, or a corner: whole millimetres from the origin.
pub type Mm = [i32; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blueprint {
    pub name: String,
    /// What it is and does, in a few sentences.
    pub does: String,
    /// How tall whoever builds it is.
    pub builder: u32,
    /// Boxes no step may reach into, each by what is kept there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keep: BTreeMap<String, Block>,
    pub steps: Vec<Step>,
    /// What must be so once every step is done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub lo: Mm,
    pub hi: Mm,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Its name in the design: small letters, digits and `-`.
    pub id: String,
    pub work: Work,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Work {
    /// What the site must have for the steps after it, and must go on having: read, never made.
    Survey(Vec<Point>),
    /// Ground taken away.
    Dig(Volume),
    /// Ground put down.
    Add { of: String, what: Volume },
    /// An element set down.
    Place {
        /// Where it was found, for whoever reads this. Its bytes are what `sha256` says, wherever they lie.
        module: String,
        sha256: String,
        at: Mm,
        /// Degrees about the upright, or, for what lies or leans, its whole turn.
        #[serde(default, skip_serializing_if = "is_nought")]
        turn: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rot: Option<[f32; 4]>,
        #[serde(default = "one", skip_serializing_if = "is_one")]
        scale: f32,
        #[serde(default = "first_seed", skip_serializing_if = "is_first_seed")]
        seed: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        params: Vec<f32>,
    },
    /// An element made to the measure of an opening the steps before it left (a door, a shutter).
    Fit {
        module: String,
        sha256: String,
        /// Where whoever measures the opening looks at it from: outside, at eye height.
        from: Mm,
        /// A point in the open middle of it.
        #[serde(rename = "in")]
        within: Mm,
        #[serde(default = "first_seed", skip_serializing_if = "is_first_seed")]
        seed: u64,
    },
    /// Something of the builder's taken away that stands there: whatever of that kind has `at` in it.
    Take {
        /// What it is, by its module or by the name it shows.
        module: String,
        at: Mm,
    },
    /// Another blueprint, whole, its origin at `at`, turned this many quarters.
    Build {
        blueprint: String,
        at: Mm,
        #[serde(default, skip_serializing_if = "is_unturned")]
        turn: u8,
    },
}

/// A piece of ground, `round`ed at its edges and let into what is about it over `blend`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Volume {
    Box {
        lo: Mm,
        hi: Mm,
        #[serde(default, skip_serializing_if = "is_none")]
        round: u32,
        #[serde(default, skip_serializing_if = "is_none")]
        blend: u32,
    },
    Ball {
        at: Mm,
        radius: u32,
        #[serde(default, skip_serializing_if = "is_none")]
        blend: u32,
    },
    /// Upright, from the middle of its foot.
    Column {
        foot: Mm,
        radius: u32,
        tall: u32,
        #[serde(default, skip_serializing_if = "is_none")]
        round: u32,
        #[serde(default, skip_serializing_if = "is_none")]
        blend: u32,
    },
}

/// What is at a point: `open`, `solid`, or a material by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub at: Mm,
    pub is: String,
}

/// Something that must be so of the finished work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub is: Vec<Point>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walk: Option<Walk>,
}

/// Someone `size` millimetres tall walks from the first of these places to each next, in a straight
/// line, opening what shuts their way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Walk {
    pub size: u32,
    pub through: Vec<Mm>,
}

fn is_none(v: &u32) -> bool {
    *v == 0
}
fn is_unturned(v: &u8) -> bool {
    *v == 0
}
fn is_nought(v: &f32) -> bool {
    *v == 0.0
}
fn one() -> f32 {
    1.0
}
fn is_one(v: &f32) -> bool {
    *v == 1.0
}
fn first_seed() -> u64 {
    1
}
fn is_first_seed(v: &u64) -> bool {
    *v == 1
}

/// `p` turned `quarters` about the upright, as a yaw of so many right angles turns it.
fn turned(p: Mm, quarters: u8) -> Mm {
    let [x, y, z] = p;
    match quarters % 4 {
        0 => p,
        1 => [z, y, -x],
        2 => [-x, y, -z],
        _ => [-z, y, x],
    }
}

fn near_enough(p: &Mm) -> bool {
    p.iter().all(|c| c.unsigned_abs() <= FARTHEST.unsigned_abs())
}

impl Block {
    fn check(&self) -> Result<(), String> {
        if !near_enough(&self.lo) || !near_enough(&self.hi) || (0..3).any(|a| self.lo[a] >= self.hi[a]) {
            return Err(format!("a box goes from its low corner to its high one, within {} m of the origin, not {:?} to {:?}", FARTHEST / 1000, self.lo, self.hi));
        }
        Ok(())
    }

    fn overlaps(&self, other: &Block) -> bool {
        (0..3).all(|a| self.lo[a] < other.hi[a] && other.lo[a] < self.hi[a])
    }
}

/// How a nested design lies in what builds it.
#[derive(Clone, Copy)]
struct Frame {
    turn: u8,
    at: Mm,
}

impl Frame {
    fn point(&self, p: Mm) -> Result<Mm, String> {
        let q = turned(p, self.turn);
        let mut out = [0; 3];
        for a in 0..3 {
            out[a] = q[a].checked_add(self.at[a]).filter(|c| c.unsigned_abs() <= FARTHEST.unsigned_abs()).ok_or("something is farther from the origin than a design may reach")?;
        }
        Ok(out)
    }

    fn block(&self, b: &Block) -> Result<Block, String> {
        let (p, q) = (self.point(b.lo)?, self.point(b.hi)?);
        Ok(Block { lo: [0, 1, 2].map(|a| p[a].min(q[a])), hi: [0, 1, 2].map(|a| p[a].max(q[a])) })
    }

    fn volume(&self, v: &Volume) -> Result<Volume, String> {
        Ok(match *v {
            Volume::Box { lo, hi, round, blend } => {
                let b = self.block(&Block { lo, hi })?;
                Volume::Box { lo: b.lo, hi: b.hi, round, blend }
            }
            Volume::Ball { at, radius, blend } => Volume::Ball { at: self.point(at)?, radius, blend },
            Volume::Column { foot, radius, tall, round, blend } => Volume::Column { foot: self.point(foot)?, radius, tall, round, blend },
        })
    }

    fn points(&self, points: &[Point]) -> Result<Vec<Point>, String> {
        points.iter().map(|p| Ok(Point { at: self.point(p.at)?, is: p.is.clone() })).collect()
    }

    fn work(&self, work: &Work) -> Result<Work, String> {
        let mut out = work.clone();
        match &mut out {
            Work::Survey(points) => *points = self.points(points)?,
            Work::Dig(v) | Work::Add { what: v, .. } => *v = self.volume(v)?,
            Work::Place { at, turn, rot, .. } => {
                *at = self.point(*at)?;
                match rot {
                    Some(r) => *r = quat_mul(euler_quat(f32::from(self.turn) * std::f32::consts::FRAC_PI_2, 0.0, 0.0), *r),
                    None => *turn += 90.0 * f32::from(self.turn),
                }
            }
            Work::Fit { from, within, .. } => {
                *from = self.point(*from)?;
                *within = self.point(*within)?;
            }
            Work::Take { at, .. } => *at = self.point(*at)?,
            Work::Build { at, turn, .. } => {
                *at = self.point(*at)?;
                *turn = (*turn + self.turn) % 4;
            }
        }
        Ok(out)
    }

    fn check(&self, check: &Check) -> Result<Check, String> {
        let walk = match &check.walk {
            Some(w) => Some(Walk { size: w.size, through: w.through.iter().map(|p| self.point(*p)).collect::<Result<_, _>>()? }),
            None => None,
        };
        Ok(Check { name: check.name.clone(), is: self.points(&check.is)?, walk })
    }
}

impl Volume {
    fn block(&self) -> Block {
        match *self {
            Volume::Box { lo, hi, .. } => Block { lo, hi },
            Volume::Ball { at, radius, .. } => {
                let r = radius.min(FARTHEST as u32) as i32;
                Block { lo: at.map(|c| c.saturating_sub(r)), hi: at.map(|c| c.saturating_add(r)) }
            }
            Volume::Column { foot: [x, y, z], radius, tall, .. } => {
                let (r, t) = (radius.min(FARTHEST as u32) as i32, tall.min(FARTHEST as u32) as i32);
                Block { lo: [x.saturating_sub(r), y, z.saturating_sub(r)], hi: [x.saturating_add(r), y.saturating_add(t), z.saturating_add(r)] }
            }
        }
    }

    fn check(&self) -> Result<(), String> {
        let b = self.block();
        b.check()?;
        let (round, blend) = match *self {
            Volume::Box { round, blend, .. } | Volume::Column { round, blend, .. } => (round, blend),
            Volume::Ball { blend, .. } => (0, blend),
        };
        let thin = (0..3).map(|a| b.hi[a].abs_diff(b.lo[a])).min().unwrap_or(0);
        if 2 * u64::from(round) > u64::from(thin) {
            return Err(format!("its thinnest side is {thin} mm, so it is rounded by at most {}, not {round}", thin / 2));
        }
        if blend > thin.max(1) {
            return Err(format!("its thinnest side is {thin} mm, so it is let in over at most {thin}, not {blend}"));
        }
        Ok(())
    }

    /// Cubic millimetres of the box about it.
    fn size(&self) -> u64 {
        let b = self.block();
        (0..3).map(|a| u64::from(b.hi[a].abs_diff(b.lo[a]))).try_fold(1u64, u64::checked_mul).unwrap_or(u64::MAX)
    }

    /// The stroke that makes it, by a builder `size` tall, at `origin`.
    fn edit(&self, op: Op, material: Option<Material>, origin: Mm, size: f32) -> Edit {
        let at = |p: Mm| world(origin, p);
        let mm = |v: u32| v as f32 / 1000.0;
        let (shape, center, blend) = match *self {
            Volume::Box { lo, hi, round, blend } => {
                let (lo, hi) = (at(lo), at(hi));
                (Shape::Box { half: [0, 1, 2].map(|a| (hi[a] - lo[a]) * 0.5), round: mm(round) }, [0, 1, 2].map(|a| (lo[a] + hi[a]) * 0.5), mm(blend))
            }
            Volume::Ball { at: c, radius, blend } => (Shape::Sphere { radius: mm(radius) }, at(c), mm(blend)),
            Volume::Column { foot, radius, tall, round, blend } => {
                let [x, y, z] = at(foot);
                (Shape::Cylinder { radius: mm(radius), half_height: 0.5 * mm(tall), round: mm(round) }, [x, y + 0.5 * mm(tall), z], mm(blend))
            }
        };
        match op {
            Op::Carve => Edit::carve(shape, center, blend, None, size),
            Op::Add => Edit::add(shape, center, blend, material.unwrap_or(Material::Soil), size),
        }
    }

    fn told(&self) -> String {
        let b = self.block();
        let side = |a: usize| f64::from(b.hi[a].abs_diff(b.lo[a])) / 1000.0;
        match self {
            Volume::Ball { radius, .. } => format!("a ball {:.2} m across", f64::from(2 * *radius) / 1000.0),
            Volume::Column { radius, tall, .. } => format!("a column {:.2} m across and {:.2} m tall", f64::from(2 * *radius) / 1000.0, f64::from(*tall) / 1000.0),
            Volume::Box { .. } => format!("{:.2} m wide, {:.2} m high and {:.2} m deep", side(0), side(1), side(2)),
        }
    }
}

fn world(origin: Mm, p: Mm) -> [f32; 3] {
    [0, 1, 2].map(|a| (i64::from(origin[a]) + i64::from(p[a])) as f32 / 1000.0)
}

fn material(name: &str) -> Result<Material, String> {
    Material::ALL.into_iter().find(|m| m.name() == name).ok_or_else(|| format!("{name:?} is no material"))
}

fn plain_id(id: &str, most: usize) -> bool {
    !id.is_empty() && id.len() <= most && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

impl Blueprint {
    /// Reads and checks one. What is wrong with it is said for whoever wrote it.
    pub fn parse(bytes: &[u8]) -> Result<Blueprint, String> {
        if bytes.len() > MOST_BYTES {
            return Err(format!("a blueprint is at most {MOST_BYTES} bytes, not {}", bytes.len()));
        }
        let design: Blueprint = serde_json::from_slice(bytes).map_err(|e| format!("it is not a blueprint: {e}"))?;
        design.check()?;
        Ok(design)
    }

    /// It without the steps `out`, and without the checks `unkept`, which are not so without them.
    /// `Err`: there is no such step, or it is one of a design this one builds, which goes as a whole.
    pub fn without(&self, out: &[String], unkept: &[String]) -> Result<Blueprint, String> {
        if let Some(name) = out.iter().find(|n| !self.steps.iter().any(|s| s.id == **n)) {
            return Err(match name.split_once('.').filter(|(of, _)| self.steps.iter().any(|s| s.id == *of)) {
                Some((of, _)) => format!("{name} is a step of {of}, which is left out whole or not at all"),
                None => format!("it has no step {name:?}"),
            });
        }
        let mut left = self.clone();
        left.steps.retain(|s| !out.contains(&s.id));
        left.checks.retain(|c| !unkept.contains(&c.name));
        if !out.is_empty() {
            let (named, counted) = (format!("{} without {}", self.name, out.join(", ")), format!(" without {} of its steps", out.len()));
            // As many of its own words as leave room to say so.
            let fits = |own: &&str| own.len() + counted.len() <= 80;
            let own = self.name.char_indices().map(|(i, c)| &self.name[..i + c.len_utf8()]).take_while(fits).last().unwrap_or_default();
            left.name = if named.len() <= 80 { named } else { format!("{own}{counted}") };
        }
        left.check()?;
        Ok(left)
    }

    /// As it is kept: what its hash is of.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default() + "\n"
    }

    fn check(&self) -> Result<(), String> {
        let faults = self.faults();
        if faults.is_empty() { Ok(()) } else { Err(faults.join("\n")) }
    }

    /// Everything about it that no site could put right, each in a line.
    fn faults(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut take = |found: Result<(), String>| out.extend(found.err());
        let text = |what: &str, t: &str, most: usize| match t.len() {
            n if t.trim().is_empty() || n > most => Err(format!("say {what} in 1 to {most} bytes, not {n}")),
            _ => Ok(()),
        };
        take(text("its name", &self.name, 80));
        take(text("what it does (`does`)", &self.does, LONGEST_TEXT));
        let size = self.builder as f32 / 1000.0;
        if !(SMALLEST..=LARGEST).contains(&size) {
            take(Err(format!("whoever builds it is {} to {} mm tall, not {}", (SMALLEST * 1000.0).ceil(), (LARGEST * 1000.0) as u32, self.builder)));
        }
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS {
            take(Err(format!("a blueprint has 1 to {MAX_STEPS} steps, not {}", self.steps.len())));
        }
        if self.checks.len() > MOST_CHECKS || self.keep.len() > MOST_CHECKS {
            take(Err(format!("a blueprint keeps at most {MOST_CHECKS} boxes and checks as many things")));
        }
        for (what, b) in &self.keep {
            take(text("what is kept", what, 40));
            take(b.check().map_err(|why| format!("what is kept as {what:?}: {why}")));
        }
        let points = |points: &[Point]| -> Result<(), String> {
            if points.is_empty() || points.len() > 64 {
                return Err("name 1 to 64 points".into());
            }
            for p in points {
                if !near_enough(&p.at) {
                    return Err(format!("{:?} is too far from the origin", p.at));
                }
                if !["open", "solid"].contains(&p.is.as_str()) {
                    material(&p.is).map_err(|why| format!("{why}, and neither `open` nor `solid`"))?;
                }
            }
            Ok(())
        };
        let mut ids = std::collections::BTreeSet::new();
        for step in &self.steps {
            if !plain_id(&step.id, 24) || !ids.insert(&step.id) {
                take(Err(format!("a step's id is 1 to 24 small letters, digits and `-`, and no other's: {:?}", step.id)));
            }
            let sha = |s: &str| if crate::gallery::is_sha256(s) { Ok(()) } else { Err(format!("{s:?} is no SHA-256")) };
            take(match &step.work {
                Work::Survey(p) => points(p),
                Work::Dig(v) => v.check(),
                Work::Add { of, what } => material(of).and_then(|m| if m.is_solid() { what.check() } else { Err(format!("{of} cannot be built with")) }),
                Work::Place { sha256, at, turn, rot, scale, params, .. } => sha(sha256).and_then(|()| {
                    let whole = turn.is_finite() && turn.abs() <= 360.0 && scale.is_finite() && (0.01..=20.0).contains(scale);
                    let rot = rot.is_none_or(|r| ((0..4).map(|k| r[k] * r[k]).sum::<f32>() - 1.0).abs() < 1e-3);
                    if whole && rot && near_enough(at) && crate::wasm::check_params(params).is_ok() { Ok(()) } else { Err("it cannot be placed like that".into()) }
                }),
                Work::Fit { sha256, from, within, .. } => sha(sha256).and_then(|()| {
                    if near_enough(from) && near_enough(within) && (from[0], from[2]) != (within[0], within[2]) { Ok(()) } else { Err("an opening is measured from beside it, `from` one place towards another, `in` it".into()) }
                }),
                Work::Take { module, at } => text("what is taken away", module, 200).and_then(|()| if near_enough(at) { Ok(()) } else { Err("it is taken away within reach of the origin".into()) }),
                Work::Build { blueprint, at, turn } => sha(blueprint).and_then(|()| if near_enough(at) && *turn < 4 { Ok(()) } else { Err("it is built within reach of the origin, turned 0 to 3 quarters".into()) }),
            }
            .map_err(|why| format!("the step {:?}: {why}", step.id)));
        }
        for c in &self.checks {
            take(text("what is checked", &c.name, 80));
            let of = |why: String| format!("the check {:?}: {why}", c.name);
            if c.is.is_empty() && c.walk.is_none() {
                take(Err(of("it checks nothing".into())));
            }
            if !c.is.is_empty() {
                take(points(&c.is).map_err(of));
            }
            if let Some(w) = &c.walk
                && (!(2..=32).contains(&w.through.len()) || !w.through.iter().all(near_enough) || !(SMALLEST..=LARGEST).contains(&(w.size as f32 / 1000.0)))
            {
                take(Err(of("someone walks through 2 to 32 places near the origin, and is as tall as a player may be".into())));
            }
        }
        out
    }
}

/// A blueprint and all it builds, each by its hash.
#[derive(Clone, Debug, Default)]
pub struct Designs(BTreeMap<String, Blueprint>);

/// A step of the whole.
#[derive(Clone, Debug, PartialEq)]
struct Flat {
    name: String,
    /// What it does, in words and in the design's own axes, as whoever drew it up has it.
    says: String,
    /// From the origin, in the world's axes once it is `turned`.
    work: Work,
}

impl Flat {
    /// The stroke it makes on the ground of `site`, if it makes one.
    fn stroke(&self, site: &Site, size: f32) -> Option<Edit> {
        match &self.work {
            Work::Dig(v) => Some(v.edit(Op::Carve, None, site.origin, size)),
            Work::Add { of, what } => Some(what.edit(Op::Add, Some(material(of).ok()?), site.origin, size)),
            _ => None,
        }
    }
}

/// A blueprint counted out: every step of every design in it, in order.
#[derive(Clone, Debug, PartialEq)]
struct Whole {
    steps: Vec<Flat>,
    keep: Vec<(String, Block)>,
    checks: Vec<Check>,
    builder: u32,
}

impl Whole {
    /// It with its steps in the order they have in `plan`: what a project had done before it was made
    /// into this comes first there.
    fn in_order_of(mut self, plan: &Plan) -> Result<Whole, String> {
        let at = |s: &Flat| plan.steps.iter().position(|p| p.name == s.name);
        if self.steps.len() != plan.steps.len() || self.steps.iter().any(|s| at(s).is_none()) {
            return Err("its design is not the one it was planned by".into());
        }
        self.steps.sort_by_key(at);
        Ok(self)
    }

    /// Check the actual fitted or configured component, including visible details
    /// and landforms. Both the kept boxes and the component are in world axes.
    fn check_piece(&self, world_: &World, site: Site, id: u32) -> Result<(), String> {
        if self.keep.is_empty() {
            return Ok(());
        }
        let bounds = [world_.world_box(id), world_.scene.seen_box(id)];
        for (what, b) in &self.keep {
            let (lo, hi) = (world(site.origin, b.lo), world(site.origin, b.hi));
            if bounds.iter().flatten().any(|(a, b)| (0..3).all(|k| a[k] < hi[k] && lo[k] < b[k])) {
                return Err(format!("the placement reaches into what is kept: {what}"));
            }
        }
        Ok(())
    }

    /// As it lies at a site turned so many quarters.
    fn turned(&self, turn: u8) -> Result<Whole, String> {
        let frame = Frame { turn: turn % 4, at: [0; 3] };
        Ok(Whole {
            steps: self.steps.iter().map(|s| Ok(Flat { work: frame.work(&s.work)?, ..s.clone() })).collect::<Result<_, String>>()?,
            keep: self.keep.iter().map(|(what, b)| Ok((what.clone(), frame.block(b)?))).collect::<Result<_, String>>()?,
            checks: self.checks.iter().map(|c| frame.check(c)).collect::<Result<_, String>>()?,
            builder: self.builder,
        })
    }
}

/// What a step does where it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Look,
    Dig,
    Put,
    Set,
    Take,
}

/// A step where its design would lie, before anything of it is worked out there.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub name: String,
    pub says: String,
    pub does: Does,
    /// The box it reaches in, in the world; of what is set down, only where.
    pub bounds: [[f32; 3]; 2],
}

impl Designs {
    /// The entry `sha256` of the Gallery under `root`, and every one it builds.
    pub fn read(root: &Path, sha256: &str) -> Result<Designs, String> {
        let mut designs = Designs::default();
        designs.take(&Gallery::at(root), sha256, 1)?;
        Ok(designs)
    }

    /// The blueprint `bytes`, in the Gallery or not, and every one it builds from there: its hash too.
    pub fn of(root: &Path, bytes: &[u8]) -> Result<(String, Designs), String> {
        let design = Blueprint::parse(bytes)?;
        let sha = sha256_hex(bytes);
        let mut designs = Designs::default();
        designs.with(&Gallery::at(root), &sha, design, 1)?;
        Ok((sha, designs))
    }

    fn take(&mut self, gallery: &Gallery, sha256: &str, depth: usize) -> Result<(), String> {
        if self.0.contains_key(sha256) {
            return Ok(());
        }
        let short = &sha256[..sha256.len().min(12)];
        let entry = gallery.manifest(sha256).map_err(|_| format!("the blueprint {short} is not in this Gallery"))?;
        if let Some(why) = entry.refusal() {
            return Err(why);
        }
        if entry.kind != Kind::Blueprint {
            return Err(format!("{} ({short}) is a {}, not a blueprint", entry.authored.name, entry.kind.name()));
        }
        let (_, bytes) = gallery.fetch(sha256).ok_or_else(|| format!("the Gallery's blueprint {short} is not whole"))?;
        self.with(gallery, sha256, Blueprint::parse(&bytes)?, depth)
    }

    fn with(&mut self, gallery: &Gallery, sha256: &str, design: Blueprint, depth: usize) -> Result<(), String> {
        if depth > MOST_NESTED || self.0.len() >= MOST_DESIGNS {
            return Err(format!("blueprints are nested at most {MOST_NESTED} deep, {MOST_DESIGNS} in all"));
        }
        let parts: Vec<String> = design.steps.iter().filter_map(|s| if let Work::Build { blueprint, .. } = &s.work { Some(blueprint.clone()) } else { None }).collect();
        self.0.insert(sha256.to_string(), design);
        parts.iter().try_for_each(|p| self.take(gallery, p, depth + 1))
    }

    /// The design `sha256` without some of its steps and checks (`Blueprint::without`): its hash, and it
    /// with what it still builds.
    pub fn without(&self, sha256: &str, out: &[String], unkept: &[String]) -> Result<(String, Designs), String> {
        let left = self.get(sha256).ok_or("no such blueprint")?.without(out, unkept)?;
        let sha = sha256_hex(left.to_json().as_bytes());
        let mut designs = self.clone();
        designs.0.remove(sha256);
        designs.0.insert(sha.clone(), left);
        Ok((sha, designs))
    }

    pub fn get(&self, sha256: &str) -> Option<&Blueprint> {
        self.0.get(sha256)
    }

    fn expand(&self, sha256: &str) -> Result<Whole, String> {
        let builder = self.get(sha256).ok_or("no such blueprint")?.builder;
        let mut whole = Whole { steps: Vec::new(), keep: Vec::new(), checks: Vec::new(), builder };
        self.unfold(sha256, "", Frame { turn: 0, at: [0; 3] }, &mut Vec::new(), &mut whole, &mut 0)?;
        let mut moved: Vec<(u64, &str)> = whole.steps.iter().filter_map(|s| if let Work::Dig(v) | Work::Add { what: v, .. } = &s.work { Some((v.size(), s.name.as_str())) } else { None }).collect();
        let all = moved.iter().fold(0u64, |sum, (v, _)| sum.saturating_add(*v));
        if all > MOST_VOLUME {
            let m3 = |v: u64| v.div_ceil(1_000_000_000);
            moved.sort_by_key(|(v, _)| std::cmp::Reverse(*v));
            let most: Vec<String> = moved.iter().take(3).map(|(v, name)| format!("{name} {} m³", m3(*v))).collect();
            return Err(format!("it digs and fills {} m³, and at most {}: the boxes about its strokes, each by itself. The largest are {}", m3(all), m3(MOST_VOLUME), most.join(", ")));
        }
        // Nothing dug, put down or set down may reach what is kept, whichever design says so.
        for step in &whole.steps {
            let (b, solid) = match &step.work {
                Work::Dig(v) | Work::Add { what: v, .. } => {
                    let mut b = v.block();
                    let pad = match v {
                        Volume::Box { blend, .. } | Volume::Ball { blend, .. } | Volume::Column { blend, .. } => *blend as i32,
                    };
                    b.lo = b.lo.map(|c| c - pad);
                    b.hi = b.hi.map(|c| c + pad);
                    (b, true)
                }
                Work::Place { at, .. } | Work::Take { at, .. } => (Block { lo: *at, hi: at.map(|c| c + 1) }, true),
                _ => (Block { lo: [0; 3], hi: [0; 3] }, false),
            };
            if let Some((what, _)) = whole.keep.iter().find(|(_, k)| solid && k.overlaps(&b)) {
                return Err(format!("the step {:?} reaches into what is kept: {what}", step.name));
            }
        }
        Ok(whole)
    }

    fn unfold<'a>(&'a self, sha256: &'a str, under: &str, frame: Frame, path: &mut Vec<&'a str>, whole: &mut Whole, designs: &mut usize) -> Result<(), String> {
        if path.contains(&sha256) {
            return Err(format!("the blueprint {} builds itself", &sha256[..sha256.len().min(12)]));
        }
        *designs += 1;
        if path.len() >= MOST_NESTED || *designs > MOST_DESIGNS {
            return Err(format!("blueprints are nested at most {MOST_NESTED} deep, {MOST_DESIGNS} in all"));
        }
        let design = self.get(sha256).ok_or_else(|| format!("the blueprint {} is missing", &sha256[..sha256.len().min(12)]))?;
        if design.builder != whole.builder {
            return Err(format!("{} is built by someone {} mm tall, and what builds it by someone {} mm", design.name, design.builder, whole.builder));
        }
        path.push(sha256);
        for (what, b) in &design.keep {
            whole.keep.push((what.clone(), frame.block(b)?));
        }
        for step in &design.steps {
            let name = format!("{under}{}", step.id);
            let work = frame.work(&step.work)?;
            if let Work::Build { at, turn, .. } = work {
                let Work::Build { blueprint, .. } = &step.work else { unreachable!("the same step") };
                self.unfold(blueprint, &format!("{name}."), Frame { turn, at }, path, whole, designs)?;
                continue;
            }
            if name.len() > 64 {
                return Err(format!("{name:?} is too long a name for a step"));
            }
            whole.steps.push(Flat { name, says: told(&work), work });
            if whole.steps.len() > MAX_STEPS {
                return Err(format!("it has more than {MAX_STEPS} steps, those of the blueprints it builds counted"));
            }
        }
        for c in &design.checks {
            whole.checks.push(frame.check(c)?);
        }
        path.pop();
        Ok(())
    }

    /// What it takes and does, without a site: a line each step.
    pub fn lines(&self, sha256: &str) -> Result<Vec<String>, String> {
        let design = self.get(sha256).ok_or("no such blueprint")?;
        let whole = self.expand(sha256)?;
        let mut out = vec![design.does.clone(), format!("built by someone {} tall", length(design.builder as f32 / 1000.0))];
        out.extend(whole.keep.iter().map(|(what, b)| format!("keeps  {what}: {:?} to {:?}", b.lo, b.hi)));
        out.extend(whole.steps.iter().map(|s| format!("step   {}: {}", s.name, s.says)));
        out.extend(whole.checks.iter().map(|c| format!("check  {}", c.name)));
        Ok(out)
    }

    /// The steps of the whole, each as it would be written by itself, in the design's own axes.
    pub fn steps(&self, sha256: &str) -> Result<Vec<Step>, String> {
        Ok(self.expand(sha256)?.steps.into_iter().map(|s| Step { id: s.name, work: s.work }).collect())
    }

    /// Every step of the whole as it lies at `site`, and the stroke it makes, if it makes one.
    pub(crate) fn at(&self, sha256: &str, site: Site) -> Result<Vec<(Work, Option<Edit>)>, String> {
        let whole = self.expand(sha256)?.turned(site.turn)?;
        let size = whole.builder as f32 / 1000.0;
        Ok(whole.steps.into_iter().map(|s| { let edit = s.stroke(&site, size); (s.work, edit) }).collect())
    }

    /// About what building it takes, wherever that is: every stroke as if nothing of it were there, and
    /// what is set down as if it weighed nothing.
    pub fn about(&self, sha256: &str) -> Result<Cost, String> {
        let site = Site { origin: [0; 3], turn: 0 };
        let mut sum = Cost::default();
        for (work, edit) in self.at(sha256, site)? {
            let volume = edit.as_ref().map_or(0.0, volume_of);
            let (dug, put, piece) = match &work {
                Work::Dig(_) => (volume, 0.0, None),
                Work::Add { .. } => (0.0, volume, None),
                Work::Place { .. } | Work::Fit { .. } | Work::Take { .. } => (0.0, 0.0, Some(0.0)),
                Work::Survey(_) | Work::Build { .. } => continue,
            };
            sum.ticks += labour(dug, put, piece);
            if let Work::Add { of, .. } = &work {
                let of = material(of)?;
                let (timber, stone) = supplies(&[(of, volume * material_props(of).density_kg_m3)]);
                (sum.timber, sum.stone) = (sum.timber + timber, sum.stone + stone);
            }
        }
        Ok(sum)
    }

    /// The steps of the whole as they would lie at `site`, whether or not they can be done there.
    pub fn laid(&self, sha256: &str, site: Site) -> Result<Vec<Laid>, String> {
        let whole = self.expand(sha256)?.turned(site.turn)?;
        let size = whole.builder as f32 / 1000.0;
        Ok(whole.steps.into_iter().map(|s| {
            let about = |p: Mm| {
                let p = world(site.origin, p);
                [p.map(|c| c - 0.1 * size), p.map(|c| c + 0.1 * size)]
            };
            let (does, bounds) = match &s.work {
                Work::Survey(points) => (Does::Look, points.first().map_or([[0.0; 3]; 2], |p| about(p.at))),
                Work::Place { at, .. } | Work::Build { at, .. } => (Does::Set, about(*at)),
                Work::Fit { within, .. } => (Does::Set, about(*within)),
                Work::Take { at, .. } => (Does::Take, about(*at)),
                Work::Dig(_) | Work::Add { .. } => {
                    let (lo, hi) = s.stroke(&site, size).as_ref().map_or(([0.0; 3], [0.0; 3]), box_of);
                    (if matches!(s.work, Work::Dig(_)) { Does::Dig } else { Does::Put }, [lo, hi])
                }
            };
            Laid { name: s.name, says: s.says, does, bounds }
        }).collect())
    }

    /// The modules it places and fits, each once: where they were found, and their hashes.
    pub fn modules(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self.0.values().flat_map(|d| &d.steps).filter_map(|s| match &s.work {
            Work::Place { module, sha256, .. } | Work::Fit { module, sha256, .. } => Some((module.clone(), sha256.clone())),
            _ => None,
        }).collect();
        out.sort_by(|a, b| a.1.cmp(&b.1));
        out.dedup_by(|a, b| a.1 == b.1);
        out
    }
}

fn told(work: &Work) -> String {
    let stem = |m: &str| crate::compose::namespace_of(m).to_string();
    match work {
        Work::Survey(p) => format!("needs {}", p.iter().map(|p| format!("{} at {:?}", p.is, p.at)).collect::<Vec<_>>().join(", ")),
        Work::Dig(v) => format!("dig out {}", v.told()),
        Work::Add { of, what } => format!("put down {of}, {}", what.told()),
        Work::Place { module, at, .. } => format!("set down {} at {at:?}", stem(module)),
        Work::Fit { module, within, .. } => format!("fit {} to the opening at {within:?}", stem(module)),
        Work::Take { module, at } => format!("take away {} at {at:?}", stem(module)),
        Work::Build { blueprint, .. } => format!("build {}", &blueprint[..12]),
    }
}

impl Step {
    /// What it does, in words.
    pub fn says(&self) -> String {
        told(&self.work)
    }
}

/// Where a blueprint is built: its origin (millimetres in the world), and how many quarters it is
/// turned about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Site {
    pub origin: Mm,
    pub turn: u8,
}

impl Site {
    /// The site whose origin is nearest the world's `at`.
    pub fn at(at: [f32; 3], turn: u8) -> Site {
        Site { origin: at.map(|c| (f64::from(c) * 1000.0).round() as i32), turn: turn % 4 }
    }

    /// The point of a design that is at the world's `p` here.
    pub fn of(&self, p: [f32; 3]) -> Mm {
        let off = [0, 1, 2].map(|a| (f64::from(p[a]) * 1000.0).round() as i32 - self.origin[a]);
        turned(off, (4 - self.turn % 4) % 4)
    }

    /// A place of a design, in metres in its own axes, in the world.
    pub fn to_world(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let [x, z] = match self.turn % 4 {
            0 => [x, z],
            1 => [z, -x],
            2 => [-x, -z],
            _ => [-z, x],
        };
        let o = self.origin.map(|c| c as f32 / 1000.0);
        [o[0] + x, o[1] + y, o[2] + z]
    }

    /// What is not there, by a design's own axes.
    fn told(&self, m: &Missing) -> String {
        format!("{} at {:?}", m.what, self.of(m.at))
    }
}

/// A step worked out for a site as it is.
struct Resolved {
    action: Option<Action>,
    /// Of the module it places.
    sha256: Option<String>,
    probes: Vec<Probe>,
    says: String,
    bounds: [[f32; 3]; 2],
    cost: Cost,
    /// Kilograms it needs of each material, and of what comes ready made.
    needs: Vec<(Material, f32)>,
    piece: Option<(String, f32)>,
}

impl Resolved {
    fn pinned(&self) -> Result<Pinned, String> {
        match &self.action {
            Some(a) => Pinned::resolved(a, self.sha256.as_deref()).map_err(|e| format!("{e:#}")),
            None => Ok(Pinned::Survey { probes: self.probes.clone() }),
        }
    }
}

/// Labour by the ground moved and the weight set down, in ticks: a cubic metre dug in a second, put
/// down in two; a piece, a second and a half and more the heavier it is.
fn labour(dug: f32, put: f32, piece_kg: Option<f32>) -> u32 {
    let ticks = 60.0 * dug + 120.0 * put + piece_kg.map_or(0.0, |kg| 90.0 + kg / 25.0);
    (ticks.ceil() as u32).max(1)
}

/// Supplies of `kg` of `of`: a unit of stone is half a tonne, of timber 75 kg, begun ones counted
/// whole. Earth is what is dug.
fn supplies(kg: &[(Material, f32)]) -> (u32, u32) {
    let units = |wanted: &dyn Fn(Material) -> bool, each: f32| {
        let kg: f32 = kg.iter().filter(|(m, _)| wanted(*m)).map(|(_, k)| *k).sum();
        (kg / each).ceil() as u32
    };
    (units(&|m| m == Material::Wood, TIMBER_KG), units(&|m| m == Material::Stone, STONE_KG))
}

fn words(e: wasmtime::Error) -> String {
    format!("{e:#}")
}

/// Works `step` out at `site` as `world` is now: what is asked of the world for it, by a builder
/// `size` tall, and what that takes. `tool`: what to dig with, if it digs what is there; whatever is
/// there, if the ground is `dug` already.
fn resolve(world_: &mut World, root: &Path, step: &Flat, site: &Site, size: f32, tool: Option<Tool>, dug: bool) -> Result<Resolved, String> {
    let at = |p: Mm| world(site.origin, p);
    let blank = Resolved { action: None, sha256: None, probes: Vec::new(), says: step.says.clone(), bounds: [[0.0; 3]; 2], cost: Cost::default(), needs: Vec::new(), piece: None };
    let element = |world_: &mut World, module: &str, sha256: &str| -> Result<(String, std::sync::Arc<CompiledElement>), String> {
        let read = exact_bytes(module, locate(module, root), root, Some(sha256), ModuleCheck::Strict).map_err(words)?;
        let path = relative_to_root(&read.path.to_string_lossy(), root);
        let el = world_.catalog.get_or_load(&path).map_err(words)?;
        Ok((path, el))
    };
    match &step.work {
        Work::Survey(points) => {
            let seen = world_.survey_points(&points.iter().map(|p| at(p.at)).collect::<Vec<_>>(), size).map_err(words)?;
            let mut probes = Vec::new();
            for (p, s) in points.iter().zip(&seen) {
                let has = (s.distance < 0.0).then_some(s.material);
                let so = match p.is.as_str() {
                    "open" => s.distance > 0.0,
                    "solid" => has.is_some_and(Material::is_solid),
                    name => has.is_some_and(|m| m.name() == name),
                };
                if !so {
                    return Err(format!("the site has {} at {:?}, where it needs {}", has.map_or("nothing", |m| m.name()), site.of(at(p.at)), p.is));
                }
                probes.push(Probe { offset: p.at, material: has });
            }
            let (lo, hi) = points.iter().fold(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]), |(lo, hi), p| {
                let p = at(p.at);
                ([0, 1, 2].map(|a| lo[a].least(p[a])), [0, 1, 2].map(|a| hi[a].most(p[a])))
            });
            Ok(Resolved { probes, bounds: [lo, hi], ..blank })
        }
        Work::Dig(v) => {
            let edit = v.edit(Op::Carve, None, site.origin, size);
            let tool = if dug { tool.unwrap_or(Tool::Shovel) } else { tool_for(world_, &edit, size, tool)? };
            let (lo, hi) = edit.influence_bounds();
            Ok(Resolved { action: Some(stroke(edit, tool)), bounds: [lo, hi], cost: Cost { ticks: labour(volume_of(&edit), 0.0, None), ..Cost::default() }, ..blank })
        }
        Work::Add { of, what } => {
            let of = material(of)?;
            let edit = what.edit(Op::Add, Some(of), site.origin, size);
            let tool = [Tool::Shovel, Tool::Pickaxe, Tool::Saw].into_iter().find(|t| t.can_add(of).is_ok()).unwrap_or(Tool::All);
            let (lo, hi) = edit.influence_bounds();
            let needs = vec![(of, volume_of(&edit) * material_props(of).density_kg_m3)];
            let (timber, stone) = supplies(&needs);
            Ok(Resolved { action: Some(stroke(edit, tool)), bounds: [lo, hi], cost: Cost { ticks: labour(0.0, volume_of(&edit), None), timber, stone }, needs, ..blank })
        }
        Work::Place { module, sha256, at: p, turn, rot, scale, seed, params } => {
            let (path, el) = element(world_, module, sha256)?;
            let yaw = if rot.is_some() { 0.0 } else { turn.rem_euclid(360.0).to_radians() };
            let action = Action::Place { module: path, pos: at(*p), yaw, rot: *rot, scale: *scale, fitted: false, opening: None, seed: Some(*seed), params: params.clone() };
            Ok(piece(blank, &el, action, sha256, at(*p), rot.unwrap_or_else(|| euler_quat(yaw, 0.0, 0.0)), *scale))
        }
        Work::Fit { module, sha256, from, within, seed } => {
            let (path, el) = element(world_, module, sha256)?;
            let (from, middle) = (at(*from), at(*within));
            let within = site.of(middle);
            // Measured as if one that fills it already, somewhere on the way in, were not there.
            let way = [0, 1, 2].map(|k| middle[k] - from[k]);
            let on_it = |(lo, hi): ([f32; 3], [f32; 3])| ray_aabb(from, way, lo.map(|c| c - 0.5 * size), hi.map(|c| c + 0.5 * size), 1.0).is_some();
            let fills = world_.placed.iter().filter(|p| world_.catalog.sha256_of(&p.module) == Some(sha256.as_str())).map(|p| p.id);
            let there: Vec<u32> = fills.filter(|id| world_.world_box(*id).is_some_and(on_it)).collect();
            let (site, fitted) = world_.without(&there, |region, scene| {
                let site = opening_at(&mut Combined { region: &mut *region, world: scene }, from, middle, size)?;
                if site.cavity.is_none() {
                    return Err(format!("there is no opening to fit {} to at {within:?}: {}", el.name, site.summary()));
                }
                let fitted = fit_to_site(region, scene, &site, &el, *seed).map_err(words)?.map_err(|why| format!("{} does not fit the opening at {within:?}: {why}", el.name))?;
                Ok((site, fitted))
            })?;
            let opening = Opening { target: site.target, normal: site.normal, size: site.size };
            let tf = fitted.tf;
            let action = Action::Place { module: path, pos: tf.pos, yaw: 0.0, rot: Some(tf.rot), scale: tf.scale, fitted: true, opening: Some(opening), seed: Some(*seed), params: fitted.params };
            Ok(piece(blank, &el, action, sha256, tf.pos, tf.rot, tf.scale))
        }
        Work::Take { module, at: p } => {
            let there = at(*p);
            let near = NEAR * size;
            let holds = |(lo, hi): ([f32; 3], [f32; 3])| (0..3).all(|k| there[k] >= lo[k] - near && there[k] <= hi[k] + near);
            let plain = |name: &str| name.to_lowercase().replace([' ', '_'], "-");
            let of = plain(&crate::compose::namespace_of(module));
            // The one whose middle is nearest, where two of a kind stand side by side.
            let far = |(lo, hi): ([f32; 3], [f32; 3])| (0..3).map(|k| 0.5 * (lo[k] + hi[k]) - there[k]).map(|d| d * d).sum::<f32>();
            let found = world_.placed.iter().filter(|pl| plain(&crate::compose::namespace_of(&pl.module)) == of || plain(&world_.element_name(pl.id)) == of)
                .filter_map(|pl| Some((pl.id, world_.world_box(pl.id).filter(|b| holds(*b))?)))
                .min_by(|a, b| far(a.1).total_cmp(&far(b.1)));
            // Nothing of the kind there, there is nothing to take: it is done.
            let Some((id, (lo, hi))) = found else {
                return Ok(Resolved { action: Some(Action::Remove { id: NO_ONE }), bounds: [there, there], ..blank });
            };
            let pl = world_.find(id).cloned().ok_or("it is gone")?;
            let el = world_.catalog.get_or_load(&pl.module).map_err(words)?;
            let kg: f32 = crate::cut::mass_by_material(&el.preview_scene, pl.scale).iter().map(|(_, k)| *k).sum();
            Ok(Resolved { action: Some(Action::Remove { id }), sha256: Some(el.sha256.clone()), bounds: [lo, hi], cost: Cost { ticks: labour(0.0, 0.0, Some(kg)), ..Cost::default() }, ..blank })
        }
        Work::Build { .. } => Err("a blueprint within another is counted out before it is worked out".into()),
    }
}

fn stroke(edit: Edit, tool: Tool) -> Action {
    Action::Sculpt { edit, hit: edit.center, tool, target: SculptTarget::Terrain { aimed: None } }
}

/// The opening whose open middle is at `middle`, measured from `from`: its side wall is looked for
/// across the way one looks in, along the nearer of the world's axes.
fn opening_at(area: &mut dyn crate::Region, from: [f32; 3], middle: [f32; 3], size: f32) -> Result<SiteContext, String> {
    let [dx, dz] = [middle[0] - from[0], middle[2] - from[2]];
    let across = if dz.abs() >= dx.abs() { [-dz.signum(), 0.0, 0.0] } else { [0.0, 0.0, dx.signum()] };
    let hit = body::look(area, middle.map(f64::from), across, size, 8.0).map_err(words)?.ok_or("there is no wall beside it to measure an opening by")?;
    let normal = surface_normal(area, hit, size).map_err(words)?;
    SiteContext::measure(area, &SiteProbe { target: hit.map(|v| v as f32), normal, from: Some(from), size }).map_err(words)
}

/// `el` set down by `action`, at a pose: how much of it there is, and what that takes.
fn piece(blank: Resolved, el: &CompiledElement, action: Action, sha256: &str, pos: [f32; 3], rot: [f32; 4], scale: f32) -> Resolved {
    let kg = crate::cut::mass_by_material(&el.preview_scene, scale);
    let all: f32 = kg.iter().map(|(_, k)| *k).sum();
    let (timber, stone) = supplies(&kg);
    let physics = crate::cut::ObjectPhysics::compute(&el.preview_scene, scale);
    let mut bounds = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
    for k in 0..8 {
        let c = [0, 1, 2].map(|a| scale * if (k >> a) & 1 == 0 { physics.local_lo[a] } else { physics.local_hi[a] });
        let r = quat_rotate(rot, c);
        for a in 0..3 {
            bounds[0][a] = bounds[0][a].least(pos[a] + r[a]);
            bounds[1][a] = bounds[1][a].most(pos[a] + r[a]);
        }
    }
    Resolved { action: Some(action), sha256: Some(sha256.to_string()), bounds, cost: Cost { ticks: labour(0.0, 0.0, Some(all)), timber, stone }, piece: Some((el.name.clone(), all)), ..blank }
}

/// Cubic metres of a stroke's shape.
fn volume_of(edit: &Edit) -> f32 {
    match edit.shape {
        Shape::Sphere { radius } => 4.0 / 3.0 * std::f32::consts::PI * radius * radius * radius,
        Shape::Box { half, .. } => 8.0 * half[0] * half[1] * half[2],
        Shape::Cylinder { radius, half_height, .. } => 2.0 * std::f32::consts::PI * radius * radius * half_height,
    }
}

/// What of a stroke's box is solid now, and of what: shares of its shape.
fn ground_in(world: &mut World, edit: &Edit, size: f32) -> Result<Vec<(Material, f32)>, String> {
    let half = edit.shape.half_extents();
    let mut points = Vec::new();
    const N: usize = 9;
    for k in 0..N * N * N {
        let u = [k % N, (k / N) % N, k / (N * N)].map(|i| (2.0 * i as f32 + 1.0) / N as f32 - 1.0);
        let p = [0, 1, 2].map(|a| edit.center[a] + u[a] * half[a]);
        if edit.distance(p) < 0.0 {
            points.push(p);
        }
    }
    let seen = world.survey_points(&points, size).map_err(words)?;
    let mut out: Vec<(Material, f32)> = Vec::new();
    for s in seen.iter().filter(|s| s.distance < 0.0) {
        match out.iter_mut().find(|(m, _)| *m == s.material) {
            Some((_, n)) => *n += 1.0,
            None => out.push((s.material, 1.0)),
        }
    }
    out.iter_mut().for_each(|(_, n)| *n /= points.len().max(1) as f32);
    Ok(out)
}

/// The tool that digs all there is where `edit` digs: the one `agreed` on, else a shovel, else a
/// pickaxe, else a saw, else, in the workshop, any.
fn tool_for(world: &mut World, edit: &Edit, size: f32, agreed: Option<Tool>) -> Result<Tool, String> {
    let there = ground_in(world, edit, size)?;
    let digs = |t: &Tool| there.iter().all(|(m, _)| t.can_carve(*m).is_ok());
    match agreed.into_iter().chain([Tool::Shovel, Tool::Pickaxe, Tool::Saw]).find(digs) {
        Some(tool) => Ok(tool),
        None if world.mode == WorldMode::Workshop => Ok(Tool::All),
        None => Err(format!("no one tool digs through {}: dig each in a step of its own", there.iter().map(|(m, _)| m.name()).collect::<Vec<_>>().join(" and "))),
    }
}

/// A step as it was estimated.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub name: String,
    /// What it does, in words.
    pub says: String,
    /// The box it reaches in, in the world.
    pub bounds: [[f32; 3]; 2],
    /// What is asked of the world for it. `None`: it only looks.
    pub action: Option<Action>,
    pub cost: Cost,
    /// Whether it was there already.
    pub there: bool,
    /// Whether the project has done it.
    pub done: bool,
}

/// What building a design at a site would come to, tried on a copy of the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    /// Every operation pinned, no step approved to be done without its owner yet.
    pub plan: Plan,
    pub steps: Vec<Planned>,
    /// Kilograms of ground put down and dug up, by what it is of.
    pub needs: Vec<(Material, f32)>,
    pub yields: Vec<(Material, f32)>,
    /// What comes ready made: each piece, and what it weighs.
    pub pieces: Vec<(String, f32)>,
    /// Why it cannot be built as it is, in the order it was found out. Empty: it can.
    pub trouble: Vec<String>,
    /// What can be built, and will not look as it was meant to.
    pub notes: Vec<String>,
    /// The checks it keeps when it is done, and those it does not (what is wrong is in `trouble`).
    pub kept: Vec<String>,
    pub unkept: Vec<String>,
}

impl Cost {
    /// In words: the time it takes, and what it uses up.
    pub fn told(&self) -> String {
        format!("{:.1} s of work{}{}", self.ticks as f32 / 60.0, units(self.timber, "timber"), units(self.stone, "stone"))
    }
}

impl Estimate {
    /// The whole work: labour and supplies.
    pub fn total(&self) -> Cost {
        self.steps.iter().fold(Cost::default(), |t, s| Cost { ticks: t.ticks + s.cost.ticks, timber: t.timber + s.cost.timber, stone: t.stone + s.cost.stone })
    }

    /// The plan with the steps `delegated` says yes to approved to be done without their owner. What
    /// is done already stays as it was approved.
    pub fn approved(&self, delegated: impl Fn(&str) -> bool) -> Plan {
        let mut plan = self.plan.clone();
        for (step, _) in plan.steps.iter_mut().zip(&self.steps).filter(|(_, planned)| !planned.done) {
            step.delegated = delegated(&step.name);
        }
        plan
    }

    pub fn lines(&self) -> Vec<String> {
        let kg = |of: &[(Material, f32)]| of.iter().map(|(m, kg)| format!("{} of {}", crate::cut::format_mass(*kg), m.name())).collect::<Vec<_>>().join(", ");
        let mut out: Vec<String> = self.steps.iter().map(|s| {
            let state = if s.done { "done  " } else if s.there { "there " } else { "to do " };
            let cost = if s.cost == Cost::default() { String::new() } else { format!("  ({})", s.cost.told()) };
            format!("{state} {}: {}{cost}", s.name, s.says)
        }).collect();
        let t = self.total();
        out.push(format!("in all {}", t.told()));
        for (what, of) in [("puts down", &self.needs), ("digs up", &self.yields)] {
            if !of.is_empty() {
                out.push(format!("{what} about {}", kg(of)));
            }
        }
        let mut pieces: Vec<(usize, &(String, f32))> = Vec::new();
        for piece in &self.pieces {
            match pieces.iter_mut().find(|(_, p)| *p == piece) {
                Some((many, _)) => *many += 1,
                None => pieces.push((1, piece)),
            }
        }
        if !pieces.is_empty() {
            let told = |(many, (name, kg)): &(usize, &(String, f32))| match many {
                1 => format!("{name} ({})", crate::cut::format_mass(*kg)),
                n => format!("{n} times {name} ({} each)", crate::cut::format_mass(*kg)),
            };
            out.push(format!("sets down {}", pieces.iter().map(told).collect::<Vec<_>>().join(", ")));
        }
        out.extend(self.kept.iter().map(|k| format!("kept   {k}")));
        out.extend(self.notes.iter().map(|n| format!("note   {n}")));
        out.extend(self.trouble.iter().map(|t| format!("CANNOT {t}")));
        out
    }
}

/// What is said of a step that puts down what is ground there already, with nothing of it to be seen.
fn of_ground(step: &str, of: Material) -> String {
    format!("the step {step:?}: it would lie wholly underground, in {} that is there already: nothing of it is seen", of.name())
}

/// What is said of a step that takes away what is not there.
fn nothing_to_take(step: &str) -> String {
    format!("the step {step:?}: nothing of that kind stands there, so nothing is taken away")
}

fn units(n: u32, of: &str) -> String {
    if n == 0 { String::new() } else { format!(", {n} {of}") }
}

/// Whose building it is, and where they stand.
pub struct Builder<'a> {
    pub root: &'a Path,
    pub who: &'a str,
    pub body: &'a Body,
}

/// What building the blueprint `design` at `site` would come to, or, with `project`, what is left of
/// that project now (its design and site are its own): tried on a copy of `save`. `look` is shown the
/// copy once everything is built. `Err`: it could not even be tried.
pub fn estimate(save: WorldSave, by: &Builder<'_>, designs: &Designs, design: &str, site: Site, project: Option<u32>, look: &mut dyn FnMut(&mut World)) -> Result<Estimate, String> {
    let (root, who) = (by.root, by.who);
    let (mut world, _) = World::open(save, None, root, Limits::default(), ModuleCheck::Strict, by.body.size).map_err(|e| format!("the copy could not be opened: {e:#}"))?;
    let prior = match project {
        Some(id) => Some(world.project(id).cloned().ok_or_else(|| format!("there is no project {id} here"))?),
        None => None,
    };
    let (design, site) = prior.as_ref().map_or((design.to_string(), site), |p| (p.plan.blueprint.clone(), Site { origin: p.plan.origin, turn: p.plan.turn }));
    let mut whole = designs.expand(&design)?.turned(site.turn)?;
    if let Some(p) = &prior {
        whole = whole.in_order_of(&p.plan)?;
    }
    let size = whole.builder as f32 / 1000.0;
    let done = prior.as_ref().map_or(0, |p| p.completed());
    let mut body = by.body.clone();
    let mut out = Estimate {
        plan: Plan {
            id: prior.as_ref().map_or_else(|| world.next_project_id(), |p| p.plan.id),
            blueprint: design, origin: site.origin, turn: site.turn, size_mm: whole.builder, timber: 0, stone: 0, steps: Vec::new(),
        },
        steps: Vec::new(), needs: Vec::new(), yields: Vec::new(), pieces: Vec::new(), trouble: Vec::new(), notes: Vec::new(), kept: Vec::new(), unkept: Vec::new(),
    };
    if body.size != size {
        out.trouble.push(format!("it is built by someone {} tall, and you are {}", length(size), length(body.size)));
        body = Body { size, ..body };
    }
    let start = world.state();
    let gather = |of: &mut Vec<(Material, f32)>, m: Material, kg: f32| match of.iter_mut().find(|(o, _)| *o == m) {
        Some((_, sum)) => *sum += kg,
        None => of.push((m, kg)),
    };
    // Each step by itself, as the player's own action, on the site the ones before it left.
    for (i, step) in whole.steps.iter().enumerate() {
        let of = |why: String| format!("the step {:?}: {why}", step.name);
        if let Some(old) = prior.as_ref().and_then(|p| p.plan.steps.get(i)).filter(|_| i < done) {
            out.steps.push(Planned { name: step.name.clone(), says: step.says.clone(), bounds: [[0.0; 3]; 2], action: None, cost: old.cost, there: false, done: true });
            out.plan.steps.push(old.clone());
            continue;
        }
        let after: Vec<Edit> = whole.steps[i + 1..].iter().filter_map(|s| s.stroke(&site, size)).collect();
        let mut there = step.stroke(&site, size).is_some_and(|edit| world.found(who, size, &stroke(edit, Tool::All), None, &after).is_ok());
        let mut r = match resolve(&mut world, root, step, &site, size, None, there) {
            Ok(r) => r,
            Err(why) => {
                out.trouble.push(of(why));
                break;
            }
        };
        if let Some(action) = r.action.clone() {
            there = there || world.found(who, size, &action, r.sha256.as_deref(), &after).is_ok();
            if there {
                r.cost = Cost::default();
                if matches!(action, Action::Remove { .. }) {
                    out.notes.push(nothing_to_take(&step.name));
                }
                if let Some(edit) = step.stroke(&site, size)
                    && let Some(of) = world.buried(size, &edit, &after).map_err(|m| m.to_string())?
                {
                    out.notes.push(of_ground(&step.name, of));
                }
            } else {
                let mut hidden = false;
                match &action {
                    Action::Sculpt { edit, .. } if edit.op == Op::Carve => {
                        let volume = volume_of(edit);
                        for (m, share) in ground_in(&mut world, edit, size)? {
                            gather(&mut out.yields, m, share * volume * material_props(m).density_kg_m3);
                        }
                        if let Some(p) = world.skin_left(size, edit, &after).map_err(|m| m.to_string())? {
                            out.notes.push(of(format!("it stops at {:?}, level with the open beyond, and leaves a skin there: dig through that side", site.of(p))));
                        }
                    }
                    Action::Sculpt { edit, .. } => {
                        if let Err(m) = world.will_show(size, edit) {
                            out.trouble.push(of(site.told(&m)));
                            hidden = true;
                        }
                    }
                    _ => {}
                }
                // As a step of a design it is asked for no room, where it is built (`World::room_for_new`): nor here.
                let mut built = action.clone();
                if let Action::Place { fitted, .. } = &mut built {
                    *fitted = true;
                }
                match world.apply_settled(Actor { id: who, body: &mut body }, built) {
                    Outcome::Done(s) if !s.fell.is_empty() => {
                        let what: Vec<String> = s.fell.iter().map(|id| world.element_name(*id)).collect();
                        out.trouble.push(of(format!("{} would fall", what.join(" and "))));
                    }
                    // Done, it is there: nothing let it down, the ground did not keep it from showing,
                    // and no tool stopped short.
                    Outcome::Done(_) if hidden => {}
                    Outcome::Done(s) => {
                        if let Err(m) = world.found(who, size, &action, r.sha256.as_deref(), &[]) {
                            let short = s.said.filter(|s| !s.is_empty() && matches!(action, Action::Sculpt { .. })).map_or_else(String::new, |s| format!(" ({s})"));
                            out.trouble.push(of(format!("once it is done, {}{short}", site.told(&m))));
                        }
                    }
                    other => {
                        out.trouble.push(of(other.said().unwrap_or("it would change nothing").to_string()));
                        break;
                    }
                }
                r.needs.iter().for_each(|&(m, kg)| gather(&mut out.needs, m, kg));
                out.pieces.extend(r.piece.clone());
            }
        }
        out.plan.steps.push(Approved { name: step.name.clone(), delegated: false, cost: r.cost, work: r.pinned().map_err(of)? });
        out.steps.push(Planned { name: step.name.clone(), says: r.says, bounds: r.bounds, action: r.action, cost: r.cost, there, done: false });
    }
    let total = out.total();
    (out.plan.timber, out.plan.stone) = match &prior {
        // What was put into it is still in it.
        Some(p) => (p.plan.timber.max(total.timber), p.plan.stone.max(total.stone)),
        None => (total.timber, total.stone),
    };
    if total.ticks > MAX_TICKS || total.timber + total.stone > MAX_UNITS {
        out.trouble.push(format!("it takes {} ticks of work and {} units of timber and stone, and one project is given at most {MAX_TICKS} and {MAX_UNITS}", total.ticks, total.timber + total.stone));
    }
    if !out.trouble.is_empty() {
        return Ok(out);
    }
    // Then as the project will do it: what one step leaves must still be what another surveyed.
    world.restore(&start).map_err(words)?;
    let plan = std::sync::Arc::new(out.approved(|_| true));
    // What it takes is to be had, for the trial.
    let pack = world.inventory(who);
    for (m, units, each) in [(Material::Wood, plan.timber, TIMBER_KG), (Material::Stone, plan.stone, STONE_KG)] {
        world.stock(who, m, (units as f32 * each - pack.get(m)).most(0.0));
    }
    if world.counts_material() {
        // It is begun with what of that there is, and the rest is brought as it is needed.
        let had = |now: u32, before: u32, m: Material, each: f32| now.min(before + (pack.get(m) / each) as u32).max(before);
        let before = prior.as_ref().map_or((0, 0), |p| (p.plan.timber, p.plan.stone));
        out.plan.timber = had(out.plan.timber, before.0, Material::Wood, TIMBER_KG);
        out.plan.stone = had(out.plan.stone, before.1, Material::Stone, STONE_KG);
    }
    let begin = if prior.is_some() { Action::ReviseProject { plan } } else { Action::StartProject { plan } };
    let mut asked = vec![(None, begin)];
    asked.extend(out.steps.iter().filter(|s| !s.done).map(|s| {
        let step = Action::BuildStep { project: out.plan.id, step: s.name.clone(), delegated: true, found: s.there };
        (Some(s.name.clone()), step)
    }));
    for (name, action) in asked {
        match world.apply_settled(Actor { id: who, body: &mut body }, action) {
            Outcome::Done(_) => {}
            // A project whose plan is as it was needs no changing.
            Outcome::Unchanged(_) if name.is_none() => {}
            other => {
                let why = other.said().unwrap_or("refused").to_string();
                out.trouble.push(name.map_or_else(|| why.clone(), |n| format!("the step {n:?}: {why}")));
                return Ok(out);
            }
        }
    }
    // Check components on the copy, after all fits and refits. Include work
    // found on site, which may have a slightly different pose.
    if let Some(p) = world.project(out.plan.id) {
        for (step, id) in p.components() {
            if let Err(why) = whole.check_piece(&world, site, id) {
                out.trouble.push(format!("the step {step:?}: {why}"));
            }
        }
    }
    // Each check finds the work as it was finished: no door the one before left open.
    let finished = world.state();
    for check in &whole.checks {
        world.restore(&finished).map_err(words)?;
        match keeps(&mut world, who, check, &site, size) {
            Ok(()) => out.kept.push(check.name.clone()),
            Err(why) => {
                out.trouble.push(format!("{}: {why}", check.name));
                out.unkept.push(check.name.clone());
            }
        }
    }
    world.restore(&finished).map_err(words)?;
    // It is lit as it is finished, and that is how it is shown. Left to itself it may not stay so.
    let set: Vec<(String, u32)> = world.project(out.plan.id).into_iter().flat_map(|p| p.components()).map(|(step, id)| (step.to_string(), id)).collect();
    let ids: Vec<u32> = set.iter().map(|(_, id)| *id).collect();
    for (id, after) in world.going_out(Actor { id: who, body: &mut body }, &ids, WATCHED) {
        let step = set.iter().find(|(_, of)| *of == id).map_or("?", |(step, _)| step);
        out.notes.push(format!("the step {step:?}: its light goes out by itself after {after} s"));
    }
    world.restore(&finished).map_err(words)?;
    look(&mut world);
    Ok(out)
}

/// `design` without the steps `out`, as `tried` finds it: it as it is then (its hash, and it with every
/// design in it), and what it comes to. A check that is kept with those steps and not without them is
/// left out with them, and that is told; one that is not kept either way still speaks against it.
fn lessened<T>(
    designs: &Designs, design: &str, out: &[String], comes: fn(&mut T) -> &mut Estimate, tried: &mut dyn FnMut(&Designs, &str) -> Result<T, String>,
) -> Result<(String, Designs, T), String> {
    if out.is_empty() {
        return Ok((design.to_string(), designs.clone(), tried(designs, design)?));
    }
    let without = |unkept: &[String], tried: &mut dyn FnMut(&Designs, &str) -> Result<T, String>| -> Result<(String, Designs, T), String> {
        let (sha256, left) = designs.without(design, out, unkept)?;
        let is = tried(&left, &sha256)?;
        Ok((sha256, left, is))
    };
    let mut first = without(&[], tried)?;
    let e = comes(&mut first.2);
    let unkept = e.unkept.clone();
    if unkept.is_empty() || unkept.len() < e.trouble.len() {
        return Ok(first);
    }
    let mut with = tried(designs, design)?;
    let lost: Vec<String> = unkept.into_iter().filter(|c| comes(&mut with).kept.contains(c)).collect();
    if lost.is_empty() {
        return Ok(first);
    }
    let mut left = without(&lost, tried)?;
    comes(&mut left.2).notes.extend(lost.iter().map(|c| format!("without {} it is not held to this any more: {c}", out.join(", "))));
    Ok(left)
}

/// `design` without the steps `out`, tried at `site`.
pub fn estimate_without(save: WorldSave, by: &Builder<'_>, designs: &Designs, design: &str, out: &[String], site: Site, look: &mut dyn FnMut(&mut World)) -> Result<(String, Designs, Estimate), String> {
    lessened(designs, design, out, |e| e, &mut |of, sha256| estimate(save.clone(), by, of, sha256, site, None, look))
}

#[allow(clippy::too_many_arguments)]
/// What the project `id` built, by what is in `was`, made into what `design` without the steps `out` is.
pub fn change_without(save: WorldSave, by: &Builder<'_>, was: &Designs, now: &Designs, design: &str, out: &[String], id: u32, look: &mut dyn FnMut(&mut World)) -> Result<(String, Designs, Changed), String> {
    lessened(now, design, out, |c: &mut Changed| &mut c.estimate, &mut |of, sha256| change(save.clone(), by, was, of, sha256, id, look))
}

/// What it takes to make what a project built into what another design is.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    /// The steps of it that are taken down, in order; what they had cost; and those that only looked.
    pub down: Vec<String>,
    pub back: Cost,
    looked: Vec<String>,
    /// What of them stays all the same, in words: it was there before, or was made by hand.
    pub stays: Option<String>,
    /// The other design on what is left, in which all of that is there already.
    pub estimate: Estimate,
    /// What the project goes on by: what is left of it first, and then what is new.
    pub plan: Plan,
    left: usize,
}

impl Changed {
    /// What is taken down, and what comes back of what it had cost, in a line; if anything is.
    pub fn down_told(&self) -> Option<String> {
        let down: Vec<&str> = self.down.iter().filter(|n| !self.looked.contains(n)).map(String::as_str).collect();
        (!down.is_empty()).then(|| format!("taken down first: {} ({} given back)", down.join(", "), self.back.told()))
    }

    /// What is asked of the world for it. What is new is done without its owner where `delegated` says.
    pub fn asked(&self, delegated: impl Fn(&str) -> bool) -> Action {
        let mut plan = self.plan.clone();
        plan.steps[self.left..].iter_mut().for_each(|s| s.delegated = delegated(&s.name));
        Action::TakeDown { project: plan.id, steps: self.down.clone(), then: Then::Into(plan.into()) }
    }

    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.down_told().into_iter().chain(self.stays.clone()).collect();
        out.extend(self.estimate.lines());
        out
    }
}

/// Which of `was` and `now` are the same step, in the same order: the most that can be.
fn alike_in(was: &[Flat], now: &[Flat]) -> Vec<(usize, usize)> {
    let (n, m) = (was.len(), now.len());
    let mut most = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            most[i][j] = if was[i].work == now[j].work { 1 + most[i + 1][j + 1] } else { most[i + 1][j].max(most[i][j + 1]) };
        }
    }
    let (mut out, mut i, mut j) = (Vec::new(), 0, 0);
    while i < n && j < m {
        if was[i].work == now[j].work {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if most[i + 1][j] >= most[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// What it would take to make what the project `id` built, finished or not, into what `design` is, at the
/// same site: which of its steps are taken down again, those that are not in the new design and what was
/// done over them, and what is then built. Tried on a copy of `save`, as `estimate` does. `was` holds the
/// design it was built by.
pub fn change(save: WorldSave, by: &Builder<'_>, was: &Designs, now: &Designs, design: &str, id: u32, look: &mut dyn FnMut(&mut World)) -> Result<Changed, String> {
    let open = || World::open(save.clone(), None, by.root, Limits::default(), ModuleCheck::Strict, by.body.size).map(|(w, _)| w).map_err(|e| format!("the copy could not be opened: {e:#}"));
    let world = open()?;
    let p = world.project(id).cloned().ok_or_else(|| format!("there is no project {id} here"))?;
    let site = Site { origin: p.plan.origin, turn: p.plan.turn };
    let (old, new) = (was.expand(&p.plan.blueprint)?.turned(site.turn)?.in_order_of(&p.plan)?, now.expand(design)?.turned(site.turn)?);
    if old.builder != new.builder {
        return Err(format!("it was built by someone {} mm tall, and the other design is for someone {} mm", old.builder, new.builder));
    }
    let done = p.completed();
    let same = alike_in(&old.steps[..done], &new.steps);
    let laid = now.laid(design, site)?;
    let mut gone: BTreeSet<usize> = (0..done).filter(|i| !same.iter().any(|(k, _)| k == i)).collect();
    loop {
        // What is new goes in before the next that is there: what was done after that, where it reaches,
        // was done without it.
        let stays = |j: usize| same.iter().any(|(i, k)| *k == j && !gone.contains(i));
        let also: Vec<(usize, Box3)> = laid.iter().enumerate().filter(|(j, l)| l.does != Does::Look && !stays(*j)).map(|(j, l)| {
            let before = same.iter().find(|(_, k)| *k > j).map_or(done, |(i, _)| *i);
            (before, (l.bounds[0], l.bounds[1]))
        }).collect();
        gone = world.resting_on(id, &gone, &also);
        let steps: Vec<&Approved> = gone.iter().map(|&i| &p.plan.steps[i]).collect();
        let down: Vec<String> = steps.iter().map(|s| s.name.clone()).collect();
        let (mut copy, mut body, mut notes) = (open()?, by.body.clone(), Vec::new());
        let stay = match copy.apply_settled(Actor { id: by.who, body: &mut body }, Action::TakeDown { project: id, steps: down.clone(), then: Then::Over }) {
            Outcome::Done(s) => {
                if !s.fell.is_empty() {
                    notes.push(format!("{} would fall as it is taken down", s.fell.iter().map(|&f| copy.element_name(f)).collect::<Vec<_>>().join(" and ")));
                }
                s.said.as_ref().and_then(|s| s.split_once("; ")).map(|(_, stays)| stays.to_string())
            }
            other => return Err(other.said().unwrap_or("it cannot be taken down").to_string()),
        };
        let mut estimate = estimate(copy.to_save(), by, now, design, site, None, look)?;
        // What was changed since by hand is built again, with what was done over it.
        let left: Vec<(usize, usize)> = same.iter().filter(|(i, _)| !gone.contains(i)).copied().collect();
        let spoilt: Vec<usize> = left.iter().filter(|(_, j)| estimate.steps.get(*j).is_some_and(|s| !s.there && s.action.is_some())).map(|(i, _)| *i).collect();
        if !spoilt.is_empty() {
            gone.extend(spoilt);
            continue;
        }
        let kept = left.iter().map(|&(i, j)| Approved { name: new.steps[j].name.clone(), ..p.plan.steps[i].clone() });
        let rest = estimate.plan.steps.iter().enumerate().filter(|(j, _)| !left.iter().any(|(_, k)| k == j)).map(|(_, s)| s.clone());
        let steps_now: Vec<Approved> = kept.chain(rest).collect();
        let sum = |of: &mut dyn Iterator<Item = &Approved>| of.fold(Cost::default(), |t, s| Cost { ticks: t.ticks + s.cost.ticks, timber: t.timber + s.cost.timber, stone: t.stone + s.cost.stone });
        let (all, back) = (sum(&mut steps_now.iter()), sum(&mut steps.iter().copied()));
        if all.ticks > MAX_TICKS || all.timber + all.stone > MAX_UNITS {
            estimate.trouble.push(format!("with what is there already it takes {} ticks of work and {} units of timber and stone, and one project is given at most {MAX_TICKS} and {MAX_UNITS}", all.ticks, all.timber + all.stone));
        }
        // What the project took away is gone because it did.
        let taken: Vec<String> = left.iter().map(|&(_, j)| nothing_to_take(&new.steps[j].name)).collect();
        estimate.notes.retain(|n| !taken.contains(n));
        estimate.notes.splice(0..0, notes);
        let looked = steps.iter().filter(|s| s.work.action().is_none()).map(|s| s.name.clone()).collect();
        let plan = Plan { id, blueprint: design.into(), timber: all.timber, stone: all.stone, steps: steps_now, ..estimate.plan.clone() };
        return Ok(Changed { down, back, looked, stays: stay, estimate, plan, left: left.len() });
    }
}

/// Whether the finished work is as `check` says.
fn keeps(world_: &mut World, who: &str, check: &Check, site: &Site, size: f32) -> Result<(), String> {
    let at = |p: Mm| world(site.origin, p);
    let seen = world_.survey_points(&check.is.iter().map(|p| at(p.at)).collect::<Vec<_>>(), size).map_err(words)?;
    for (p, s) in check.is.iter().zip(&seen) {
        let has = (s.distance < 0.0).then_some(s.material);
        let so = match p.is.as_str() {
            "open" => has.is_none(),
            "solid" => has.is_some_and(Material::is_solid),
            name => has.is_some_and(|m| m.name() == name),
        };
        if !so {
            return Err(format!("there is {} at {:?}, not {}", has.map_or("nothing", |m| m.name()), site.of(at(p.at)), p.is));
        }
    }
    let Some(w) = &check.walk else { return Ok(()) };
    let tall = w.size as f32 / 1000.0;
    let named = |p: Mm| site.of(at(p));
    let [x, y, z] = at(w.through[0]);
    let within = world_.survey_points(&[[x, y + 0.5 * tall, z]], tall).map_err(words)?[0];
    if within.distance < 0.0 {
        return Err(format!("no one stands at {:?}: that is inside {}", named(w.through[0]), within.material.name()));
    }
    let [x, y, z] = [x, y, z].map(f64::from);
    let mut body = Body::standing(&mut world_.combined(), [x, y + 0.3 * f64::from(tall), z], tall).map_err(words)?;
    if (body.feet[1] - y).abs() > 0.5 * f64::from(tall) {
        return Err(format!("no one stands at {:?}: the ground there is {} away", named(w.through[0]), length((body.feet[1] - y).abs() as f32)));
    }
    let near = 0.2 * tall;
    for &next in &w.through[1..] {
        let goal = at(next);
        let far = |b: &Body| {
            let [dx, dz] = [goal[0] - b.feet[0] as f32, goal[2] - b.feet[2] as f32];
            (dx * dx + dz * dz).sqrt()
        };
        let (mut best, mut stuck, mut pressed) = (far(&body), 0, false);
        while far(&body) > near {
            body.yaw = crate::math::atan2(body.feet[0] as f32 - goal[0], body.feet[2] as f32 - goal[2]);
            body.step(&mut world_.combined(), Intent { forward: 1.0, ..Intent::default() }, 1.0 / 60.0).map_err(words)?;
            if far(&body) < best - 0.002 * tall {
                (best, stuck) = (far(&body), 0);
                continue;
            }
            stuck += 1;
            if stuck < 45 {
                continue;
            }
            // Something shuts the way: it is opened, once.
            if pressed || !open_ahead(world_, who, &mut body) {
                let stuck = site.of(body.feet.map(|c| c as f32));
                return Err(format!("someone {} tall gets no nearer {:?} than {stuck:?}", length(tall), named(next)));
            }
            (pressed, stuck) = (true, 0);
        }
        if (body.feet[1] as f32 - goal[1]).abs() > 0.5 * tall {
            return Err(format!("someone {} tall comes to {:?} {} too {}", length(tall), named(next), length((body.feet[1] as f32 - goal[1]).abs()), if body.feet[1] as f32 > goal[1] { "high" } else { "low" }));
        }
    }
    Ok(())
}

/// `F` on what stands before `body`, and time for it to swing open: whether there was anything.
fn open_ahead(world: &mut World, who: &str, body: &mut Body) -> bool {
    let eye = body.eye().map(|c| c as f32);
    let look = [-crate::math::sin(body.yaw), 0.0, -crate::math::cos(body.yaw)];
    let Some((owner, id, t)) = world.scene.raycast_dynamic_owned(eye, look, 1.5 * body.size) else { return false };
    let aim = [0, 1, 2].map(|a| eye[a] + look[a] * t);
    let ps = PlayerState { feet: body.feet.map(|c| c as f32), eye, look, size: body.size, grounded: true, holding_use: true, target: id, aim, ..PlayerState::default() };
    let mut there = body.clone();
    if world.interact(Actor { id: who, body: &mut there }, &ps, owner, id).is_empty() {
        return false;
    }
    let seen = PlayerState { holding_use: false, ..ps };
    for _ in 0..30 {
        world.tick(4.0 / 60.0, Actor { id: who, body: &mut there }, &seen, 0, 0);
    }
    true
}

/// How the next step of a project is to be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    /// Without its owner, if they approved that.
    Delegated,
    /// By its owner, as it was planned.
    ByHand,
    /// It was done by hand already, however its owner went about it.
    Found,
}

/// What is asked of the world for the next step of the project `id`. What is there already is taken as
/// done; the rest is worked out again from its design as the site is now. `Err`: nothing is left to
/// do, or what it would do is no longer what was approved (`estimate` it again, with its project), or,
/// for `How::Found`, it is not there.
pub fn next(world: &mut World, root: &Path, designs: &Designs, id: u32, how: How) -> Result<Action, String> {
    let p = world.project(id).cloned().ok_or_else(|| format!("there is no project {id} here"))?;
    let at = p.completed();
    let step = p.plan.steps.get(at).ok_or("every step of it is done")?;
    if how == How::Delegated && !step.delegated {
        return Err(format!("the next step, {:?}, is yours to do", step.name));
    }
    let size = p.plan.size_mm as f32 / 1000.0;
    let ask = |found: bool| Ok(Action::BuildStep { project: id, step: step.name.clone(), delegated: how == How::Delegated, found });
    // What it still lacks is put to it out of the pack first.
    if let Some(plan) = world.supplied(id)? {
        return Ok(Action::ReviseProject { plan: plan.into() });
    }
    if let Some(action) = step.work.action() {
        let after: Vec<Edit> = p.plan.steps[at + 1..].iter().filter_map(|s| s.work.stroke().copied()).collect();
        match world.found(&p.owner, size, action, step.work.module_sha256(), &after) {
            Ok(component) => {
                if let Some(component) = component {
                    let whole = designs.expand(&p.plan.blueprint)?.turned(p.plan.turn)?;
                    whole.check_piece(world, Site { origin: p.plan.origin, turn: p.plan.turn }, component)?;
                }
                return ask(true);
            }
            Err(m) if how == How::Found => return Err(m.to_string()),
            Err(_) => {}
        }
    } else if how == How::Found {
        return Err("a survey is made, not found".into());
    }
    let whole = designs.expand(&p.plan.blueprint)?.turned(p.plan.turn)?.in_order_of(&p.plan)?;
    let flat = &whole.steps[at];
    let changed = |why: String| format!("the site has changed since {:?} was approved: {why}", step.name);
    let tool = if let Some(Action::Sculpt { tool, .. }) = step.work.action() { Some(*tool) } else { None };
    let r = resolve(world, root, flat, &Site { origin: p.plan.origin, turn: p.plan.turn }, size, tool, false).map_err(changed)?;
    if step.cost.ticks == 0 && r.action.is_some() {
        return Err(changed("work counted as already present is missing and must be estimated again".into()));
    }
    if r.pinned()? != step.work {
        return Err(changed(format!("it would {} otherwise than was agreed to", r.says)));
    }
    ask(false)
}

/// The box about a stroke's shape.
fn box_of(e: &Edit) -> ([f32; 3], [f32; 3]) {
    let h = e.shape.half_extents();
    ([0, 1, 2].map(|a| e.center[a] - h[a]), [0, 1, 2].map(|a| e.center[a] + h[a]))
}

/// How long what gives light is watched, in seconds, for whether it stays lit.
const WATCHED: u32 = 600;

/// The most places a design is looked for at in finding where it was begun.
const MOST_LOOKED_AT: usize = 16;

/// Where `who` built of a design already, within twenty of its builder's heights of `near`: about a
/// stroke of theirs that is the first of its, the site where the most of its strokes are theirs. Of
/// two as good, the one where more of its first strokes are found, and then the nearer. `None`:
/// nowhere. What is there without them says little: turned about, its rooms lie in the open air.
pub fn begun_at(world: &mut World, who: &str, designs: &Designs, sha256: &str, near: [f32; 3]) -> Result<Option<Site>, String> {
    let whole = designs.expand(sha256)?;
    let size = whole.builder as f32 / 1000.0;
    let theirs: Vec<Edit> = world.edits.edits().iter().zip(world.edit_authors.iter()).filter(|(_, by)| by.as_deref() == Some(who)).map(|(e, _)| *e).collect();
    let within = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 0.002);
    let alike = |a: &Edit, b: &Edit| a.op == b.op && (a.op == Op::Carve || a.material == b.material) && within(a.shape.half_extents(), b.shape.half_extents());
    let mut places: Vec<(usize, f32, Site, Vec<Edit>)> = Vec::new();
    for turn in 0..4 {
        let way = whole.turned(turn)?;
        let strokes = |site: &Site| -> Vec<Edit> { way.steps.iter().filter_map(|s| s.stroke(site, size)).collect() };
        let Some(first) = strokes(&Site { origin: [0; 3], turn }).first().copied() else { return Ok(None) };
        for e in theirs.iter().filter(|e| alike(e, &first)) {
            let d = [0, 1, 2].map(|k| e.center[k] - near[k]);
            let far = crate::math::dot3(d, d).sqrt();
            if far < 20.0 * size {
                let site = Site::at([0, 1, 2].map(|k| e.center[k] - first.center[k]), turn);
                let all = strokes(&site);
                let made = all.iter().filter(|s| theirs.iter().any(|t| within(s.center, t.center) && alike(s, t))).count();
                places.push((made, far, site, all));
            }
        }
    }
    places.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
    let most = places.first().map_or(0, |p| p.0);
    let mut best: Option<(usize, Site)> = None;
    for (_, _, site, all) in places.into_iter().take_while(|p| p.0 == most).take(MOST_LOOKED_AT) {
        let found = (0..all.len()).take_while(|&i| world.found(who, size, &stroke(all[i], Tool::All), None, &all[i + 1..]).is_ok()).count();
        if best.is_none_or(|(n, _)| found > n) {
            best = Some((found, site));
        }
    }
    Ok(best.map(|(_, site)| site))
}

/// The box about all that `who` built that hangs together with what of theirs is at `at`: strokes on
/// the ground and things set down, each touching another. `None`: nothing there is theirs.
pub fn together(world: &World, who: &str, at: [f32; 3], size: f32) -> Option<([f32; 3], [f32; 3])> {
    let strokes = world.edits.edits().iter().zip(world.edit_authors.iter()).filter(|(_, a)| a.as_deref() == Some(who)).map(|(e, _)| box_of(e));
    let things = world.placed.iter().filter(|p| world.owner_of(p.id) == Some(who)).filter_map(|p| world.world_box(p.id));
    let mut left: Vec<_> = strokes.chain(things).collect();
    let gap = 0.05 * size;
    let mut all: Option<([f32; 3], [f32; 3])> = None;
    let mut about = vec![(at, at)];
    while let Some(of) = about.pop() {
        let meets = |b: &([f32; 3], [f32; 3])| (0..3).all(|k| of.0[k] - gap <= b.1[k] && b.0[k] - gap <= of.1[k]);
        for (lo, hi) in left.extract_if(.., |b| meets(b)) {
            about.push((lo, hi));
            let (a, b) = all.unwrap_or((lo, hi));
            all = Some(([0, 1, 2].map(|k| a[k].least(lo[k])), [0, 1, 2].map(|k| b[k].most(hi[k]))));
        }
    }
    all
}

/// Where what `who` built within the box `lo`..`hi` (`together`) is set down by: on the ground it stands
/// on, under its middle, whatever of it one points at. That is the ground as it was before they built,
/// at its surface nearest the top of the box, so that the same thing has the same origin in the lawn, on
/// a slope and dug into a hill, and stands as high wherever it is built again by a point on the ground.
pub fn standing(world: &mut World, who: &str, (lo, hi): ([f32; 3], [f32; 3]), size: f32, turn: u8) -> Site {
    let middle = |a: usize| 0.5 * (lo[a] + hi[a]);
    let from = [middle(0), hi[1], middle(2)].map(|c| (f64::from(c) * 1000.0).round() / 1000.0);
    let ground = world.before(who, |region| -> crate::Result<Option<f64>> {
        let [x, mut y, z] = from;
        let mut seen = Vec::new();
        for _ in 0..256 {
            region.sample(&[[x as f32, y as f32, z as f32]], size, &mut seen)?;
            if seen[0].distance > 0.0 {
                return Ok(body::look(region, [x, y, z], [0.0, -1.0, 0.0], size, y as f32 - lo[1] + 4.0 * size)?.map(|h| h[1]));
            }
            y += f64::from((-seen[0].distance).most(0.02 * size));
        }
        Ok(None)
    });
    let y = ground.ok().flatten().unwrap_or(f64::from(lo[1]));
    Site::at([from[0] as f32, y as f32, from[2] as f32], turn)
}

/// How far apart, in millimetres, two places of designs may be that are the same: rounded once each.
const SAME: i32 = 2;

impl Blueprint {
    /// Whether it builds the same as `other`, whatever each is called, a quarter turned or not.
    pub fn alike(&self, other: &Blueprint) -> bool {
        self.builder == other.builder && self.steps.len() == other.steps.len()
            && (0..4).any(|turn| self.steps.iter().zip(&other.steps).all(|(a, b)| Frame { turn, at: [0; 3] }.work(&a.work).is_ok_and(|a| same(&a, &b.work))))
    }
}

fn same(a: &Work, b: &Work) -> bool {
    let near = |p: &Mm, q: &Mm| (0..3).all(|k| p[k].abs_diff(q[k]) <= SAME.unsigned_abs());
    let volumes = |v: &Volume, w: &Volume| {
        let (p, q) = (v.block(), w.block());
        std::mem::discriminant(v) == std::mem::discriminant(w) && near(&p.lo, &q.lo) && near(&p.hi, &q.hi)
    };
    let points = |p: &[Point], q: &[Point]| p.len() == q.len() && p.iter().zip(q).all(|(p, q)| p.is == q.is && near(&p.at, &q.at));
    match (a, b) {
        (Work::Survey(p), Work::Survey(q)) => points(p, q),
        (Work::Dig(v), Work::Dig(w)) => volumes(v, w),
        (Work::Add { of, what }, Work::Add { of: other, what: w }) => of == other && volumes(what, w),
        (Work::Place { sha256, at, turn, rot, scale, seed, params, .. }, Work::Place { sha256: s, at: p, turn: t, rot: r, scale: c, seed: e, params: q, .. }) => {
            let whole = |turn: f32, rot: &Option<[f32; 4]>| rot.unwrap_or_else(|| euler_quat(turn.to_radians(), 0.0, 0.0));
            let (x, y) = (whole(*turn, rot), whole(*t, r));
            sha256 == s && near(at, p) && (0..4).map(|k| x[k] * y[k]).sum::<f32>().abs() > 0.9999 && (scale / c - 1.0).abs() < 1e-3 && seed == e && params == q
        }
        (Work::Fit { sha256, from, within, seed, .. }, Work::Fit { sha256: s, from: f, within: w, seed: e, .. }) => sha256 == s && near(from, f) && near(within, w) && seed == e,
        (Work::Take { module, at }, Work::Take { module: m, at: p }) => module == m && near(at, p),
        (Work::Build { blueprint, at, turn }, Work::Build { blueprint: b, at: p, turn: t }) => blueprint == b && near(at, p) && turn == t,
        _ => false,
    }
}

/// What was taken from the world as a design, and what was left out of it, with why.
#[derive(Clone, Debug, PartialEq)]
pub struct Captured {
    pub design: Blueprint,
    pub left: Vec<String>,
}

/// What `who` built within the box `lo`..`hi` of `world`, as a blueprint named `name` with its origin
/// and turn at `site`: their strokes on the ground and the things they set down, in the order they
/// were made, and nothing that says whose or where. Others' work, what it all stands on and what
/// lives are left out, and said. `Err`: theirs cannot be told apart from what is left out, or is too
/// fine to be written in millimetres.
pub fn capture(world: &mut World, who: &str, (lo, hi): ([f32; 3], [f32; 3]), site: Site, name: &str) -> Result<Captured, String> {
    let within = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| lo[k] <= a[k] && b[k] <= hi[k]);
    let meets = |a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3])| (0..3).all(|k| a.0[k] < b.1[k] && b.0[k] < a.1[k]);
    let edits = world.edits.edits().to_vec();
    let authors = world.edit_authors.clone();
    let author = |i: usize| authors.get(i).and_then(|a| a.as_deref());
    let mut left = Vec::new();
    let mine: Vec<usize> = (0..edits.len()).filter(|&i| author(i) == Some(who) && within(box_of(&edits[i]).0, box_of(&edits[i]).1)).collect();
    let mut builder: Option<f32> = None;
    let taller = |b: &mut Option<f32>, size: f32| *b = Some(b.map_or(size, |s| s.most(size)));
    let back = (4 - site.turn % 4) % 4;
    let mm = |p: [f32; 3]| site.of(p);
    for (j, e) in edits.iter().enumerate().filter(|(j, _)| !mine.contains(j)) {
        let what = || format!("{} by {}", if e.op == Op::Carve { "what was dug" } else { "what was put" }, author(j).unwrap_or("no one knows whom"));
        let Some(&first) = mine.iter().find(|&&i| meets(e.influence_bounds(), box_of(&edits[i]))) else { continue };
        if j > first {
            return Err(format!("{} at ({:.1}, {:.1}, {:.1}) changed yours afterwards and is not wholly in the box: choose a box that has all of it, or none", what(), e.center[0], e.center[1], e.center[2]));
        }
        left.push(format!("{} at ({:.1}, {:.1}, {:.1}): yours stands on it", what(), e.center[0], e.center[1], e.center[2]));
    }
    let mut steps: Vec<(usize, usize, Step)> = Vec::new();
    for &i in &mine {
        let e = &edits[i];
        let fine = 0.02 * e.stamp_size;
        let round = |v: f32| -> Result<u32, String> {
            let mm = (f64::from(v) * 1000.0).round();
            if (mm / 1000.0 - f64::from(v)).abs() as f32 > fine {
                return Err(format!("a stroke at ({:.3}, {:.3}, {:.3}) is too fine to be written in millimetres", e.center[0], e.center[1], e.center[2]));
            }
            Ok(mm as u32)
        };
        // One that went round what its tool does not dig is whole if nothing of that is left.
        if e.only.is_some() || e.spare.is_some() {
            let after: Vec<Edit> = mine.iter().filter(|&&j| j > i).map(|&j| edits[j]).collect();
            if world.found(who, e.stamp_size, &stroke(*e, Tool::All), None, &after).is_err() {
                left.push(format!("a stroke at ({:.1}, {:.1}, {:.1}) that went round something: it would not be the same elsewhere", e.center[0], e.center[1], e.center[2]));
                continue;
            }
        }
        if e.op == Op::Add && !e.material.is_none_or(Material::is_solid) {
            left.push(format!("{} poured at ({:.1}, {:.1}, {:.1})", e.material.map_or("something", |m| m.name()), e.center[0], e.center[1], e.center[2]));
            continue;
        }
        let blend = round(e.blend)?;
        let volume = match e.shape {
            Shape::Sphere { radius } => Volume::Ball { at: mm(e.center), radius: round(radius)?, blend },
            Shape::Box { round: r, .. } => {
                let (a, b) = box_of(e);
                let (p, q) = (mm(a), mm(b));
                Volume::Box { lo: [0, 1, 2].map(|k| p[k].min(q[k])), hi: [0, 1, 2].map(|k| p[k].max(q[k])), round: round(r)?, blend }
            }
            Shape::Cylinder { radius, half_height, round: r } => {
                let foot = [e.center[0], e.center[1] - half_height, e.center[2]];
                Volume::Column { foot: mm(foot), radius: round(radius)?, tall: round(2.0 * half_height)?, round: round(r)?, blend }
            }
        };
        taller(&mut builder, e.stamp_size);
        let work = match e.op {
            Op::Carve => Work::Dig(volume),
            Op::Add => Work::Add { of: e.material.unwrap_or(Material::Soil).name().to_string(), what: volume },
        };
        steps.push((i, 0, Step { id: if e.op == Op::Carve { "dig" } else { "put" }.into(), work }));
    }
    for pl in world.placed.iter().filter(|p| (0..3).all(|k| lo[k] <= p.pos[k] && p.pos[k] <= hi[k])) {
        let thing = world.element_name(pl.id);
        let why = if world.owner_of(pl.id) != Some(who) {
            Some("it is not yours")
        } else if world.is_held(pl.id) {
            Some("it is being carried")
        } else if world.life(pl.id).is_some() {
            Some("it lives, and would begin again elsewhere")
        } else if !pl.clips.is_empty() || !pl.local_edits.is_empty() || !pl.part_edits.is_empty() {
            Some("it was cut or carved, and only whole things are set down again")
        } else {
            None
        };
        if let Some(why) = why {
            left.push(format!("{thing} #{}: {why}", pl.id));
            continue;
        }
        let sha256 = world.catalog.sha256_of(&pl.module).ok_or_else(|| format!("{thing} is not loaded"))?.to_string();
        let opening = world.graph.out_of(&crate::graph::Node::Element(pl.id)).find_map(|r| if let crate::graph::Data::Opening(o) = r.data { Some(o) } else { None });
        let work = match opening {
            Some(o) => {
                // Seen from before it, a height and a half away, at eye height; its middle where it hangs.
                let tf = pl.transform();
                let out = tf.local_to_world_dir([0.0, 0.0, 1.0]);
                let eye = [0, 1, 2].map(|a| tf.pos[a] + 1.5 * o.size * out[a] + if a == 1 { 0.9 * o.size } else { 0.0 });
                let middle = [0, 1, 2].map(|a| tf.pos[a] - 0.3 * o.size * out[a] + if a == 1 { 0.6 * o.size } else { 0.0 });
                Work::Fit { module: pl.module.clone(), sha256, from: mm(eye), within: mm(middle), seed: pl.seed }
            }
            None => {
                let tf = pl.transform();
                let rot = quat_mul(euler_quat(f32::from(back) * std::f32::consts::FRAC_PI_2, 0.0, 0.0), tf.rot);
                // Upright, a turn in degrees says it all.
                let upright = rot[0].abs() < 1e-4 && rot[2].abs() < 1e-4;
                let turn = 2.0 * crate::math::atan2(rot[1], rot[3]).to_degrees();
                let turn = if turn > 180.0 { turn - 360.0 } else if turn < -180.0 { turn + 360.0 } else { turn };
                Work::Place { module: pl.module.clone(), sha256, at: mm(pl.pos), turn: if upright { (turn * 1000.0).round() / 1000.0 } else { 0.0 }, rot: (!upright).then_some(rot), scale: pl.scale, seed: pl.seed, params: pl.params.clone() }
            }
        };
        taller(&mut builder, pl.stamp_size);
        let stem: String = crate::compose::namespace_of(&pl.module).to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(16).collect();
        steps.push((pl.after_edits, 1, Step { id: if stem.is_empty() { "thing".into() } else { stem }, work }));
    }
    let Some(builder) = builder else {
        return Err(format!("nothing in that box was built by {who}{}", if left.is_empty() { String::new() } else { format!(" ({})", left.join("; ")) }));
    };
    // A thing was set down after so many strokes: after them here too.
    steps.sort_by_key(|(after, placed, _)| (*after, 1 - *placed));
    for (n, (_, _, step)) in steps.iter_mut().enumerate() {
        step.id += &format!("-{}", n + 1);
    }
    let design = Blueprint {
        name: name.to_string(),
        does: format!("{name}: built by hand, in {} steps.", steps.len()),
        builder: (f64::from(builder) * 1000.0).round() as u32,
        keep: BTreeMap::new(),
        steps: steps.into_iter().map(|(_, _, s)| s).collect(),
        checks: Vec::new(),
    };
    design.check()?;
    Ok(Captured { design, left })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn building(parts: &[&str]) -> Blueprint {
        let steps = parts.iter().enumerate().map(|(i, p)| Step { id: format!("n{i}"), work: Work::Build { blueprint: p.repeat(64), at: [0; 3], turn: 0 } }).collect();
        Blueprint { name: "it".into(), does: "It builds others.".into(), builder: 1700, keep: BTreeMap::new(), steps, checks: Vec::new() }
    }

    /// No one can write a design with its own hash in it, or in one it builds. Were it so, it would end.
    #[test]
    fn a_design_that_builds_itself_is_refused() {
        let designs = Designs([("a".repeat(64), building(&["b"])), ("b".repeat(64), building(&["a"]))].into());
        assert_eq!(designs.expand(&"a".repeat(64)), Err("the blueprint aaaaaaaaaaaa builds itself".into()));
        assert_eq!(designs.lines(&"b".repeat(64)), Err("the blueprint bbbbbbbbbbbb builds itself".into()));
        let missing = Designs([("a".repeat(64), building(&["b"]))].into());
        assert_eq!(missing.expand(&"a".repeat(64)), Err("the blueprint bbbbbbbbbbbb is missing".into()));
    }

    /// A design is turned as a yaw turns what stands in it, and back again to the millimetre.
    #[test]
    fn a_quarter_turn_is_a_yaw_of_a_right_angle() {
        let p = [1200, -300, 700];
        for quarters in 0..4 {
            let yaw = euler_quat(f32::from(quarters) * std::f32::consts::FRAC_PI_2, 0.0, 0.0);
            let by_yaw = quat_rotate(yaw, p.map(|c| c as f32)).map(|c| c.round() as i32);
            assert_eq!(turned(p, quarters), by_yaw, "{quarters}");
            assert_eq!(turned(turned(p, quarters), (4 - quarters) % 4), p);
        }
        // A box keeps its low corner low, a nested design's turn is added to that of what builds it,
        // and what lies askew is turned whole.
        let frame = Frame { turn: 1, at: [100, 0, 0] };
        assert_eq!(frame.block(&Block { lo: [0, 0, 0], hi: [10, 20, 30] }), Ok(Block { lo: [100, 0, -10], hi: [130, 20, 0] }));
        let Ok(Work::Build { at, turn, .. }) = frame.work(&Work::Build { blueprint: "a".into(), at: [5, 6, 7], turn: 3 }) else { panic!() };
        assert_eq!((at, turn), ([107, 6, -5], 0));
        assert!(frame.point([FARTHEST, 0, 0]).is_ok() && frame.point([0, 0, FARTHEST]).is_err());
    }
}
