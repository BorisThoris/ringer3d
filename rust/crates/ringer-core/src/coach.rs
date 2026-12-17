//! First-game coaching and the Home mascot's tips (port of the Roblox `Coach.luau` and the
//! lobby mascot's tip lines, rewritten for this game's own screens). Pure: what to say, when, and
//! the record of what has been said (saved by the game, so each tip shows once, ever).

use serde::{Deserialize, Serialize};

/// What just happened in a match that a first-timer may want explained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Moment {
    /// The person's turn to aim (first shot of a turn: they may slide along the line).
    Aim { first_of_turn: bool },
    /// The person knocked a marble out.
    Captured,
    /// The person captured and stayed in: shoot again.
    ShootAgain,
    /// The person's shooter left the ring.
    ShooterOut,
    /// The match ended.
    GameOver { won: bool },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tip {
    pub key: &'static str,
    pub text: &'static str,
    /// Seconds on screen (0 = until the next moment replaces it).
    pub secs: f32,
}

const fn tip(key: &'static str, text: &'static str, secs: f32) -> Tip {
    Tip { key, text, secs }
}

/// Every first-game tip, in the order a first match usually meets them.
pub const TIPS: [Tip; 8] = [
    tip("aim", "Pull back from your shooter and let go to flick it. Further back hits harder.", 0.0),
    tip("goal", "Knock marbles out of the chalk ring to keep them. Most marbles wins.", 7.0),
    tip("place", "First shot of a turn: slide along the ring line to pick your spot.", 7.0),
    tip("capture", "Got one! Every marble you knock out is yours.", 5.0),
    tip("again", "You captured and stayed inside: shoot again from where you stopped.", 6.0),
    tip("out", "Your shooter left the ring, so the turn passes. A softer flick keeps it in.", 6.0),
    tip("win", "You won! Every match pays coins: spend them on Marble Bags in Collection.", 7.0),
    tip("lose", "Every match pays coins, win or lose. The bot gets easier to read each game.", 7.0),
];

pub fn tip_by_key(key: &str) -> Option<&'static Tip> {
    TIPS.iter().find(|t| t.key == key)
}

/// The tips seen so far (saved).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Coached {
    pub seen: Vec<String>,
    /// Coaching switched off (Settings, or "Got it, stop tips").
    pub off: bool,
}

impl Coached {
    pub fn has_seen(&self, key: &str) -> bool {
        self.seen.iter().any(|s| s == key)
    }
    /// The tip for this moment, if there is one still unseen; marks it seen.
    pub fn on(&mut self, m: Moment) -> Option<&'static Tip> {
        if self.off {
            return None;
        }
        let keys: &[&str] = match m {
            Moment::Aim { first_of_turn: true } => &["aim", "goal", "place"],
            Moment::Aim { first_of_turn: false } => &["aim"],
            Moment::Captured => &["capture"],
            Moment::ShootAgain => &["again"],
            Moment::ShooterOut => &["out"],
            Moment::GameOver { won: true } => &["win"],
            Moment::GameOver { won: false } => &["lose"],
        };
        let t = keys.iter().filter_map(|k| tip_by_key(k)).find(|t| !self.has_seen(t.key))?;
        self.seen.push(t.key.to_string());
        Some(t)
    }
    /// Every tip has been shown (the coach can stop listening).
    pub fn done(&self) -> bool {
        self.off || TIPS.iter().all(|t| self.has_seen(t.key))
    }
}

/// The Home mascot's lines: hellos, then tips that point at what the game has.
pub const HELLOS: [&str; 4] = ["Hi! Ready to knuckle down?", "Back again? The ring missed you.", "Psst. I'm chalk. I draw the rings.", "Good to see you!"];

pub const HOME_TIPS: [&str; 12] = [
    "Three daily quests every day. Finish all three for a bonus.",
    "The daily wheel spins once a day. Mine says 'coins'. It always says 'coins'.",
    "Climb the Tower: eight floors, one Black Taw at the top.",
    "Big knockouts farm aura. Lose your shooter for nothing and it costs you.",
    "Five marbles of one rarity trade up into one of the next.",
    "Every Marble Bag shows its odds before you open it.",
    "Fill a Marble Book page for a coin bonus.",
    "Press F3 in a match to see the frame rate and the replay check.",
    "Press V (or X on a pad) after a shot to watch it again.",
    "Soft shots keep your shooter in the ring. Then you shoot again!",
    "Weekends pay double coins.",
    "Your best marble shows on your profile card. Go on, flex.",
];

/// The line for the `n`-th time the mascot speaks this visit: a hello first, then tips in turn.
/// `seed` varies the start per visit (the day, say) so it doesn't always open the same way.
pub fn mascot_line(n: u32, seed: u32) -> &'static str {
    if n == 0 {
        HELLOS[(seed as usize) % HELLOS.len()]
    } else {
        HOME_TIPS[((n - 1) as usize + seed as usize) % HOME_TIPS.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn each_tip_once_in_order() {
        let mut c = Coached::default();
        let first = Moment::Aim { first_of_turn: true };
        assert_eq!(c.on(first).unwrap().key, "aim");
        assert_eq!(c.on(first).unwrap().key, "goal");
        assert_eq!(c.on(Moment::Captured).unwrap().key, "capture");
        assert!(c.on(Moment::Captured).is_none(), "once only");
        assert_eq!(c.on(first).unwrap().key, "place");
        assert!(c.on(first).is_none());
        assert!(c.on(Moment::Aim { first_of_turn: false }).is_none());
        for m in [Moment::ShootAgain, Moment::ShooterOut, Moment::GameOver { won: true }, Moment::GameOver { won: false }] {
            assert!(c.on(m).is_some());
        }
        assert!(c.done());
        let back: Coached = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back, c);
        let mut off = Coached { off: true, ..Default::default() };
        assert!(off.on(first).is_none() && off.done());
        // Every tip is reachable from some moment, and every key is unique.
        let mut keys: Vec<&str> = TIPS.iter().map(|t| t.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), TIPS.len());
    }

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn mascot_says_hello_then_tips() {
        assert!(HELLOS.contains(&mascot_line(0, 7)));
        assert_eq!(mascot_line(1, 0), HOME_TIPS[0]);
        assert_eq!(mascot_line(1, 3), HOME_TIPS[3]);
        assert_eq!(mascot_line(13, 0), HOME_TIPS[0], "wraps round");
        assert!(HOME_TIPS.iter().chain(HELLOS.iter()).all(|t| t.len() <= 90), "fits the bubble");
    }
}
