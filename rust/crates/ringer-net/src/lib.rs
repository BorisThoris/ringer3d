//! Ringer 3D online play, ported from the TS game's `src/net` (protocol version 2).
//!
//! - `wire`: the peer messages (`PeerMsg`), JSON exactly as the TS clients write it.
//! - `lobby`: the lobby relay's messages (server/index.mjs) and a sans-io relay client.
//! - `session`: the sans-io session state machine: lobby, seats, start, turns, shots, desync
//!   detection with `Match::hash`, resync from snapshots, reconnects, forfeits, rematches.
//! - `transport`: the `PeerTransport` trait, `pump`, Steam framing, and `MemNet` for tests.
//! - `relay`: the relay as a `PeerTransport` over any `TextSocket`.
//! - `web` (wasm32): the browser's WebSocket as a `TextSocket`.
//! - `game`: wire config to `ringer_core::Match`, as the TS session builds it.
//! - `invite`: invite links (src/invite.ts), without the share sheet.
//!
//! Native WebSocket: not included. The relay client needs only `TextSocket`; on native the
//! smallest fit is `tungstenite` (sync, no async runtime; add `rustls` for wss://), driven
//! from a thread that forwards frames through a channel.

pub mod game;
pub mod invite;
pub mod json;
pub mod lobby;
pub mod relay;
pub mod session;
pub mod transport;
#[cfg(target_arch = "wasm32")]
pub mod web;
pub mod wire;

pub use session::{Controller, NetEvent, Outgoing, PeerId, Role, Session, SessionConfig, Stage};
pub use transport::{LinkEvent, MemNet, PeerTransport, pump};
pub use wire::{AimPreview, DecodeError, EXT_VERSION, MAX_FRAME, OnlineMatchConfig, PROTOCOL_VERSION, PeerMsg, RosterEntry, Seats, WireMap};
