# Steamworks partner-site setup (generated)

Generated from `rust/crates/ringer-steam/src/catalog.rs` by `ringer_steam::partner`; edit the catalog, then run
`RINGER_STEAM_WRITE_DOCS=1 cargo test -p ringer-steam partner`. API names must match exactly. Everything below
was created on the partner site for App 5915990 on 2026-12-19; a catalog change needs the same change there,
then a Steamworks publish (testing on App 480 uses Spacewar's own names).

## Achievements (22)

Stats & Achievements > Achievements. Icons: 256x256 JPG/PNG, achieved and locked (see `achievement-icons.txt`).
Where a progress stat is given, set it as the achievement's progress stat (min 0, max as shown).

| API name | Display name | Description | Hidden | Progress stat |
| --- | --- | --- | --- | --- |
| `FIRST_WIN` | First knuckle | Win your first match | no | - |
| `CLEAN_SWEEP` | Clean sweep | Win a match without your opponent capturing a marble | no | - |
| `ONLINE_WIN` | Ringer abroad | Win an online match | no | - |
| `STREAK_5` | On a roll | Win five matches in a row | no | `best_streak` 0..5 |
| `TOWER_CLEARED` | Black Taw | Beat the Tower with any fighter | no | - |
| `FIRST_BAG` | Mint condition | Open your first Marble Bag | no | - |
| `LEGENDARY_PULL` | Legend in the bag | Pull a Legendary marble | no | - |
| `MYTHIC_PULL` | Myth made glass | Pull a Mythic marble | no | - |
| `SHINY_PULL` | Something shiny | Own a Shiny marble | no | - |
| `PHENOMENON_PULL` | Something stirs | Own a marble with a phenomenon inside | no | - |
| `MINT_PULL` | Factory fresh | Own a Mint marble | no | - |
| `TRADE_UP` | Five for one | Trade up five marbles | no | - |
| `BOOK_SET` | Page complete | Complete a Marble Book set | no | - |
| `COLLECTOR_25` | Pocketful | Own 25 collectible marbles | no | `marbles_owned` 0..25 |
| `DAILY_7` | Every day a ringer | Claim the daily reward seven days in a row | no | `daily_streak` 0..7 |
| `FULL_SWEEP` | Thirteen for thirteen | Capture all 13 marbles in one match | no | - |
| `QUEST_DONE` | Errand runner | Finish a daily quest | no | - |
| `RACE_FINISH` | Down the Mountain | Finish a race down Marble Mountain | no | - |
| `RACE_GOLD` | Mountain Gold | Win gold on Marble Mountain | no | - |
| `RACE_STARS` | Star Collector | Pick up all 24 stars on Marble Mountain in one run | no | `race_best_stars` 0..24 |
| `LEVEL_20` | Marble Master | Reach level 20 | no | `player_level` 0..20 |
| `BAGS_25` | Bag habit | Open 25 Marble Bags | no | `bags_opened` 0..25 |

## Stats (12)

Stats & Achievements > Stats. Set by the game client ("SetBy: client"), default 0, no max change limit.

| API name | Type | Display name | Increment only | Notes |
| --- | --- | --- | --- | --- |
| `games_played` | INT | Games played | yes | Matches finished |
| `games_won` | INT | Games won | yes | Matches won |
| `marbles_captured` | INT | Marbles captured | yes | Marbles knocked out of the ring, all matches |
| `bags_opened` | INT | Marble Bags opened | yes | Bags opened (coins earned in play only); progress for BAGS_25 |
| `marbles_owned` | INT | Marbles owned | no | Collectible marbles held now (melting lowers it); progress for COLLECTOR_25 |
| `best_streak` | INT | Best win streak | yes | Longest run of wins; progress for STREAK_5 |
| `daily_streak` | INT | Daily streak | no | Daily rewards claimed in a row now; progress for DAILY_7 |
| `races_finished` | INT | Races finished | yes | Marble Mountain finishes |
| `race_best_stars` | INT | Most stars in a run | yes | Most Marble Mountain stars in one run; progress for RACE_STARS |
| `aura_points` | INT | Aura points | no | The aura status score (can fall) |
| `player_level` | INT | Level | yes | ringer_core::progression::player_level from match stats; progress for LEVEL_20 |
| `race_best_time` | FLOAT | Best Marble Mountain time | no | Seconds, best run (0 = none yet); the board keeps milliseconds |

## Leaderboards (6)

Stats & Achievements > Leaderboards. Community name = the title; writes: "trusted" is not needed (client
uploads). The game creates a missing board on first submit with these settings if the app allows it.

| Name | Title | Sort | Display | Upload | Details (in order) |
| --- | --- | --- | --- | --- | --- |
| `ringer_wins` | Most wins | Descending | Numeric | keep best | games played; games won; best win streak |
| `ringer_captures` | Most marbles captured | Descending | Numeric | keep best | games played; marbles captured |
| `ringer_collection` | Best collection | Descending | Numeric | force update | marbles owned; Legendary or better; Shiny; with a phenomenon |
| `ringer_aura` | Most aura | Descending | Numeric | force update | aura rank (0 NPC .. 4 Infinite Aura) |
| `marble_mountain_v2` | Marble Mountain (fastest) | Ascending | Time (milliseconds) | keep best | finish tick (60 Hz); stars; stars on the course; respawns; medal (0 none, 1 bronze, 2 silver, 3 gold); course version |
| `ringer_tower` | Tower (highest floor) | Descending | Numeric | keep best | best floor (1..8); fighters who cleared the Tower |

## Steam Cloud

Enable Steam Cloud; byte quota 1 MB, 10 files. Files (in the game's Remote Storage, no Auto-Cloud paths):

- `settings.json` ← save key `ringer3d.settings.v1` (envelope `{"at": ms, "data": ...}`, newest wins)
- `progress.json` ← save key `ringer3d.progress.v1` (envelope `{"at": ms, "data": ...}`, newest wins)
- `wallet.json` ← save key `ringer3d.wallet.v1` (envelope `{"at": ms, "data": ...}`, newest wins)
- `hooks.json` ← save key `ringer3d.hooks.v1` (envelope `{"at": ms, "data": ...}`, newest wins)

## Rich presence

Upload `rich_presence.vdf` (Localization > Rich Presence). Tokens: `#Menu`, `#Collection`, `#Tower`, `#Match`, `#Online`, `#Browsing`, `#Lobby`, `#Race`, `#Status`.

## Steam Input

`game_actions_5915990.vdf` declares the action sets. Default bindings per
controller type are made in Steam's configurator and published as the official config (owner step).

- `ring` (Ring): `aim`, `camera`, `power`, `fine_aim`, `shoot`, `cancel_shot`, `spin_left`, `spin_right`, `place_left`, `place_right`, `pause`
- `race` (Marble Mountain): `steer`, `throttle`, `brake`, `jump`, `respawn`, `pause`
- `menu` (Menus): `menu_cursor`, `menu_up`, `menu_down`, `menu_left`, `menu_right`, `menu_select`, `menu_back`, `menu_prev_tab`, `menu_next_tab`

## Inventory (earned cosmetics only)

Upload `itemdefs-earned.json` (Inventory Service > Item Definitions) after setting `appid` and the icon URLs.
Nothing is sold, nothing is random, nothing is tradable or marketable. Every promo rule is `ach:<API>`: the game
asks with AddPromoItem and Steam grants the item only if that achievement is unlocked, so a client claim is
never trusted. The call is compiled in only with the `inventory-grants` feature.

| itemdef | Marble | Promo rule | How it is earned |
| --- | --- | --- | --- |
| 2001 | Golden Taw | `ach:FULL_SWEEP` | Win a match 13 to 0 |
| 2002 | Prism | `ach:LEVEL_20` | Reach level 20 |
| 2003 | Aurora | `ach:PHENOMENON_PULL` | Own a marble with a phenomenon inside |
| 2004 | Comet | `ach:BAGS_25` | Open 25 Marble Bags |
