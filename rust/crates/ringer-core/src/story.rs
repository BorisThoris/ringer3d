//! The Tower (port of the TS `src/game/story.ts`): nine fighters, a ladder of seven
//! challengers on their home fields and then the Black Taw. Fighter text generated once from
//! the TS table; edit here from now on.

use crate::maps::{ArenaId, Difficulty};
use crate::rng::hash_string;

/// How much aim guide a player sees: the whole line, a stub, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GuideMode {
    Full,
    Short,
    Off,
}

impl GuideMode {
    pub fn id(self) -> &'static str {
        match self {
            GuideMode::Full => "full",
            GuideMode::Short => "short",
            GuideMode::Off => "off",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fighter {
    pub id: &'static str,
    /// Marble look id.
    pub marble: &'static str,
    pub name: &'static str,
    pub title: &'static str,
    pub bio: &'static str,
    /// Shown on the versus screen when you face them.
    pub intro: &'static str,
    /// Said when they beat you.
    pub taunt: &'static str,
    /// Said when you beat them.
    pub defeat: &'static str,
    pub home_arena: ArenaId,
    /// Ending text when this fighter conquers the tower.
    pub ending: &'static str,
    /// Playable from the start? Others unlock by beating them in the tower.
    pub starter: bool,
}

pub const FIGHTERS: [Fighter; 9] = [
    Fighter {
        id: "ember",
        marble: "ember",
        name: "Ember",
        title: "The Playground Prodigy",
        bio: "Won her first ring at six. Has not lost a recess since. Fire in the glass, fire in the thumb.",
        intro: "You knuckle down like you mean it. Good. So do I.",
        taunt: "Keep the marble. Call it a souvenir.",
        defeat: "Huh. Nobody's ever cooled me off before.",
        home_arena: ArenaId::Culdesac,
        ending: "Ember carried the Black Taw home in her pocket and set it on the kerb at the end of her street. Every morning the kids touch it for luck on the way to school. She never takes it down.",
        starter: true,
    },
    Fighter {
        id: "tide",
        marble: "tide",
        name: "Tide",
        title: "The Undertow",
        bio: "A boardwalk hustler who reads a ring like a swell: wait, wait, then everything at once.",
        intro: "Every wave looks small until it takes your feet.",
        taunt: "Washed out. Happens to everyone.",
        defeat: "The tide always comes back. Remember that.",
        home_arena: ArenaId::Sand,
        ending: "Tide threw the Black Taw into the sea at dawn. Fishermen still swear something dark rolls along the sand at low tide, looking for a ring.",
        starter: true,
    },
    Fighter {
        id: "pip",
        marble: "pip",
        name: "Pip",
        title: "The Clay Kid",
        bio: "Shoots a hand-rolled clay taw his grandpa made. Not the best. Absolutely the most stubborn.",
        intro: "Grandpa says clay doesn't crack. Let's test it!",
        taunt: "Clay beats glass! I KNEW it!",
        defeat: "Okay... okay. One more? Best of fifty?",
        home_arena: ArenaId::Grass,
        ending: "Pip pressed a dent of the Black Taw into fresh clay and fired it into a new shooter. It never wins pretty. It never stops winning.",
        starter: true,
    },
    Fighter {
        id: "jade",
        marble: "jade",
        name: "Jade",
        title: "The Still Hand",
        bio: "Keeper of a garden where the sand is raked each dawn. Believes a perfect shot is one you never rush.",
        intro: "Breathe out. The marble already knows where it goes.",
        taunt: "You flicked before you saw. Again tomorrow.",
        defeat: "Your hand was quieter than your heart. Rare.",
        home_arena: ArenaId::Grass,
        ending: "Jade buried the Black Taw beneath the oldest stone in the garden and raked a ring around it. The sand has never needed raking since.",
        starter: true,
    },
    Fighter {
        id: "volt",
        marble: "volt",
        name: "Volt",
        title: "The Night Shift",
        bio: "Runs the money games on his bedroom desk. Streams every shot. Has never been off camera, or off tilt.",
        intro: "Chat says you're cooked. Let's prove chat right.",
        taunt: "Clip it. CLIP IT.",
        defeat: "Stream's over. Don't... don't clip that.",
        home_arena: ArenaId::Desk,
        ending: "Volt broadcast the final shot to eleven million viewers. The Black Taw now spins on a pedestal in a neon case, and his desk has a waiting list a year long.",
        starter: false,
    },
    Fighter {
        id: "rime",
        marble: "rime",
        name: "Rime",
        title: "Queen of Glacier Hall",
        bio: "Plays only on ice, where a breath too hard sends a marble across the hall. She never breathes too hard.",
        intro: "On my ice, the timid slide forever.",
        taunt: "Frozen out. As foretold.",
        defeat: "Spring arrives early this year, it seems.",
        home_arena: ArenaId::Ice,
        ending: "Rime sealed the Black Taw inside a pillar of blue ice at the heart of Glacier Hall. On still nights you can see it glowing faintly, still trying to roll.",
        starter: false,
    },
    Fighter {
        id: "ironside",
        marble: "ironside",
        name: "Ironside",
        title: "The Steelie",
        bio: "Ball-bearing taw, foundry-worker hands. Hits like a freight train and apologises after.",
        intro: "Sorry in advance. It's a heavy marble.",
        taunt: "Told you. Heavy.",
        defeat: "Good shooting. Honest work.",
        home_arena: ArenaId::Gravel,
        ending: "Ironside melted the Black Taw into the foundry's next pour. Somewhere out there is a bridge that can never quite be crossed by the unworthy.",
        starter: false,
    },
    Fighter {
        id: "nova",
        marble: "nova",
        name: "Nova",
        title: "The Far Shooter",
        bio: "Nobody knows where she came from. Her marble has stars in it. Real ones, she insists.",
        intro: "I have played on rings around other suns.",
        taunt: "Small ring. Small player.",
        defeat: "Interesting. This planet has teeth.",
        home_arena: ArenaId::Sand,
        ending: "Nova pocketed the Black Taw and pointed at the sky. \"That one next,\" she said. Nobody has seen her since, but there is one more star over the beach now.",
        starter: false,
    },
    Fighter {
        id: "obsidian",
        marble: "obsidian",
        name: "Obsidian",
        title: "The Black Taw",
        bio: "The first marble ever shot, they say, cut from the black ice of a frozen lake. It has taken every ring it has ever entered. It keeps them.",
        intro: "Every marble you ever lost... rolled to me.",
        taunt: "For keeps.",
        defeat: "Then keep me. If you can.",
        home_arena: ArenaId::Ice,
        ending: "Obsidian takes your marble, as it has taken all the others. The lake freezes a little deeper.",
        starter: false,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TowerStage {
    pub opponent: &'static str,
    pub arena: ArenaId,
    pub bot: &'static str,
    /// Harder the higher you climb; the same course every time you retry.
    pub difficulty: Difficulty,
    pub map_seed: u32,
    /// The most aim guide this floor allows.
    pub guide: GuideMode,
    /// Games to win to take the floor: 1, or a best-of series.
    pub wins: u32,
}

const STAGE_GUIDE: [GuideMode; 8] = [GuideMode::Full, GuideMode::Full, GuideMode::Full, GuideMode::Short, GuideMode::Short, GuideMode::Short, GuideMode::Off, GuideMode::Off];
const STAGE_DIFFICULTY: [Difficulty; 8] = [Difficulty::Easy, Difficulty::Easy, Difficulty::Medium, Difficulty::Medium, Difficulty::Hard, Difficulty::Hard, Difficulty::Hard, Difficulty::Hard];

/// On ice one break can take half the ring, so ice floors are a best-of-three series.
fn series_on(arena: ArenaId) -> u32 {
    if arena == ArenaId::Ice { 2 } else { 1 }
}

/// Seven challengers then the Black Taw; your own fighter is skipped for the next free one.
pub fn build_tower(player_fighter: &str) -> Vec<TowerStage> {
    let order = ["pip", "tide", "jade", "volt", "ironside", "rime", "nova", "ember"];
    let bots = ["rookie", "novice", "casual", "regular", "skilled", "expert", "master"];
    let mut stages: Vec<TowerStage> = order
        .iter()
        .filter(|f| **f != player_fighter)
        .take(7)
        .enumerate()
        .map(|(i, id)| {
            let arena = fighter(id).home_arena;
            TowerStage { opponent: id, arena, bot: bots[i], difficulty: STAGE_DIFFICULTY[i], map_seed: hash_string(&format!("tower:{id}:{i}")) % 100_000, guide: STAGE_GUIDE[i], wins: series_on(arena) }
        })
        .collect();
    stages.push(TowerStage { opponent: "obsidian", arena: ArenaId::Ice, bot: "legend", difficulty: Difficulty::Hard, map_seed: hash_string("tower:obsidian") % 100_000, guide: STAGE_GUIDE[7], wins: 3 });
    stages
}

pub fn fighter(id: &str) -> &'static Fighter {
    FIGHTERS.iter().find(|f| f.id == id).unwrap_or(&FIGHTERS[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ladders as the TS buildTower made them.
    const EXPECT: [(&str, &str); 4] = [
        ("ember", "pip:grass:rookie:easy:43467:full:1,tide:sand:novice:easy:34241:full:1,jade:grass:casual:medium:86862:full:1,volt:desk:regular:medium:58732:short:1,ironside:gravel:skilled:hard:95235:short:1,rime:ice:expert:hard:82998:short:2,nova:sand:master:hard:99046:off:1,obsidian:ice:legend:hard:90949:off:3"),
        ("pip", "tide:sand:rookie:easy:56622:full:1,jade:grass:novice:easy:9243:full:1,volt:desk:casual:medium:36351:full:1,ironside:gravel:regular:medium:83330:short:1,rime:ice:skilled:hard:60617:short:2,nova:sand:expert:hard:21427:short:1,ember:culdesac:master:hard:41255:off:1,obsidian:ice:legend:hard:90949:off:3"),
        ("nova", "pip:grass:rookie:easy:43467:full:1,tide:sand:novice:easy:34241:full:1,jade:grass:casual:medium:86862:full:1,volt:desk:regular:medium:58732:short:1,ironside:gravel:skilled:hard:95235:short:1,rime:ice:expert:hard:82998:short:2,ember:culdesac:master:hard:41255:off:1,obsidian:ice:legend:hard:90949:off:3"),
        ("obsidian", "pip:grass:rookie:easy:43467:full:1,tide:sand:novice:easy:34241:full:1,jade:grass:casual:medium:86862:full:1,volt:desk:regular:medium:58732:short:1,ironside:gravel:skilled:hard:95235:short:1,rime:ice:expert:hard:82998:short:2,nova:sand:master:hard:99046:off:1,obsidian:ice:legend:hard:90949:off:3"),
    ];

    #[cfg_attr(not(target_arch = "wasm32"), test)]
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    fn ladders_match_the_ts_tower() {
        for (who, want) in EXPECT {
            let got: Vec<String> = build_tower(who).iter().map(|s| format!("{}:{}:{}:{}:{}:{}:{}", s.opponent, s.arena.id(), s.bot, s.difficulty.id(), s.map_seed, s.guide.id(), s.wins)).collect();
            assert_eq!(got.join(","), want, "playing as {who}");
        }
    }
}
