//! The peer transports the online session runs over, behind one enum so the driver holds one
//! value (a non-send resource: `MemLink` is `Rc`, the browser socket holds JS closures).
//!
//! - `Mem`: ringer-net's in-memory links (tests, the screenshot tour).
//! - `Platform`: Steam P2P through ringer-steam (`Platform::send` / `PlatformEvent::Message`),
//!   framed like the TS Steam build (`steam_frame`), lobby membership as links. It never calls
//!   the platform itself: sends are queued and flushed by a system that holds the platform, and
//!   received events are pushed in from the platform's fan-out. On `NullPlatform` it runs over a
//!   `NullHub`, so two players in one process play exactly as over Steam.
//! - `Relay`: the lobby relay (server/index.mjs) over a text WebSocket: the browser's on the web.
//!   Native builds have no WebSocket client in the workspace, so there it reports why it can't.

use ringer_net::relay::{RelayTransport, SocketEvent, TextSocket};
use ringer_net::transport::{MemLink, SteamFrame, steam_bye, steam_frame, steam_unframe};
use ringer_net::{LinkEvent, PeerTransport};
use ringer_steam::{LobbyChange, PlatformEvent};

/// P2P channel online play uses.
pub const CHANNEL: u32 = 0;

/// Steam (or NullHub) lobby P2P.
pub struct PlatformLink {
    pub lobby: u64,
    pub me: u64,
    /// The match host (the lobby's owner when we joined); None when we are the host.
    pub host: Option<u64>,
    /// Bytes to send: (to, framed bytes).
    pub outbox: Vec<(u64, Vec<u8>)>,
    inbox: Vec<LinkEvent>,
}

impl PlatformLink {
    pub fn new(lobby: u64, me: u64, host: Option<u64>) -> Self {
        PlatformLink { lobby, me, host, outbox: Vec::new(), inbox: Vec::new() }
    }

    /// A peer is in the lobby (on join: the members already there).
    pub fn member_up(&mut self, user: u64, name: &str) {
        if user != self.me {
            self.inbox.push(LinkEvent::Up { peer: user.to_string(), name: name.into() });
        }
    }

    /// Feed one platform event (called with every `PlatformMsg` before the session pump).
    pub fn feed(&mut self, e: &PlatformEvent) {
        match e {
            PlatformEvent::Message { from, channel, data } if *channel == CHANNEL => match steam_unframe(data) {
                Ok(SteamFrame::Msg(bytes)) => self.inbox.push(LinkEvent::Data { peer: from.to_string(), bytes }),
                Ok(SteamFrame::Bye) => self.inbox.push(LinkEvent::Down { peer: from.to_string() }),
                Err(_) => {}
            },
            PlatformEvent::LobbyMember { lobby, user, change } if *lobby == self.lobby && *user != self.me => match change {
                LobbyChange::Entered => self.inbox.push(LinkEvent::Up { peer: user.to_string(), name: user.to_string() }),
                LobbyChange::Left => {
                    self.inbox.push(LinkEvent::Down { peer: user.to_string() });
                    // The host left: the room is gone (Steam hands the lobby to someone else,
                    // but the match's host was the owner).
                    if self.host == Some(*user) {
                        self.inbox.push(LinkEvent::RoomClosed);
                    }
                }
            },
            _ => {}
        }
    }
}

impl PeerTransport for PlatformLink {
    fn send(&mut self, to: &str, bytes: &[u8]) {
        if let Ok(id) = to.parse::<u64>() {
            self.outbox.push((id, steam_frame(bytes)));
        }
    }
    fn poll(&mut self, out: &mut Vec<LinkEvent>) {
        out.append(&mut self.inbox);
    }
    fn close_peer(&mut self, peer: &str) {
        if let Ok(id) = peer.parse::<u64>() {
            self.outbox.push((id, steam_bye()));
        }
    }
}

/// Any text socket, boxed (the browser's, or one a native build supplies).
pub struct DynSocket(pub Box<dyn TextSocket>);

impl TextSocket for DynSocket {
    fn send_text(&mut self, text: &str) {
        self.0.send_text(text)
    }
    fn poll(&mut self, out: &mut Vec<SocketEvent>) {
        self.0.poll(out)
    }
    fn close(&mut self) {
        self.0.close()
    }
}

/// Open a WebSocket to the lobby relay.
pub fn connect_relay(url: &str) -> Result<RelayTransport<DynSocket>, String> {
    #[cfg(target_arch = "wasm32")]
    {
        ringer_net::web::BrowserSocket::connect(url).map(|s| RelayTransport::new(DynSocket(Box::new(s)))).map_err(|e| format!("Couldn't reach the lobby server ({e:?})."))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Err(format!("This build can't reach the lobby server at {url}: online play here needs Steam (or the web build)."))
    }
}

pub enum Transport {
    None,
    Mem(MemLink),
    Platform(PlatformLink),
    Relay(RelayTransport<DynSocket>),
}

impl PeerTransport for Transport {
    fn send(&mut self, to: &str, bytes: &[u8]) {
        match self {
            Transport::None => {}
            Transport::Mem(t) => t.send(to, bytes),
            Transport::Platform(t) => t.send(to, bytes),
            Transport::Relay(t) => t.send(to, bytes),
        }
    }
    fn poll(&mut self, out: &mut Vec<LinkEvent>) {
        match self {
            Transport::None => {}
            Transport::Mem(t) => t.poll(out),
            Transport::Platform(t) => t.poll(out),
            Transport::Relay(t) => t.poll(out),
        }
    }
    fn close_peer(&mut self, peer: &str) {
        match self {
            Transport::None => {}
            Transport::Mem(t) => t.close_peer(peer),
            Transport::Platform(t) => t.close_peer(peer),
            Transport::Relay(t) => t.close_peer(peer),
        }
    }
}
