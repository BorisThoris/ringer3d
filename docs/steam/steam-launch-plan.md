# Ringer 3D Steam launch plan

Written 2026-11-28 from live Steam data and the repo (`origin/main` at `0a4bbdb`). Nothing here has been done
in Steamworks or posted anywhere; each step that pays, changes Steam or posts publicly needs the owner's OK.

## Comparable games on Steam (checked 2026-11-28)

Data: `store.steampowered.com/api/appdetails` (price, short description, demo, languages) and the review
summary on each store page (`appreviews` answered with a redirect from this PC, so the page's own tooltip was
read instead). "All" = all languages, "EN" = English reviews only, as each page reported it. Prices are list
prices; Steam's autumn discounts were running, noted where a game was on sale.

| Game (app id) | Price | Reviews | Short description opens with | Demo | Languages |
|---|---|---|---|---|---|
| Ringer (3308190) | $9.99 | 81% of 27 (all), Positive | "Ringer reinvents the classic game of marbles with a deckbuilding twist." | no | 1 |
| Boardcraft: Crokinole (4628460) | $6.99 | 5 reviews, no score yet | "Boardcraft: Crokinole brings the classic tabletop game to a digital format..." | no | 1 |
| Carrom Slam! (2417650) | $5.99 | 6 reviews, no score yet | "The classic tabletop game Carrom is brought to you in a true to life 3D simulation." | no | 2 |
| Pool Nation (254440) | $6.99 | 89% of 1,359 (EN), Very Positive | "Play POOL NATION and become mesmerised by our balls..." | no | 5 |
| Golf With Your Friends (431240) | $4.99 on sale (-90%; list price unclear, see below) | 88% of 37,680 (EN), Very Positive | "Why have friends if not to play Golf... With Your Friends!" | no | 10 |
| Cozy Marbles (2836460) | $9.99 | 96% of 147 (all), Very Positive | "Engineer the marble run of your dreams." | **yes** | 11 |
| Marbles on Stream (1170970) | Free, in-app purchases | 84% of 1,578 (EN), Very Positive | "The marble racing game your chat plays with you." | no | 7 |
| Real Pool 3D - Poolians (670290) | Free, in-app purchases | 72% of 4,061 (EN), Mostly Positive | "Real Pool 3D (Poolians) is one of the best online pool games." | no | 15 |

Also seen: Marble's Marbles (4137920, $7.99, 91% of 148, single-player marble platformer), Pure Pool (300610,
$9.99 list, 58% of 681, Mixed). Raw data: `D:\agent-work\ringer3d\2026-11-28-steam\comp\comp.json`.

What it shows:
- **No one owns "playground marbles" on Steam.** The one real marbles-rules game, "Ringer", is a single-player
  deckbuilder with 27 reviews. The tabletop flick games closest in feel (Crokinole, Carrom) have under 10
  reviews each, no story mode and one or two languages.
- **The well-reviewed physics party games sell cheap and on friends:** Golf With Your Friends and Pool Nation
  sit at $5-7 (GWYF often deeply discounted), lead with playing together, and grew through DLC (18 and 7 packs).
- **Free-to-play with purchases works for online-first games with a big player pool** (Poolians: 8 pool modes,
  worldwide matchmaking; Marbles on Stream: Twitch chat as the player base). Ringer 3D would start with an
  empty matchmaking pool either way, which is why it has bots in every seat.
- **Demos are rare in this niche** (only Cozy Marbles of the eight), so a demo is a way to stand out, and it is
  required for Steam Next Fest.
- **Name:** "Ringer" (3308190) is a different game with nearly the same name in the same niche. "Ringer 3D" is
  not an exact collision, but search results will show both (owner decision 7).
- Golf With Your Friends' list price couldn't be pinned down: appdetails gave $49.99 at -90% (likely a bundle
  or a changed list price), the page showed packages at $12.99 and $69.99. Its review data is solid.

## Price (owner decides)

**Decided (2026-12-21): paid, $7.99, with a 20% launch discount ($6.39) for the first week; coins earned by playing only.** (Earlier recommendation was $4.99; the closest competitors sit at $5.99-$9.99, see `competitors.md`.)
The comparable flick and table games sell at $5-7, the name-alike "Ringer" is $9.99 with few reviews, and the
same game is free on the web and itch.io, so the Steam version has to be an impulse buy whose extras are the
Steam ones (achievements, cloud saves, invites, items). 20% is the smallest discount that emails every
wishlister (Valve: 20% or more).

- **$6.99** (Pool Nation, Crokinole) also fits if Steam Inventory and lobbies ship at launch and the page can
  show them.
- **Free-to-play with coin packs** is built (`server/steamStore.mjs` with Steam's own microtransaction API,
  `PRODUCTS` $0.99 / $2.99 / $7.99 in `src/core/economy.ts`), but it needs:
  the server running full-time with the publisher key; a sandbox test (`STEAM_SANDBOX=1`) that hasn't been run;
  and an answer to the loot-box question below. Coin packs from Google Play or anywhere else can't be used on
  Steam: Steam requires its own in-game purchase API for anything bought inside a Steam game.
- Set regional prices with Steamworks' suggested pricing. No other discount for 30 days after launch (seasonal
  sales excepted).

## Demo and playtest

- **Demo (recommended): a separate Steam demo app** with Quick Match on two or three fields and the first two
  Tower floors, no collection. Steam emails wishlisters once when a demo launches, and a demo is the ticket to
  Steam Next Fest. Building it means a demo edition flag (as VoiceDrift has `steam-demo`); nothing like that
  exists in Ringer 3D yet.
- **Steam Playtest (recommended before launch) for online play.** Two-player Steam lobbies and P2P have only
  run against a fake Steam (`tests/steam.test.ts`), because that needs two accounts on two machines. A free
  Playtest app is the cheapest way to get real two-player sessions, Steam Inventory drops and invites tested
  by strangers before the reviews start.

## Launch timeline

Rules behind it: Steam Direct costs **$100 per app** (recouped after the app earns $1,000 gross); a release
can't happen until **30 days after the fee is paid**; the **Coming Soon page must be public at least 2 weeks**
before release; Valve reviews the store page and the build separately, **about 3-5 business days each**
(allow longer in December).

| When | What |
|---|---|
| Week of 30 Nov | Owner decisions below. Pay the $100 fee, create the app, put its App ID in `steam/steam_appid.txt`. Screenshot pass on the current build (see `steam-store-page.md`). |
| Week of 7 Dec | Fill the store page (text, art, screenshots, tags, price, AI and content surveys); create achievements, stats, cloud, rich presence; submit the store page for review. Start the Playtest app if online play ships. |
| ~mid Dec | Coming Soon page public. Collect wishlists through the Winter Sale traffic; don't launch inside a big sale. |
| Early Jan | Upload the release build (`npm run pack` in `steam/`, `depot/app_build.vdf`), submit it for build review. 30 days after the fee has passed by then. |
| **Tue 12 Jan 2027** (earliest sensible) | Release with the 20% launch discount. |
| or Feb 2027 | If the owner wants a demo in Steam Next Fest first: release in the weeks after the February Next Fest (sign-up and dates on Steamworks; not checked). |
| +30 days | First regular discount allowed; first content update (a new field or marble set). |

## After launch

- Updates that demo well, one every 4-6 weeks: a new field, a new phenomenon marble, a new Tower fighter, each
  with a Steam event and a short clip.
- Short video first: one trick shot or one rare marble per 10-20 s clip.
- Answer every early negative review in Steam's reply box and fix what it names. Reddit only with the owner's
  explicit go-ahead (standing rule).

## Owner decisions

1. **The $100 Steam Direct fee**: pay it and create the app (recouped after $1,000 gross).
2. **Paid or free-to-play on Steam.** Paid ($7.99, decided 2026-12-21) with coins earned only, or free with coin packs
   through Steam's in-game purchase API and our server holding the publisher key (built, never run against
   Steam's sandbox). Play Store coin packs and Play billing don't carry over to Steam.
3. **Loot-box exposure.** Marble Bags are random items with published odds. Bought with earned coins they are
   simple. Money can reach them two ways: coin packs (free-to-play path), and the Steam item store, where
   `steam/README.md` has the Marble Bag sold at a price set in Steamworks. Bought with money, and tradable or
   marketable as Steam items, they are what several
   countries regulate as loot boxes (Belgium treats paid random items as gambling; the rules elsewhere vary and
   change, so check before launch). Choose
   at most two of: paid coins, random bags, marketable items.
4. **Multiplayer at launch**: ship Steam lobbies and P2P (only fake-Steam tested; needs a two-account test or a
   Playtest), use the web build's peer-to-peer mode inside the Steam build, or launch with local play and bots
   only and add online later.
5. **Steam Inventory at launch**: marbles as tradable Steam items, the item store (which sells Marble Bags
   for money, see 3), trade-ups and Market listing (`steam/inventory.cjs`, `itemdefs.json`; tried only on App
   480's items), or later. Inventory with bags earned through play only, and no paid bag in the item store, is
   the low-risk version.
6. **Leaderboards at launch** (built in `social.cjs`, created on first submit).
7. **The name next to "Ringer" (3308190).** Keep "Ringer 3D" (recommended: it is the name on itch.io and Play),
   or add a subtitle.
8. **Demo and Next Fest**: build a demo edition and aim for February's Next Fest, or release in January
   without one.
9. **AI-content disclosure**: approve or edit the draft in `steam-store-page.md` (code heavily AI-assisted;
   visuals procedurally generated by that code; CC0 HDRIs and sounds; no AI music or voices). Confirm who
   wrote the Tower fighters' bios and taunts.
10. **Controller support**: launch mouse and keyboard only (no gamepad code exists; don't claim Steam Deck),
    or add gamepad input first.
11. **Developer and publisher name, website and support contact**, and whether to use a custom EULA (none
    exists; `public/privacy.html` is the privacy policy).
12. **Approve the copy, art and screenshots**, and the screenshot pass on the current build.
