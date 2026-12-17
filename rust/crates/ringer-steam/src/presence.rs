//! Rich presence: what friends see next to your name. Each state picks a `steam_display` token
//! from `catalog::PRESENCE_TOKENS` and fills its `%keys%`; `status` always carries the plain
//! English line too (friends lists and the TS build read it).

use ringer_core::arenas::arena;
use ringer_core::maps::ArenaId;

use crate::Platform;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Presence {
    Menu,
    Collection,
    /// Tower floor, 1-based.
    Tower { floor: usize },
    Match { arena: ArenaId, mine: u32, theirs: u32 },
    Online { arena: ArenaId, mine: u32, theirs: u32 },
    Browsing,
    Lobby,
    Race,
    /// Free text through the TS-era `#Status` token.
    Custom(String),
}

impl Presence {
    /// `(key, value)` pairs to set, `steam_display` first.
    pub fn keys(&self) -> Vec<(&'static str, String)> {
        let score = |m: u32, t: u32| format!("{m} to {t}");
        let extra: Vec<(&'static str, String)> = match self {
            Presence::Tower { floor } => vec![("floor", floor.to_string())],
            Presence::Match { arena, mine, theirs } | Presence::Online { arena, mine, theirs } => vec![("arena", arena.id().into()), ("score", score(*mine, *theirs))],
            _ => vec![],
        };
        let mut out = vec![("steam_display", self.keys_token().to_string())];
        out.extend(extra);
        out.push(("status", self.english()));
        out
    }

    /// The line in English, as Steam will render the token, without the player's level (the
    /// `Level %level% - ` lead is dropped; Menu reads "In the menu").
    pub fn english(&self) -> String {
        self.english_with(None)
    }

    /// The line in English with the player's level and title filled in (`%level%`, `%title%`).
    pub fn english_with(&self, level: Option<(u32, &str)>) -> String {
        let mut text = crate::catalog::PRESENCE_TOKENS.iter().find(|(t, _)| *t == self.keys_token()).map(|(_, e)| *e).unwrap_or("").to_string();
        match level {
            Some((l, title)) => text = text.replace("%level%", &l.to_string()).replace("%title%", title),
            None if *self == Presence::Menu => text = "In the menu".into(),
            None => text = text.replace("Level %level% - ", ""),
        }
        let text = text.as_str();
        match self {
            Presence::Tower { floor } => text.replace("%floor%", &floor.to_string()),
            Presence::Match { arena: a, mine, theirs } | Presence::Online { arena: a, mine, theirs } => {
                text.replace("{#Arena_%arena%}", arena(*a).name).replace("%score%", &format!("{mine} to {theirs}"))
            }
            Presence::Custom(s) => s.clone(),
            _ => text.to_string(),
        }
    }

    fn keys_token(&self) -> &'static str {
        match self {
            Presence::Menu => "#Menu",
            Presence::Collection => "#Collection",
            Presence::Tower { .. } => "#Tower",
            Presence::Match { .. } => "#Match",
            Presence::Online { .. } => "#Online",
            Presence::Browsing => "#Browsing",
            Presence::Lobby => "#Lobby",
            Presence::Race => "#Race",
            Presence::Custom(_) => "#Status",
        }
    }
}

/// Set presence. `group` = (lobby id, members) groups lobby mates in friends lists.
pub fn set(p: &dyn Platform, state: &Presence, group: Option<(u64, usize)>) {
    p.clear_presence();
    for (k, v) in state.keys() {
        p.set_presence(k, Some(&v));
    }
    if let Some((lobby, size)) = group {
        p.set_presence("steam_player_group", Some(&lobby.to_string()));
        p.set_presence("steam_player_group_size", Some(&size.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NullPlatform;
    use crate::catalog::{PRESENCE_TOKENS, arena_tokens};

    fn all() -> Vec<Presence> {
        vec![
            Presence::Menu,
            Presence::Collection,
            Presence::Tower { floor: 3 },
            Presence::Match { arena: ArenaId::Ice, mine: 7, theirs: 4 },
            Presence::Online { arena: ArenaId::Desk, mine: 0, theirs: 1 },
            Presence::Browsing,
            Presence::Lobby,
            Presence::Race,
            Presence::Custom("Watching a replay".into()),
        ]
    }

    #[test]
    fn every_state_uses_a_token_in_the_vdf_and_every_arena_has_one() {
        let vdf = crate::partner::rich_presence_vdf();
        for s in all() {
            let k = s.keys();
            assert_eq!(k[0].0, "steam_display");
            assert!(PRESENCE_TOKENS.iter().any(|(t, _)| *t == k[0].1), "{s:?}");
            assert!(vdf.contains(&format!("\"{}\"", k[0].1)), "{s:?} not in rich_presence.vdf");
            // Steam limits: values 256 bytes, 20 keys.
            assert!(k.len() <= 20 && k.iter().all(|(_, v)| v.len() < 256));
        }
        for a in ArenaId::ALL {
            assert!(vdf.contains(&format!("\"#Arena_{}\"", a.id())));
        }
        assert_eq!(arena_tokens().len(), ArenaId::ALL.len());
    }

    #[test]
    fn english_lines() {
        assert_eq!(Presence::Match { arena: ArenaId::Ice, mine: 7, theirs: 4 }.english(), format!("Playing on {}: 7 to 4", arena(ArenaId::Ice).name));
        assert_eq!(Presence::Tower { floor: 3 }.english(), "Tower floor 3 of 8");
        assert_eq!(Presence::Menu.english(), "In the menu");
        assert_eq!(Presence::Collection.english(), "Opening Marble Bags");
        // With the player's level (hooks/presence.rs sends these).
        assert_eq!(Presence::Menu.english_with(Some((12, "Sharpshooter"))), "Level 12 - Sharpshooter");
        assert_eq!(Presence::Tower { floor: 3 }.english_with(Some((4, "Rookie"))), "Level 4 - Tower floor 3 of 8");
        assert_eq!(Presence::Race.english_with(Some((4, "Rookie"))), "Racing down Marble Mountain");
        // No placeholder is ever left in the plain line.
        for st in all() {
            assert!(!st.english().contains('%'), "{st:?}");
            assert!(!st.english_with(Some((3, "Rookie"))).contains('%'), "{st:?}");
        }
        assert_eq!(ringer_core::story::build_tower("ember").len(), 8, "the #Tower token says 'of 8'");
    }

    #[test]
    fn set_writes_keys_and_group() {
        let p = NullPlatform::default();
        set(&p, &Presence::Online { arena: ArenaId::Sand, mine: 2, theirs: 3 }, Some((77, 2)));
        assert_eq!(p.presence("steam_display").as_deref(), Some("#Online"));
        assert_eq!(p.presence("arena").as_deref(), Some("sand"));
        assert_eq!(p.presence("score").as_deref(), Some("2 to 3"));
        assert_eq!(p.presence("steam_player_group_size").as_deref(), Some("2"));
        set(&p, &Presence::Menu, None);
        assert_eq!(p.presence("arena"), None);
    }
}
