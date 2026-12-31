//! What an element is to work with, wear, fit and drive (ISLAND_PLAN.md, I5): its grips, its edges
//! and what they wear, its sockets and plugs, its shafts, its wheel, its engine and its mills, as
//! its module says of itself (`Region::gear`). Data only, checked on load as every output of a
//! module is; what a stroke does, what fits what and what turns what is `World`'s (`live/tools.rs`,
//! `live/fitted.rs`, `live/works.rs`), by these alone and never by whose module it is.

use crate::math::{Exact, dot3, len3};
use crate::{Material, Result, material_props};
use wasmtime::{bail, format_err};

/// What an edge does to what it meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Deed {
    Dig,
    Pick,
    Saw,
    Kindle,
    Douse,
}

impl Deed {
    pub fn from_number(n: u8) -> Option<Deed> {
        [Deed::Dig, Deed::Pick, Deed::Saw, Deed::Kindle, Deed::Douse].get(n as usize).copied()
    }

    /// The tool of the engine's own that does the same (`Tool`): what it may work and what not.
    pub fn tool(self) -> Option<crate::Tool> {
        match self {
            Deed::Dig => Some(crate::Tool::Shovel),
            Deed::Pick => Some(crate::Tool::Pickaxe),
            Deed::Saw => Some(crate::Tool::Saw),
            Deed::Kindle | Deed::Douse => None,
        }
    }

    /// How hard its edge must be to do it (`MaterialProps::hardness`), or `None` when it is not done
    /// by an edge's hardness.
    pub fn hardness(self) -> u8 {
        match self {
            Deed::Dig => 3,
            Deed::Pick | Deed::Saw => 4,
            Deed::Kindle | Deed::Douse => 0,
        }
    }

    /// What it is called in a sentence: "digs".
    pub fn verb(self) -> &'static str {
        match self {
            Deed::Dig => "dig",
            Deed::Pick => "pick",
            Deed::Saw => "saw",
            Deed::Kindle => "kindle",
            Deed::Douse => "douse",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grip {
    pub id: u16,
    pub name: String,
    pub at: [f32; 3],
    pub along: [f32; 3],
    pub front: [f32; 3],
    pub thick: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Wear {
    pub id: u16,
    pub name: String,
    pub lasts: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolEdge {
    pub id: u16,
    pub name: String,
    pub does: Deed,
    pub at: [f32; 3],
    pub rest: u32,
    pub wears: u16,
    /// What the solid it is on is of, found by the engine (`Gear::on`).
    pub of: Material,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub id: u16,
    pub name: String,
    pub takes: String,
    pub at: [f32; 3],
    pub along: [f32; 3],
    pub front: [f32; 3],
    pub width: f32,
    pub heaviest: f32,
    pub drives: u32,
    pub filled: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plug {
    pub id: u16,
    pub fits: String,
    pub at: [f32; 3],
    pub along: [f32; 3],
    pub front: [f32; 3],
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shaft {
    pub id: u16,
    pub name: String,
    pub at: [f32; 3],
    pub along: [f32; 3],
    pub gives: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterWheel {
    pub at: [f32; 3],
    pub axle: [f32; 3],
    pub radius: f32,
    pub area: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Engine {
    pub watts: f32,
    pub holds: u32,
    pub starts: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mill {
    pub id: u16,
    pub name: String,
    pub shaft: u16,
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub blade: [f32; 3],
    pub along: [f32; 3],
    pub kerf: f32,
    pub length: f32,
    pub watts: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gear {
    pub grips: Vec<Grip>,
    pub wears: Vec<Wear>,
    pub edges: Vec<ToolEdge>,
    pub sockets: Vec<Socket>,
    pub plugs: Vec<Plug>,
    pub shafts: Vec<Shaft>,
    pub mills: Vec<Mill>,
    pub wheel: Option<WaterWheel>,
    pub engine: Option<Engine>,
}

/// How far (metres, at the element's own scale) an edge may be said to be from the solid it is on,
/// and a socket or plug from its element's shape.
pub const NEAR: f32 = 0.05;

/// Two directions square to one another, each of length 1: as given, or refused.
fn frame(what: &str, along: [f32; 3], front: [f32; 3]) -> Result<()> {
    if !unit(along) || !unit(front) || dot3(along, front).abs() > 0.02 {
        bail!("{what}'s `along` and `front` must be of length 1 and square to one another, not {along:?} and {front:?}");
    }
    Ok(())
}

fn unit(v: [f32; 3]) -> bool {
    v.iter().all(|c| c.is_finite()) && (len3(v) - 1.0).abs() <= 0.01
}

fn within(p: [f32; 3]) -> bool {
    p.iter().all(|c| c.is_finite() && c.abs() <= 64.0)
}

fn between(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

/// Every id of one sort given, and given once.
fn ids(what: &str, ids: impl Iterator<Item = u16>) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        if id == 0 || !seen.insert(id) {
            bail!("every {what}'s id must be given, not 0, and given once: {id} is not");
        }
    }
    Ok(())
}

fn named(what: &str, name: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
        bail!("a {what}'s name must be 1 to 64 bytes, not {name:?}");
    }
    Ok(())
}

/// What two authors agree on that their pieces fit by: `tool-head/1`.
fn fitting(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-/.".contains(&b)) {
        bail!("what a socket takes and a plug fits is named in small letters, digits, `-`, `.` and `/`, not {name:?}");
    }
    Ok(())
}

impl Gear {
    pub const MOST_GRIPS: usize = 4;
    pub const MOST_WEARS: usize = 8;
    pub const MOST_EDGES: usize = 4;
    pub const MOST_SOCKETS: usize = 8;
    pub const MOST_PLUGS: usize = 4;
    pub const MOST_SHAFTS: usize = 4;
    pub const MOST_MILLS: usize = 2;
    /// How long a stroke may take until the next (ticks).
    pub const REST: std::ops::RangeInclusive<u32> = 15..=600;

    pub fn is_empty(&self) -> bool {
        *self == Gear::default()
    }

    pub fn grip(&self, id: u16) -> Option<&Grip> {
        self.grips.iter().find(|g| g.id == id)
    }

    pub fn edge(&self, id: u16) -> Option<&ToolEdge> {
        self.edges.iter().find(|e| e.id == id)
    }

    pub fn socket(&self, id: u16) -> Option<&Socket> {
        self.sockets.iter().find(|s| s.id == id)
    }

    pub fn wear(&self, id: u16) -> Option<&Wear> {
        self.wears.iter().find(|w| w.id == id)
    }

    /// Whether it has anything of its own that turns something: a wheel in water or an engine.
    pub fn powers(&self) -> bool {
        self.wheel.is_some() || self.engine.is_some()
    }

    /// Checked on load: within the caps, every number finite and in range, every name given, every
    /// reference to something it has, of the `parts` it is made of.
    pub fn check(&self, parts: &crate::Parts) -> Result<()> {
        for (what, n, most) in [
            ("grips", self.grips.len(), Self::MOST_GRIPS),
            ("wears", self.wears.len(), Self::MOST_WEARS),
            ("edges", self.edges.len(), Self::MOST_EDGES),
            ("sockets", self.sockets.len(), Self::MOST_SOCKETS),
            ("plugs", self.plugs.len(), Self::MOST_PLUGS),
            ("shafts", self.shafts.len(), Self::MOST_SHAFTS),
            ("mills", self.mills.len(), Self::MOST_MILLS),
        ] {
            if n > most {
                bail!("the element has {n} {what}, at most {most}");
            }
        }
        ids("grip", self.grips.iter().map(|g| g.id))?;
        ids("wear", self.wears.iter().map(|g| g.id))?;
        ids("edge", self.edges.iter().map(|g| g.id))?;
        ids("socket", self.sockets.iter().map(|g| g.id))?;
        ids("plug", self.plugs.iter().map(|g| g.id))?;
        ids("shaft", self.shafts.iter().map(|g| g.id))?;
        ids("mill", self.mills.iter().map(|g| g.id))?;
        for g in &self.grips {
            named("grip", &g.name)?;
            frame(&format!("grip `{}`", g.name), g.along, g.front)?;
            if !within(g.at) || !between(g.thick, 0.0002, 0.5) {
                bail!("grip `{}` is out of range: at {:?}, {} m thick", g.name, g.at, g.thick);
            }
        }
        for w in &self.wears {
            named("wear", &w.name)?;
            if !(1..=10_000_000).contains(&w.lasts) {
                bail!("`{}` lasts {} ticks, not 1 to 10000000", w.name, w.lasts);
            }
        }
        for e in &self.edges {
            named("edge", &e.name)?;
            if !within(e.at) || !Self::REST.contains(&e.rest) {
                bail!("edge `{}` is out of range: at {:?}, a stroke every {} ticks ({} to {})", e.name, e.at, e.rest, Self::REST.start(), Self::REST.end());
            }
            if self.wear(e.wears).is_none() {
                bail!("edge `{}` wears {}, which the element does not say of (`wears`)", e.name, e.wears);
            }
        }
        for s in &self.sockets {
            named("socket", &s.name)?;
            fitting(&s.takes)?;
            frame(&format!("socket `{}`", s.name), s.along, s.front)?;
            if !within(s.at) || !between(s.width, 0.0005, 8.0) || !between(s.heaviest, 0.0001, 100_000.0) || s.filled.is_some_and(|x| !x.is_finite()) {
                bail!("socket `{}` is out of range: at {:?}, {} m wide, bears {} kg", s.name, s.at, s.width, s.heaviest);
            }
            if (0..32).any(|k| s.drives >> k & 1 == 1 && parts.parts.get(k).is_none_or(|p| p.kind == crate::PartKind::Hull || p.kind == crate::PartKind::Motor)) {
                bail!("socket `{}` drives parts the element does not have, or none an engine turns", s.name);
            }
        }
        for p in &self.plugs {
            fitting(&p.fits)?;
            frame(&format!("the plug that fits `{}`", p.fits), p.along, p.front)?;
            if !within(p.at) || !between(p.width, 0.0005, 8.0) {
                bail!("the plug that fits `{}` is out of range: at {:?}, {} m wide", p.fits, p.at, p.width);
            }
        }
        for s in &self.shafts {
            named("shaft", &s.name)?;
            if !within(s.at) || !unit(s.along) {
                bail!("shaft `{}` is out of range: at {:?} along {:?}", s.name, s.at, s.along);
            }
        }
        if self.shafts.iter().any(|s| s.gives) && !self.powers() {
            bail!("a shaft turns another's only with a wheel or an engine to turn it");
        }
        for m in &self.mills {
            named("mill", &m.name)?;
            let bed = (0..3).all(|i| between(m.high[i] - m.low[i], 0.01, 16.0) && between(m.blade[i], m.low[i], m.high[i]));
            if !within(m.low) || !within(m.high) || !bed || !unit(m.along) || !between(m.kerf, 0.0005, 0.05) || !between(m.length, 0.02, 8.0) || !between(m.watts, 1.0, 100_000.0) {
                bail!("mill `{}` is out of range: a bed from {:?} to {:?}, its blade at {:?} in it, across {:?}, {} m of kerf, pieces {} m long, {} W", m.name, m.low, m.high, m.blade, m.along, m.kerf, m.length, m.watts);
            }
            match self.shafts.iter().find(|s| s.id == m.shaft) {
                Some(s) if s.gives => bail!("mill `{}` is driven by shaft `{}`, which gives", m.name, s.name),
                None if m.shaft != 0 => bail!("mill `{}` is driven by shaft {}, which the element does not have", m.name, m.shaft),
                None if self.engine.is_none() => bail!("mill `{}` needs a shaft or an engine to drive it", m.name),
                _ => {}
            }
        }
        if let Some(w) = &self.wheel && (!within(w.at) || !unit(w.axle) || !between(w.radius, 0.05, 8.0) || !between(w.area, 0.001, 16.0)) {
            bail!("the water wheel is out of range: at {:?} about {:?}, {} m out, {} m² of blades", w.at, w.axle, w.radius, w.area);
        }
        if let Some(e) = &self.engine && (!between(e.watts, 1.0, 1_000_000.0) || e.holds == 0 || e.holds > 10_000_000 || e.starts > e.holds) {
            bail!("the engine is out of range: {} W, holds {} kJ and starts with {}", e.watts, e.holds, e.starts);
        }
        if self.engine.is_some() && !parts.is_empty() {
            bail!("an engine's own element has no `parts`: it drives those of what it is fitted in");
        }
        Ok(())
    }

    /// Checked against the element's own solid: every edge on it, and what is there hard enough for
    /// what the edge is to do (`ToolEdge::of`). `solid`: how far a point is from it, and of what it is.
    pub fn on(mut self, solid: impl Fn([f32; 3]) -> Option<(f32, Material)>) -> Result<Gear> {
        for e in &mut self.edges {
            let (far, of) = solid(e.at).ok_or_else(|| format_err!("edge `{}` has no solid of the element's to be on", e.name))?;
            if far > NEAR {
                bail!("edge `{}` is {:.0} cm from the nearest solid of the element's", e.name, far * 100.0);
            }
            if material_props(of).hardness < e.does.hardness() {
                bail!("edge `{}` is of {}, too soft to {}", e.name, of.name(), e.does.verb());
            }
            e.of = of;
        }
        Ok(self)
    }

    /// What is left of it once its element is cut or carved: a grip, an edge, a socket or a plug
    /// while there is something of it where it is (`left`: how far from there), and what turns or is
    /// turned only while the element is whole (`cut`: it is not).
    pub fn left(&self, cut: bool, left: impl Fn([f32; 3]) -> Option<f32>) -> Gear {
        let near = |p: [f32; 3], far: f32| left(p).is_some_and(|d| d <= far);
        Gear {
            grips: self.grips.iter().filter(|g| near(g.at, g.thick)).cloned().collect(),
            wears: self.wears.clone(),
            edges: self.edges.iter().filter(|e| near(e.at, NEAR)).cloned().collect(),
            sockets: self.sockets.iter().filter(|s| near(s.at, s.width.most(NEAR))).cloned().collect(),
            plugs: self.plugs.iter().filter(|p| near(p.at, p.width.most(NEAR))).cloned().collect(),
            shafts: if cut { Vec::new() } else { self.shafts.clone() },
            mills: if cut { Vec::new() } else { self.mills.clone() },
            wheel: self.wheel.filter(|_| !cut),
            engine: self.engine.filter(|_| !cut),
        }
    }

    /// How long what wears as `wear` does really lasts, its edge `of` this material: as its author
    /// says and no longer than the material bears.
    pub fn lasts(wear: &Wear, of: Material) -> u32 {
        wear.lasts.min(match material_props(of).hardness {
            0 => 60,
            1 => 600,
            2 => 1_800,
            3 => 60_000,
            _ => 600_000,
        })
    }
}
