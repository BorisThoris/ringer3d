//! Invite links, as src/invite.ts makes and reads them (the share sheet and app-link plumbing
//! stay with the platform layer).
//!
//! `https://ringer3d.modaxxx009.workers.dev/join?room=ABCD`; `/join/ABCD` is read too. The codes
//! are the room codes of the TS game's peer-to-peer (Nostr) rooms.

pub const INVITE_ORIGIN: &str = "https://ringer3d.modaxxx009.workers.dev";

pub fn invite_link(code: &str) -> String {
    format!("{INVITE_ORIGIN}/join?room={}", code.to_uppercase())
}

fn is_code(s: &str) -> bool {
    s.len() == 4 && s.bytes().all(|b| b.is_ascii_alphabetic())
}

/// The room code in an invite link (`?room=ABCD`, or `/join/ABCD`), upper-cased, or None.
/// Accepts absolute URLs and paths relative to the invite origin, like `new URL(url, origin)`.
pub fn code_from_url(url: &str) -> Option<String> {
    let url = url.trim();
    // Drop scheme and authority: the path starts at the first '/', '?' or '#' after them.
    let rest = match url.find("://") {
        Some(i) => {
            let after = &url[i + 3..];
            match after.find(['/', '?', '#']) {
                Some(j) => &after[j..],
                None => "",
            }
        }
        None => url,
    };
    let rest = rest.split('#').next().unwrap_or("");
    let (path, query) = match rest.split_once('?') {
        Some((p, q)) => (p, q),
        None => (rest, ""),
    };
    // /join/ABCD or /join/ABCD/ at the end of the path.
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    if let Some(i) = trimmed.rfind('/') {
        let (head, code) = (&trimmed[..i], &trimmed[i + 1..]);
        if is_code(code) && head.to_ascii_lowercase().ends_with("/join") {
            return Some(code.to_uppercase());
        }
    }
    // URLSearchParams.get('room'): the first `room` parameter.
    let room = query.split('&').filter_map(|kv| kv.split_once('=').or(Some((kv, "")))).find(|(k, _)| *k == "room").map(|(_, v)| v)?;
    is_code(room).then(|| room.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    // tests/invite.test.ts, case for case.
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn invite_links_like_ts() {
        assert_eq!(invite_link("abcd"), "https://ringer3d.modaxxx009.workers.dev/join?room=ABCD");
        assert_eq!(code_from_url(&invite_link("wxyz")).as_deref(), Some("WXYZ"));
        assert_eq!(code_from_url("https://ringer3d.modaxxx009.workers.dev/join/qrst").as_deref(), Some("QRST"));
        assert_eq!(code_from_url("https://pc.local/ringer3d/join?room=EFGH").as_deref(), Some("EFGH"));
        assert_eq!(code_from_url("/?room=mnop").as_deref(), Some("MNOP"));
        assert_eq!(code_from_url("https://ringer3d.modaxxx009.workers.dev/"), None);
        assert_eq!(code_from_url("https://ringer3d.modaxxx009.workers.dev/join?room=ABC"), None);
        assert_eq!(code_from_url("https://ringer3d.modaxxx009.workers.dev/join?room=AB12"), None);
        assert_eq!(code_from_url("not a url at all ::"), None);
        assert_eq!(code_from_url("https://x.dev/join/abcd/#top").as_deref(), Some("ABCD"));
    }
}
