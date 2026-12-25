//! What an element does with other things (ISLAND_PLAN.md, I5), as its module gives it
//! (`Region::workings`): the grips a hand holds it by, the strokes it makes, what fits on it, what it
//! runs on, the heat it gives off, how it burns, mills and seeds. All of it is data, checked on load.
//! What comes of it is the world's (`live::hands`, `live::toil`, `live::births`).
//!
//! The numbers a module gives are held to bounds of the engine's own, so no stroke takes more, no
//! machine works for less, and no family seeds further than the rules of this file let it.

use crate::physics::Tool;
use crate::{Material, Result};

/// A shaft or handle a hand closes about, in the element's own frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Grip {
    pub id: u16,
    pub name: String,
    pub at: [f32; 3],
    /// Which way the working end is from the hand.
    pub along: [f32; 3],
    pub across: f32,
    /// Strokes made by it that wear it out (0: none do).
    pub lasts: u32,
}

/// What a stroke is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Deed {
    Dig,
    Hew,
    Saw,
    Kindle,
}

impl Deed {
    pub const ALL: [Deed; 4] = [Deed::Dig, Deed::Hew, Deed::Saw, Deed::Kindle];

    pub fn name(self) -> &'static str {
        match self {
            Deed::Dig => "dig",
            Deed::Hew => "hew",
            Deed::Saw => "saw",
            Deed::Kindle => "kindle",
        }
    }

    /// The tool the world checks the stroke as (`physics::Tool`): what it may take is the same as by
    /// any other way of digging, breaking or sawing.
    pub fn tool(self) -> Tool {
        match self {
            Deed::Dig => Tool::Shovel,
            Deed::Hew => Tool::Pickaxe,
            Deed::Saw => Tool::Saw,
            Deed::Kindle => Tool::Hands,
        }
    }
}

/// One thing an element does held, or worked at one of its controls.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub id: u16,
    pub name: String,
    pub deed: Deed,
    pub control: Option<u32>,
    pub at: [f32; 3],
    pub radius: f32,
    pub length: f32,
    pub every: u32,
    pub part: u16,
    pub lasts: u32,
    pub spends: f32,
}

/// Where another element fits on this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub id: u16,
    pub name: String,
    pub fits: String,
    pub at: [f32; 3],
    pub heaviest: f32,
    pub drives: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plug {
    pub id: u16,
    pub fits: String,
    pub at: [f32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tank {
    pub holds: f32,
    pub begins: f32,
    pub burns: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hearth {
    pub at: [f32; 3],
    pub watts: f32,
    pub reach: f32,
    pub lit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tinder {
    pub ignites: f32,
    pub damp: f32,
    pub keeps: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterWheel {
    pub at: [f32; 3],
    pub axis: [f32; 3],
    pub radius: f32,
    pub width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shaft {
    pub id: u16,
    pub at: [f32; 3],
    pub reach: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mill {
    pub id: u16,
    pub name: String,
    pub at: [f32; 3],
    pub half: [f32; 3],
    pub takes: u32,
    pub piece: f32,
    pub kerf: f32,
    pub work: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seeding {
    pub child: u16,
    pub spread: f32,
    pub holds: u64,
    pub costs: u64,
    pub ends: Option<u16>,
}

/// Everything an element says it does with other things.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workings {
    pub grips: Vec<Grip>,
    pub strokes: Vec<Stroke>,
    pub sockets: Vec<Socket>,
    pub plug: Option<Plug>,
    pub tank: Option<Tank>,
    pub hearth: Option<Hearth>,
    pub tinder: Option<Tinder>,
    pub water_wheel: Option<WaterWheel>,
    pub shaft: Option<Shaft>,
    pub mill: Option<Mill>,
    pub seeding: Option<Seeding>,
}

/// Whether the bit mask `of` (one bit a material) has `m`.
pub fn has_material(of: u32, m: Material) -> bool {
    of >> (m as u32) & 1 == 1
}

fn out_of(what: &str, v: f32, lo: f32, hi: f32) -> Result<()> {
    if !(v.is_finite() && (lo..=hi).contains(&v)) {
        wasmtime::bail!("{what} is {v}, not from {lo} to {hi}");
    }
    Ok(())
}

impl Workings {
    /// The most of each an element may have.
    pub const MOST: usize = 8;
    /// The largest one stroke of a hand takes (a radius, metres at scale 1), and one of a machine's,
    /// which must be paid for from its tank.
    pub const MOST_RADIUS: f32 = 0.15;
    pub const MOST_WORKED_RADIUS: f32 = 0.6;
    /// The farthest a stroke reaches from its working end (metres).
    pub const MOST_LENGTH: f32 = 1.2;
    pub const MOST_WORKED_LENGTH: f32 = 4.0;
    /// Ticks from one stroke to the next.
    pub const EVERY: std::ops::RangeInclusive<u32> = 15..=600;
    /// The least a machine pays for a cubic metre it moves (joules): so none digs for nothing.
    pub const LEAST_WORK_M3: f32 = 100_000.0;
    /// The most a tank holds (joules): some 28 kWh.
    pub const MOST_TANK: f32 = 1e8;
    pub const MOST_WATTS: f32 = 50_000.0;
    /// The farthest heat is felt (metres).
    pub const MOST_WARMED: f32 = 4.0;
    /// The least work of a square metre of cut (joules).
    pub const LEAST_CUT: f32 = 5_000.0;
    /// The farthest a family spreads from its first (metres).
    pub const MOST_SPREAD: f32 = 32.0;
    pub const MOST_RESERVE: u64 = 1_000_000;
    pub const LONGEST: usize = 64;

    pub fn is_empty(&self) -> bool {
        *self == Workings::default()
    }

    pub fn grip(&self, id: u16) -> Option<&Grip> {
        self.grips.iter().find(|g| g.id == id)
    }

    pub fn stroke(&self, id: u16) -> Option<&Stroke> {
        self.strokes.iter().find(|s| s.id == id)
    }

    pub fn socket(&self, id: u16) -> Option<&Socket> {
        self.sockets.iter().find(|s| s.id == id)
    }

    /// Every part that wears, with how many strokes it lasts: a stroke's own, and a grip's (named by
    /// the grip's id, a part of its own).
    pub fn wearing(&self) -> Vec<(u16, u32)> {
        let mut out: Vec<(u16, u32)> = Vec::new();
        let parts = self.strokes.iter().filter(|s| s.lasts > 0).map(|s| (s.part, s.lasts));
        for (part, lasts) in parts.chain(self.grips.iter().filter(|g| g.lasts > 0).map(|g| (g.id, g.lasts))) {
            if !out.iter().any(|o| o.0 == part) {
                out.push((part, lasts));
            }
        }
        out
    }

    /// What is left of it for a piece cut from it: how it burns. Half a shovel is no shovel.
    pub fn of_a_piece(&self) -> Workings {
        Workings { tinder: self.tinder, ..Workings::default() }
    }

    /// Checked on load, as every output of a module is. `controls` and `parts`: how many it has.
    pub fn check(&self, controls: usize, parts: usize) -> Result<()> {
        let near = |what: &str, p: [f32; 3]| -> Result<()> {
            if !p.iter().all(|c| c.is_finite() && c.abs() <= 64.0) {
                wasmtime::bail!("{what} is at {p:?}, more than 64 m off");
            }
            Ok(())
        };
        let way = |what: &str, p: [f32; 3]| -> Result<()> {
            near(what, p)?;
            if crate::math::dot3(p, p) < 1e-6 {
                wasmtime::bail!("{what} points no way");
            }
            Ok(())
        };
        let name = |what: &str, n: &str| -> Result<()> {
            if n.trim().is_empty() || n.len() > Self::LONGEST {
                wasmtime::bail!("a {what}'s name must be 1 to {} bytes, not `{n}`", Self::LONGEST);
            }
            Ok(())
        };
        let ids = |what: &str, of: Vec<u16>| -> Result<()> {
            if of.len() > Self::MOST {
                wasmtime::bail!("an element has {} {what}s, at most {}", of.len(), Self::MOST);
            }
            let distinct: std::collections::BTreeSet<_> = of.iter().collect();
            if distinct.len() != of.len() || of.contains(&0) {
                wasmtime::bail!("the ids of its {what}s must each be its own and not nought: {of:?}");
            }
            Ok(())
        };
        ids("grip", self.grips.iter().map(|g| g.id).collect())?;
        ids("stroke", self.strokes.iter().map(|s| s.id).collect())?;
        ids("socket", self.sockets.iter().map(|s| s.id).collect())?;
        for g in &self.grips {
            name("grip", &g.name)?;
            near("a grip", g.at)?;
            way("a grip's shaft", g.along)?;
            out_of("a grip's thickness", g.across, 1e-3, 1.0)?;
        }
        let mut lasts = std::collections::BTreeMap::new();
        for g in self.grips.iter().filter(|g| g.lasts > 0) {
            lasts.insert(g.id, g.lasts);
        }
        for s in &self.strokes {
            name("stroke", &s.name)?;
            near("a stroke", s.at)?;
            let worked = s.control.is_some();
            let (radius, length) = if worked { (Self::MOST_WORKED_RADIUS, Self::MOST_WORKED_LENGTH) } else { (Self::MOST_RADIUS, Self::MOST_LENGTH) };
            out_of(&format!("the radius of `{}`", s.name), s.radius, 1e-3, radius)?;
            out_of(&format!("the length of `{}`", s.name), s.length, 1e-3, length)?;
            if !Self::EVERY.contains(&s.every) {
                wasmtime::bail!("`{}` is made every {} ticks, not {} to {}", s.name, s.every, Self::EVERY.start(), Self::EVERY.end());
            }
            if let Some(k) = s.control
                && k as usize >= controls
            {
                wasmtime::bail!("`{}` is worked from control {k}, which it does not offer", s.name);
            }
            if (s.part == 0) != (s.lasts == 0) {
                wasmtime::bail!("`{}` must name both the part that wears and how many strokes it lasts, or neither", s.name);
            }
            if s.lasts > 0 && *lasts.entry(s.part).or_insert(s.lasts) != s.lasts {
                wasmtime::bail!("part {} lasts one number of strokes, whatever wears it", s.part);
            }
            out_of(&format!("what `{}` spends", s.name), s.spends, 0.0, 1e7)?;
            if s.spends > 0.0 && self.tank.is_none() {
                wasmtime::bail!("`{}` spends from a tank it has not", s.name);
            }
            let volume = 4.18879 * s.radius * s.radius * s.radius;
            if worked && matches!(s.deed, Deed::Dig | Deed::Hew) && s.spends < Self::LEAST_WORK_M3 * volume {
                wasmtime::bail!("`{}` moves {volume:.3} m³ for {} J: a machine spends at least {:.0} J on that", s.name, s.spends, Self::LEAST_WORK_M3 * volume);
            }
        }
        for s in &self.sockets {
            name("socket", &s.name)?;
            name("socket's fit", &s.fits)?;
            near("a socket", s.at)?;
            out_of("what a socket holds", s.heaviest, 1e-6, 50_000.0)?;
            if parts < 32 && s.drives >> parts != 0 {
                wasmtime::bail!("socket `{}` drives parts it has not", s.name);
            }
        }
        if let Some(p) = &self.plug {
            name("plug's fit", &p.fits)?;
            near("its plug", p.at)?;
            if p.id == 0 {
                wasmtime::bail!("its plug's id is nought");
            }
        }
        if let Some(t) = self.tank {
            out_of("its tank", t.holds, 1.0, Self::MOST_TANK)?;
            out_of("what its tank begins with", t.begins, 0.0, t.holds)?;
        }
        if let Some(h) = self.hearth {
            near("its hearth", h.at)?;
            out_of("its heat", h.watts, 1.0, Self::MOST_WATTS)?;
            out_of("how far its heat is felt", h.reach, 1e-3, Self::MOST_WARMED)?;
        }
        if let Some(t) = self.tinder {
            out_of("what it takes fire at", t.ignites, 100.0, 2000.0)?;
            out_of("how damp it is", t.damp, 0.0, 1.0)?;
            out_of("what is left of it", t.keeps, 0.0, 1.0)?;
        }
        if let Some(w) = self.water_wheel {
            near("its water wheel", w.at)?;
            way("its water wheel's axle", w.axis)?;
            out_of("its water wheel's radius", w.radius, 0.01, 8.0)?;
            out_of("its water wheel's width", w.width, 0.01, 8.0)?;
        }
        if let Some(s) = self.shaft {
            near("its shaft", s.at)?;
            out_of("how far its shaft reaches", s.reach, 0.01, 4.0)?;
            if s.id == 0 {
                wasmtime::bail!("its shaft's id is nought");
            }
        }
        if let Some(m) = &self.mill {
            name("mill", &m.name)?;
            near("its mill's bed", m.at)?;
            for h in m.half {
                out_of("its mill's bed", h, 0.005, 8.0)?;
            }
            out_of("its mill's pieces", m.piece, 0.005, 8.0)?;
            out_of("its mill's kerf", m.kerf, 0.0, 0.25 * m.piece)?;
            out_of("the work of its cut", m.work, Self::LEAST_CUT, 1e8)?;
            if m.id == 0 || m.takes == 0 {
                wasmtime::bail!("its mill has no id, or takes nothing");
            }
        }
        if let Some(s) = self.seeding {
            out_of("how far its children stand", s.spread, 0.01, Self::MOST_SPREAD)?;
            if s.child == 0 || s.costs == 0 || s.costs > s.holds || s.holds > Self::MOST_RESERVE {
                wasmtime::bail!("each child costs 1 to {} of its reserve, and that at most {}: {} of {}", s.holds, Self::MOST_RESERVE, s.costs, s.holds);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dig() -> Workings {
        Workings {
            grips: vec![Grip { id: 4, name: "handle".into(), at: [0.0; 3], along: [0.0, -1.0, 0.0], across: 0.032, lasts: 0 }],
            strokes: vec![Stroke { id: 1, name: "dig".into(), deed: Deed::Dig, control: None, at: [0.0, -1.0, 0.0], radius: 0.1, length: 0.3, every: 30, part: 2, lasts: 2, spends: 0.0 }],
            ..Workings::default()
        }
    }

    #[test]
    fn each_bound_is_kept_at_it_and_refused_past_it() {
        let ok = |f: &dyn Fn(&mut Workings)| {
            let mut w = dig();
            f(&mut w);
            w.check(1, 2)
        };
        ok(&|_| ()).unwrap();
        ok(&|w| w.strokes[0].radius = Workings::MOST_RADIUS).unwrap();
        ok(&|w| w.strokes[0].every = 15).unwrap();
        ok(&|w| w.strokes[0].every = 600).unwrap();
        let bad: [&dyn Fn(&mut Workings); 16] = [
            &|w| w.strokes[0].radius = Workings::MOST_RADIUS + 1e-3,
            &|w| w.strokes[0].radius = f32::NAN,
            &|w| w.strokes[0].length = 1.3,
            &|w| w.strokes[0].every = 14,
            &|w| w.strokes[0].every = 601,
            &|w| w.strokes[0].lasts = 0,
            &|w| w.strokes[0].part = 0,
            &|w| w.strokes[0].spends = 1.0,
            &|w| w.strokes[0].control = Some(1),
            &|w| w.grips[0].id = 0,
            &|w| w.grips[0].along = [0.0; 3],
            &|w| w.grips.push(w.grips[0].clone()),
            &|w| w.sockets.push(Socket { id: 1, name: "s".into(), fits: "f".into(), at: [0.0; 3], heaviest: 1.0, drives: 4 }),
            &|w| w.seeding = Some(Seeding { child: 1, spread: 32.1, holds: 2, costs: 1, ends: None }),
            &|w| w.seeding = Some(Seeding { child: 1, spread: 1.0, holds: 1, costs: 2, ends: None }),
            &|w| w.hearth = Some(Hearth { at: [0.0; 3], watts: 60_000.0, reach: 1.0, lit: false }),
        ];
        for (i, f) in bad.iter().enumerate() {
            assert!(ok(*f).is_err(), "case {i}");
        }
        // A machine that digs pays for what it moves.
        let worked = |spends: f32| {
            ok(&|w| {
                w.tank = Some(Tank { holds: 1e6, begins: 1e6, burns: 0 });
                w.strokes[0] = Stroke { control: Some(0), radius: 0.5, spends, ..w.strokes[0].clone() };
            })
        };
        worked(60_000.0).unwrap();
        assert!(worked(40_000.0).is_err());
    }
}
