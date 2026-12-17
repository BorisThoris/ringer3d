//! Steam Timeline (game recording) markers for the moments worth a clip: a match starting, a
//! capture, a win or loss, a race finish. steamworks 0.13.1 wraps ISteamTimeline (events, the
//! state line, the game mode), so these reach Steam as they are.

use ringer_core::arenas::arena;
use ringer_core::maps::ArenaId;
use ringer_core::race::RunResult;

use crate::catalog::{TIMELINE_MAX_PRIORITY, timeline_icons as icon};
use crate::{Platform, RecordingMode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marker {
    /// A built-in `steam_*` icon (`catalog::timeline_icons`).
    pub icon: &'static str,
    pub title: String,
    pub description: String,
    /// 0..=1000: which marker wins when several overlap.
    pub priority: u32,
    /// Steam suggests it as a highlight clip.
    pub featured: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Moment<'a> {
    MatchStart { arena: ArenaId, online: bool },
    /// `took` marbles knocked out by one shot.
    Capture { took: u32 },
    MatchEnd { won: bool, mine: u32, theirs: u32 },
    RaceFinish(&'a RunResult),
}

impl Moment<'_> {
    pub fn marker(&self) -> Marker {
        let m = |icon, title: String, description: String, priority: u32, featured| Marker { icon, title, description, priority: priority.min(TIMELINE_MAX_PRIORITY), featured };
        match self {
            Moment::MatchStart { arena: a, online } => m(icon::MATCH_START, "Match start".into(), format!("{}{}", arena(*a).name, if *online { ", online" } else { "" }), 100, false),
            Moment::Capture { took } => {
                let title = match took {
                    0 | 1 => "Capture".to_string(),
                    n => format!("{n} in one shot"),
                };
                // Multi-knockouts are the shots people clip.
                m(icon::CAPTURE, title, String::new(), 200 + 150 * took.saturating_sub(1).min(4), *took >= 3)
            }
            Moment::MatchEnd { won: true, mine, theirs } => m(icon::WIN, "Won the match".into(), format!("{mine} to {theirs}"), 800, *theirs == 0 || *mine >= ringer_core::TARGET_COUNT as u32),
            Moment::MatchEnd { won: false, mine, theirs } => m(icon::LOSS, "Match over".into(), format!("{mine} to {theirs}"), 300, false),
            Moment::RaceFinish(r) => {
                let gold = r.medal.is_some_and(|x| x.name == ringer_core::race::MEDALS[0].name);
                let medal = r.medal.map(|x| format!(", {}", x.name)).unwrap_or_default();
                m(if gold { icon::RACE_GOLD } else { icon::RACE_FINISH }, "Marble Mountain finish".into(), format!("{:.2} s{medal}, {}/{} stars", r.time, r.stars, r.star_total), if gold { 900 } else { 500 }, gold)
            }
        }
    }
}

/// Add the moment to the recording; a match start also switches the timeline to "playing".
pub fn record(p: &dyn Platform, moment: &Moment) {
    if let Moment::MatchStart { .. } = moment {
        p.timeline_mode(RecordingMode::Playing);
    }
    p.timeline_marker(&moment.marker());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NullPlatform;

    const ICONS: &[&str] = &["steam_flag", "steam_attack", "steam_trophy", "steam_x", "steam_timer", "steam_crown"];

    #[test]
    fn markers_use_builtin_icons_and_valid_priorities() {
        let run = RunResult { time: 38.0, finish_tick: 2280, medal: ringer_core::race::medal_for(38.0), coins: 0, reduced: false, respawns: 0, stars: 3, star_total: 24 };
        let all = [
            Moment::MatchStart { arena: ArenaId::Desk, online: true },
            Moment::Capture { took: 1 },
            Moment::Capture { took: 9 },
            Moment::MatchEnd { won: true, mine: 13, theirs: 0 },
            Moment::MatchEnd { won: false, mine: 2, theirs: 7 },
            Moment::RaceFinish(&run),
        ];
        for mo in &all {
            let mk = mo.marker();
            assert!(ICONS.contains(&mk.icon), "{mk:?}");
            assert!(mk.priority <= TIMELINE_MAX_PRIORITY);
        }
        assert!(all[3].marker().featured);
        assert_eq!(all[5].marker().icon, "steam_crown");
        assert!(all[2].marker().featured && !all[1].marker().featured);
    }

    #[test]
    fn record_logs_on_the_null_platform() {
        let p = NullPlatform::default();
        record(&p, &Moment::MatchStart { arena: ArenaId::Ice, online: false });
        record(&p, &Moment::Capture { took: 2 });
        let log = p.timeline_log();
        assert_eq!(log.len(), 2);
        assert_eq!(log[1].title, "2 in one shot");
    }
}
