//! Where a chunk's time goes (`WORLD_PLAN.md`, phase J, "measure first"): asking the area (its
//! module), applying the edits, asking the placed elements, and meshing. Kept per thread, added to
//! as the parts run (`Composed::sample`, `chunk::make_with`), and read when a chunk is made, so a
//! chunk made on a worker thread reports its own.
//!
//! Wall time, so it differs by machine and is kept out of every hash and law; it measures, and
//! changes nothing.

use std::cell::Cell;
use std::time::{Duration, Instant};

/// Time spent in each part of making chunks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spent {
    /// Asking the area's module (WASM) at points.
    pub area: Duration,
    /// Applying the edits (and water) to what the area answered.
    pub edits: Duration,
    /// Asking the placed SDF elements.
    pub elements: Duration,
    /// Everything else of making a chunk: its surface, materials, shading, skirts.
    pub meshing: Duration,
}

impl Spent {
    pub fn total(&self) -> Duration {
        self.area + self.edits + self.elements + self.meshing
    }
}

impl std::ops::AddAssign for Spent {
    fn add_assign(&mut self, o: Spent) {
        self.area += o.area;
        self.edits += o.edits;
        self.elements += o.elements;
        self.meshing += o.meshing;
    }
}

/// A part of making chunks.
#[derive(Clone, Copy, Debug)]
pub enum Part {
    Area,
    Edits,
    Elements,
}

thread_local! {
    static SPENT: Cell<Spent> = Cell::new(Spent::default());
}

/// Adds the time since `since` to `part`, on this thread.
pub fn add(part: Part, since: Instant) {
    let d = since.elapsed();
    SPENT.with(|s| {
        let mut v = s.get();
        match part {
            Part::Area => v.area += d,
            Part::Edits => v.edits += d,
            Part::Elements => v.elements += d,
        }
        s.set(v);
    });
}

/// What this thread has spent since the last `take`, and starts again from nothing.
pub fn take() -> Spent {
    SPENT.with(|s| s.replace(Spent::default()))
}
