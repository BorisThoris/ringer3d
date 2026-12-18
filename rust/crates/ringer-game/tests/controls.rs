//! Controls, headless: a simulated gamepad (Bevy's raw gamepad road, the one gilrs feeds) plays
//! a whole match to the same shots and table as ringer-core's seeded replay; focus navigation
//! over a sample layout; device switching flips glyph sets; a 30 s frame is clamped; focus loss
//! pauses; rumble and the Deck keyboard go through Steam Input's extras when present.

use std::sync::Arc;
use std::time::Duration;

use bevy::{
    input::{
        ButtonState, InputPlugin,
        gamepad::{GamepadAxis, GamepadButton},
        keyboard::{Key, KeyCode, KeyboardInput},
    },
    prelude::*,
    time::TimeUpdateStrategy,
    window::WindowFocused,
};
use ringer_core::{Match, Phase, bot::bot_rng, bot::plan_bot_shot, physics::quantize_shot, quant};
use ringer_game::controls::{
    self, ControlSettings, ControlsCorePlugin, LastDevice, PadShot, PadsOverride, Rumble,
    actions::OnDeck,
    deck::{FocusPause, KeyboardRequests, MAX_FRAME_DT, OnScreenKeyboard},
    focus::{FocusRect, first, nearest},
    glyphs::{GlyphStyle, Origin, glyph_text, origin, style_for},
    play::ticks,
    rumble::{RumbleLog, RumbleOut},
    sim::{self, VirtualPad},
};
use ringer_game::session::{BOT, HUMAN, MatchSetup, Session, SessionPlugin, autopilot_shot, bot_context, build_match, replay_direct};
use ringer_steam::input::{KeyboardMode, NullPads, PadCall, PadKind};

fn app_with(setup: Option<&MatchSetup>, frame: Duration) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin)).insert_resource(TimeUpdateStrategy::ManualDuration(frame));
    if let Some(setup) = setup {
        app.add_plugins(SessionPlugin { setup: setup.clone() });
        app.world_mut().resource_mut::<Session>().bot_budget_ms = 0.0;
    }
    app.add_plugins(ControlsCorePlugin);
    app
}

// ---- 1. a full match from the pad -----------------------------------------------------------

#[derive(Resource, Default)]
struct Driver {
    turn: Option<(usize, u32, bool)>,
    stage: u8,
    frames: u32,
    target: (i64, i64),
    perturbed: bool,
}

/// A person with a pad: push the aim off (to prove the stick turns it), steer it back onto the
/// autopilot's aim with coarse, fine and slow stick, pull the trigger to the autopilot's power,
/// let go (the power stays latched), press A. Runs after the controls each frame and its pad
/// events reach them next frame, as a real pad's would.
fn drive(mut d: ResMut<Driver>, s: Res<Session>, shot: Res<PadShot>, mut pad: ResMut<VirtualPad>) {
    let my_turn = s.m.phase == Phase::Aim && s.m.current == HUMAN;
    if !my_turn {
        pad.neutral();
        d.turn = None;
        return;
    }
    let key = (s.m.current, s.m.shots_taken, s.m.first_shot_of_turn);
    if d.turn != Some(key) {
        let want = quantize_shot(&autopilot_shot(&s.m));
        *d = Driver { turn: Some(key), stage: 0, frames: 0, target: (ticks(want.aim_angle, quant::ANGLE), ticks(want.power, quant::POWER)), perturbed: false };
    }
    d.frames += 1;
    assert!(d.frames < 5000, "the pad driver is stuck at stage {} (aim {:?}, want {:?})", d.stage, shot.aim_ticks, d.target);
    match d.stage {
        // Engage and push the aim well off target for 12 frames.
        0 => {
            pad.axis(GamepadAxis::LeftStickX, 1.0);
            if d.frames >= 12 {
                d.perturbed = true;
                d.stage = 1;
            }
        }
        1 => {
            let Some(aim) = shot.aim_ticks else { return };
            let mut err = d.target.0 - aim;
            // Shortest way round.
            let turn = 62_832;
            if err > turn / 2 {
                err -= turn;
            } else if err < -turn / 2 {
                err += turn;
            }
            if err == 0 {
                pad.axis(GamepadAxis::LeftStickX, 0.0);
                pad.button(GamepadButton::LeftTrigger2, 0.0);
                d.stage = 2;
                return;
            }
            // Stick right turns the aim down (negative): push against the error.
            let dir = -(err.signum() as f32);
            let (stick, fine) = match err.abs() {
                e if e > 400 => (1.0, false),
                e if e > 30 => (1.0, true),
                _ => (0.3, true),
            };
            pad.button(GamepadButton::LeftTrigger2, if fine { 1.0 } else { 0.0 });
            pad.axis(GamepadAxis::LeftStickX, dir * stick);
        }
        2 => {
            pad.button(GamepadButton::RightTrigger2, sim::trigger_raw(d.target.1 as f64 * quant::POWER));
            d.stage = 3;
        }
        3 => {
            assert_eq!(shot.power_ticks, d.target.1, "the trigger set the power");
            pad.button(GamepadButton::RightTrigger2, 0.0);
            d.stage = 4;
        }
        4 => {
            assert_eq!((shot.aim_ticks, shot.power_ticks), (Some(d.target.0), d.target.1), "aim and power held after letting go");
            pad.press(GamepadButton::South, true);
            d.stage = 5;
        }
        _ => pad.press(GamepadButton::South, false),
    }
}

fn play_direct(setup: &MatchSetup) -> Match {
    let (mut m, _) = build_match(setup);
    while m.phase != Phase::GameOver {
        let shot = if m.current == HUMAN {
            autopilot_shot(&m)
        } else {
            assert_eq!(m.current, BOT);
            plan_bot_shot(bot_context(&m), setup.profile(), bot_rng(m.config.seed, m.shots_taken, m.current))
        };
        assert!(m.shoot(&shot));
        m.finish_shot();
    }
    m
}

#[test]
fn a_gamepad_plays_the_seeded_match_to_ringer_cores_result() {
    let setup = MatchSetup::default();
    let mut app = app_with(Some(&setup), Duration::from_secs_f64(1.0 / 60.0));
    sim::connect(&mut app, sim::XBOX);
    app.init_resource::<Driver>().add_systems(Update, drive.after(controls::play::match_controls).before(ringer_game::session::SessionSet));
    app.update();
    let mut frames = 0u64;
    while app.world().resource::<Session>().m.phase != Phase::GameOver {
        app.update();
        frames += 1;
        assert!(frames < 2_000_000, "match never ended");
    }
    let s = app.world().resource::<Session>();
    let direct = play_direct(&setup);
    println!("pad: {} shots in {frames} frames, hash {}; direct {} shots, scores {:?}", s.shots.len(), s.m.hash(), direct.shot_log.len(), direct.scores);
    assert_eq!(s.shots.len(), direct.shot_log.len(), "different number of shots");
    for (i, ((seat, a), b)) in s.shots.iter().zip(&direct.shot_log).enumerate() {
        assert_eq!((*seat, *a), (b.player, b.shot), "shot {i} differs");
    }
    assert_eq!(s.m.hash(), direct.hash());
    assert_eq!(replay_direct(&setup, &s.shots).hash(), s.m.hash());
    let last = app.world().resource::<LastDevice>();
    assert_eq!(last.device, controls::InputDevice::Gamepad);
    // Every shot of the person's was a charge release: a rumble each went to the pad.
    let log = app.world().resource::<RumbleLog>();
    assert!(log.sent.iter().any(|(r, out)| matches!(r, Rumble::ChargeRelease(_)) && matches!(out, RumbleOut::Gamepad(_))));
}

// ---- 2. focus navigation ----------------------------------------------------------------------

#[test]
fn focus_moves_to_the_right_neighbour_on_a_sample_layout() {
    let mut w = World::new();
    let mut e = || w.spawn_empty().id();
    let (play, tower, race, settings, back, star) = (e(), e(), e(), e(), e(), e());
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::new(x0, y0, x1, y1);
    let fr = |entity, rect: Rect, order| FocusRect { entity, rect, anchor: rect.center(), order, claims_left_right: false };
    // A 1280x800 menu: three cards in a row, a wide settings bar under them, a back chip at the
    // top left, and a skewed star sticker whose focus rect (not its bounding box) is small and
    // sits right of the race card.
    let live = vec![
        fr(back, r(20.0, 20.0, 140.0, 70.0), 9),
        fr(play, r(100.0, 200.0, 420.0, 520.0), 0),
        fr(tower, r(480.0, 200.0, 800.0, 520.0), 1),
        fr(race, r(860.0, 200.0, 1180.0, 520.0), 2),
        fr(settings, r(100.0, 580.0, 1180.0, 660.0), 3),
        fr(star, r(1200.0, 330.0, 1260.0, 390.0), 4),
    ];
    assert_eq!(first(&live), Some(play), "first focus: lowest order");
    assert_eq!(nearest(&live, play, Vec2::X), Some(tower));
    assert_eq!(nearest(&live, tower, Vec2::X), Some(race));
    assert_eq!(nearest(&live, race, Vec2::X), Some(star), "the sticker by its focus rect");
    assert_eq!(nearest(&live, star, Vec2::X), None);
    assert_eq!(nearest(&live, tower, Vec2::Y), Some(settings), "down from the middle card: the wide bar");
    assert_eq!(nearest(&live, settings, Vec2::NEG_Y), Some(tower), "up from the wide bar's centre: the card straight above it");
    assert_eq!(nearest(&live, play, Vec2::NEG_Y), Some(back));
    assert_eq!(nearest(&live, race, Vec2::NEG_X), Some(tower));
    assert_eq!(nearest(&live, back, Vec2::NEG_X), None);
}

// ---- 3. device switching ----------------------------------------------------------------------

fn key(app: &mut App, k: KeyCode, down: bool) {
    app.world_mut().write_message(KeyboardInput {
        key_code: k,
        logical_key: Key::Character("x".into()),
        state: if down { ButtonState::Pressed } else { ButtonState::Released },
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

fn style(app: &App) -> Option<GlyphStyle> {
    style_for(app.world().resource::<LastDevice>())
}

#[test]
fn the_last_device_used_picks_the_glyph_set_at_once() {
    let mut app = app_with(None, Duration::from_secs_f64(1.0 / 60.0));
    sim::connect(&mut app, sim::XBOX);
    app.update();
    key(&mut app, KeyCode::Enter, true);
    app.update();
    assert_eq!(style(&app), Some(GlyphStyle::Keyboard));
    assert_eq!(origin(controls::Action::Confirm, GlyphStyle::Keyboard), Some(Origin::Key("Enter")));

    // One press on the pad: the next frame's prompts are pad glyphs.
    app.world_mut().resource_mut::<VirtualPad>().press(GamepadButton::South, true);
    app.update();
    assert_eq!(style(&app), Some(GlyphStyle::Xbox));
    assert_eq!(glyph_text(origin(controls::Action::Shoot, GlyphStyle::Xbox).unwrap(), GlyphStyle::Xbox), "A");

    // Back to the keyboard.
    key(&mut app, KeyCode::Enter, false);
    key(&mut app, KeyCode::Space, true);
    app.update();
    assert_eq!(style(&app), Some(GlyphStyle::Keyboard));

    // A DualSense: PlayStation shapes.
    let mut app = app_with(None, Duration::from_secs_f64(1.0 / 60.0));
    sim::connect(&mut app, sim::DUALSENSE);
    app.update();
    app.world_mut().resource_mut::<VirtualPad>().axis(GamepadAxis::LeftStickY, 1.0);
    app.update();
    assert_eq!(style(&app), Some(GlyphStyle::PlayStation));
    assert_eq!(glyph_text(Origin::South, GlyphStyle::PlayStation), "", "a drawn cross, no letter");

    // On a Deck Steam's virtual pad reports an Xbox id; the glyphs are the Deck's.
    let mut app = app_with(None, Duration::from_secs_f64(1.0 / 60.0));
    sim::connect(&mut app, sim::XBOX);
    app.update();
    app.insert_resource(OnDeck(true));
    app.world_mut().resource_mut::<VirtualPad>().button(GamepadButton::RightTrigger2, 0.8);
    app.update();
    assert_eq!(style(&app), Some(GlyphStyle::Deck));
    assert_eq!(glyph_text(Origin::TriggerR, GlyphStyle::Deck), "R2");
}

// ---- 4. long frames ---------------------------------------------------------------------------

#[derive(Resource, Default)]
struct Ticks(u32);

#[test]
fn a_thirty_second_frame_is_clamped() {
    let setup = MatchSetup::default();
    let mut app = app_with(Some(&setup), Duration::from_secs_f64(1.0 / 60.0));
    app.init_resource::<Ticks>().add_systems(FixedUpdate, |mut t: ResMut<Ticks>| t.0 += 1);
    app.update();
    app.update();
    // The person shoots, then the machine sleeps for 30 s mid-roll.
    let shot = autopilot_shot(&app.world().resource::<Session>().m);
    app.world_mut().write_message(ringer_game::session::ShotIntent { seat: HUMAN, shot });
    app.update();
    assert_eq!(app.world().resource::<Session>().m.phase, Phase::Rolling);
    let steps_before = app.world().resource::<Session>().m.sim.as_ref().unwrap().steps;
    let before = app.world().resource::<Ticks>().0;
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(30)));
    app.update();
    let ticks = app.world().resource::<Ticks>().0 - before;
    let virt = app.world().resource::<Time<Virtual>>().delta_secs_f64();
    let s = app.world().resource::<Session>();
    let sim = s.m.sim.as_ref().expect("still rolling");
    println!("30 s frame: virtual dt {virt:.3} s, {ticks} sim ticks, {} -> {} physics steps", steps_before, sim.steps);
    assert!(virt <= MAX_FRAME_DT + 1e-9, "virtual time clamped ({virt})");
    assert!(ticks <= (MAX_FRAME_DT * 60.0).ceil() as u32 + 1, "{ticks} sim ticks after a 30 s frame");
    assert_eq!(sim.steps - steps_before, ticks * s.steps_per_tick, "ordinary ticks of ordinary steps");
    // The same number of steps on ringer-core directly lands every marble in the same place.
    let (mut direct, _) = build_match(&setup);
    assert!(direct.shoot(&shot));
    for _ in 0..sim.steps {
        direct.step();
    }
    let poses = |m: &Match| {
        let sim = m.sim.as_ref().unwrap();
        sim.bodies.iter().map(|b| format!("{:?}", sim.pose_of(b.body).0)).collect::<Vec<_>>()
    };
    assert_eq!(poses(&direct), poses(&s.m));
    assert_eq!(controls::deck::clamp_dt(30.0), MAX_FRAME_DT);
}

// ---- 5. focus loss, rumble, Deck keyboard -----------------------------------------------------

#[test]
fn losing_focus_pauses_the_match_and_focus_back_resumes_it() {
    let setup = MatchSetup::default();
    let mut app = app_with(Some(&setup), Duration::from_secs_f64(1.0 / 60.0));
    app.add_message::<WindowFocused>();
    app.update();
    app.world_mut().write_message(WindowFocused { window: Entity::PLACEHOLDER, focused: false });
    app.update();
    assert!(app.world().resource::<Session>().paused);
    app.world_mut().write_message(WindowFocused { window: Entity::PLACEHOLDER, focused: true });
    app.update();
    assert!(!app.world().resource::<Session>().paused);
    // A pause menu that adopts PauseRequest owns the session's pause: this layer only asks.
    app.world_mut().resource_mut::<FocusPause>().adopted = true;
    app.world_mut().write_message(WindowFocused { window: Entity::PLACEHOLDER, focused: false });
    app.update();
    assert!(!app.world().resource::<Session>().paused);
}

#[test]
fn rumble_and_the_deck_keyboard_go_through_steam_input_when_present() {
    let pads = Arc::new(NullPads::new(Some(PadKind::SteamDeck)));
    let mut app = app_with(None, Duration::from_secs_f64(1.0 / 60.0));
    app.insert_resource(PadsOverride(pads.clone()));
    app.update();
    {
        let mut last = app.world_mut().resource_mut::<LastDevice>();
        last.device = controls::InputDevice::Gamepad;
        last.steam = true;
    }
    app.world_mut().write_message(Rumble::Capture);
    app.update();
    assert!(matches!(pads.calls().first(), Some(PadCall::Vibrate(l, _)) if *l > 0.5), "{:?}", pads.calls());
    // Off in settings: nothing more is sent.
    app.world_mut().resource_mut::<ControlSettings>().rumble = false;
    let n = pads.calls().len();
    app.world_mut().write_message(Rumble::Capture);
    app.update();
    assert!(pads.calls()[n..].iter().all(|c| *c == PadCall::Vibrate(0.0, 0.0)), "only the stop of the earlier buzz: {:?}", &pads.calls()[n..]);

    // A text field confirmed on a Deck opens the floating keyboard over it.
    let rect = Rect::new(400.0, 300.0, 880.0, 360.0);
    app.world_mut().write_message(OnScreenKeyboard { rect, mode: KeyboardMode::SingleLine });
    app.update();
    assert_eq!(app.world().resource::<KeyboardRequests>().skipped, 1, "not on a Deck: no keyboard");
    app.world_mut().resource_mut::<controls::DeckProfile>().on_deck = true;
    app.world_mut().write_message(OnScreenKeyboard { rect, mode: KeyboardMode::SingleLine });
    app.update();
    assert_eq!(app.world().resource::<KeyboardRequests>().shown, vec![(KeyboardMode::SingleLine, [400, 300, 480, 60])]);
    assert!(pads.calls().contains(&PadCall::Keyboard(KeyboardMode::SingleLine, [400, 300, 480, 60])));
}

// ---- Steam Input drives one shot, once -------------------------------------------------------

#[derive(Resource, Default)]
struct Intents(Vec<(usize, f64)>);

fn count_intents(mut msgs: MessageReader<ringer_game::session::ShotIntent>, mut out: ResMut<Intents>) {
    for m in msgs.read() {
        out.0.push((m.seat, m.shot.power));
    }
}

/// A Steam Input controller (the `ring` set) pulls the power trigger, presses and releases
/// shoot: exactly one ShotIntent goes out (the platform layer once wrote its own as well), at the
/// trigger's power.
#[test]
fn a_steam_input_shot_is_sent_once() {
    use ringer_game::platform::{PlatformPlugin, PlatformRes, Saves};
    use ringer_steam::{NullPlatform, PadFrame, catalog::SET_RING};
    let setup = MatchSetup { seed: 7, ..default() };
    let p = NullPlatform::default();
    let feed = p.pad_feed();
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, InputPlugin)).insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));
    app.insert_resource(PlatformRes(Box::new(p))).insert_resource(Saves::new(Box::new(ringer_game::platform::MemStore::default())));
    app.add_plugins(SessionPlugin { setup: setup.clone() });
    app.world_mut().resource_mut::<Session>().bot_budget_ms = 0.0;
    app.add_plugins((PlatformPlugin, ControlsCorePlugin));
    app.init_resource::<Intents>().add_systems(Update, count_intents.after(ringer_game::session::SessionSet));
    let frame = |power: f32, shoot: bool, stick: f32| PadFrame { analog: vec![("aim", [stick, 0.0]), ("power", [power, 0.0])], buttons: vec![("shoot", shoot)] };
    // Wait for the person's turn.
    for _ in 0..600 {
        app.update();
        let s = app.world().resource::<Session>();
        if s.m.phase == Phase::Aim && s.m.current == HUMAN {
            break;
        }
    }
    // Engage with the stick, pull the trigger to 0.6, let go, press and release shoot.
    let script: Vec<PadFrame> = [(0.0, false, 0.4)].into_iter().chain(std::iter::repeat_n((0.6, false, 0.0), 5)).chain(std::iter::repeat_n((0.0, false, 0.0), 3)).chain(std::iter::repeat_n((0.0, true, 0.0), 3)).chain(std::iter::repeat_n((0.0, false, 0.0), 30)).map(|(p, s, x)| frame(p, s, x)).collect();
    for f in script {
        feed.set(&SET_RING, Some(f));
        app.update();
    }
    let mine: Vec<_> = app.world().resource::<Intents>().0.iter().filter(|(seat, _)| *seat == HUMAN).cloned().collect();
    assert_eq!(mine.len(), 1, "one press, one shot: {mine:?}");
    assert!((mine[0].1 - 0.6).abs() < 2e-3, "the trigger's power: {mine:?}");
    assert_eq!(app.world().resource::<Session>().shots.len(), 1);
}

// ---- settings persist -------------------------------------------------------------------------

/// Rumble strength survives a restart (a saved record), and "Vibration" (the game settings'
/// haptics) is the rumble switch.
#[test]
fn control_settings_are_saved_and_loaded() {
    use ringer_game::platform::{MemStore, Saves};
    let mut a = app_with(None, Duration::from_millis(16));
    a.insert_resource(Saves::new(Box::new(MemStore::default())));
    a.update();
    a.world_mut().resource_mut::<ControlSettings>().rumble_strength = 0.3;
    a.update();
    let saved = a.world().resource::<Saves>().read(controls::CONTROLS_KEY).expect("controls saved");

    let mut store = MemStore::default();
    store.0.insert(controls::CONTROLS_KEY.into(), saved);
    let mut b = app_with(None, Duration::from_millis(16));
    b.insert_resource(Saves::new(Box::new(store)));
    b.update();
    let s = b.world().resource::<ControlSettings>().clone();
    assert!((s.rumble_strength - 0.3).abs() < 1e-6, "loaded {s:?}");

    let mut gs = ringer_game::persist::GameSettings::default();
    gs.s.haptics = false;
    b.insert_resource(gs);
    b.update();
    assert!(!b.world().resource::<ControlSettings>().rumble, "Vibration off turns rumble off");
}

// ---- one focus ring --------------------------------------------------------------------------

/// The game draws focus once: the controls layer's ring (in the skin's brackets). The skin's
/// own ring is only for apps without the controls layer (the skin demo).
#[test]
fn the_game_has_exactly_one_focus_ring() {
    // The rings are made at start-up (the frame systems need a window this test has no use for).
    fn startup(app: &mut App) {
        app.world_mut().run_schedule(PreStartup);
        app.world_mut().run_schedule(Startup);
    }
    fn rings(app: &mut App) -> usize {
        let mut q = app.world_mut().query::<&ringer_game::skin::SkinImage>();
        q.iter(app.world()).filter(|s| s.piece.starts_with("focus/")).count()
    }
    let mut app = app_with(None, Duration::from_millis(16));
    app.add_plugins(bevy::asset::AssetPlugin::default()).init_asset::<Image>().init_asset::<Font>();
    app.add_plugins((controls::focus::FocusPlugin, ringer_game::skin::SkinPlugin));
    startup(&mut app);
    assert_eq!(rings(&mut app), 1, "the controls ring and no second one from the skin");

    // Without the controls layer the skin brings its own.
    let mut demo = App::new();
    demo.add_plugins((MinimalPlugins, InputPlugin, bevy::asset::AssetPlugin::default())).init_asset::<Image>().init_asset::<Font>();
    demo.add_plugins(ringer_game::skin::SkinPlugin);
    startup(&mut demo);
    assert_eq!(rings(&mut demo), 1);
}
