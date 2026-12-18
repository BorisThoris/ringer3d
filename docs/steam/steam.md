# Ringer 3D on Steam: the submission package

Everything Steamworks asks for, ready to paste, for the native (Rust + Bevy) build. Supersedes the
Electron-era draft in `steam-store-page.md` (kept for its research notes). Nothing is submitted.
The App ID is **5915990** (created 2026-12-18): `ringer_steam::APP_ID`, `steam/steam_appid.txt` and
`steam/depot/app_build.vdf` use it. `RINGER_STEAM_APP_ID=480` runs the game as Spacewar for testing.

## Owner-only steps, in order
1. Pay the Steam Direct fee in Steamworks and create the app. Note the App ID.
2. Put the App ID in `rust/crates/ringer-game` (the `STEAM_APP_ID` constant) and `steam_appid.txt`
   next to the exe, and create the achievements, stats and leaderboards listed below (names must match).
3. Paste the store fields below, upload the art from `project-media/steam-art-v2/`
   (`docs/steam/store-art.md` maps file to slot) and the description media under Extras.
4. Answer the content survey and the AI disclosure (drafts below) yourself.
5. Upload a build with the depot script, set it live on a beta branch, test it, then mark the
   store page and the build ready for review. Valve reviews both (a few business days each).

Decisions still open for the owner: price (the page says pay-once; $4.99 was the earlier
recommendation), and whether to keep the Android/iOS builds (the Rust build covers Steam and the
web; phones would need Bevy's mobile targets, extra work).

## Basic info
The store fields (short description, About text, requirements, genres, tags, categories, controller
text, languages, price) are fact-checked against the Rust game in `steam-store-page.md`, which
supersedes the lists that used to be here. In short: online play is one on one with Steam friends,
there is no pass and play, and Steam Inventory is not a store feature.

## Every claim on the page, and what proves it before submission
| Claim | Proof needed in the Rust build |
| --- | --- |
| Same shot always rolls the same way | `ringer-core/tests/golden.rs` (done, native and wasm32) |
| Seven fields, generated symmetric maps, breakables | `tests/maps.rs` (done); seen in captures |
| Tower: 8 rivals, 4 starters, endings, guide shortens | `story.rs` (done); screens to build |
| Eight bot levels that see what you see | `bot.rs` (done) |
| Marble Mountain: jumps, tunnel, boost pads, 2 shortcuts, medals, leaderboard | race port + ascending leaderboard |
| Bags with odds printed, Shiny, phenomena, Premium Collection, earned four, Marble Book, melt | forge + economy port, shop screens |
| Online 1 on 1 with Steam friends, invites, bot takes a dropped seat (no pass and play) | Steam lobbies + P2P, tested with two accounts |
| Daily quests, playtime gifts, daily reward | `progression.rs` (done) + screens |
| Achievements, leaderboards, Cloud, rich presence, controller support | each checked on App 480 (`steam/README.md` table) |
| No money spent inside | no microtransactions and no paid Inventory items in the Steam build |

Remove a line from `steam-about.txt` if its proof isn't done when the page is submitted.

## Content survey and AI disclosure (owner answers)
- No violence, blood, sexual content or gambling with money. Marble Bags are random cosmetic items
  bought only with coins earned in play, with the odds shown; they cannot be bought with money.
- AI disclosure draft: "The game's code was written with heavy help from AI coding tools. Every
  image in the game and on the store page is drawn by that code or by scripts from it (no image
  generator was used); sound effects are Kenney's CC0 sounds and sounds synthesised in code. No
  AI-generated images, music or voices are in the game." The owner confirms who wrote the Tower
  fighters' bios and taunts before sending.

## Media
- Capsules, library art, icons, section plates, badge strip: `project-media/steam-art-v2/`, made
  by `scripts/store-art/build.py all` (see `store-art.md`). Backgrounds are still TS captures; the
  final set is made from 4K captures of the Rust build.
- Screenshots (at least 5, 1920x1080, the game only, no added text) and the trailer (MP4 H.264,
  with game sound) come from the Rust build.
- Description clips: 12 s or shorter, MP4 converted to WebM on upload; Tower, Marble Mountain,
  bag opening and daily screens still need footage.
