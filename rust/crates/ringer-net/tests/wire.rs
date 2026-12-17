//! The wire format against the TS game's own output (tests/golden/wire.json, written by
//! `JSON.stringify` in the TS code base from a real generated map and a real `Match`).

use ringer_core::maps::Difficulty;
use ringer_core::{Phase, PlayerInfo, PlayerKind};
use ringer_net::game::{build_match, wire_map};
use ringer_net::json::to_js_string;
use ringer_net::lobby::{LobbyClientMsg, LobbyServerMsg, RelayClient, RelayEvent, RoomInfo, relay_frame};
use ringer_net::transport::{SteamFrame, steam_frame, steam_unframe};
use ringer_net::{DecodeError, MAX_FRAME, OnlineMatchConfig, PROTOCOL_VERSION, PeerMsg, Seats};
use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Deserialize)]
struct Golden {
    #[serde(rename = "protocolVersion")]
    protocol_version: u32,
    messages: Vec<Named>,
    matches: Vec<GoldenMatch>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
    json: String,
}

#[derive(Deserialize)]
struct GoldenMatch {
    config: String,
    steps: Vec<Step>,
    snapshot: String,
}

#[derive(Deserialize)]
struct Step {
    n: u32,
    seat: usize,
    shot: ringer_core::Shot,
    hash: String,
}

fn golden() -> Golden {
    serde_json::from_str(include_str!("golden/wire.json")).unwrap()
}

fn msg<'a>(g: &'a Golden, name: &str) -> &'a str {
    &g.messages.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no golden {name}")).json
}

fn same_json(a: &str, b: &str) {
    let va: serde_json::Value = serde_json::from_str(a).unwrap();
    let vb: serde_json::Value = serde_json::from_str(b).unwrap();
    assert_eq!(va, vb);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn protocol_version_matches_ts() {
    assert_eq!(golden().protocol_version, PROTOCOL_VERSION);
}

/// Every peer message the TS game writes decodes, and encodes back to the same bytes.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn peer_messages_round_trip_byte_for_byte() {
    let g = golden();
    let mut n = 0;
    for m in g.messages.iter().filter(|m| !m.name.starts_with("c-") && !m.name.starts_with("s-") && !m.name.starts_with("steam-")) {
        let decoded = PeerMsg::decode(m.json.as_bytes()).unwrap_or_else(|e| panic!("{}: {e}", m.name));
        assert!(decoded.is_core(), "{}", m.name);
        let back = String::from_utf8(decoded.encode()).unwrap();
        assert_eq!(back, m.json, "{} re-encodes differently", m.name);
        n += 1;
    }
    assert!(n >= 20, "only {n} peer goldens");
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn decoded_fields_mean_what_ts_meant() {
    let g = golden();
    match PeerMsg::decode(msg(&g, "hello-v1").as_bytes()).unwrap() {
        PeerMsg::Hello { version, ext, resume, .. } => assert_eq!((version, ext, resume), (1, None, None)),
        m => panic!("{m:?}"),
    }
    match PeerMsg::decode(msg(&g, "roster").as_bytes()).unwrap() {
        PeerMsg::Roster { roster, difficulty, map_seed, ext, .. } => {
            assert_eq!(roster.len(), 3);
            assert!(roster[2].is_bot && roster[2].bot_profile.as_deref() == Some("skilled"));
            assert!(!roster[1].is_bot && roster[0].is_host);
            assert_eq!((difficulty, map_seed, ext), (Some(Difficulty::Hard), Some(42), None));
        }
        m => panic!("{m:?}"),
    }
    match PeerMsg::decode(msg(&g, "roster-old").as_bytes()).unwrap() {
        PeerMsg::Roster { difficulty, map_seed, arena, .. } => assert_eq!((difficulty, map_seed, arena.as_str()), (None, None, "schoolyard")),
        m => panic!("{m:?}"),
    }
    match PeerMsg::decode(msg(&g, "pong").as_bytes()).unwrap() {
        PeerMsg::Pong { ts } => assert_eq!(ts, 1e21),
        m => panic!("{m:?}"),
    }
    // An old host's start (no map) still builds a match: the legacy field maps to a real one.
    match PeerMsg::decode(msg(&g, "start-nomap").as_bytes()).unwrap() {
        PeerMsg::Start { config, seats } => {
            assert!(config.map.is_none());
            assert_eq!(seats.get("guest-2"), Some(1));
            let m = build_match(&config);
            assert_eq!(m.phase, Phase::Aim);
            assert!(!m.config.pieces.is_empty());
        }
        m => panic!("{m:?}"),
    }
}

/// The TS-built start config builds the same Match in Rust: replaying the TS shots gives the TS
/// hashes, and the final snapshot encodes to the TS bytes.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn ts_matches_replay_to_the_same_hashes() {
    let g = golden();
    for gm in &g.matches {
        let PeerMsg::Start { config, .. } = PeerMsg::decode(gm.config.as_bytes()).unwrap() else { panic!() };
        let mut m = build_match(&config);
        m.start();
        for s in &gm.steps {
            assert_eq!((m.shots_taken, m.current), (s.n, s.seat));
            assert!(m.shoot(&s.shot));
            m.finish_shot();
            assert_eq!(m.hash(), s.hash, "{} shot {}", config.arena, s.n);
        }
        assert_eq!(to_js_string(&m.snapshot()), gm.snapshot, "{} snapshot bytes", config.arena);
    }
}

/// A Rust host's start message is the TS host's, byte for byte (map generation included).
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn rust_start_equals_ts_start() {
    let g = golden();
    let players = vec![
        PlayerInfo { id: "host-1".into(), name: "Hosty".into(), marble: "ember".into(), kind: PlayerKind::Human, bot_profile: None },
        PlayerInfo { id: "guest-2".into(), name: "Gus".into(), marble: "tide".into(), kind: PlayerKind::Human, bot_profile: None },
        PlayerInfo { id: "bot-1".into(), name: "Robo".into(), marble: "jade".into(), kind: PlayerKind::Bot, bot_profile: Some("skilled".into()) },
    ];
    let seats = Seats(vec![("host-1".into(), 0), ("guest-2".into(), 1), ("bot-1".into(), 2)]);
    for (arena, diff, map_seed, seed) in [("minigolf", Difficulty::Hard, 7, 123456789), ("desk", Difficulty::Medium, 3, 2024), ("sand", Difficulty::Easy, 11, 99)] {
        let config = OnlineMatchConfig { seed, arena: arena.into(), players: players.clone(), map: Some(wire_map(arena, diff, map_seed)) };
        let mine = String::from_utf8(PeerMsg::Start { config, seats: seats.clone() }.encode()).unwrap();
        assert_eq!(mine, msg(&g, &format!("start-{arena}")), "{arena}");
    }
}

/// The relay's 64 KiB frame limit: the biggest start (hard maps) and syncs fit, wrapped.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn biggest_messages_fit_a_relay_frame() {
    let players: Vec<PlayerInfo> = (0..4).map(|i| PlayerInfo { id: format!("00000000-0000-4000-8000-00000000000{i}"), name: "A fourteen chr".into(), marble: "ironside".into(), kind: PlayerKind::Human, bot_profile: None }).collect();
    let mut seats = Seats::default();
    for (i, p) in players.iter().enumerate() {
        seats.insert(&p.id, i as u32);
    }
    let mut biggest = 0;
    for arena in ringer_core::maps::ArenaId::ALL {
        for seed in 0..40 {
            let config = OnlineMatchConfig { seed: 2147483647, arena: arena.id().into(), players: players.clone(), map: Some(wire_map(arena.id(), Difficulty::Hard, seed)) };
            let bytes = PeerMsg::Start { config: config.clone(), seats: seats.clone() }.encode();
            let framed = relay_frame(&players[0].id, &bytes);
            biggest = biggest.max(framed.len());
            assert!(framed.len() < MAX_FRAME, "{} seed {seed}: {} bytes", arena.id(), framed.len());
            if seed == 0 {
                let m = build_match(&config);
                let sync = PeerMsg::Sync { n: 99, snapshot: m.snapshot() }.encode();
                assert!(relay_frame(&players[0].id, &sync).len() < MAX_FRAME);
            }
        }
    }
    assert!(biggest > 1000);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn lobby_client_messages_match_ts() {
    let g = golden();
    let relay_data: Box<RawValue> = RawValue::from_string(r#"{"t":"ping","ts":1}"#.into()).unwrap();
    for (name, m) in [
        ("c-list", LobbyClientMsg::List),
        ("c-create", LobbyClientMsg::create("Test ring", "Hosty", "sand", 2, false)),
        ("c-join-code", LobbyClientMsg::join_code("abcd", "Gus")),
        ("c-join-id", LobbyClientMsg::join_room("r-1", "Gus")),
        ("c-update", LobbyClientMsg::Update { players: 2, started: true, arena: "sand".into() }),
        ("c-relay", LobbyClientMsg::Relay { to: "host-1".into(), data: relay_data }),
        ("c-leave", LobbyClientMsg::Leave),
    ] {
        assert_eq!(m.encode(), msg(&g, name), "{name}");
    }
    assert_eq!(relay_frame("host-1", &PeerMsg::Ping { ts: 1.0 }.encode()), msg(&g, "c-relay"));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn lobby_server_messages_decode_and_round_trip() {
    let g = golden();
    for m in g.messages.iter().filter(|m| m.name.starts_with("s-")) {
        let d = LobbyServerMsg::decode(&m.json).unwrap_or_else(|e| panic!("{}: {e}", m.name));
        assert!(!matches!(d, LobbyServerMsg::Unknown), "{}", m.name);
        if m.name == "s-signal" {
            // Opaque WebRTC payloads go through serde_json::Value (keys sorted): same meaning.
            same_json(&d.encode(), &m.json);
        } else {
            assert_eq!(d.encode(), m.json, "{}", m.name);
        }
    }
    let mut c = RelayClient::new();
    assert_eq!(c.on_text(msg(&g, "s-welcome")), Some(RelayEvent::Welcome { peer_id: "p-1".into() }));
    assert_eq!(c.peer_id.as_deref(), Some("p-1"));
    assert!(c.ice_servers.is_some());
    let Some(RelayEvent::PeerData { from, bytes }) = c.on_text(msg(&g, "s-relay")) else { panic!() };
    assert_eq!(from, "host-1");
    assert!(matches!(PeerMsg::decode(&bytes).unwrap(), PeerMsg::Shot { n: 0, seat: 0, .. }));
    let Some(RelayEvent::Joined { room, host_id }) = c.on_text(msg(&g, "s-joined")) else { panic!() };
    assert_eq!((room.code.as_str(), host_id.as_str(), room.max_players), ("ABCD", "host-1", 2));
    assert_eq!(c.on_text(msg(&g, "s-signal")), None);
    assert_eq!(c.on_text("{nope"), None);
    assert_eq!(c.on_text(r#"{"t":"newer-thing"}"#), None);
    assert_eq!(c.refused, 1);
    let _: RoomInfo = serde_json::from_str(r#"{"id":"a","code":"B","name":"c","arena":"sand","players":1,"maxPlayers":2,"private":false,"started":false,"hostName":"h","version":2}"#).unwrap();
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn steam_frames_match_ts() {
    let g = golden();
    let inner = PeerMsg::Hash { n: 3, hash: "x".into() }.encode();
    assert_eq!(String::from_utf8(steam_frame(&inner)).unwrap(), msg(&g, "steam-msg"));
    assert_eq!(steam_unframe(msg(&g, "steam-msg").as_bytes()).unwrap(), SteamFrame::Msg(inner));
    assert_eq!(steam_unframe(msg(&g, "steam-bye").as_bytes()).unwrap(), SteamFrame::Bye);
    assert!(steam_unframe(br#"{"k":"what"}"#).is_err());
}

/// Malformed input is refused with a reason, never a panic; an unknown type is not an error.
#[cfg_attr(not(target_arch = "wasm32"), test)]
#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
fn malformed_messages_are_refused() {
    let bad: [(&[u8], fn(&DecodeError) -> bool); 8] = [
        (b"", |e| matches!(e, DecodeError::Json(_))),
        (b"{\"t\":\"shot\"", |e| matches!(e, DecodeError::Json(_))),
        (b"[1,2]", |e| matches!(e, DecodeError::NotObject)),
        (b"{\"seat\":1}", |e| matches!(e, DecodeError::NoTag)),
        (b"{\"t\":7}", |e| matches!(e, DecodeError::NoTag)),
        (b"{\"t\":\"shot\",\"seat\":0,\"n\":0}", |e| matches!(e, DecodeError::Fields(_))),
        (b"{\"t\":\"hash\",\"n\":-1,\"hash\":\"x\"}", |e| matches!(e, DecodeError::Fields(_))),
        (b"{\"t\":\"hello\",\"name\":\"a\",\"marble\":\"b\",\"version\":\"2\"}", |e| matches!(e, DecodeError::Fields(_))),
    ];
    for (bytes, ok) in bad {
        let e = PeerMsg::decode(bytes).unwrap_err();
        assert!(ok(&e), "{:?}: {e:?}", String::from_utf8_lossy(bytes));
    }
    let huge = format!("{{\"t\":\"emote\",\"seat\":0,\"id\":\"{}\"}}", "x".repeat(MAX_FRAME));
    assert!(matches!(PeerMsg::decode(huge.as_bytes()), Err(DecodeError::TooLarge(_))));
    assert_eq!(PeerMsg::decode(br#"{"t":"teleport","seat":0}"#).unwrap(), PeerMsg::Unknown);
    // Extra fields (a newer peer) are fine.
    assert!(matches!(PeerMsg::decode(br#"{"t":"ready","ready":true,"color":"red"}"#).unwrap(), PeerMsg::Ready { ready: true }));
    same_json(&String::from_utf8(PeerMsg::Ready { ready: true }.encode()).unwrap(), r#"{"t":"ready","ready":true}"#);
}
