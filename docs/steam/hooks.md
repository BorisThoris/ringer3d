# Ringer 3D on Steam: the Roblox hooks, translated

The Roblox build has a stack of "come back tomorrow" systems. This page says what each one became
in the native game: kept, translated for Steam, or dropped, and why. Code lives in
`rust/crates/ringer-core/src/{profile,coach,shot_check,premium}.rs` (rules, all unit-tested) and
`rust/crates/ringer-game/src/hooks/` (UI and wiring). `--mode hooks` screenshots all of it.

## What became what

| Roblox | Native (Steam) |
|---|---|
| Levels / XP / titles | Same rules as the web game (`progression::player_level`, `TITLES`). Shown on the Home XP strip and the Profile card. Roblox's own curve (10/game, 15/win, 25n(n-1)) is not used; one curve, the one the LEVEL_20 achievement and the Prism already depend on. |
| Overhead nameplate | The Profile card (Home → "Profile & leaderboards"): name, level, XP bar, title, aura and rank, rarest marble in its tier colour, stats, Tower and Marble Mountain bests, supporter crown. |
| Announcements (level up, streak, sweep, legendary pull) | Toasts in-game, plus a Steam Timeline marker for the big ones (`hooks/news.rs`). |
| Overhead tag in a server | Rich Presence keys `level` and `title` (see the token note below), and the versus tag (`profile::Tag`, "t1\|lvl\|aura\|best\|supporter") for the online opponent: needs a field in the ringer-net Hello. |
| Daily quests | Already native: 3 a day, deterministic per day, saved in the wallet (so Steam Cloud). |
| Global wins board | Steam leaderboards: wins, aura, Tower (new: `ringer_tower`, highest floor), Marble Mountain, captures, collection. Viewer with Global / Friends / Around me. |
| Limited marbles with serials | **Dropped.** See below. |
| Bags | Already coin-only with odds on screen; stays that way (no paid random items). |
| Robux products, VIP, Trails, Premium | One optional DLC, the **Supporter Pack**, all cosmetic: crown on the card, gold card, Chalky's party hat, a "Supporter: thank you!" line on the card. `premium::SUPPORTER_DLC_APP_ID` is 0 until the DLC exists; until then the button only says thanks. No coin multiplier: coins buy bags, so a paid boost would be paying for random items. |
| Pet marble | Your equipped marble floats and turns beside the Home title and on the Profile card. The opponent's in versus needs the versus tag. |
| Lobby mascot | **Chalky**, an original character drawn in code (`hooks/home.rs`): a stubby stick of playground chalk with a dusty foot. Blinks, bobs, watches the pointer or the pad focus, says hello and a tip every 8 s; select it (widget `hooks.mascot`) for the next tip and a hop. |
| Coach | First-game tips (aim, goal, placing, capture, shoot again, shooter out, win, lose), each shown once, saved in `ringer3d.hooks.v1`. |
| Instant replay | V on keyboard, X (West) on a pad: re-runs the last shot from its recorded start with ghost marbles at double speed, then says whether it came out bit-for-bit (layout hash). Timeline marker when watched. Every shot is also re-simulated in the background and checked (`shot_check.rs`). Props are not redrawn in the replay. |
| Debug stats | F3, or Select + Y on a pad: fps, frame time, memory, entity count, replay checks (passed/total, last hash). |
| Lobby toys (lawn coins, mushrooms, balloons) | **Dropped**: Steam has no lobby to walk around. The daily reward, wheel and playtime gifts already pay for coming back. |
| Juice | Camera shake by trauma, sparks on clacks, shockwave rings on hard hits and captures, a rising "+1", combo calls ("TRIPLE KNOCKOUT +250 AURA"), level-up banner with confetti, coins flying into the coin chip. Cosmetic only; it reads match events and never writes the session. |

## Limited serials: dropped

Roblox Limiteds were "#12 of 500" marbles minted by the server from a global counter. On Steam:

- Steam Inventory has no global mint counter or per-item serial (to confirm against the Steamworks Inventory Service docs before relying on it). An itemdef can be a generator or
  a promo, but nothing limits how many exist or numbers them.
- Faking it needs our own server to count and sign mints. The game has none (offline first,
  peer-to-peer online) and one would cost money and upkeep.
- Scarcity you can trade invites real-money trading of random drops. Bags stay coin-only and
  marbles stay untradable (see `itemdefs-earned.json`: `tradable: false`, `marketable: false`).

So no itemdef is drafted for Limiteds. The collection keeps its rarities, shinies and phenomena,
which are local and need no counter. If a server ever exists, a "numbered" marble could be an
itemdef with `tags: "serial:N"` granted by that server through the Inventory Service web API.

## Adoption notes for files this work did not edit

- `ringer-steam/src/catalog.rs`
  - Add `hooks::boards::BOARD_TOWER` (`ringer_tower`, MOST, keep best, details: best floor, fighters cleared) to `BOARDS`, so it is created on the partner site with the others. Until then nothing breaks: `submit_score` uses find-or-create, so Steam makes the board on the first upload, and the viewer shows "No scores here yet" for a board that does not exist yet.
  - `CLOUD_FILES`: add `("ringer3d.hooks.v1", "hooks.json")` so coach progress follows the player.
  - `PRESENCE_TOKENS`: use the new keys, e.g. `"#Menu" "Level %level% · %title%"`, `"#Tower" "Level %level% · Tower floor %floor% of 8"`. The keys are set by `hooks/presence.rs`. Add the tokens in the same change as the keys (to confirm against the Steamworks Rich Presence docs: how a token that names an unset key renders).
  - Timeline icons used: `steam_star`, `steam_gem`, `steam_crown`, `steam_view`. Check these against Valve's list of built-in timeline icons before shipping.
  - Optional: a `SUPPORTER_DLC` app id constant once the DLC exists; move `premium::SUPPORTER_DLC_APP_ID` to it.
- `ringer-net` Hello: add `tag: Option<String>` carrying `profile::Tag::encode()`; validate it on receipt with `Tag::decode` (it is capped at 96 bytes and rejects junk). The online HUD then shows "Lv 14 · Hotshot" and the rarest marble under the opponent's name, and can float their marble.
- `collection/`: to throw the party on a legendary pull or a daily reward, write `hooks::news::Celebrate`. Without that, the hooks pick up level-ups and pulls from `Economy.version` changes anyway.

## Steam-only extras (need the partner site; nothing created or posted)

These need the Steamworks partner account (the fee is unpaid), so this is a spec, not a setup.

- **Trading cards** (card count and eligibility are set by Valve; to confirm in the Steamworks trading-card docs). Proposed 6: the six arena fields (Desk, Cul-de-sac, Back Lawn, Beach, Frozen Lake, Mini-Golf), each a 1920x1080 field render with a marble mid-roll, plus a 206x184 card crop. Rendered from the game's own scenes (the trailer/still pipeline), no AI art.
- **Emoticons** (5, 18x18 and 54x54): a marble, a taw, Chalky's face, a crown, a cracked marble. The art in `art.rs` (`icon_marble`, `icon_trophy`, `icon_crack`, `chalky`) scales down to these.
- **Profile backgrounds** (3, 1920x1080): the Desk from above, Marble Mountain, the Tower stair.
- **Badge levels 1 to 5 and foil**: marble rarities Common to Mythic, foil = Shiny.
- **Remote Play Together**: needs a local two-player mode first (seat 0 is the only human today; the other seat is a bot or the online peer). After that it is a tick box on the partner site.
- **Invite a friend**: online play already runs on Steam lobbies with invites (`online/`, `ringer-steam/src/lobby.rs`).
- **Rich Presence join**: once the tokens above exist, friends see "Level 12 · Tower floor 4".
