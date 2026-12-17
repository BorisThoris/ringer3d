# Ringer 3D on Steam Deck

The Rust build (`rust/`, Bevy 0.20) aims at **Steam Deck Verified**: every screen playable with
the built-in controls, no keyboard or mouse needed. This page is the status of each Verified item,
how to build and ship the native Linux depot, launch options, and what the owner must set on the
Steamworks partner site.

No Deck hardware was used to write this. Everything marked *simulated* ran in headless tests or
offscreen captures on a PC; *compile-checked* means the code builds against the real Steamworks
SDK but has not run under Steam.

## Verified checklist

| Valve item | Status | How |
| --- | --- | --- |
| **Input: all functionality accessible with the Deck's controls** | Match: done (*simulated*). Menus, Tower, settings, lobbies: API ready, screens must adopt it (see "Adoption" below). Race: actions ready, `race_mode` must read them. | `controls/` action layer; a virtual pad plays a whole seeded match to ringer-core's exact result (`tests/controls.rs`). |
| **Input: on-screen glyphs match the Deck's controls** | Done (*simulated* for drawn glyphs; *compile-checked* for Valve's). | Under Steam Input the prompts use `GetGlyphPNGForActionOrigin` (Valve's own art for whatever the player bound). Elsewhere drawn Deck/Xbox/PlayStation/keyboard glyphs, chosen by the last device used. On a Deck the Deck set wins even though gilrs sees Steam's virtual Xbox pad. |
| **Input: no mouse/keyboard needed for text entry** | API done (*compile-checked*); the name and lobby-code fields must carry `TextField`. | Confirming a focused `TextField` calls `ShowFloatingGamepadTextInput` over the field when `IsSteamRunningOnSteamDeck` (or Big Picture); the keyboard types into the game as key events. |
| **Input: controller config** | `docs/steam/game_actions.vdf` updated (fine aim, spin, lag-line slide added to `ring`). Owner must publish the official config. | Generated from `ringer-steam/src/catalog.rs` (`RINGER_STEAM_WRITE_DOCS=1 cargo test -p ringer-steam partner`). |
| **Display: default resolution 1280x800 / 16:10** | Layout checked at 1280x800 (offscreen captures). On a Deck the window goes borderless fullscreen at the panel's size. | `controls/deck.rs` `setup_deck`; screenshots in the hand-back. |
| **Display: text legible (about 9 px x-height at 1280x800)** | Rule documented below; prompt and glyph text meet it. Other modules must keep to the minimum sizes. | x-height read from the shipped fonts' `OS/2` tables (`deck::font_x_height_ratio`). |
| **Seamless: no launcher, no compatibility warnings, no unsupported-OS notices** | Done: the game starts straight into the shell. | |
| **Seamless: sensible default graphics, 30+ fps** | Deck preset 60 fps cap, 2x MSAA, 1024 shadow map; 45 and 40 fps (battery) presets. Frame rate on hardware: **needs a real Deck**. | `deck::GraphicsPreset`; `view.rs` must read `msaa()` and `shadow_map()`. |
| **Seamless: suspend/resume** | Done (*simulated*): a 30 s frame advances the game by at most 0.1 s (6 sim ticks of ordinary steps); losing focus or opening the Steam overlay pauses the match, focus back resumes it. | `deck::MAX_FRAME_DT` sets `Time<Virtual>::max_delta`; `deck::focus_pause`. |
| **Seamless: Steam Cloud on Linux** | Works by design: saves go through the ISteamRemoteStorage API (`ringer-steam/src/cloud.rs`), which has no paths, so Windows, Proton and native Linux share the same three files. The local copy lives under `$XDG_DATA_HOME/ringer3d` (`~/.local/share/ringer3d`). **Needs a real Steam account test** across a Windows PC and a Deck. | |
| **System support: Proton or native** | Native Linux build script: `scripts/build-linux.sh`. Proton also works with the Windows build (see below). | |
| **Rumble** | Done (*simulated* through gilrs; Steam path *compile-checked*). Settings toggle `controls.rumble`. | `controls/rumble.rs`. |
| **Browser build gamepad** | Compiles for wasm32 with the Gamepad API through gilrs (*compile-checked*). Browsers expose a pad only after its first button press; no rumble on the web. | |

## Controls

| Action | Deck / Xbox pad | PlayStation | Keyboard |
| --- | --- | --- | --- |
| Aim | left stick | left stick | A / D (arrows) |
| Fine aim (hold) | L2 / LT | L2 | Shift |
| Power (pull, stays latched) | R2 / RT | R2 | hold Space to charge |
| Shoot | A | cross | Space (release) |
| Cancel (power, then aim) | B | circle | X |
| Spin left / right | L1 / R1 (LB / RB) | L1 / R1 | Q / E |
| Move along the lag line (first shot) | d-pad left / right | d-pad | Z / C |
| Camera orbit / tilt | right stick | right stick | mouse |
| Zoom | d-pad up / down | d-pad | R / F |
| Pause | Start (menu) | Options | Esc |
| Menus: move / confirm / back / tabs | d-pad or stick / A / B / L1 R1 | d-pad / cross / circle / L1 R1 | arrows or WASD / Enter / Esc / Q E |
| Race: steer / push / brake / jump / reset | left stick / R2 / L2 / A / Y | | A D / W / S / Space / R |

Aim and power move in whole quanta of the shot quantization (1e-4), so the meter is exactly the
shot that goes out. The aim starts pointed at the nearest marble.

## Text size rule (for every module)

Valve asks for about 9 px x-height at 1280x800. Measured from the fonts the game ships
(`OS/2.sxHeight / head.unitsPerEm`):

| Font | x-height / em | Smallest size at UiScale 1.0 | at Deck UiScale 1.25 |
| --- | --- | --- | --- |
| Manrope (body) | MANROPE_RATIO | MANROPE_1 px | MANROPE_125 px |
| Bricolage Grotesque (titles) | BRICO_RATIO | BRICO_1 px | BRICO_125 px |

So: **no body text below MANROPE_1 px as authored** (it renders at 1.25x on a Deck through the
platform's `UiScale(DECK_UI_SCALE)`, and the UI is laid out for 1280x800 logical px, so the rule
holds at Deck size with margin). `deck::min_font_px(ratio, ui_scale)` computes it; use it in
tests for new screens.

## Building the native Linux depot

```sh
# in WSL (Ubuntu 24.04) or any x86_64 Linux with libudev-dev libasound2-dev libx11-dev libxkbcommon-dev
scripts/build-linux.sh /path/to/depot            # steam feature on
scripts/build-linux.sh /path/to/depot --sniper   # inside Steam Runtime 3 (sniper) SDK: release depots
```

The depot holds `ringer3d.sh` (launcher: sets `LD_LIBRARY_PATH` for `libsteam_api.so` and
`RINGER_ASSETS`), `ringer-game`, `libsteam_api.so` and `assets/`.

A build on Ubuntu 24.04 needs glibc 2.39 symbols. SteamOS itself is newer, but Steam runs native
games inside Steam Linux Runtime 3 ("sniper", glibc 2.31) when the app is set to use it, and
other distros may be older. Build release depots with `--sniper` (Valve's SDK container), and
in Steamworks set the Linux launch option to run in "Steam Linux Runtime 3.0 (sniper)".

## Proton vs native

- **Native (recommended)**: one less layer, Steam Input and the Deck keyboard work directly, the
  Cloud files are the same. Vulkan is wgpu's first backend on Linux; if a driver misbehaves,
  `WGPU_BACKEND=gl` falls back to OpenGL.
- **Proton**: the Windows build already forces Vulkan (`lib.rs` `wgpu_settings`), which maps
  straight onto the Deck's RADV driver through Proton's Vulkan passthrough. Steam API calls work
  under Proton. Use Proton only if the native depot is not shipped; Valve tests whichever build
  the Deck runs by default (native if a Linux depot exists).
- `IsSteamRunningOnSteamDeck` and the `SteamDeck=1` environment variable are both checked
  (`deck::detect`), so Deck defaults apply in either case.

## Launch options

| Option | What |
| --- | --- |
| *(none)* | Normal launch: Deck preset and fullscreen are automatic on a Deck. |
| `RINGER_DECK=1 %command%` | Force the Deck preset (testing on a desktop, or a Deck-like handheld). |
| `WGPU_BACKEND=gl %command%` | OpenGL fallback if Vulkan fails. |
| `%command% --mute` | No audio device. |
| `%command% --size 1280x800` | Windowed at the Deck's size (desktop testing). |

For the Steamworks "Launch Options" page: one Linux entry, executable `ringer3d.sh`, OS Linux,
and the Windows entry for the exe.

## What the owner sets on the Steamworks partner site

1. **Steam Input**: Application > Steam Input: "Use the game's actions" with
   `game_actions_<AppID>.vdf` (rename `docs/steam/game_actions.vdf`), and publish an official
   configuration for Xbox, PlayStation, Switch Pro, generic and **Steam Deck** layouts
   matching the table above (Steam's configurator; it cannot be made from here).
2. **Controller support**: Store page > "Full controller support" (all three: Xbox, PlayStation,
   and "uses Steam Input API").
3. **Steam Deck compatibility review**: Steamworks > Steam Deck Compatibility > request review
   after the adoption list below is done and a Deck run confirms frame rate and glyphs.
4. **Steam Cloud**: byte quota and file count as `docs/steam/steamworks-setup.md` lists (3 files).
5. **Linux depot**: add a Linux depot, upload the `scripts/build-linux.sh --sniper` folder, and set
   the launch option above.

## Still needs a real Deck

- Frame rate of the Deck preset (60/45/40) on the APU; battery draw; thermal.
- Valve's glyph PNGs and the official controller config under Steam Input (no Steam client here).
- The floating keyboard over the name and lobby-code fields.
- TriggerVibration on the Deck's haptics; rumble strength.
- Suspend/resume from the power button (the clamp and pause are tested with simulated long
  frames and focus events only).
- Text legibility judged on the 7" panel at arm's length.
- Touch screen use alongside the pad (touch switches prompts off; pointer road unchanged).
