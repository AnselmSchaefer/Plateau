//! What an element does with other things, as data (ISLAND_PLAN.md, I5): the grip a hand holds it
//! by, the strokes it makes, what fits on it, what it runs on, how it takes fire, mills and seeds.
//! Everything here is a claim the engine measures against the world: a stroke says how much it
//! takes, never what is taken. Units are metres, kilograms, joules and ticks of the clock (1/60 s),
//! at the element's scale of 1.

use crate::{Deed, Grip, Hearth, Material, Mill, Plug, Point, Seeding, Shaft, Socket, Stroke, Tank, Tinder, WaterWheel, Workings};
#[allow(clippy::derivable_impls)] // the type is made from the WIT, where nothing can be derived
impl Default for Workings {
    fn default() -> Self {
        Workings {
            grips: Vec::new(),
            strokes: Vec::new(),
            sockets: Vec::new(),
            plug: None,
            tank: None,
            hearth: None,
            tinder: None,
            water_wheel: None,
            shaft: None,
            mill: None,
            seeding: None,
        }
    }
}

/// The materials `of`, one bit each, as a tank's, a mill's or a scatter's record wants them.
pub fn materials(of: &[Material]) -> u32 {
    of.iter().fold(0, |m, k| m | 1 << (*k as u32))
}

impl Grip {
    /// A grip `across` metres thick at `at`, the working end the way `along` points.
    pub fn new(id: u16, name: &str, at: Point, along: Point, across: f32) -> Grip {
        Grip { id, name: name.into(), at, along, across, lasts: 0 }
    }

    /// It gives way after `strokes` strokes.
    pub fn lasts(self, strokes: u32) -> Grip {
        Grip { lasts: strokes, ..self }
    }
}

impl Stroke {
    /// A stroke `deed` whose working end is at `at`, taking `radius` metres within `length` of it,
    /// every `every` ticks, by whoever holds the element or what it is fitted to.
    pub fn new(id: u16, name: &str, deed: Deed, at: Point, radius: f32, length: f32, every: u32) -> Stroke {
        Stroke { id, name: name.into(), deed, control: None, at, radius, length, every, part: 0, lasts: 0, spends: 0.0 }
    }

    /// Part `part` wears by it, and lasts `strokes` strokes.
    pub fn wears(self, part: u16, strokes: u32) -> Stroke {
        Stroke { part, lasts: strokes, ..self }
    }

    /// Worked from control `control` (its place in the controls), each stroke drawing `joules` from
    /// the tank.
    pub fn worked(self, control: u32, joules: f32) -> Stroke {
        Stroke { control: Some(control), spends: joules, ..self }
    }
}

impl Socket {
    /// A place at `at` for what has a plug that `fits`, at most `heaviest` kg.
    pub fn new(id: u16, name: &str, fits: &str, at: Point, heaviest: f32) -> Socket {
        Socket { id, name: name.into(), fits: fits.into(), at, heaviest, drives: 0 }
    }

    /// A motor fitted here drives the parts `parts` (their places in `parts`).
    pub fn drives(self, parts: &[u32]) -> Socket {
        Socket { drives: parts.iter().fold(0, |m, k| m | 1 << k), ..self }
    }
}

impl Plug {
    pub fn new(id: u16, fits: &str, at: Point) -> Plug {
        Plug { id, fits: fits.into(), at }
    }
}

impl Tank {
    /// A tank made full with `holds` joules, filled again with the materials `burns`.
    pub fn full(holds: f32, burns: &[Material]) -> Tank {
        Tank { holds, begins: holds, burns: materials(burns) }
    }
}

impl Hearth {
    /// Heat of `watts` at `at`, felt within `reach`, always.
    pub fn new(at: Point, watts: f32, reach: f32) -> Hearth {
        Hearth { at, watts, reach, lit: false }
    }

    /// Only while its light is lit.
    pub fn while_lit(self) -> Hearth {
        Hearth { lit: true, ..self }
    }
}

impl Tinder {
    pub fn new(ignites: f32, damp: f32, keeps: f32) -> Tinder {
        Tinder { ignites, damp, keeps }
    }
}

impl WaterWheel {
    /// A wheel of `radius` about `axis` with its middle at `at`, its blades `width` wide.
    pub fn new(at: Point, axis: Point, radius: f32, width: f32) -> WaterWheel {
        WaterWheel { at, axis, radius, width }
    }
}

impl Shaft {
    pub fn new(id: u16, at: Point, reach: f32) -> Shaft {
        Shaft { id, at, reach }
    }
}

impl Mill {
    /// A mill whose bed is `half` to each side of `at`, cutting `takes` into lengths of `piece`.
    pub fn new(id: u16, name: &str, at: Point, half: Point, takes: &[Material], piece: f32) -> Mill {
        Mill { id, name: name.into(), at, half, takes: materials(takes), piece, kerf: 0.01, work: 40_000.0 }
    }

    /// Each cut wastes `kerf` metres of the length and takes `work` joules a square metre.
    pub fn cuts(self, kerf: f32, work: f32) -> Mill {
        Mill { kerf, work, ..self }
    }
}

impl Seeding {
    /// Children begin in form `child`, none farther than `spread` metres from the first of the
    /// family, each costing `costs` of a reserve of at most `holds`.
    pub fn new(child: u16, spread: f32, costs: u64, holds: u64) -> Seeding {
        Seeding { child, spread, holds, costs, ends: None }
    }

    /// In form `form` it is spent, and gone.
    pub fn ends_in(self, form: u16) -> Seeding {
        Seeding { ends: Some(form), ..self }
    }
}
