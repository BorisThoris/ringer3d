# Steam store page: Ringer 3D (no App ID yet)

What goes into Steamworks → Edit Store Page. Draft for the owner's review (2026-11-28); nothing here is
submitted, and no Steamworks app exists yet (development uses App 480, `steam/steam_appid.txt`).

**Source of the facts:** `origin/main` at `0a4bbdb` (README, `steam/README.md`, `src/`, `packages/marble-forge`),
the itch.io page text and the Play listing draft. This checkout (`E:\Repos\ringer3d`) is on `ringer-parallel`,
the older alternative build without `steam/`; these files belong on `main`.

How the images are made:
1. Screenshots: the existing 1920x1080 captures from the itch.io pass (2026-10-31,
   `D:\agent-work\ringer3d\2026-10-31-itch\shots`, made by a headless capture like
   `scripts/capture-store-shots.mjs`). No new captures were taken for this draft. See "Screenshot gaps".
2. Art: `py D:\agent-work\steam-kit\steam-art-kit.py project-media\steam-art\steam-art.json OUT` draws every
   capsule, library image and icon from the game icon and two screenshots. Output of this draft:
   `D:\agent-work\ringer3d\2026-11-28-steam\art`, copied into `project-media/steam-art/`.

Steam's upload dialog asks, per capsule, for "a legible logo (it should fill at least 1/3 of the image)" and "no
additional text aside from the game's logo"; the library hero has no text or logo at all. The art script follows
that: big lockup (icon + "Ringer 3D"), the game blurred behind it, an abstract rings hero.

Steam's text rules: no links in the description, no time-based text ("Now available", "New"), no review scores
or awards in images, screenshots must show the product itself. The itch page's emoji, "OUT NOW" and mentions of
browsers, phones and other stores are left out on purpose.

## Product name
Ringer 3D

## Short description (plain text, a few hundred characters at most)
The classic playground marble game, rebuilt in 3D. Flick your shooter into the cross, knock marbles out of the ring and keep them. Seven fields with their own physics, a Tower of eight rivals, fair bots and online play for up to four.

(Leader pattern, 2026-11-28: Golf With Your Friends opens with what you do and with whom; Cozy Marbles "Engineer the
marble run of your dreams."; Boardcraft: Crokinole "brings the classic tabletop game to a digital format". One
plain sentence of what it is, then the proof (fields, Tower, bots, online). What beats the field: the closest
title, "Ringer" (3308190), is a single-player deckbuilder on marbles; the tabletop flick games on Steam
(Crokinole, Carrom) have under 10 reviews and no story mode. Ringer 3D is the actual playground rules with
physics, a story ladder and multiplayer.)

If the owner chooses free-to-play, swap the last sentence for: "Free to play: every marble plays the same, so
nothing you buy wins a match." If online play doesn't ship at launch, end it with "...a Tower of eight rivals,
fair bots and pass and play for up to four." instead.

## About this game (Steam's description editor; `[h2]` and `[list]` are its BBCode)

Blocks marked OPTIONAL depend on an owner decision (see `steam-launch-plan.md`). Delete the whole block if the
feature does not ship at launch; nothing else refers to them.

```
[h2]Knuckle down. Flick. Keep what you win.[/h2]
Ringer 3D is the classic playground marble game, rebuilt in 3D with real physics. Thirteen marbles sit in a cross in the middle of the ring. Flick your shooter from the ring line, knock them out, and every marble you knock out is yours.

[h2]How Ringer works[/h2]
[list]
[*]Each turn starts on the ring line, anywhere around it.
[*]Knock a marble out and keep your shooter inside the ring: shoot again from where it stopped.
[*]A miss, or your shooter leaving the ring, ends your turn. You keep what you won.
[*]When the ring is empty, most marbles wins.
[*]Spin matters: backspin stops your shooter dead after contact, topspin follows through.
[/list]

[h2]Seven fields, seven kinds of ground[/h2]
The Desk, the Cul-de-sac, the Back Lawn, the Beach, the Frozen Lake, the Gravel Pit and the Mini-Golf Course. Each has its own bumps, camber, grip and edge, so a shot that works on the desk runs away on the ice.

[h2]A new map whenever you want one[/h2]
[list]
[*]Maps are generated from what you would really find there: books, pencils and coins on the desk; cracks, puddles and cones in the street; molehills and twigs on the lawn; driftwood and shells on the beach; black ice on the lake.
[*]Bumpers, speed pads and cups live only on the mini-golf course.
[*]Easy, medium or hard, shuffle for a new one. Every map is laid out with rotational symmetry, so every seat is equally fair.
[/list]

[h2]The Tower[/h2]
Pick a fighter and climb eight floors of rivals, each with their own marble, personality and taunts, up to Obsidian, the Black Taw. Start with four fighters; beat the others to unlock them and their endings.

[h2]Fair bots[/h2]
Quick Match against eight skill levels, from Rookie to Legend. Bots see only what you see and shoot with the same aim, power and spin you do. Difficulty is how steady their hand is and how well they plan, never a hidden advantage.

[h2]Play together[/h2]
[list]
[*]Pass and play: 2 to 4 players on one PC.
[/list]

OPTIONAL (online play at launch):
[list]
[*]Online: 2 to 4 players. Open rooms show in the room browser, or join a friend with a 4-letter code. A bot takes over if someone drops.
[/list]

OPTIONAL (Steam lobbies and invites at launch):
[list]
[*]Invite Steam friends straight into a private room, or join their game from your friends list.
[/list]

[h2]Real glass marbles[/h2]
[list]
[*]Cat's-eye blades, swirl ribbons, onionskins, aventurine galaxies and clearies with bubbles, with dispersion and coloured caustics. Spin any marble up close in 3D.
[*]Every match pays coins, and so does a daily reward. Open a Marble Bag for a one-of-a-kind marble with its own wear, pattern number and rarity.
[*]The odds are on the bag: Common 55%, Rare 28%, Epic 12%, Legendary 4.5%, Mythic 0.5%. One in 50 is Shiny, and rare ones carry a phenomenon inside: an aurora, a fire, a black hole, a thunderstorm, a geode or falling stars.
[*]Every marble plays the same. Collecting is for the look, never for an edge.
[*]Melt marbles you don't want back into coins, and fill the Marble Book for rewards.
[/list]

OPTIONAL (Steam Inventory at launch):
[list]
[*]Your marbles can be Steam items: trade them with friends, keep their exact look, wear and pattern, and trade up five of a kind for one of the next rarity.
[/list]

OPTIONAL (free-to-play with coin packs):
[list]
[*]Free to play. Coins come from playing; coin packs are there if you want more bags sooner.
[/list]

[h2]Steam features[/h2]
[list]
[*]Achievements, Steam Cloud saves for your settings, progress and collection, and rich presence.
[/list]

OPTIONAL (leaderboards at launch):
[list]
[*]Leaderboards for most wins, most captures and best collection, for everyone or just your friends.
[/list]

[h2]Controls[/h2]
Drag with the mouse to aim, pull the power slider down and let go to flick, and set spin on the spin pad. On the keyboard: arrows to aim (Shift for fine), A and D to slide along the ring, hold Space to charge, Q and E for spin, T for the camera.
```

## System requirements (estimates: nothing has been measured on low-end hardware)

**Minimum**
- OS: Windows 10 64-bit
- Processor: dual-core 2 GHz
- Memory: 4 GB RAM
- Graphics: a GPU with WebGL 2 support (integrated graphics from the last ~8 years); the game picks Medium
  graphics on CPUs with fewer than 8 threads
- Storage: 500 MB available space
- Network: broadband for online play
- Additional notes: mouse recommended

**Recommended**
- OS: Windows 11 64-bit
- Processor: 8 threads or more (the game picks High graphics on these)
- Memory: 8 GB RAM
- Graphics: a dedicated GPU
- Storage: 500 MB available space

(Measured: the packed Steam folder `steam/dist/win-unpacked` was 327 MB on 2026-11-28, built from an older
`main`. The Electron 38 shell needs Windows 10 or later. The auto quality rule is `detectQuality()` in
`src/game/settings.ts`. No frame-rate figures exist for any machine.)

## Basic info
- Type: Game
- Genre: **Casual**, **Indie**, **Sports** (add **Free to Play** only on that path). The tabletop flick games
  on Steam file under Casual/Indie/Strategy/Simulation; Pool Nation and Golf With Your Friends add Sports.
- Tags (most relevant first, from Steam's list): Physics, Tabletop, Casual, Multiplayer, Singleplayer, 3D,
  Local Multiplayer, Online PvP (only if online ships), Family Friendly, Colorful, Collectathon, Cute. Physics and Tabletop lead
  because they are what Boardcraft: Crokinole and Carrom Slam! open with; Billiards is left out (it isn't).
- Steam categories: Single-player, Multi-player, PvP, Online PvP (only if online ships), Shared/Split Screen
  PvP (pass and play),
  Steam Achievements, Steam Cloud, Family Sharing; add Steam Leaderboards, In-App Purchases and Steam
  Trading/Inventory only if those ship. Steam Trading Cards: none planned.
- Languages: English, interface only (the game has no voice acting, so no subtitles or audio to tick). The store page can be translated
  later from `steam-store-i18n/source-en.txt` without translating the game; list those languages for the store
  page only.
- Developer / Publisher: the owner's name or studio as shown in Steamworks.
- Website: https://boristhoris.itch.io/ringer-3d or the game's own site (allowed in basic info, not in the
  description).
- Controller support: **none**. The game has no gamepad input (no Gamepad API code in `src/`). Do not tick
  Steam Deck or controller support; the Deck code only lowers the default graphics.
- Price: the owner's call; see `steam-launch-plan.md` (recommended: $4.99 paid, or free with coin packs).

## Content questionnaires (owner answers these)
- **Mature content survey:** no violence, blood, nudity, sexual content or real-money gambling. Two things to
  answer carefully: Marble Bags (random cosmetic items with published odds, bought with in-game coins) and, on
  the free-to-play path, coin packs that buy those coins. If Steam Inventory ships, those items are tradable.
  If Steam Inventory ships, Marble Bags are also sold for money in the Steam item store
  (`steam/README.md`: "set the Marble Bag's price") and the marbles are marketable. Steam's survey and some
  countries treat paid random items as loot boxes (see the launch plan, decision 3).
- **AI content disclosure (draft for Steamworks' AI survey):**
  > Ringer 3D's code was written by the developer with heavy assistance from AI coding tools. The fields,
  > scenery, map pieces and glass marbles you see are generated procedurally by that code at runtime (no image
  > generator was used); lighting comes from CC0 HDRIs by Poly Haven. Sound effects are Kenney's CC0 Impact
  > Sounds plus sounds synthesised in code; the background music is a synthesised pad, and the game has no
  > voices. The store art is drawn by script from the game's icon and real screenshots. No AI-generated
  > images, music or voices are in the game.
  
  Owner checks before sending: whether procedurally generated visuals written by an AI-assisted program count
  as "AI-generated content" for Steam's form (Steam asks about pre-generated content and live-generated
  content; the honest default is to disclose the AI-assisted code and say what it generates); who wrote the
  fighter names, bios, taunts and endings in `src/game/story.ts` (if drafted by AI, say so); and that the
  ACE-Step music from the Roblox version is not in the Steam build (it isn't on `main` at `0a4bbdb`).

## Images
| Steam slot | Size | File (`project-media/steam-art/`) |
|---|---|---|
| Header capsule | 920x430 | `header_capsule.png` |
| Small capsule | 462x174 | `small_capsule.png` |
| Main capsule | 1232x706 | `main_capsule.png` |
| Vertical capsule | 748x896 | `vertical_capsule.png` |
| Page background | 1438x810 | `page_background.png` |
| Shortcut icon | 256x256 | `shortcut_icon.png` |
| App (community) icon | 184x184 JPG | `community_icon.jpg` |
| Library capsule | 600x900 | `library_capsule.png` |
| Library header | 920x430 | `library_header.png` |
| Library hero | 3840x1240, no text | `library_hero.png` |
| Library logo | 1280x720 transparent | `library_logo.png` |
| Screenshots | 1920x1080 (8) | in the art output's `screenshots/` (not copied into the repo) |

Achievement icons (15, `ACHIEVEMENTS` in `src/services/catalog.ts`) and Steam Inventory tier/bag icons are not
made yet.

## Screenshots (store order, with captions for the owner's review)

**Superseded by "Store media (2026-11-28)" below**: new captures from the current build with the game's real fonts. This earlier set and its gap list are kept for reference.
Steam shows no captions on the page; these say what each shot proves. All 1920x1080, from the 2026-10-31 itch
pass.

1. `14-mini-golf-course-aim.png`: the mini-golf course, aiming at the cross between flags and cups.
2. `12-beach-aim.png`: the beach, ring drawn in wet sand, sandcastles and driftwood.
3. `10-desk-roll-500.png`: the desk, a shot breaking the cross among pencils and paper.
4. `13-frozen-lake-roll-1100.png`: the frozen lake, marbles scattering on dark ice.
5. `11-back-lawn-charge.png`: the back lawn, aim line and power slider charged.
6. `01-menu.png`: the main menu (Tower, Quick match, Online, Pass and play) over the desk. It also shows the
   Online and Leaderboards buttons and the coin "+" (buy) button, so it depends on decisions 2, 4 and 6; reshoot
   or drop it if those don't ship.
7. `12-beach-top.png`: overhead view of a generated beach map.
8. `14-mini-golf-course-roll-1100.png`: mini-golf mid-shot, marbles running between the holes.

Left out: `02-shop.png` (shows US$ coin-pack prices; usable only on the free-to-play path), the captioned itch
thumbnails (`out-t*.png`, marketing text on the image), the portrait phone shots.

### Screenshot gaps (for a screenshot pass on the current `main` build)
Eight shots meet Steam's minimum (5, at least 1280x720), but they show only five of the seven fields and
almost nothing beyond the match itself. A pass should take, at 1920x1080 in the Steam shell:
- The Cul-de-sac and the Gravel Pit in play (no shots exist).
- The Tower ladder and a versus screen (fighter, marble, intro line).
- Opening a Marble Bag, the marble close-up spinning, and the collection / Marble Book.
- An online room with 3-4 seats, and the room browser.
- A capture moment (marble leaving the ring, shoot-again) and the results screen.
- A Shiny or phenomenon marble on the field.
- Steam-specific screens only if they ship: friends panel, leaderboards, Steam items.

## Trailer (optional)
None exists for the PC game. Steam takes MP4 (H.264), 1920x1080 recommended; a 30-60 s capture of the shots
above in motion would do.


## Store media (2026-11-28, `project-media/steam-2026-11-28/`)

Captured from the running product by scripts/capture-steam-media.mjs with LOCAL_FONTS (frame-stepped virtual clock, the game's real fonts), current main. Steam screenshots are the product only (no text added); the
section headers carry text, which Steam allows in the description. Everything is a draft for the owner's review.

### Screenshots (gallery order)

| # | File | What it shows |
|---|---|---|
| 1 | `screenshots/01-lake-after.jpg` | The Frozen Lake: one shot scatters the cross across the ice |
| 2 | `screenshots/02-beach-after.jpg` | The Beach: aim line, power and spin |
| 3 | `screenshots/03-desk-after.jpg` | The Desk: lining up between mugs, pencils and books |
| 4 | `screenshots/04-golf-after.jpg` | The Mini-Golf Course: bumpers, cups and a broken cross |
| 5 | `screenshots/05-menu.jpg` | The main menu: Tower, Quick match, Online, Pass and play |
| 6 | `screenshots/06-gravel-ring.jpg` | The Gravel Pit: backspin set on the spin pad |
| 7 | `screenshots/07-street-after.jpg` | The Cul-de-sac after the break |
| 8 | `screenshots/08-lawn-after.jpg` | The Back Lawn, molehills and twigs |

### Description clips (Steam: animations 12 s or shorter; MP4 is converted to WebM on upload)

- `clips/clip-beach.mp4`
- `clips/clip-desk.mp4`
- `clips/clip-golf.mp4`
- `clips/clip-gravel.mp4`
- `clips/clip-lake.mp4`
- `clips/clip-lawn.mp4`
- `clips/clip-street.mp4`
- `clips/montage-silent.mp4`: a silent gameplay cut for the top of the gallery. Add sound before using it as the Steam trailer.

### Section headers (1232x220, shown at 616 px)

- `description/header-01.jpg`: Knuckle down. Flick.
- `description/header-02.jpg`: How Ringer works
- `description/header-03.jpg`: Seven fields
- `description/header-04.jpg`: A new map every time
- `description/header-05.jpg`: The Tower
- `description/header-06.jpg`: Fair bots
- `description/header-07.jpg`: Play together
- `description/header-08.jpg`: Real glass marbles

### About section, paste-ready with media

Upload the headers and clips in Steamworks (Store Page > Description > "Upload image" or drag in), then use:

```
[img]{STEAM_APP_IMAGE}/extras/header-01.jpg[/img]
[img]{STEAM_APP_IMAGE}/extras/clip-desk.webm[/img]
Ringer 3D is the classic playground marble game, rebuilt in 3D with real physics. Thirteen marbles sit in a cross in the middle of the ring. Flick your shooter from the ring line, knock them out, and every marble you knock out is yours.

[img]{STEAM_APP_IMAGE}/extras/header-02.jpg[/img]
[list]
[*]Each turn starts on the ring line, anywhere around it.
[*]Knock a marble out and keep your shooter inside the ring: shoot again from where it stopped.
[*]A miss, or your shooter leaving the ring, ends your turn. You keep what you won.
[*]When the ring is empty, most marbles wins.
[*]Spin matters: backspin stops your shooter dead after contact, topspin follows through.
[/list]

[img]{STEAM_APP_IMAGE}/extras/header-03.jpg[/img]
[img]{STEAM_APP_IMAGE}/extras/clip-lake.webm[/img]
The Desk, the Cul-de-sac, the Back Lawn, the Beach, the Frozen Lake, the Gravel Pit and the Mini-Golf Course. Each has its own bumps, camber, grip and edge, so a shot that works on the desk runs away on the ice.

[img]{STEAM_APP_IMAGE}/extras/header-04.jpg[/img]
[img]{STEAM_APP_IMAGE}/extras/clip-golf.webm[/img]
[list]
[*]Maps are generated from what you would really find there: books, pencils and coins on the desk; cracks, puddles and cones in the street; molehills and twigs on the lawn; driftwood and shells on the beach; black ice on the lake.
[*]Bumpers, speed pads and cups live only on the mini-golf course.
[*]Easy, medium or hard, shuffle for a new one. Every map is laid out with rotational symmetry, so every seat is equally fair.
[/list]

[img]{STEAM_APP_IMAGE}/extras/header-05.jpg[/img]
Pick a fighter and climb eight floors of rivals, each with their own marble, personality and taunts, up to Obsidian, the Black Taw. Start with four fighters; beat the others to unlock them and their endings.

[img]{STEAM_APP_IMAGE}/extras/header-06.jpg[/img]
[img]{STEAM_APP_IMAGE}/extras/clip-beach.webm[/img]
Quick Match against eight skill levels, from Rookie to Legend. Bots see only what you see and shoot with the same aim, power and spin you do. Difficulty is how steady their hand is and how well they plan, never a hidden advantage.

[img]{STEAM_APP_IMAGE}/extras/header-07.jpg[/img]
[list]
[*]Pass and play: 2 to 4 players on one PC.
[*]Online: 2 to 4 players. Open rooms show in the room browser, or join a friend with a 4-letter code. A bot takes over if someone drops.   (OPTIONAL: only if online play at launch)
[*]Invite Steam friends straight into a private room, or join their game from your friends list.   (OPTIONAL: only if Steam lobbies at launch)
[/list]

[img]{STEAM_APP_IMAGE}/extras/header-08.jpg[/img]
[list]
[*]Cat's-eye blades, swirl ribbons, onionskins, aventurine galaxies and clearies with bubbles, with dispersion and coloured caustics. Spin any marble up close in 3D.
[*]Every match pays coins, and so does a daily reward. Open a Marble Bag for a one-of-a-kind marble with its own wear, pattern number and rarity.
[*]The odds are on the bag: Common 55%, Rare 28%, Epic 12%, Legendary 4.5%, Mythic 0.5%. One in 50 is Shiny.
[*]Every marble plays the same. Collecting is for the look, never for an edge.
[/list]

```

Price on the page: $4.99, 20% launch discount ($3.99); see the launch plan.

## Unverified
- That the 2026-10-31 screenshots match the current `main` build (UI and fields changed since: a new phone
  layout, Marble Forge, more marbles).
- System requirements: all low-end numbers are estimates; no frame rate has been measured; storage is from an
  older packed build.
- "Ringer 3D" name collision: none checked by the owner on 2026-11-28, but a marbles game named **"Ringer"**
  (App 3308190, March 2025, deckbuilding roguelike, $9.99) exists; search confusion is likely.
- Who wrote the Tower fighters' bios, taunts and endings (AI-drafted or not) for the AI disclosure.
- Whether online play on Steam will use Steam lobbies (the `steam/` shell) or the peer-to-peer Nostr/WebRTC
  mode of the web build; the store text above works for both except the OPTIONAL invite block.
- That Steam Cloud, achievements, rich presence and inventory work on a real Ringer 3D app (tested only on App
  480 and against a fake Steam in `tests/steam.test.ts`).
- Steam microtransactions: the server path (`server/steamStore.mjs`) is written and unit-tested, never run
  against Steam's sandbox.
- Launch-plan rules taken from Valve's docs as remembered or carried over from VoiceDrift's plan, not
  re-checked today: the $100 fee recouped after $1,000 gross, the 30-day wait after paying the fee, 20% as the
  smallest discount that emails wishlisters, the 30-day discount cooldown, review times of 3-5 business days.
- Steam Next Fest (February 2027) and Winter Sale dates were not looked up.
- Golf With Your Friends' list price (appdetails and the store page disagree).
- The loot-box line (Belgium treats paid random items as gambling) is general knowledge, not legal advice.
- "No story mode" for Boardcraft: Crokinole and Carrom Slam! is read from their short descriptions and tags,
  not from playing them.
- The README says "six skill levels" in one place; the Quick Match screen (`BOT_SKILLS` in `src/ui/screens.tsx`)
  has eight. The page says eight.
