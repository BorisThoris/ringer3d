# Steam store art (v2)

Drawn by script from real game renders, with no image generator: `scripts/store-art/build.py`, configured by
`scripts/store-art/store-art.json`. The output goes to `project-media/steam-art-v2/`.

## Run (in WSL)

```
python3 scripts/store-art/build.py all        # capsules, headers, badges, clips, sheet, then verify
python3 scripts/store-art/build.py capsules   # or headers | badges | clips | sheet | verify
```

Needs Pillow, numpy and ffmpeg/ffprobe. The fonts are Bricolage Grotesque, Manrope and Permanent Marker from Google
Fonts. Bricolage Grotesque and Manrope are under the OFL. Permanent Marker is under Apache 2.0. The fonts are not
committed. The build looks for them in this order:

1. `$STORE_ART_FONTS`
2. the `fonts.dirs` folders in the config
3. `~/.local/share/fonts`

`verify` checks the following:
- every capsule has its exact size
- `library_logo` is RGBA with transparent corners
- `community_icon` is a JPEG
- the plates and the badge strip have their sizes
- every clip is H.264 yuv420p at 1280x720, 12 s or shorter, with no audio

## Swapping inputs (the Rust game)

- **Stills:** add the new captures under `shots`. Set `"hud": "none"` if they are captured without HUD, or add a
  rect preset under `hud_presets`; those rects are inpainted from their surroundings. Then point each capsule's
  `shot` at the new capture. `crop` is a source rect in 1920x1080 coordinates, `focus` is where the cover-crop
  keeps, and `blur` and `dim` set the background treatment.
- **Clips:** set `file`, `start` and `dur` (12 s at most) on each entry in `clips`. Entries with `"file": null`
  are skipped; they are waiting for Rust captures of the Tower, Marble Mountain, a bag opening and the Today
  screen. Keep each caption true to the footage it sits on.
- **Badges:** values given as `auto:<key>` are parsed from the TS sources. The review sheet prints each count
  with its source. Once `src/` is gone, replace them with literals.
- **Copy:** section titles, subtitles and colours are under `sections`. Colours are named after `src/ui/styles.css`.

## Outputs

| File | Steam slot | Size |
|---|---|---|
| `header_capsule.png` | Header capsule | 920x430 |
| `small_capsule.png` | Small capsule | 462x174 |
| `main_capsule.png` | Main capsule | 1232x706 |
| `vertical_capsule.png` | Vertical capsule (two-line logo) | 748x896 |
| `library_capsule.png` | Library capsule (two-line logo) | 600x900 |
| `library_header.png` | Library header | 920x430 |
| `library_hero.png` | Library hero, no text | 3840x1240 |
| `library_logo.png` | Library logo, transparent | 1280x720 |
| `page_background.png` | Page background, no text | 1438x810 |
| `shortcut_icon.png` | Shortcut icon | 256x256 |
| `community_icon.jpg` | Community icon | 184x184 |
| `extras/h0N_*.png` | About-section plates 01..08 | 1100x150 |
| `extras/badges.png` | Proof strip at the top of the About section | 1090x120 |
| `extras/clip_<section>_<id>.mp4` | Framed motion loops; Steam converts them to WebM | 1280x720, 12 s or shorter |
| `review-sheet.png` | Everything on one page, with sizes and badge sources | for review, not upload |

Plate 08 ("Pay once") fits only the paid path. On the free-to-play path with coin packs, drop it from the page.

## Capsule rules followed

- The wordmark is the only legible text. It is drawn the way the in-game menu logo is: marble-coloured letters
  from `src/ui/screens.tsx`, in Bricolage 800 at width 80, with an ink outline, a toon extrusion and a marble for
  the dot on the i. It is large, set on a soft dark ellipse, over a game render that is blurred and has its HUD
  inpainted.
- The library hero and page background carry no text at all. The library logo is a transparent PNG.

## Steam's image rules (Steamworks graphical-asset guidelines)

- Capsules show the game's logo and art only. No review scores, awards, quotes, prices, discount, "new" or
  "sale" text, and nothing time-limited.
- The library hero has no text or logo; Steam overlays `library_logo.png` on it.
- Screenshots show the game itself. No marketing overlays.
- The store page states that the art contains no AI-generated images, so keep every input a real game capture.
