# Ringer 3D native: Rust + Bevy rewrite, tracking list

Owner's decision (2026-12-17): one native stack, Rust + Bevy, built natively for Steam and to
wasm32 for web deploys; UI drawn from authored images made by scripts (no AI art); every feature
of the TypeScript game plus everything the Roblox version has that it doesn't; ready for Steam
with the store page prepared (the owner submits once the app exists).

The TypeScript game (`src/`, branch `native-port`) is the reference until the Rust game reaches
parity; its builds (Electron/Steam, Tauri, Capacitor, web) keep working until then.

Status: **done** (ported and checked), **wip**, **todo**, **mapped** (done differently, reason
given), **dropped** (not carried over, reason given).

## Workspace (`rust/`)

| Crate | What | Targets |
| --- | --- | --- |
| `ringer-core` | rules, deterministic physics, rng, props, (to come) maps, bots, economy, progression, race sim | every target, no engine |
| `ringer-game` | the Bevy app: rendering, input, UI, audio, scenes | native, wasm32 |
| `ringer-steam` | `Platform` trait; `SteamPlatform` (steamworks 0.13.1, raw sys for inventory/timeline) and `NullPlatform` | Steam on native; Null on wasm32 |

Pins: rapier3d =0.36.1 (`enhanced-determinism`; the same parry 0.31.1 / nalgebra 0.35 the JS
`rapier3d-deterministic-compat` 0.21 was built from), Bevy 0.20.1, steamworks =0.13.1.

## Determinism (the foundation)

| Check | Status |
| --- | --- |
| Rust sim replays the TS game's recorded matches bit for bit (7 fields x 3 difficulties, 293 shots: layout bits, hash, scores, steps, impacts) | **done** (`ringer-core/tests/golden.rs`, goldens from `tests/golden-export.test.ts`) |
| Same replay in wasm32 (`wasm-bindgen-test-runner` under Node) | **done**: 293/293, so Steam and web players can share a table |
| Glue maths: `libm` for transcendentals, V8's `Math.hypot`/`Math.round`, f64 glue crossing into Rapier as f32 where the TS did | **done** (`jsmath.rs`) |

## The TypeScript game, feature by feature

| Area | TS source | Rust |
| --- | --- | --- |
| Shot physics, props, cups, zones, bumps, camber, hop, safety net | `src/core/physics.ts`, `props.ts` | **done** |
| Rules: turns, shoot again, captures, game over, dry shots, snapshot/restore, shot log, hash | `src/core/match.ts` | **done** |
| Rng (mulberry32), hashString | `packages/marble-forge/src/rng.ts` | **done** |
| Fields and surfaces (7) | `src/game/arenas.ts` | **done** (`arenas.rs`; surfaces checked against the goldens) |
| Map generator (difficulty, seed, pieces) | `src/game/maps.ts` | **done**: all 21 golden maps piece for piece (`tests/maps.rs`) |
| Bots and profiles (imagine on the sim, careful, blunder, tremor) | `src/ai/` | **done**: 22 bot shots across 7 fields and 6 profiles pick the TS shot (quantized; the tremor's last float bit can differ from V8's `Math.log`) and land on the same hash; `BotPlanner` thinks in slices for wasm |
| Session: fixed step, slow motion, hit-stop, fast-forward, bot aiming | `src/game/session.ts` | todo |
| Controls: drag aim, knuckle down, power bar, spin pad, keys, camera modes | `src/render/controls.ts`, `Hud.tsx` | todo |
| Rendering: fields, marbles (marble-forge), phenomena, toon/ink, bloom, surface FX, juice | `src/render/`, `packages/marble-forge/src/three/` | wip (render spike) |
| Marble generator, collectibles, wear, Shiny, phenomena, Marble Book, trade-up, melt | `packages/marble-forge/src/` | **done** (`forge/`; ~1,500 marbles and collectibles equal to the TS output, native and wasm32) |
| Economy: wallet, coins, bags, daily reward, store receipts | `src/core/economy.ts`, `src/game/wallet.ts` | rules **done** (`economy.rs`, wallet JSON unchanged); coin packs dropped (no money spent inside on Steam) |
| Progression: levels, titles, quests, gifts, Tower floor pay | `src/core/progression.ts` | **done** (`progression.rs`; quest draws checked against TS draws) |
| Tower (story ladder, fighters, series) | `src/game/story.ts`, `src/ui/story.tsx` | rules **done** (`story.rs`; ladders checked against TS); screens todo |
| Menus, profile, settings, collection/shop, Today, news, coaching, callouts, bag reveal | `src/ui/` | todo (authored-image UI) |
| Sound: synthesised SFX, UI sounds, roll, ambience | `src/render/audio.ts`, `uiSounds.ts` | todo |
| Online: rooms, relay server, host-authoritative hash check, resync, emotes | `src/net/`, `server/` | todo: Steam lobbies + P2P on Steam; WebSocket relay on web |
| Headless agent interface (JSON over stdio), headless bot runner | `src/headless/` | todo |
| Replays (shot log) | `src/core/match.ts` | todo (UI) |
| Steam: achievements, stats, leaderboards, cloud, rich presence, inventory bags, overlay | `steam/*.cjs`, `src/steam*.ts`, `src/services/` | wip: `ringer-steam` builds for Windows/Linux/wasm; read-only probe passed on App 480 |
| Platform stores: Play billing, Microsoft Store | `src/platformStore.ts` | dropped for now: the native build targets Steam and web; mobile needs Bevy mobile (owner decision) |
| Mobile builds (Android/iOS via Capacitor) | `android/`, `ios/` | **open question for the owner**: Bevy can target Android/iOS, but it is extra scope |

## Roblox-only features (to port)

| Feature | Roblox source | Rust |
| --- | --- | --- |
| Daily quests, playtime gifts, level titles, Tower floor pay | `Social.luau` | ported to TS (bf23b4f); Rust todo |
| Bag reveal (shake, burst, rays, sting), UI sounds | `Kit.showcase`, `Sfx.luau` | ported to TS (27562c3); Rust todo |
| Juice: hit-stop, POW words, combo calls, ring-line flash, STICK!, LAST MARBLE!, coach cards | `Juice.luau`, `Coach.luau` | ported to TS (27562c3, 2bae361); Rust todo |
| Premium Collection (8 marbles for coins), earned Golden Taw / Prism / Aurora / Comet, Ruby / Moss / Sunset | `Config.luau`, `Market.luau` | catalogue **done** in Rust (`premium.rs`); shop screen todo |
| MarbleFX: signature effects per named marble, by tier, phenomenon, Shiny; auras, moons | `MarbleFX.luau` | todo |
| Companion marble floating beside the player | `Pets.luau` | todo (menu companion) |
| Limited marbles with serial numbers | `Collectibles.luau` | mapped: local Marble Book rewards (no global counter offline); Steam Inventory could serialise later |
| Stats overlay (F3): fps, shot hash check, layout hash | `Stats.luau` | todo |
| Per-field skies, set pieces, critters, ambience | `Skies.luau`, `Ambience.luau`, `Ground.luau` | todo |
| Marble Mountain race: spline track, 60 Hz track-space sim, jumps, boost pads, shortcuts, medals, input-log verification, bot drivers | `RaceTrack.luau`, `RaceSim.luau`, `Race.luau`, `RaceClient.luau` | todo (tests: expert bot about 37.0 s, clean main route about 49.5 s; Gold 39.5 s, Silver 45 s, Bronze 54 s) |
| Lobby hub: roll your marble, gates, lawn coins, mushrooms, mascot | `LobbyWorld.luau`, `LobbyFun.luau`, `Mascot.luau` | todo (last) |
| Global leaderboard | `Leaderboard.luau` | mapped: Steam leaderboards |
| Badges | `store/listing.json` | mapped: Steam achievements |
| Game passes, VIP x2, Premium x1.25, Robux products | `Market.luau` | dropped: pay once on Steam; no paid multipliers, no paid random items |
| ACE-Step music | `audio/music-*.ogg` | dropped: the Steam page says no AI content |
| Analytics economy events | `Data.luau` | dropped (no telemetry in the Steam build) |

### Newer Roblox work on `origin/play-store` (not on this branch's `roblox/`)

About 30 Roblox commits (to 2026-11-18) live only on `play-store`. Its `roblox/src` is the
reference for these.

| Feature | Roblox source (play-store) | Rust |
| --- | --- | --- |
| Aura points: knockouts farm them, flops cost them; ranks NPC to Infinite Aura; the table's Main Character | `Server/Aura.luau`, `Juice.luau` popups | rules **done** (`flex.rs`); popups todo; an Aura leaderboard on Steam |
| Level auras (Spark to Prism), shop auras for coins (Frost to Celestial), pick what you wear, crown for the race record holder | `Server/Flex.luau` | rules **done** (`flex.rs`); drawn round the player's marble instead of an avatar |
| Friend boost: +10% coins per friend at the table, up to +30% | `Flex.luau`, `Economy.luau` | rules **done**; friends = Steam friends in the lobby |
| Daily wheel (coins, 15 min double coins, a free bag) | `Flex.luau` (179b096) | rules **done** (seeded by day and player, so a respin can't change it) |
| Welcome-back gift (300 coins after 3+ days away), weekend double coins, all-three-quests bonus (100) | `Config.luau`, `Social.luau` | rules **done** (`flex.rs`, `progression.rs`) |
| Race: River Leap finale, Summit Drop, physical banking, course versions, own-best and rival ghosts with splits, stars on learnable lines, Bronze 55 s, race pay capped after 5 a day | `RaceTrack`, `RaceSim`, `Race.luau` | **done** (course 2: expert 36.03 s Gold, clean 49.15 s, 24 stars; native = wasm32; ghosts/splits as data); race HUD todo |
| Race badges (Down the Mountain, Mountain Gold, Star Collector) | `store/listing.json` | mapped: Steam achievements |
| Promo codes, weekly race prizes, favourite prompt | `Flex.luau`, `Race.luau` | dropped: need Roblox's server or platform |

## Steam features (all that fit the game)

Achievements (with progress), stats, leaderboards (score boards, ascending race time board),
Steam Cloud saves, rich presence (+ localisation tokens), friends and invites, lobbies and P2P
(online play), overlay, Inventory (Marble Bags as items, drops), Timeline markers (captures,
wins, race finishes), Remote Play Together, Steam Input (controller), screenshots, Steam Deck
detection. Each is listed with its check on App 480 in `steam/README.md` once wired.
