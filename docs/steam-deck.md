# Ringer 3D on Steam Deck

The Rust build (`rust/`, Bevy 0.20) aims at **Steam Deck Verified**: every screen playable with
the built-in controls, no keyboard or mouse needed. This page is the status of each Verified item,
how to build and ship the native Linux depot, launch options, and what the owner must set on the
Steamworks partner site.

No Deck hardware and no Steam client were used to write this. The words below mean:

- **tested**: an automated test exercises it on a PC (headless Bevy app, simulated gamepad through
  Bevy's own raw gamepad events, not a physical pad).
- **compiled**: the code builds (named feature or target) but has never run in that configuration.
- **not done**: the API exists in `controls/`, but the screen or module that has to use it has
  not adopted it yet.
- **needs a Deck**: can only be confirmed on hardware.

## Verified checklist

| Valve item | Status | Evidence |
| --- | --- | --- |
| **Input: all functionality accessible with the Deck's controls** | Match: **tested** (simulated pad). Menus, Tower, settings, lobbies, race: **not done** (screens and `race_mode` still use their own input; see "Adoption"). | `tests/controls.rs` `a_gamepad_plays_the_seeded_match_to_ringer_cores_result`: a virtual Xbox pad aims with the stick and LT, sets power with RT, shoots with A, and plays a whole seeded match (22 shots) to the same shots, scores and state hash as ringer-core's direct replay. |
| **Input: on-screen glyphs match the Deck's controls** | Drawn glyphs: **tested** (glyph set flips with the last device). Valve's glyphs (`GetGlyphPNGForActionOrigin`): **compiled** only. | `the_last_device_used_picks_the_glyph_set_at_once`: keyboard, Xbox, DualSense and Deck (Xbox ids on a Deck) each pick their set in one frame. |
| **Input: no mouse/keyboard needed for text entry** | Call path **tested** against a stand-in for Steam; real `ShowFloatingGamepadTextInput` **compiled** only; name and lobby-code fields **not done** (must carry `TextField`). | `rumble_and_the_deck_keyboard_go_through_steam_input_when_present`. |
| **Input: controller config** | Action manifest regenerated (fine aim, spin, lag-line slide added to `ring`). Official config: **owner step**. | `docs/steam/game_actions.vdf`, generated from `ringer-steam/src/catalog.rs`. |
| **Display: default resolution 1280x800 / 16:10** | See "1280x800 captures" below. Borderless fullscreen on a Deck: **compiled**, **needs a Deck**. | `controls/deck.rs` `setup_deck`. |
| **Display: text legible (about 9 px x-height at 1280x800)** | Rule measured from the shipped fonts (**tested**). Whether every screen keeps to it: **not checked**. | `deck::tests::x_height_of_the_game_fonts`. |
| **Seamless: sensible default graphics, 30+ fps** | Preset values exist (60 fps cap, 2x MSAA, 1024 shadow map; 45 and 40 fps battery presets); `view.rs` does **not** read them yet (**not done**). Frame rate: **needs a Deck**. | `deck::GraphicsPreset`. |
| **Seamless: suspend/resume** | Long-frame clamp and focus pause: **tested**. Real suspend from the power button: **needs a Deck**. | `a_thirty_second_frame_is_clamped`: a 30 s frame advances the game 0.1 s (5 sim ticks, 10 physics steps) and stays on ringer-core's exact replay. `losing_focus_pauses_the_match_and_focus_back_resumes_it`. |
| **Seamless: Steam Cloud on Linux** | By design, **not tested under Steam**: saves go through ISteamRemoteStorage (`ringer-steam/src/cloud.rs`), which has no paths, so Windows, Proton and native Linux share the same files. | Needs a real Steam account across a Windows PC and a Deck. |
| **System support: Proton or native** | Native: see "Building the native Linux depot". Proton: the Windows build is unchanged by this work. | |
| **Rumble** | gilrs path and the Steam stand-in: **tested** (requests recorded, not felt). Real `TriggerVibration`: **compiled** only. Settings toggle `controls.rumble`: **not done** (the settings screen must add it). | `controls/rumble.rs`. |
| **Browser build gamepad** | See "Builds checked". Browsers expose a pad only after its first button press; no rumble on the web. | |

## Controls

Wired today: everything in the match rows except Camera, Zoom and Pause, which the action layer
reads but no system acts on yet (`view.rs` and the pause screen must adopt them). Menus are
wired only for widgets that carry `Focusable` (today: Play again). Race: **not wired**
(`race_mode` reads its own input).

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
| Manrope (body) | 0.540 | 17 px | 14 px |
| Bricolage Grotesque (titles) | 0.528 | 18 px | 14 px |

So: **no text below 14 px as authored** if the Deck's `UiScale(DECK_UI_SCALE = 1.25)` is
applied, and **no text below 17 px (body) / 18 px (titles)** for anything drawn without that
scale. The game's existing screens have not been audited against this rule. `deck::min_font_px(ratio, ui_scale)` computes it; use it in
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

Neither path has been run on a Deck or under Steam.

- **Native (recommended)**: one less layer; Steam Input and the Deck keyboard are called
  directly. On Linux `wgpu_settings` leaves wgpu's backend choice alone (Vulkan first);
  `WGPU_BACKEND=gl` should select OpenGL through wgpu's own environment override (untested).
- **Proton**: on Windows `lib.rs` `wgpu_settings` defaults to Vulkan (`WGPU_BACKEND` overrides it),
  which Proton passes through to the Deck's Vulkan driver. Use Proton only if no native depot is
  shipped; the Deck runs the native depot when one exists.
- `deck::detect` treats the game as on a Deck if the platform reports
  `IsSteamRunningOnSteamDeck` or the `SteamDeck` / `RINGER_DECK` environment variable is set to 1.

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

## Builds checked (2026-12-17, WSL Ubuntu 24.04)

| Command | Result |
| --- | --- |
| `cargo check -p ringer-game --tests` | passes |
| `cargo check -p ringer-steam --features steam --tests` | passes |
| `cargo check -p ringer-game --features steam` | passes |
| `cargo check -p ringer-game --target wasm32-unknown-unknown --features webgl2` | passes (gilrs is in the wasm dependency tree through `bevy_gilrs`; no browser run) |
| `scripts/build-linux.sh <dir>` (host toolchain, not `--sniper`) | release build with `--features steam` links; depot staged (118 MB: binary, `libsteam_api.so`, launcher, assets); `ldd` finds every library. Needs glibc 2.35, newer than sniper's 2.31, so a release depot must use `--sniper`. Not started (no display in WSL). |
| `scripts/build-linux.sh --sniper` | not run (needs docker and the Steam Runtime SDK image) |

## 1280x800 captures

Offscreen Windows release build, 1280x800, run in an isolated window station with
`RINGER_PAD_AUTOPLAY=xbox|ps|deck`: a virtual pad (Bevy raw gamepad events, not a physical pad)
plays the human seat of a full match against the Casual bot, then presses Play again with A /
cross. All three runs finished the match and started a new one. The prompt bar showed the Xbox,
PlayStation and Deck glyph sets as expected, and the focus ring sat on Play again.

Found in the captures, still open:

- The prompt bar covers the lower half of the power meter (HUD layout; one of them must move).
- The LB/RB (L1/R1) pill labels are smaller than the 14 px minimum above.

Not captured: menus, Tower, settings, lobbies, race (they do not take the pad yet).

## Adoption (what other modules still have to do)

The controls layer only drives what opts in. Until these land, the Deck checklist's input items
stay incomplete:

- `platform/pad.rs` reads Steam Input `ring`/`menu` itself; with `controls/` also reading them, a
  Steam pad would shoot twice. Remove its `ShotIntent`/`MenuNav` writes (must do).
- `ui/mod.rs` UiKit: put `Focusable` on its buttons (or have its focus read `ActionState`), so
  menus, Tower and settings answer the pad with one focus ring.
- Screens: set `ActiveActionSet` (Menu on every non-match screen), handle `PauseRequest` and set
  `FocusPause::adopted` when they own pausing; add the `controls.rumble` toggle to settings and
  persist `ControlSettings`.
- `race_mode`: read `ActionState` (Steer, Throttle, Brake, Jump, Respawn) with the Race set.
- `online`: put `TextField` on the name and lobby-code fields.
- `view.rs`: read `Camera`/`Zoom`, and `GraphicsPreset::msaa()` / `shadow_map()`.
- `skin`: give irregular widgets a `Focusable { rect: Some(..) }` focus rect.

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
- A physical pad of any kind: every pad test drives Bevy's raw gamepad events, not gilrs, SDL or
  Steam Input.
