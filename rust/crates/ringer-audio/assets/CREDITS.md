# Sound credits (ringer-audio)

## Recordings (`sfx/`)

From **Kenney**, *Impact Sounds* (https://kenney.nl/assets/impact-sounds).
License: **CC0 1.0 Universal** (public domain dedication): free for any use, commercial
included, no attribution required. We credit the source anyway. Recorded sounds, not
AI-generated.

Copied unchanged from the TS game's `public/assets/sfx/` (75 files: 15 sets x 5 takes, only
the sets the game plays; `footstep_wood` and `impactGeneric_light` are not used and not
shipped):

- glass impacts (`impactGlass_light/medium/heavy`): marble on marble
- `impactPunch_medium`: mini-golf bumpers
- wood, plate, soft and mining impacts: each field's boundary
- concrete, grass, snow and carpet footsteps, light wood and soft impacts: the flick

Which file plays, how loud and how fast: `src/samples.rs` (`sample_for`).

## Everything else

Synthesised in code (`src/`), no recordings and no models: chimes, UI and reveal sounds,
the rolling rumble, the ambient pad and the charge hum. Recipes from the TS game
(`src/render/audio.ts`, `src/render/uiSounds.ts`) and the Roblox version
(`roblox/audio/build_sprite.py`, the charge hum).
