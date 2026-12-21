# Steam store page: Ringer 3D (App 5915990)

What goes into Steamworks → Edit Store Page for **App 5915990** (created 2026-12-18 on the owner's
Steamworks partner account). This is a draft for the owner. The page is filled in as drafts only and
nothing is submitted for review. Every claim describes the **Rust + Bevy game** on `rust-rewrite-round2`
(`rust/`, checked at `512f95c`). The Electron/WebGL text that this page used to carry is gone.
`steam-about.txt` is the same About text as a bare file, so it can be pasted straight in.

**Before submitting:**
- **App ID.** The game connects as App 5915990 (`ringer_steam::APP_ID`; `RINGER_STEAM_APP_ID=480`
  runs it as Spacewar for testing). The achievements, stats and leaderboards in
  `steamworks-setup.md` were created on the partner site on 2026-12-19 (with Steam Cloud, 10 MB and
  10 files, and launch option `ringer-game.exe`); they take effect once the Steamworks settings
  are published. A build started outside Steam relaunches through Steam unless `steam_appid.txt`
  sits next to the exe (development only; the depot must not ship it).
- **The name.** The owner chose "Ringer 3D" for the store and kept the in-game logo as "Ringer".

Steam's text rules, followed below: no links in the description, no time-based words ("new", "now
available"), no review scores or awards in images, and screenshots that show only the game.

## Fact check (what each claim rests on)

"Code" means it is in the Rust source at `512f95c`. "Captured" means it was seen in the 2026-12-18
Windows Vulkan captures (RTX 3090, isolated window station). "Not on Steam" means it was never run
against a real Steam client or App 5915990: every capture ran on the null platform, because Steam
was not running.

| Claim | Status | Where |
| --- | --- | --- |
| 13 marbles in a cross; knock them out and keep them; shoot again; most marbles wins | code + captured | `ringer-core/src/rules.rs`, coach tips |
| Start a turn anywhere on the ring line | code + captured | coach tip "slide along the ring line", Z/C keys |
| Backspin/topspin on the shooter | code | `physics.rs` `launch` (spin scales the rolling spin) |
| Same shot rolls the same way; instant replay re-runs a shot bit for bit | code + tests | `ringer-core/tests/golden.rs`, `hooks/replay.rs` |
| 7 fields with their own ground physics | code + captured (all 7) | `ringer-core/src/arenas.rs` `ARENAS: [Arena; 7]` |
| Generated maps, Easy/Medium/Hard, rotational symmetry | code + captured (setup screen) | `maps.rs` |
| Mugs and pots shatter, sandcastles crumble, books, erasers, cones, logs slide | code | `ringer-core/src/props.rs` |
| Black ice on the lake; bumpers, speed pads and cups only on mini-golf | code | `maps.rs` skins |
| Toy block towers, domino runs, can pyramids around the ring get knocked over (cosmetic) | code + captured | `breakables/` |
| Tower: 8 floors (7 challengers + Obsidian, the Black Taw), each on the rival's home field | code + captured (select, ladder, versus, floor) | `story.rs` `build_tower` |
| 4 starting fighters, 5 to unlock; one ending per fighter | code + captured (select screen) | `story.rs` `FIGHTERS` (`starter`, `ending`) |
| Aim guide shortens, then goes; ice floors best of three, Black Taw best of five | code + captured (ladder) | `story.rs` `STAGE_GUIDE`, `series_on` |
| 8 bot levels, Rookie to Legend; bots see what you see | code + captured (setup screen text) | `ringer-core/src/bot.rs` |
| Marble Mountain: banked turns, a tunnel, jumps, boost pads, 2 shortcuts, 24 stars, Gold/Silver/Bronze, race your best run's ghost | code + captured (race tour) | `ringer-core/src/race/`, `race_mode/` |
| Marble Bags for coins only, odds on the bag (55 / 28 / 12 / 4.5 / 0.5 %) | code + captured | `forge/generate.rs` `RARITY`, bag screen |
| Shiny 1 in 50; phenomena: aurora, inferno, void, storm, geode, starfall | code | `forge/collectible.rs` `SHINY_ODDS`, `generate.rs` `Effect` |
| Premium Collection: 8 marbles for coins, never money; 4 earned (Golden Taw, Prism, Aurora, Comet); 3 free picks | code + captured (shop) | `ringer-core/src/premium.rs` |
| Marble Book sets, melt for coins, trade up 5 for 1 | code + captured | `collection/` |
| Daily reward streak, welcome-back gift, weekend double coins, daily wheel, 3 daily quests | code + captured | `collection/ui.rs`, `progression.rs` |
| Levels, titles, aura, profile card | code + captured | `hooks/profile.rs` |
| Online: **1 on 1** with Steam friends (invite or "Join game"), add a bot, a bot takes a dropped seat, rematch vote | code, **not on Steam** | `online/` (`max_players: 2`), `ringer-steam/src/lobby.rs` |
| Every online shot is re-simulated and hash-checked on both sides | code + tests | `ringer-net/src/session.rs` |
| 22 achievements, 6 leaderboards, Steam Cloud (4 files), rich presence, Timeline markers | code, **not on Steam** | `ringer-steam/src/catalog.rs`, `steam.rs` |
| Controller: match, menus, Tower, collection, race; Xbox / PlayStation / Deck prompt glyphs | code + captured (virtual pad, not a physical one) | `controls/`, pad tour and pad autoplay captures |
| Steam Input action sets | code, **not on Steam** | `docs/steam/game_actions_5915990.vdf` |
| No money spent inside the game | code | no purchase API is called; the Supporter Pack DLC id is 0 (`premium.rs`) |

**Left out because they are not true of the Rust game:**
- Pass and play. There is no local multiplayer: seat 0 is the only human seat, and the other seat
  is a bot or the online peer.
- Online rooms for 2 to 4, a room browser and 4-letter codes on Steam. Rooms hold two players.
  Room codes belong to the web build's relay, which the native build cannot reach because it has no
  WebSocket client.
- Steam Inventory items. Granting them is compiled only with the `inventory-grants` feature.
- Playtime gifts. The rule exists in `progression.rs`, but no screen shows them.
- Spinning a marble up close. Bag reveals and the collection draw flat marble icons; only the
  match, the Home screen and the race draw marbles in 3D glass.
- Remote Play Together (it needs local multiplayer) and the Supporter Pack (no DLC exists).

## Short description (267 characters, limit 300)

```
The playground marble game, rebuilt in 3D with real physics. Flick your shooter into the cross, knock marbles out of the ring and keep them. Seven fields, a Tower of eight rivals, a downhill marble race, eight bot levels and one-on-one online play with Steam friends.
```

If online play is not proven with two real Steam accounts before launch, end it with "...a downhill
marble race and eight bot levels from Rookie to Legend." instead, and delete the online block below.

## About This Game (Steam BBCode)

The `[img]` lines are the section plates and badge strip from `project-media/steam-art-v2/extras/`.
Upload them under Store Page → Description → "Upload image" first, or delete those lines to paste
plain text. There are no description clips yet: the old ones were TypeScript-game footage and are
removed. The same text is in `steam-about.txt`.

```
[img]{STEAM_APP_IMAGE}/extras/badges.png[/img]
[h2]The playground marble game, rebuilt in 3D with real physics.[/h2]
[b]Pay once. No ads, no subscription, nothing to buy inside, and every marble plays the same.[/b]

[img]{STEAM_APP_IMAGE}/extras/h01_flick.png[/img]
[b]Thirteen marbles sit in a cross. Knock them out of the ring and they are yours.[/b]
[list]
[*][b]Knuckle down anywhere:[/b] start each turn from any point on the ring line.
[*][b]Shoot again:[/b] knock one out and keep your shooter inside, and you go again from where it stopped.
[*][b]Spin:[/b] backspin holds your shooter back after a hit, topspin rolls it on through.
[*][b]Real physics:[/b] every roll, bounce and break is simulated, and the same shot always rolls the same way. Watch any shot again with the instant replay.
[/list]

[img]{STEAM_APP_IMAGE}/extras/h02_fields.png[/img]
[b]A shot that works on the desk runs away on the ice.[/b]
[list]
[*][b]Seven grounds:[/b] the Desk, the Cul-de-sac, the Back Lawn, the Beach, the Frozen Lake, the Gravel Pit and the Mini-Golf Course, each with its own grip, bumps, slope and edge.
[*][b]A new map whenever you want one:[/b] books, pencils and coins on the desk, cracks and cones in the street, molehills and twigs on the lawn, driftwood and shells on the beach, black ice on the lake, bumpers and cups on the mini-golf course. Easy, Medium or Hard.
[*][b]Fair to every seat:[/b] maps are laid out with rotational symmetry, so nobody gets the easy side.
[*][b]Things break:[/b] mugs shatter, sandcastles crumble, books slide when you hit them, and toy towers and domino runs around the ring go flying.
[/list]

[img]{STEAM_APP_IMAGE}/extras/h03_tower.png[/img]
[b]Eight rivals, each on their home ground, and the Black Taw waiting at the top.[/b]
[list]
[*][b]Pick a fighter:[/b] four to start, each with a marble and an ending of their own. Beat the rest to unlock them.
[*][b]It gets harder as you climb:[/b] tougher maps, steadier hands, best-of series on the ice, and the aim guide shortens and then disappears.
[*][b]Fair bots:[/b] eight skill levels from Rookie to Legend for Quick Match. They see only what you see and flick with a shaky thumb like anyone else.
[/list]

[img]{STEAM_APP_IMAGE}/extras/h04_mountain.png[/img]
[b]Leave the ring and roll down Marble Mountain.[/b]
[list]
[*][b]A downhill track:[/b] banked turns, a glowing tunnel, jumps, boost pads and two shortcuts for the brave.
[*][b]Beat the clock:[/b] Gold, Silver and Bronze times, 24 stars to collect, and the ghost of your best run to race.
[/list]

[img]{STEAM_APP_IMAGE}/extras/h05_collect.png[/img]
[b]Glass marbles, and no two from a bag alike.[/b]
[list]
[*][b]Marble Bags:[/b] bought with coins you win by playing. The odds are printed on the bag: Common 55%, Rare 28%, Epic 12%, Legendary 4.5%, Mythic 0.5%.
[*][b]Rare finds:[/b] one in 50 is Shiny, and some carry a phenomenon inside the glass: an aurora, an inferno, a void, a storm, a geode or falling stars.
[*][b]The Premium Collection:[/b] eight marbles you buy with coins, never with money. Four more can only be earned.
[*][b]The Marble Book:[/b] complete sets for coins, trade up five of a kind, and melt the marbles you don't want back into coins.
[/list]

[img]{STEAM_APP_IMAGE}/extras/h06_together.png[/img]
[b]One on one with a Steam friend.[/b]
[list]
[*][b]Invite a friend[/b] to your table, or join theirs from your friends list. Add a bot to the room, and a bot takes the seat of anyone who drops.
[*][b]Fair online:[/b] both games roll every shot the same way and check each other, so nobody can fake a result.
[/list]

[img]{STEAM_APP_IMAGE}/extras/h07_daily.png[/img]
[b]Something every day.[/b]
[list]
[*][b]Daily reward:[/b] a seven-day streak, a welcome-back gift and double coins at the weekend.
[*][b]Daily wheel and three daily quests,[/b] paid in coins.
[*][b]Levels, titles and aura[/b] on your profile card, and Steam leaderboards for wins, captures, aura, collection, the Tower and Marble Mountain.
[/list]

[img]{STEAM_APP_IMAGE}/extras/h08_payonce.png[/img]
[b]One price, the whole game.[/b]
[list]
[*][b]No ads, no subscription, nothing to buy with money inside.[/b]
[*][b]Steam features:[/b] 22 achievements, leaderboards, Steam Cloud saves, rich presence, Timeline markers, invites, and controller support with Xbox, PlayStation and Steam Deck button prompts.
[*][b]Mouse, keyboard or controller:[/b] pull back from your shooter and let go to flick, or aim with the stick and squeeze the trigger for power.
[/list]
```

Delete a line or block when its proof is not done by submission (see "Unverified" below). The
online block (`h06` and its list) and "invites" in the last list go together.

## System requirements

**Measured** (2026-12-18, Windows 11, RTX 3090 driver 621.47, Vulkan, 1920x1080, the exe from
`scripts/build-windows.sh` with the steam feature on the null platform):
- Install folder: 124 MB (exe 101 MB, DXC DLLs 16 MB, `steam_api64.dll`, sky maps and sounds).
- Game memory (largest working set, sampled every 2 s): 364 MB in the collection screens, 548 to
  768 MB in matches, the Tower and the race.
- GPU memory: about 1 to 2 GB above the desktop's own use (the whole-card reading, shared with other
  programs, rose from about 2.9 GB to 4.7 GB).
- Frame rate (offscreen and uncapped, so it shows headroom, not a play cap): Marble Mountain 218 and
  269 fps average over two runs (p95 6.5 and 4.7 ms). The three-glass-marble close-up bench ran at
  95 fps.
- Backend: the game picks **Vulkan** on Windows (`WGPU_BACKEND=dx12` switches to DirectX 12). It
  does not fall back to DX12 by itself, so a PC with no Vulkan driver will not start it. On DX12 the
  first field takes about 4 s to prepare with the bundled DXC (minutes without it).

No low-end PC has been measured. The minimum column is an estimate.

**Minimum (estimate)**
- OS: Windows 10 64-bit
- Processor: 4 threads, 2.5 GHz
- Memory: 4 GB RAM
- Graphics: a GPU with a Vulkan driver and 2 GB of video memory (Intel UHD 620 / GeForce GTX 750 Ti / Radeon RX 460 class)
- Storage: 300 MB available space
- Additional notes: set Graphics quality to "Battery saver" on integrated graphics. Online play needs a broadband connection and Steam.

**Recommended (estimate, from the RTX 3090 headroom)**
- OS: Windows 10 or 11, 64-bit
- Processor: 6 threads or more
- Memory: 8 GB RAM
- Graphics: a GPU with a Vulkan driver and 4 GB (GeForce GTX 1060 / Radeon RX 580 class)
- Storage: 300 MB available space

**Linux / SteamOS:** leave it unticked for now. `scripts/build-linux.sh` links a Linux build, but that
build has never been started. A release depot must be built with `--sniper` (see
`docs/steam-deck.md`). The Windows build under Proton was not tried either.

## Basic info, genres, tags, categories

- **Name:** Ringer 3D (see the name note at the top)
- **Genres:** Casual, Indie, Sports
- **Tags, most relevant first:** Physics, Tabletop, Casual, Singleplayer, 3D, Family Friendly,
  Colorful, Collectathon, Online PvP, Racing, Controller, Cute, Stylized, Relaxing.
  Leave out Local Multiplayer, Split Screen and Remote Play Together (there is no local
  multiplayer), and Online PvP if online play does not ship.
- **Steam categories:** Single-player, Multi-player, PvP, Online PvP, Steam Achievements,
  Steam Cloud, Steam Leaderboards, Family Sharing, and controller support (see below). Add Steam
  Timeline if Steamworks lists it as a category; the markers are in the code. Leave Shared/Split Screen,
  Remote Play Together, In-App Purchases, Steam Trading Cards and Steam Workshop unticked.
- **Languages:** English, interface only. The game has no voice acting and no other language.
- **Website:** leave empty (no link to another store).
- **Price:** paid, **$7.99** (owner's call, 2026-12-21: "whatever price is best given competitors"),
  coins earned in play only and no coin packs. The closest games are $5.99-$9.99 (Carrom Slam
  $5.99, Crokinole and Pool Nation $6.99, Marble's Marbles $7.99, Cozy Marbles and the other
  "Ringer" $9.99; `competitors.md`); $7.99 is the middle, and the money gripes there are about
  subscriptions, paid editors and DLC, not a one-time price. Optional 20% launch discount ($6.39);
  see `steam-launch-plan.md`.

## Controller support

**Owner's call.** Every screen takes a pad in code, and the pad tour drove Home, the race,
results and pause, and Home again with a virtual pad and no clicks. Pad autoplay played whole
matches with Xbox, PlayStation and Deck glyph sets. No physical pad, Steam Input configuration or
Deck has been used yet. Tick "Full controller support" once a real Xbox or PlayStation pad has
played a match, the Tower, the race and the collection with no mouse. Until then tick "Partial
controller support".

Paste-ready (for the controller details field or the end of the About text):

```
Play with a mouse, a keyboard or a controller. Xbox and PlayStation controllers work in matches, menus, the Tower, the collection and Marble Mountain, with matching button prompts. On Steam Deck the prompts show the Deck's own buttons.
```

The Steam Input action manifest is `docs/steam/game_actions_5915990.vdf`. Publish an official configuration in Steam's configurator (see
`docs/steam-deck.md`). Steam Deck compatibility review: request it only after a Deck run. Do not
claim Deck Verified on the page.

## Content survey and AI disclosure (the owner answers the survey)

- **Mature content:** none: no violence, blood, sexual content or gambling with money. Marble
  Bags are random cosmetic marbles, bought only with coins earned by playing, with the odds shown on
  the bag. They cannot be bought, sold or traded for money. Every marble plays the same.
- **AI content disclosure (draft):**
  > Ringer 3D's code was written by the developer with heavy assistance from AI coding tools. Nothing
  > players see or hear was made by an AI image, music or voice generator. The fields, scenery, map
  > pieces, marbles, characters and menus are drawn procedurally by the game's own code as it runs.
  > Lighting comes from CC0 HDRIs by Poly Haven. Sound effects are Kenney's CC0 Impact Sounds, and the
  > rolling sound and the music pad are synthesised in code. The store art and screenshots are real
  > game renders composed by script. No AI-generated images, music or voices are in the game or on
  > this page.

  Owner checks before sending: whether visuals drawn at runtime by AI-assisted code count as
  "live-generated content" on Steam's form (the honest default is to disclose the AI-assisted code,
  as above). Also confirm who wrote the Tower fighters' names, bios, taunts and endings and the
  coach and mascot lines (`ringer-core/src/story.rs`, `coach.rs`), and add a line if AI drafted them.

## Images

Art: `project-media/steam-art-v2/`, rebuilt from the Rust captures by
`python3 scripts/store-art/build.py all` (see `store-art.md`). Upload-ready copies, with the
screenshots, are in `D:\agent-work\ringer3d\2026-12-18-store\upload\`.

| Steam slot | Size | File |
|---|---|---|
| Header capsule | 920x430 | `header_capsule.png` |
| Small capsule | 462x174 | `small_capsule.png` |
| Main capsule | 1232x706 | `main_capsule.png` |
| Vertical capsule | 748x896 | `vertical_capsule.png` |
| Page background (no text) | 1438x810 | `page_background.png` |
| Shortcut icon | 256x256 | `shortcut_icon.png` |
| Community icon | 184x184 JPG | `community_icon.jpg` |
| Library capsule | 600x900 | `library_capsule.png` |
| Library header | 920x430 | `library_header.png` |
| Library hero (no text) | 3840x1240 | `library_hero.png` |
| Library logo | 1280x720 transparent | `library_logo.png` |
| Description plates and badge strip | 1100x150, 1090x120 | `extras/` |

## Screenshots (store order)

1920x1080 PNGs of the Rust game, Windows Vulkan on the RTX 3090, with no debug overlay, captured
2026-12-18 by the game's own tours. Steam shows no captions; these say what each shot proves. The
files are in `D:\agent-work\ringer3d\2026-12-18-store\upload\screenshots\` and as JPG copies in
`project-media/steam-2026-12-18/screenshots/` (the store art reads these).

| # | File | Caption | Source capture |
|---|---|---|---|
| 1 | `01-desk-break.png` | The Desk: the opening shot hits the cross among books, pencils and coins. | `tour4/arena-1-desk.png` |
| 2 | `02-mountain-river-leap.png` | Marble Mountain: the River Leap, the last stretch before the finish gate. | `race/river-leap-native.png` |
| 3 | `03-tower-versus.png` | The Tower: Ember against Pip, the Clay Kid, on floor 1 of 8, with his taunt. | `tour5/tower-versus.png` |
| 4 | `04-culdesac-scatter.png` | The Cul-de-sac: the break scatters the cross across cracked concrete; a domino run stands behind the ring. | `tour3/arena-2-culdesac.png` |
| 5 | `05-bag-legendary.png` | A Legendary marble out of a Marble Bag bought with coins; the odds are printed on the bag behind it. | `screens/reveal-legendary-native.png` |
| 6 | `06-mountain-tunnel.png` | Marble Mountain: through the Glow Tunnel, split against the best run. | `race/tunnel-native.png` |
| 7 | `07-beach-break.png` | The Beach: a ring drawn in the sand, and the marbles spreading after the break. | `tour4/arena-4-sand.png` |
| 8 | `08-controller-aim.png` | With an Xbox controller: aim line, power at 73% and the matching button prompts. | `padplay-xbox/pad-aim-xbox.png` |

Not used: the online lobby. The capture shows the relay variant with a room code, which Steam
players never see, and no two-account Steam lobby has been captured. The marble close-up bench is a
renderer test scene, not a screen in the game.

## Trailer

**Uploaded 2026-12-21** as "Gameplay Trailer" (category Gameplay, visible, before the screenshots, all
ages): 42 s, 1920x1080 H.264, **silent** audio track. `scripts/store-shots/capture.sh OUT record`
records the takes (Home, mini-golf, desk, beach, street, Marble Mountain; one process each, every
frame on a fixed 30 fps game clock, RTX 3090), then `scripts/store-shots/trailer.sh OUT` joins them
with an end card and encodes with NVENC. The ice take is left out (the bot cleared the ring before
the player's turn).

Sound: the record job now also writes each take's `--audio-out` mix (music pad, rolling, clacks,
chimes, UI), and trailer.sh cuts it to the frames by the logged game times. That path compiles but
has **not run end to end**: the VM went down during the first sound capture. Re-run both scripts,
then use Replace on the Steam trailer.

## Unverified

- Everything marked "not on Steam" above: achievements, stats, leaderboards, Cloud, rich presence,
  Timeline, Steam Input, invites and lobbies have never run against App 5915990 or any real Steam
  client from the Rust build.
- Online play: never played between two real Steam accounts over the internet. P2P uses Steam's
  networking messages (`ISteamNetworkingMessages`, which Steam relays). It is tested only in-process
  over a stand-in hub.
- Controller: virtual pad only (Bevy raw gamepad events). No physical pad, no Steam Input config, no Deck.
- System requirements: everything except the RTX 3090 numbers is an estimate.
- AI disclosure: who wrote the Tower and coach text.
- Steam's category list (whether "Steam Timeline" is offered as a category) was not looked up.

## Store page state, 2026-12-21

- **Screenshots** replaced with ten 1920x1080 captures of the pixel-art build (RTX 3090), taken by
  `scripts/store-shots/capture.sh` and picked by `scripts/store-shots/assemble.py` (copies in
  `project-media/steam-store/`, captions in the upload's `captions.json`). Eight are Gameplay, the
  bag reveal and quick match are In-Game Menu; all marked suitable for all ages.
- **Support email**, **planned release date** (shown as "Q1 2027"; internal date 31 March 2027,
  changeable), **content survey** (published: online interactivity, simulated chance-based
  mechanics for the coin-bought bags and the daily wheel, AI disclosure for code and store text),
  **library logo placement** (bottom left) set in Steamworks.
- Not on the page yet: pass and play / Local Multiplayer (works in a GPU tour, not yet tried by a person), Remote Play Together
  (untested), sound on the trailer (see Trailer),  (capsule art is now rebuilt from the pixel captures, see below).
- The package price in Steamworks is **$7.99**, decided 2026-12-21 (see Price above).
- Capsules and library header rebuilt from the 2026-12-21 pixel captures (`build.py capsules`,
  `verify: OK`) into `project-media/steam-art-v2/`; not uploaded to Steamworks while the page is
  in review. The library hero and capsule still use the 4K marble close-up.
