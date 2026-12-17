//! The lobby relay as a `PeerTransport`, over any text WebSocket.
//!
//! `TextSocket` is the only platform piece: the browser build uses `web::BrowserSocket`
//! (web-sys); a native build needs a WebSocket client crate (not included, see the crate docs);
//! tests and tools can pipe frames any way they like.

use crate::lobby::{LobbyClientMsg, RelayClient, RelayEvent, relay_frame};
use crate::session::NetEvent;
use crate::transport::{LinkEvent, PeerTransport};

#[derive(Clone, Debug, PartialEq)]
pub enum SocketEvent {
    Open,
    Text(String),
    Closed,
}

pub trait TextSocket {
    fn send_text(&mut self, text: &str);
    fn poll(&mut self, out: &mut Vec<SocketEvent>);
    fn close(&mut self);
}

pub struct RelayTransport<S: TextSocket> {
    pub socket: S,
    pub client: RelayClient,
    open: bool,
    queued: Vec<String>,
    lobby: Vec<RelayEvent>,
}

impl<S: TextSocket> RelayTransport<S> {
    pub fn new(socket: S) -> Self {
        RelayTransport { socket, client: RelayClient::new(), open: false, queued: Vec::new(), lobby: Vec::new() }
    }

    fn send_text(&mut self, text: String) {
        if self.open {
            self.socket.send_text(&text);
        } else {
            self.queued.push(text);
        }
    }

    /// A lobby request (`list`, `create`, `join`, `update`, `leave`).
    pub fn request(&mut self, m: &LobbyClientMsg) {
        self.send_text(m.encode());
    }

    /// Lobby answers (welcome, rooms, created, joined, errors) since the last call. Peer
    /// traffic and membership go to the session through `poll` instead.
    pub fn take_lobby_events(&mut self) -> Vec<RelayEvent> {
        std::mem::take(&mut self.lobby)
    }

    /// Forward what the session wants the matchmaker to know (host `update`).
    pub fn apply(&mut self, events: &[NetEvent]) {
        for e in events {
            if let NetEvent::RoomUpdate { players, started, arena } = e {
                self.request(&LobbyClientMsg::Update { players: *players, started: *started, arena: arena.clone() });
            }
        }
    }
}

impl<S: TextSocket> PeerTransport for RelayTransport<S> {
    fn send(&mut self, to: &str, bytes: &[u8]) {
        let f = relay_frame(to, bytes);
        self.send_text(f);
    }

    fn poll(&mut self, out: &mut Vec<LinkEvent>) {
        let mut evs = Vec::new();
        self.socket.poll(&mut evs);
        for e in evs {
            match e {
                SocketEvent::Open => {
                    self.open = true;
                    for t in std::mem::take(&mut self.queued) {
                        self.socket.send_text(&t);
                    }
                }
                SocketEvent::Closed => {
                    self.open = false;
                    out.push(LinkEvent::Lost);
                }
                SocketEvent::Text(t) => match self.client.on_text(&t) {
                    Some(RelayEvent::PeerJoined { peer_id, name }) => out.push(LinkEvent::Up { peer: peer_id, name }),
                    Some(RelayEvent::PeerLeft { peer_id }) => out.push(LinkEvent::Down { peer: peer_id }),
                    Some(RelayEvent::RoomClosed) => out.push(LinkEvent::RoomClosed),
                    Some(RelayEvent::PeerData { from, bytes }) => out.push(LinkEvent::Data { peer: from, bytes }),
                    Some(other) => self.lobby.push(other),
                    None => {}
                },
            }
        }
    }
}
