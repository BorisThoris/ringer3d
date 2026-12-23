# Competitors: features and gripes (checked 2026-12-21)

Read from each game's Steam store data (`api/appdetails`, the store page tags) and about 950 English
Steam Community reviews (`steamcommunity.com/app/<id>/reviews`, top-rated and most recent; about half
negative). The review JSON endpoint (`store.steampowered.com/appreviews`) redirected to the home page
from this PC, so counts are approximate, from tagging and reading. Steam Deck status was not fetched.

## Who

| Game (app id) | Reviews | Price | Local | Remote Play Together | Online | Controller | Workshop | Langs |
|---|---|---|---|---|---|---|---|---|
| Ringer (3308190), marble roguelite deckbuilder | 82% of 28 | $9.99 | - | - | - | Full | - | 1 |
| Boardcraft: Crokinole (4628460) | too few | $6.99 | split + LAN | - | PvP + co-op | - | - | 1 |
| Carrom Slam! (2417650) | too few | $5.99 | - | - | PvP | Partial | - | 2 |
| Pool Nation (254440) | 89% of 1,360 | $6.99 | yes | TV only | PvP | Full | yes | 5 |
| Golf With Your Friends (431240) | 88% of 37,795 | $14.99 | split | yes | PvP | Partial | yes + editor | 10 |
| Cozy Marbles (2836460) | 96% of 156 | $9.99 | - | - | - | - | yes + editor | 11 |
| Marbles on Stream (1170970) | 84% of 1,588 | free + IAP | - | - | Twitch | - | paid editor | 7 |
| Real Pool 3D - Poolians (670290) | 72% of 4,074 | free + subscription | - | - | PvP | - | - | 15 |
| Marble's Marbles (4137920) | 91% of 148 | $7.99 | - | - | - | Full | - | 1 |
| Pure Pool (300610) | 59% of 686 | $9.99 | split | yes | PvP, cross-play | Full | - | 9 |
| Marble It Up! Ultra (864060) | 93% of 1,072 | - | - | - | PvP, cross-play | Full | yes | - |
| Mighty Marbles (2430310) | 91% of 24 | $11.99 | - | - | - | Full | - | 1 |
| Biida-Bash (3562520), marble party game | too few | - | split | yes | - | Full | - | 1 |

## Complaints, most common first

1. **Money** (about 110 negatives): Poolians' subscription wall, Marbles on Stream's paid editor pass
   and skins, GWYF's map DLC, achievements behind DLC and a raised base price.
2. **Bugs, crashes, lost progress after updates** (about 55): Pure Pool menu freezes; Marble It Up
   checkpoints and cloud saves; Cozy Marbles achievements not unlocking.
3. **Dead or broken online** (about 35): Pure Pool lag and gone servers, invites failing; Pool Nation
   "nobody plays"; GWYF no rejoin after a drop.
4. **Physics that feel wrong** (about 30): floaty or icy marbles; pool balls sliding; physics changed
   after release.
5. **Controls and camera** (about 30): Pool Nation's push-pull mouse power; Pure Pool menus without
   keyboard, few camera options, no ultrawide; Marble's Marbles depth is hard to read.
6. **Unfair bots** (about 12): Pure Pool's pro AI never misses; Pool Nation's AI breaks the same way
   every time; Crokinole and Carrom players ask for difficulty settings.
7. **Too little content** (about 15), **abandoned games** (about 15), **no tutorial** (about 8).
8. Smaller: guide lines that can't be turned off, dark scenes, forced countdowns before a retry,
   ducking other apps' volume.

## Praised

Physics that feel real; playing with someone in the same room; nostalgia for real marbles; easy to
pick up; looks and music; Steam Deck; community levels; a developer who answers; chasing ghosts and
par times.

## Ringer 3D against them

| Gripe or must-have | Ringer 3D | Where |
|---|---|---|
| Money | Paid once. No money spent inside the game: bags take earned coins only, odds on the bag, every marble plays the same. | `premium.rs`, `forge/generate.rs` |
| Local play | **Pass and play for two** (Quick match, Mode: Pass and play), a friendly with no coins or awards so nobody farms. Unit-tested, and played on the GPU by `capture.sh hotseat` (four turns alternate seats and sides; the bot rows hide). Remote Play Together on top of it is untested; neither is on the store page yet. | `session.rs` `hotseat` |
| Dead online | Online is 1 on 1 with Steam friends, never an empty matchmaking queue; bots in every offline mode; a bot takes a dropped seat. | `online/` |
| Fair, tunable bots | 8 levels; bots see only the table and shoot with the same aim, power and spin, with a shaky hand by level. | `ringer-core/src/bot.rs` |
| Physics feel | Deterministic fixed-step physics; the same shot rolls the same way; instant replay re-runs a shot bit for bit. | `ringer-core`, `hooks/replay.rs` |
| Controls | Drag to place and pull back to shoot, keyboard, full pad support with Xbox, PlayStation and Deck prompts; aim guide Full, Short or Off; aim sensitivity. | `input.rs`, `controls/` |
| Tutorial | Coach tips walk through placing, shooting and shoot-again in the first matches. | `hooks/coach.rs` |
| Content | 7 fields, generated maps on 3 difficulties, the Tower, Marble Mountain with ghosts and 24 stars, the Marble Book. | |
| Steam integration that works | Achievements, stats, boards, Cloud created on the partner site; **never run against App 5915990** yet. Test before launch. | `steamworks-setup.md` |
| Nobody else has | Instant replay; generated maps; a story ladder. | |
| Dark scenes | Settings, Graphics, **Brightness** (-1 to +1 stops) on every camera, the arena and race mode. | `persist.rs` `apply_brightness` |
| Forced countdown before a retry | **Race again** counts one "go" beat (1 s); only a fresh race counts 3, 2, 1. | `race_mode/core.rs` `retry_setup` |
| Photo mode | Pause menu, **Photo mode** (offline): the match holds, HUD and prompts hide, a free camera (arrows / sticks / mouse drag, R F / wheel zoom), Space or A saves a clean PNG to the save folder's `photos/`. Played on the GPU by `capture.sh photo`. | `photo.rs` |
| Sharing maps | **Map codes**: five characters name any generated map (21 million). The pause menu and result card show it; Quick match, **Map code** takes it (keyboard, or the Deck's floating keyboard). Unit-tested; the screen itself has not been looked at on the GPU yet. | `maps.rs` `code`, `screens/play.rs` |

Still missing against the field: a level editor or Workshop (map codes share maps, but nobody can draw one), more than English, online
for more than two, and cross-play. None of them is promised on the store page.
