//! What a living element is told when it wakes besides wet and occupied (ISLAND_PLAN.md, I5): the
//! season, the light, the warmth, the damp and its kin near by. Read once, at the wake, from what
//! the world knows; nothing is computed for an element that sleeps.
use super::World;
use crate::compose::PlacedElement;
use crate::wasm::life::Fact;

impl World {
    pub(super) fn sense(&self, _pl: &PlacedElement, _need: Fact, _at: [f32; 3]) -> Option<f32> {
        None
    }
}
