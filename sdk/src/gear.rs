//! What an element is to work with, wear, fit and drive (ISLAND_PLAN.md, I5; `Element::gear`): plain
//! data the engine checks and acts on. The element says where its handle, its edge and its sockets
//! are; what a stroke does, what fits, how fast it wears and what turns what is the engine's.

pub use crate::bindings::plateau::region::types::{Deed, Engine, Gear, Grip, Mill, Plug, Shaft, Socket, ToolEdge, WaterWheel, Wear};

use crate::Point;

#[allow(clippy::derivable_impls)] impl Default for Gear {
    fn default() -> Gear {
        Gear { grips: vec![], wears: vec![], edges: vec![], sockets: vec![], plugs: vec![], shafts: vec![], mills: vec![], wheel: None, engine: None }
    }
}

impl Grip {
    /// Where a hand closes about a handle `thick` metres thick: at `at`, the handle running `along`
    /// out of the hand's thumb side, the element's front looking `front`.
    pub fn new(id: u16, name: &str, at: Point, along: Point, front: Point, thick: f32) -> Grip {
        Grip { id, name: name.into(), at, along, front, thick }
    }
}

impl Wear {
    /// A part that is worn out after `lasts` ticks of work in what is as soft as earth.
    pub fn new(id: u16, name: &str, lasts: u32) -> Wear {
        Wear { id, name: name.into(), lasts }
    }
}

impl ToolEdge {
    /// An edge at `at` that `does` what the engine lets one of its material do, a stroke every `rest`
    /// ticks, wearing the part `wears`.
    pub fn new(id: u16, name: &str, does: Deed, at: Point, rest: u32, wears: u16) -> ToolEdge {
        ToolEdge { id, name: name.into(), does, at, rest, wears }
    }
}

impl Socket {
    /// A place for what fits `takes`, `width` metres wide: its middle at `at`, the way out of it
    /// `along`, the front of what is in it looking `front`. Empty, bearing up to `heaviest` kg.
    #[allow(clippy::too_many_arguments)]
    pub fn new(id: u16, name: &str, takes: &str, at: Point, along: Point, front: Point, width: f32, heaviest: f32) -> Socket {
        Socket { id, name: name.into(), takes: takes.into(), at, along, front, width, heaviest, drives: 0, filled: None }
    }

    /// An engine in it drives these parts of the element's (their places in `Element::parts`).
    pub fn drives(mut self, parts: &[u32]) -> Socket {
        self.drives = parts.iter().fold(0, |bits, k| bits | 1 << k);
        self
    }

    /// It is filled from the start: with this module given `piece` as its first param.
    pub fn filled(mut self, piece: f32) -> Socket {
        self.filled = Some(piece);
        self
    }
}

impl Plug {
    /// How it goes into a socket that takes `fits`, `width` wide: its middle at `at`, going in
    /// `along`, its front looking `front`.
    pub fn new(id: u16, fits: &str, at: Point, along: Point, front: Point, width: f32) -> Plug {
        Plug { id, fits: fits.into(), at, along, front, width }
    }
}

impl Shaft {
    /// The end of a shaft that turns another's, at `at`, looking `along` out of the element.
    pub fn giving(id: u16, name: &str, at: Point, along: Point) -> Shaft {
        Shaft { id, name: name.into(), at, along, gives: true }
    }

    /// The end of a shaft another's turns.
    pub fn taking(id: u16, name: &str, at: Point, along: Point) -> Shaft {
        Shaft { id, name: name.into(), at, along, gives: false }
    }
}
