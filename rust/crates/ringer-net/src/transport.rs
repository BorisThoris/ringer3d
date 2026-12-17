//! Transports carry encoded peer messages between peer ids. The session never sees them.
//!
//! - `PeerTransport`: what a transport offers (Steam P2P in ringer-steam, the lobby relay in
//!   `relay.rs`, the in-memory `MemNet` for tests).
//! - `pump`: one turn of the loop: transport events into the session, the session's output out.
//! - Steam framing: the TS Steam build wraps every message as `{"k":"msg","m":…}` or
//!   `{"k":"bye"}` (steamMatchmaker.ts); `steam_frame` / `steam_unframe` speak that, so a Rust
//!   Steam client can play a TS Steam client.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;

use serde::Deserialize;
use serde_json::value::RawValue;

use crate::session::{NetEvent, Session};
use crate::wire::{DecodeError, MAX_FRAME};

#[derive(Clone, Debug, PartialEq)]
pub enum LinkEvent {
    /// A peer joined / its link came up (`name` as the matchmaker knows it).
    Up { peer: String, name: String },
    Down { peer: String },
    /// One complete encoded `PeerMsg`.
    Data { peer: String, bytes: Vec<u8> },
    /// The room is gone (relay `room-closed`, Steam lobby owner left).
    RoomClosed,
    /// The transport itself died (socket closed): every link is down.
    Lost,
}

pub trait PeerTransport {
    fn send(&mut self, to: &str, bytes: &[u8]);
    fn poll(&mut self, out: &mut Vec<LinkEvent>);
    /// Drop one link (after a kick). Default: nothing (the relay can't close a peer for us).
    fn close_peer(&mut self, _peer: &str) {}
}

/// Feed the transport's events to the session, advance its clock, send what it queued.
/// Returns the session's events for the game.
pub fn pump<T: PeerTransport + ?Sized>(s: &mut Session, t: &mut T, now: u64) -> Vec<NetEvent> {
    let mut evs = Vec::new();
    t.poll(&mut evs);
    for e in evs {
        match e {
            LinkEvent::Up { peer, name } => s.peer_joined(&peer, &name, now),
            LinkEvent::Down { peer } => s.peer_left(&peer, now),
            LinkEvent::Data { peer, bytes } => s.receive(&peer, &bytes, now),
            LinkEvent::RoomClosed => s.room_closed(),
            LinkEvent::Lost => s.transport_lost(now),
        }
    }
    s.tick(now);
    for o in s.drain_outgoing() {
        t.send(&o.to, &o.bytes);
    }
    let events = s.drain_events();
    for e in &events {
        if let NetEvent::ClosePeer { peer } = e {
            t.close_peer(peer);
        }
    }
    events
}

// ---- Steam framing (steamMatchmaker.ts `Wire`) -----------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum SteamFrame {
    Msg(Vec<u8>),
    Bye,
}

/// `JSON.stringify({ k: 'msg', m })` around an encoded peer message.
pub fn steam_frame(peer_msg: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(peer_msg.len() + 16);
    v.extend_from_slice(b"{\"k\":\"msg\",\"m\":");
    v.extend_from_slice(peer_msg);
    v.push(b'}');
    v
}

pub fn steam_bye() -> Vec<u8> {
    b"{\"k\":\"bye\"}".to_vec()
}

pub fn steam_unframe(bytes: &[u8]) -> Result<SteamFrame, DecodeError> {
    if bytes.len() > MAX_FRAME {
        return Err(DecodeError::TooLarge(bytes.len()));
    }
    #[derive(Deserialize)]
    struct W<'a> {
        k: &'a str,
        #[serde(borrow, default)]
        m: Option<&'a RawValue>,
    }
    let w: W = serde_json::from_slice(bytes).map_err(|e| DecodeError::Json(e.to_string()))?;
    match (w.k, w.m) {
        ("msg", Some(m)) => Ok(SteamFrame::Msg(m.get().as_bytes().to_vec())),
        ("bye", _) => Ok(SteamFrame::Bye),
        _ => Err(DecodeError::Fields(format!("steam frame kind `{}`", w.k))),
    }
}

// ---- In-memory network (tests, local play, bots) --------------------------------------------

#[derive(Default)]
struct MemInner {
    queues: BTreeMap<String, VecDeque<LinkEvent>>,
    /// Pairs whose link is down (both directions).
    cut: BTreeSet<(String, String)>,
    /// Frames sent so far (for tests that watch the wire).
    pub log: Vec<(String, String, Vec<u8>)>,
}

/// A hub of in-memory links. Delivery is ordered and lossless while a pair isn't cut.
#[derive(Clone, Default)]
pub struct MemNet(Rc<RefCell<MemInner>>);

fn pair(a: &str, b: &str) -> (String, String) {
    if a < b { (a.into(), b.into()) } else { (b.into(), a.into()) }
}

impl MemNet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn endpoint(&self, id: &str) -> MemLink {
        self.0.borrow_mut().queues.entry(id.into()).or_default();
        MemLink { net: self.clone(), id: id.into() }
    }

    fn push(&self, to: &str, e: LinkEvent) {
        self.0.borrow_mut().queues.entry(to.into()).or_default().push_back(e);
    }

    /// `b` joins `a`'s room: both see the other come up.
    pub fn connect(&self, a: &str, a_name: &str, b: &str, b_name: &str) {
        self.0.borrow_mut().cut.remove(&pair(a, b));
        self.push(a, LinkEvent::Up { peer: b.into(), name: b_name.into() });
        self.push(b, LinkEvent::Up { peer: a.into(), name: a_name.into() });
    }

    /// The link drops: both sides are told, traffic between them is lost until `heal`.
    pub fn cut(&self, a: &str, b: &str) {
        self.0.borrow_mut().cut.insert(pair(a, b));
        self.push(a, LinkEvent::Down { peer: b.into() });
        self.push(b, LinkEvent::Down { peer: a.into() });
    }

    /// The link drops silently: traffic is lost, nobody is told (silence detection's job).
    pub fn blackhole(&self, a: &str, b: &str) {
        self.0.borrow_mut().cut.insert(pair(a, b));
    }

    pub fn heal(&self, a: &str, a_name: &str, b: &str, b_name: &str) {
        self.connect(a, a_name, b, b_name);
    }

    /// Restore traffic without telling either side (end of a `blackhole`).
    pub fn unblackhole(&self, a: &str, b: &str) {
        self.0.borrow_mut().cut.remove(&pair(a, b));
    }

    /// Put raw bytes on `to`'s link as if `from` sent them.
    pub fn inject(&self, from: &str, to: &str, bytes: &[u8]) {
        self.push(to, LinkEvent::Data { peer: from.into(), bytes: bytes.to_vec() });
    }

    /// Every frame sent so far: (from, to, bytes).
    pub fn log(&self) -> Vec<(String, String, Vec<u8>)> {
        self.0.borrow().log.clone()
    }
}

pub struct MemLink {
    net: MemNet,
    pub id: String,
}

impl PeerTransport for MemLink {
    fn send(&mut self, to: &str, bytes: &[u8]) {
        let mut n = self.net.0.borrow_mut();
        if n.cut.contains(&pair(&self.id, to)) {
            return;
        }
        n.log.push((self.id.clone(), to.into(), bytes.to_vec()));
        n.queues.entry(to.into()).or_default().push_back(LinkEvent::Data { peer: self.id.clone(), bytes: bytes.to_vec() });
    }

    fn poll(&mut self, out: &mut Vec<LinkEvent>) {
        let mut n = self.net.0.borrow_mut();
        if let Some(q) = n.queues.get_mut(&self.id) {
            out.extend(q.drain(..));
        }
    }

    fn close_peer(&mut self, peer: &str) {
        self.net.cut(&self.id, peer);
    }
}
