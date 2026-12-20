//! Durable element callbacks. Each call starts from a fresh instance. Only the
//! returned record survives, and only after the engine accepts the whole change.
pub use crate::bindings::plateau::region::types::{
    Anchor, Birth, Body, Cause, Context, Definition, DefinitionInput, Fact, Failure, Form, Fragment, Life, MatureSize, Observation, Parameter, Probe, Proposal, Separation, Start, Subscriptions, Survivor,
};

pub trait Lifecycle {
    fn describe_forms(&self) -> Definition;
    fn initial(&self, input: DefinitionInput, form: u16, now: Context) -> Result<Start, Failure>;
    /// Check the exact version, length, form and values on creation, change and restore.
    fn validate_life(&self, input: DefinitionInput, current: Life) -> Result<(), Failure>;
    fn respond(&self, input: DefinitionInput, current: Life, event: Cause, now: Context) -> Result<Proposal, Failure>;

    fn describe_body(&self, _: DefinitionInput, _: Life, _: u32) -> Result<Body, Failure> {
        Err(Failure::Unavailable)
    }
    fn partition(&self, _: DefinitionInput, _: Life, _: Separation, _: Vec<Fragment>, _: Context) -> Result<Vec<Survivor>, Failure> {
        Err(Failure::Unavailable)
    }
}

#[expect(clippy::derivable_impls, reason = "wit-bindgen generates Subscriptions without Default")]
impl Default for Subscriptions {
    fn default() -> Self {
        Self { use_item: false, immersion: false, support: false, attach: false, detach: false }
    }
}

/// A version byte followed by one little-endian counter, as in the island examples.
pub fn counter(version: u8, value: u16) -> Vec<u8> {
    let [lo, hi] = value.to_le_bytes();
    vec![version, lo, hi]
}

pub fn read_counter(version: u8, state: &[u8]) -> Result<u16, Failure> {
    match state {
        &[v, lo, hi] if v == version => Ok(u16::from_le_bytes([lo, hi])),
        _ => Err(Failure::BadState),
    }
}
