//! The peer protocol, as `src/net/protocol.ts` defines it (PROTOCOL_VERSION 2).
//!
//! Every message is one JSON object tagged by `t`. Field order and names follow the TS object
//! literals so the encoding is byte-identical to `JSON.stringify` (see `json.rs`).
//!
//! Rust-only extensions (`ack`, `forfeit`, `rematch`, `resumeToken`, `seatBack`) are new `t`
//! values. A TS peer passes unknown `t` values to its game session, which ignores them, and
//! they are only sent to a peer that advertised `ext` in its `hello` / `roster`, so the TS
//! clients see exactly the protocol they speak. The version stays 2.

use std::fmt;

use ringer_core::maps::Difficulty;
use ringer_core::{MatchSnapshot, Piece, PlayerInfo, Shot};
use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::json::to_js_string;

/// `PROTOCOL_VERSION` in protocol.ts. The relay refuses joins across versions and a host kicks
/// a guest whose `hello` carries another one.
pub const PROTOCOL_VERSION: u32 = 2;
/// The Rust extension level a peer advertises in `hello.ext` / `roster.ext`.
pub const EXT_VERSION: u32 = 1;
/// The lobby relay's WebSocket `maxPayload` (server/index.mjs): no frame may be bigger.
pub const MAX_FRAME: usize = 64 * 1024;

fn is_false(b: &bool) -> bool {
    !*b
}

/// One seat in the lobby list (`RosterEntry`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterEntry {
    pub peer_id: String,
    pub name: String,
    pub marble: String,
    pub ready: bool,
    pub is_host: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_bot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_profile: Option<String>,
    /// Rust extension: the player's versus tag (`ringer_core::profile::Tag::encode`: level,
    /// aura, rarest marble, supporter), checked with `Tag::decode` by the host. Absent from TS
    /// clients, ignored by them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// A remote player's live aim (`AimPreview`), sent at most ~11 times a second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AimPreview {
    pub place_angle: f64,
    pub aim_angle: f64,
    pub power: f64,
    pub spin: f64,
}

/// The generated map as the TS `MapDef` carries it on the wire: flat, the spec then the pieces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireMap {
    /// A field id. Kept as a string: legacy ids exist (see `ringer_core::arenas::arena_id`).
    pub arena: String,
    pub difficulty: Difficulty,
    pub seed: u32,
    pub name: String,
    pub pieces: Vec<Piece>,
}

/// `OnlineMatchConfig`: everything a peer needs to build the same `Match`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnlineMatchConfig {
    /// `(Math.random() * 2 ** 31) | 0` in TS. Read as i64 and wrapped like JS `>>> 0`.
    pub seed: i64,
    pub arena: String,
    pub players: Vec<PlayerInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub map: Option<WireMap>,
}

/// `Record<string, number>` peer id to seat, kept in insertion order like a JS object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seats(pub Vec<(String, u32)>);

impl Seats {
    pub fn get(&self, peer: &str) -> Option<u32> {
        self.0.iter().find(|(p, _)| p == peer).map(|(_, s)| *s)
    }
    pub fn peer_of(&self, seat: u32) -> Option<&str> {
        self.0.iter().find(|(_, s)| *s == seat).map(|(p, _)| p.as_str())
    }
    pub fn insert(&mut self, peer: &str, seat: u32) {
        match self.0.iter_mut().find(|(p, _)| p == peer) {
            Some(e) => e.1 = seat,
            None => self.0.push((peer.to_string(), seat)),
        }
    }
    /// Move a seat to another peer id (a player who came back on a new connection).
    pub fn rebind(&mut self, seat: u32, new_peer: &str) {
        self.0.retain(|(p, s)| *s != seat && p != new_peer);
        self.0.push((new_peer.to_string(), seat));
    }
}

impl Serialize for Seats {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            m.serialize_entry(k, v)?;
        }
        m.end()
    }
}

impl<'de> Deserialize<'de> for Seats {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Seats;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("an object of peer id to seat")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Seats, A::Error> {
                let mut v = Vec::new();
                while let Some((k, s)) = a.next_entry::<String, u32>()? {
                    v.push((k, s));
                }
                Ok(Seats(v))
            }
        }
        d.deserialize_map(V)
    }
}

/// A returning player's claim on their seat (Rust extension, inside `hello`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resume {
    pub seat: u32,
    pub token: String,
}

/// `PeerMsg`: everything peers say to each other, over a direct link or through the relay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum PeerMsg {
    /// Guest to host, first thing on a new link.
    #[serde(rename = "hello")]
    Hello {
        name: String,
        marble: String,
        version: u32,
        /// Rust extension level (absent from TS clients).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ext: Option<u32>,
        /// Rust extension: take back a seat in a running match.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume: Option<Resume>,
        /// Rust extension: the guest's versus tag (see [`RosterEntry::tag`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tag: Option<String>,
    },
    /// Host to everyone: the lobby.
    #[serde(rename = "roster")]
    Roster {
        roster: Vec<RosterEntry>,
        arena: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        difficulty: Option<Difficulty>,
        #[serde(rename = "mapSeed", default, skip_serializing_if = "Option::is_none")]
        map_seed: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ext: Option<u32>,
    },
    #[serde(rename = "ready")]
    Ready { ready: bool },
    /// Host to everyone: the match is on.
    #[serde(rename = "start")]
    Start { config: OnlineMatchConfig, seats: Seats },
    #[serde(rename = "aim")]
    Aim { seat: u32, aim: AimPreview },
    /// `n` is the match's `shotsTaken` before this shot. Shots go raw; `Match::shoot` quantizes.
    #[serde(rename = "shot")]
    Shot { seat: u32, n: u32, shot: Shot },
    /// Guest to host after shot `n` (= `shotsTaken` after it) has settled.
    #[serde(rename = "hash")]
    Hash { n: u32, hash: String },
    /// Host to one guest whose hash disagreed: the host's settled match.
    #[serde(rename = "sync")]
    Sync { n: u32, snapshot: MatchSnapshot },
    #[serde(rename = "emote")]
    Emote { seat: u32, id: String },
    /// Host to everyone: the seat's player is gone, the host's bot plays it.
    #[serde(rename = "seatLost")]
    SeatLost {
        seat: u32,
        #[serde(rename = "botProfile")]
        bot_profile: String,
    },
    #[serde(rename = "kick")]
    Kick { reason: String },
    #[serde(rename = "ping")]
    Ping { ts: f64 },
    #[serde(rename = "pong")]
    Pong { ts: f64 },

    // ---- Rust extensions (never sent to a peer without `ext`) ----
    /// Host to the guest whose shot `n` it accepted.
    #[serde(rename = "ack")]
    Ack { n: u32 },
    /// A player gives up their seat (guest to host, then host to everyone).
    #[serde(rename = "forfeit")]
    Forfeit { seat: u32 },
    /// After a match: a seat wants another one (guest to host, host to everyone).
    #[serde(rename = "rematch")]
    Rematch { seat: u32, ready: bool },
    /// Host to one guest: the token that lets it take its seat back after a reconnect.
    #[serde(rename = "resumeToken")]
    ResumeToken { seat: u32, token: String },
    /// Host to everyone: a lost seat's player is back (the bot stops).
    #[serde(rename = "seatBack")]
    SeatBack { seat: u32 },

    /// A message type this build doesn't know (a newer peer). Ignored, like the TS session does.
    #[serde(other)]
    Unknown,
}

impl PeerMsg {
    pub fn tag(&self) -> &'static str {
        match self {
            PeerMsg::Hello { .. } => "hello",
            PeerMsg::Roster { .. } => "roster",
            PeerMsg::Ready { .. } => "ready",
            PeerMsg::Start { .. } => "start",
            PeerMsg::Aim { .. } => "aim",
            PeerMsg::Shot { .. } => "shot",
            PeerMsg::Hash { .. } => "hash",
            PeerMsg::Sync { .. } => "sync",
            PeerMsg::Emote { .. } => "emote",
            PeerMsg::SeatLost { .. } => "seatLost",
            PeerMsg::Kick { .. } => "kick",
            PeerMsg::Ping { .. } => "ping",
            PeerMsg::Pong { .. } => "pong",
            PeerMsg::Ack { .. } => "ack",
            PeerMsg::Forfeit { .. } => "forfeit",
            PeerMsg::Rematch { .. } => "rematch",
            PeerMsg::ResumeToken { .. } => "resumeToken",
            PeerMsg::SeatBack { .. } => "seatBack",
            PeerMsg::Unknown => "?",
        }
    }

    /// Part of the TS protocol (safe to send to any peer).
    pub fn is_core(&self) -> bool {
        !matches!(self, PeerMsg::Ack { .. } | PeerMsg::Forfeit { .. } | PeerMsg::Rematch { .. } | PeerMsg::ResumeToken { .. } | PeerMsg::SeatBack { .. } | PeerMsg::Unknown)
    }

    /// `JSON.stringify(msg)`.
    pub fn encode(&self) -> Vec<u8> {
        to_js_string(self).into_bytes()
    }

    /// Parse one message. Refuses oversize frames, non-JSON, non-objects, a missing `t` and
    /// known types with missing or mistyped fields. An unknown `t` decodes to `Unknown`.
    pub fn decode(bytes: &[u8]) -> Result<PeerMsg, DecodeError> {
        if bytes.len() > MAX_FRAME {
            return Err(DecodeError::TooLarge(bytes.len()));
        }
        let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| DecodeError::Json(e.to_string()))?;
        let Some(obj) = v.as_object() else { return Err(DecodeError::NotObject) };
        match obj.get("t") {
            Some(serde_json::Value::String(_)) => {}
            _ => return Err(DecodeError::NoTag),
        }
        // Parse from the bytes, not the Value: the Value path would round floats through
        // serde_json's Number twice; from_slice with float_roundtrip is exact.
        serde_json::from_slice(bytes).map_err(|e| DecodeError::Fields(e.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DecodeError {
    TooLarge(usize),
    Json(String),
    NotObject,
    NoTag,
    /// A known `t` whose fields don't match the protocol.
    Fields(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            DecodeError::TooLarge(n) => write!(f, "frame of {n} bytes is over the {MAX_FRAME} byte limit"),
            DecodeError::Json(e) => write!(f, "not JSON: {e}"),
            DecodeError::NotObject => f.write_str("not a JSON object"),
            DecodeError::NoTag => f.write_str("no string `t`"),
            DecodeError::Fields(e) => write!(f, "bad fields: {e}"),
        }
    }
}

impl std::error::Error for DecodeError {}
