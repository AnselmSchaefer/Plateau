//! Plateau over a network (`WORLD_PLAN.md`, R5 and R6). The engine's `session` says what a shared world is:
//! submissions put in order, lines everyone applies. This crate carries them: a **server** (`server`,
//! the program `plateau-server`) runs the session, its clock and its save; a **client** (`client`)
//! joins it, for a window to show or for a player without one (`plateau-bot`).
//!
//! - **What goes between them** (`talk`) is JSON in WebSocket messages, and modules' bytes as they
//!   are. Neither side trusts what it reads: a message is read into its type or the connection ends.
//! - **Modules** (`files`) are named by their hash. The server says which its world is made of and may
//!   be built with; a client fetches what it has not got, checks it, and opens the world from a
//!   folder of just those. They run in the engine's sandbox, as any module does.
//! - **No one slows it for the rest**: each player's submissions wait in their own queue and are taken
//!   in turn, so many a second and for so much of the server's time; their elements' scripts have so
//!   much fuel a tick (in the world itself: `wasm::FUEL_PER_PLAYER_TICK`).
//! - **A connection lost** is taken up again where it was, if soon enough (`Session::resume`); if not,
//!   the player leaves the world, what they carried put down. A client that comes in again asks once
//!   more for what the server never answered, or lost as it broke down, and says what is lost all the
//!   same (`left`).
//! - **What players show each other** (`shows`): the tool in hand, what they aim, what they say. It is
//!   no part of the world, and goes beside its lines.
//!
//! Nothing here is secret on the way: it is for a home's own network, or within a tunnel.

pub mod client;
pub mod files;
pub mod left;
pub mod server;
pub mod shows;
pub mod spans;
pub mod talk;
pub mod wander;

/// The port a server listens on if it is told no other.
pub const PORT: u16 = 7528;
