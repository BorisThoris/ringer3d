//! Leaderboard rules the game and the null platform share: how scores become Steam's i32,
//! what "better" means per board, keep-best uploads, ranking, and the race board's details.

use ringer_core::race::{MEDALS, RunResult};

use crate::BoardSpec;

/// Steam scores are i32: larger numbers saturate instead of wrapping negative.
pub fn score_i32(v: u64) -> i32 {
    v.min(i32::MAX as u64) as i32
}

/// A race time in whole milliseconds from the 60 Hz finish tick (integer math, rounded to nearest),
/// so the same run always uploads the same score on every target.
pub fn race_ms(finish_tick: u32) -> i32 {
    score_i32((finish_tick as u64 * 1000 + 30) / 60)
}

/// Whether `a` ranks strictly above `b` on a board with this spec.
pub fn better(spec: BoardSpec, a: i32, b: i32) -> bool {
    if spec.ascending { a < b } else { a > b }
}

/// What a board keeps after an upload: `(stored, changed)`. KeepBest keeps the old score unless
/// the new one is strictly better; ForceUpdate always takes the new one.
pub fn keep(spec: BoardSpec, keep_best: bool, old: Option<i32>, new: i32) -> (i32, bool) {
    match old {
        None => (new, true),
        Some(o) if keep_best && !better(spec, new, o) => (o, false),
        Some(o) => (new, new != o),
    }
}

/// Sort best first. Stable: of equal scores, the earlier entry stays ahead (as Steam does).
pub fn rank<T>(spec: BoardSpec, entries: &mut [T], score: impl Fn(&T) -> i32) {
    entries.sort_by(|a, b| {
        let (a, b) = (score(a), score(b));
        if spec.ascending { a.cmp(&b) } else { b.cmp(&a) }
    });
}

/// The race board's upload details (`catalog::BOARD_RACE.details`, in that order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaceDetails {
    pub finish_tick: u32,
    pub stars: u32,
    pub star_total: u32,
    pub respawns: u32,
    /// 0 none, 1 bronze, 2 silver, 3 gold.
    pub medal: u32,
    pub course: u32,
}

impl RaceDetails {
    pub fn from_run(r: &RunResult) -> Self {
        let medal = r.medal.and_then(|m| MEDALS.iter().position(|x| x.name == m.name)).map(|i| (MEDALS.len() - i) as u32).unwrap_or(0);
        RaceDetails { finish_tick: r.finish_tick, stars: r.stars, star_total: r.star_total, respawns: r.respawns, medal, course: ringer_core::race::track::VERSION }
    }

    pub fn to_details(self) -> Vec<i32> {
        [self.finish_tick, self.stars, self.star_total, self.respawns, self.medal, self.course].iter().map(|&v| score_i32(v as u64)).collect()
    }

    pub fn from_details(d: &[i32]) -> Option<Self> {
        if d.len() < 6 {
            return None;
        }
        let v: Vec<u32> = d.iter().take(6).map(|&x| u32::try_from(x).ok()).collect::<Option<_>>()?;
        Some(RaceDetails { finish_tick: v[0], stars: v[1], star_total: v[2], respawns: v[3], medal: v[4], course: v[5] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{BOARD_RACE, BOARD_WINS};

    #[test]
    fn scores_saturate_and_race_time_is_milliseconds() {
        assert_eq!(score_i32(7), 7);
        assert_eq!(score_i32(u64::MAX), i32::MAX);
        assert_eq!(race_ms(60), 1000);
        assert_eq!(race_ms(2370), 39_500); // 39.5 s, the gold line
        assert_eq!(race_ms(1), 17); // 16.67 ms rounds up
        assert_eq!(race_ms(u32::MAX), i32::MAX);
    }

    #[test]
    fn descending_and_ascending_boards_rank_opposite_ways() {
        assert!(better(BOARD_WINS.spec, 10, 9));
        assert!(better(BOARD_RACE.spec, 41_000, 42_000));
        assert!(!better(BOARD_RACE.spec, 42_000, 42_000));
        let mut wins = vec![(1u64, 3), (2, 9), (3, 9), (4, 1)];
        rank(BOARD_WINS.spec, &mut wins, |e| e.1);
        assert_eq!(wins.iter().map(|e| e.0).collect::<Vec<_>>(), [2, 3, 1, 4]);
        let mut race = vec![(1u64, 45_000), (2, 39_000), (3, 45_000)];
        rank(BOARD_RACE.spec, &mut race, |e| e.1);
        assert_eq!(race.iter().map(|e| e.0).collect::<Vec<_>>(), [2, 1, 3]);
    }

    #[test]
    fn keep_best_keeps_the_faster_time_and_the_higher_score() {
        let race = BOARD_RACE.spec;
        assert_eq!(keep(race, true, None, 50_000), (50_000, true));
        assert_eq!(keep(race, true, Some(40_000), 50_000), (40_000, false));
        assert_eq!(keep(race, true, Some(40_000), 39_000), (39_000, true));
        assert_eq!(keep(BOARD_WINS.spec, true, Some(5), 4), (5, false));
        // ForceUpdate (collection, aura) follows the number down too.
        assert_eq!(keep(BOARD_WINS.spec, false, Some(5), 4), (4, true));
    }

    #[test]
    fn race_details_round_trip() {
        let d = RaceDetails { finish_tick: 2400, stars: 24, star_total: 24, respawns: 1, medal: 2, course: 2 };
        assert_eq!(d.to_details().len(), BOARD_RACE.details.len());
        assert_eq!(RaceDetails::from_details(&d.to_details()), Some(d));
        assert_eq!(RaceDetails::from_details(&[1, 2]), None);
        assert_eq!(RaceDetails::from_details(&[1, 2, 3, -1, 0, 2]), None);
    }
}
