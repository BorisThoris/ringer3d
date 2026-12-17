//! The lobby relay's protocol (`LobbyClientMsg` / `LobbyServerMsg` in protocol.ts, served by
//! server/index.mjs) and a sans-io client for it.
//!
//! The relay lists rooms, joins by code, forwards WebRTC signals and relays peer messages
//! between members of one room. A Rust client has no WebRTC, so it always plays through the
//! relay: a TS `PeerLink` switches to relay mode as soon as a relayed message arrives from us
//! (or after its 7 s fallback), and our side simply ignores the signals it gets.

use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::json::to_js_string;
use crate::wire::{DecodeError, MAX_FRAME, PROTOCOL_VERSION};

/// `RoomInfo`: one room in the server browser.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomInfo {
    pub id: String,
    pub code: String,
    pub name: String,
    pub arena: String,
    pub players: u32,
    pub max_players: u32,
    pub private: bool,
    pub started: bool,
    pub host_name: String,
    pub version: u32,
}

/// Client to relay (encode only: the relay is the reader).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "t")]
pub enum LobbyClientMsg {
    #[serde(rename = "list")]
    List,
    #[serde(rename = "create", rename_all = "camelCase")]
    Create { name: String, host_name: String, arena: String, max_players: u32, private: bool, version: u32 },
    #[serde(rename = "join", rename_all = "camelCase")]
    Join {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        room_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        name: String,
        version: u32,
    },
    #[serde(rename = "update")]
    Update { players: u32, started: bool, arena: String },
    #[serde(rename = "signal")]
    Signal { to: String, data: serde_json::Value },
    #[serde(rename = "relay")]
    Relay { to: String, data: Box<RawValue> },
    #[serde(rename = "leave")]
    Leave,
}

/// Relay to client.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "t")]
pub enum LobbyServerMsg {
    #[serde(rename = "welcome", rename_all = "camelCase")]
    Welcome {
        peer_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ice_servers: Option<serde_json::Value>,
    },
    #[serde(rename = "rooms")]
    Rooms { rooms: Vec<RoomInfo> },
    #[serde(rename = "created")]
    Created { room: RoomInfo },
    #[serde(rename = "joined", rename_all = "camelCase")]
    Joined { room: RoomInfo, host_id: String },
    #[serde(rename = "peer-joined", rename_all = "camelCase")]
    PeerJoined { peer_id: String, name: String },
    #[serde(rename = "peer-left", rename_all = "camelCase")]
    PeerLeft { peer_id: String },
    #[serde(rename = "room-closed")]
    RoomClosed,
    #[serde(rename = "signal")]
    Signal { from: String, data: serde_json::Value },
    /// Decoded by hand in `decode` (a raw value can't pass through serde's tagged-enum buffer).
    #[serde(rename = "relay", skip_deserializing)]
    Relay { from: String, data: Box<RawValue> },
    #[serde(rename = "error")]
    Error { message: String },
    #[serde(other)]
    Unknown,
}

impl LobbyClientMsg {
    pub fn encode(&self) -> String {
        to_js_string(self)
    }
    pub fn create(name: &str, host_name: &str, arena: &str, max_players: u32, private: bool) -> Self {
        LobbyClientMsg::Create { name: name.into(), host_name: host_name.into(), arena: arena.into(), max_players, private, version: PROTOCOL_VERSION }
    }
    pub fn join_code(code: &str, name: &str) -> Self {
        LobbyClientMsg::Join { room_id: None, code: Some(code.to_uppercase()), name: name.into(), version: PROTOCOL_VERSION }
    }
    pub fn join_room(room_id: &str, name: &str) -> Self {
        LobbyClientMsg::Join { room_id: Some(room_id.into()), code: None, name: name.into(), version: PROTOCOL_VERSION }
    }
}

impl LobbyServerMsg {
    pub fn decode(text: &str) -> Result<LobbyServerMsg, DecodeError> {
        if text.len() > MAX_FRAME {
            return Err(DecodeError::TooLarge(text.len()));
        }
        #[derive(Deserialize)]
        struct Peek<'a> {
            #[serde(borrow)]
            t: std::borrow::Cow<'a, str>,
        }
        #[derive(Deserialize)]
        struct RelayIn {
            from: String,
            data: Box<RawValue>,
        }
        let peek: Peek = serde_json::from_str(text).map_err(|e| DecodeError::Json(e.to_string()))?;
        if peek.t == "relay" {
            let r: RelayIn = serde_json::from_str(text).map_err(|e| DecodeError::Fields(e.to_string()))?;
            return Ok(LobbyServerMsg::Relay { from: r.from, data: r.data });
        }
        serde_json::from_str(text).map_err(|e| DecodeError::Fields(e.to_string()))
    }
    pub fn encode(&self) -> String {
        to_js_string(self)
    }
}

/// Wrap an encoded peer message for the relay: `{"t":"relay","to":…,"data":…}`, byte for byte
/// what `JSON.stringify` writes for the TS `LobbyClient.send({ t: 'relay', to, data })`.
pub fn relay_frame(to: &str, peer_msg: &[u8]) -> String {
    let to = serde_json::to_string(to).expect("string");
    let data = std::str::from_utf8(peer_msg).expect("peer messages are UTF-8 JSON");
    format!("{{\"t\":\"relay\",\"to\":{to},\"data\":{data}}}")
}

/// What the relay client tells its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum RelayEvent {
    /// The relay gave us our peer id: the session's `my_id`.
    Welcome { peer_id: String },
    Rooms(Vec<RoomInfo>),
    Created(RoomInfo),
    Joined { room: RoomInfo, host_id: String },
    PeerJoined { peer_id: String, name: String },
    PeerLeft { peer_id: String },
    RoomClosed,
    /// A relayed peer message, still encoded (feed it to `Session::receive`).
    PeerData { from: String, bytes: Vec<u8> },
    Error { message: String },
}

/// Sans-io client for the lobby relay: text frames in, events out; requests out as text frames.
#[derive(Default)]
pub struct RelayClient {
    pub peer_id: Option<String>,
    pub ice_servers: Option<serde_json::Value>,
    /// Frames from the relay that didn't parse (ignored, as the TS client does).
    pub refused: u32,
}

impl RelayClient {
    pub fn new() -> Self {
        Self::default()
    }

    /// One text frame from the relay.
    pub fn on_text(&mut self, text: &str) -> Option<RelayEvent> {
        let Ok(m) = LobbyServerMsg::decode(text) else {
            self.refused += 1;
            return None;
        };
        Some(match m {
            LobbyServerMsg::Welcome { peer_id, ice_servers } => {
                self.peer_id = Some(peer_id.clone());
                self.ice_servers = ice_servers;
                RelayEvent::Welcome { peer_id }
            }
            LobbyServerMsg::Rooms { rooms } => RelayEvent::Rooms(rooms),
            LobbyServerMsg::Created { room } => RelayEvent::Created(room),
            LobbyServerMsg::Joined { room, host_id } => RelayEvent::Joined { room, host_id },
            LobbyServerMsg::PeerJoined { peer_id, name } => RelayEvent::PeerJoined { peer_id, name },
            LobbyServerMsg::PeerLeft { peer_id } => RelayEvent::PeerLeft { peer_id },
            LobbyServerMsg::RoomClosed => RelayEvent::RoomClosed,
            LobbyServerMsg::Relay { from, data } => RelayEvent::PeerData { from, bytes: data.get().as_bytes().to_vec() },
            LobbyServerMsg::Error { message } => RelayEvent::Error { message },
            // WebRTC offers/answers/ICE: we only ever play through the relay.
            LobbyServerMsg::Signal { .. } | LobbyServerMsg::Unknown => return None,
        })
    }
}
