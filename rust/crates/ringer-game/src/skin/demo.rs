//! `--mode skin` (web: `?mode=skin`): every skin widget in every colourway on a 1280x800
//! (Steam Deck) screen, walked on a fixed clock. Moments are screenshotted
//! (`{out}/skin-NAME-native.png` offscreen; on the web the page script shoots on the console
//! line `ringer: moment NAME`): the shells unfolding, each colourway with a live glint and the
//! focus brackets, a real (synthetic mouse) press, and a modal folding away. It also checks the
//! alpha-mask picking through the real input road (`ringer: skin hit ...`). Ends with
//! `ringer: tour done` (and exits offscreen).

use std::time::Duration;

use bevy::{
    app::ScheduleRunnerPlugin,
    asset::RenderAssetUsages,
    input::{
        ButtonState,
        mouse::{MouseButton, MouseButtonInput},
    },
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        view::screenshot::{Screenshot, save_to_disk},
    },
    time::TimeUpdateStrategy,
    ui::{ComputedNode, UiGlobalTransform, widget::NodeImageMode},
    window::{CursorMoved, ExitCondition},
};

use super::{Look, NubKind, ShellKind, Skin, SkinCommand, SkinEvent, SkinFocus, SkinKit, SkinPlugin, SkinPointer, SkinState, SkinTheme, SkinValue, close_shell};
use crate::{Config, Stats};

pub fn run(cfg: Config) -> AppExit {
    let mut app = App::new();
    let offscreen = cfg.out.is_some();
    let asset = AssetPlugin { file_path: cfg.asset_root.clone(), ..default() };
    if offscreen {
        app.add_plugins(
            DefaultPlugins
                .set(asset)
                .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
                .disable::<bevy::winit::WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>(),
        )
        .add_plugins(ScheduleRunnerPlugin::run_loop(Duration::ZERO));
    } else {
        app.add_plugins(
            DefaultPlugins
                .set(asset)
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Ringer 3D skin".into(),
                        canvas: Some("#bevy".into()),
                        fit_canvas_to_parent: true,
                        prevent_default_event_handling: true,
                        resolution: (cfg.width, cfg.height).into(),
                        ..default()
                    }),
                    ..default()
                })
                .disable::<bevy::audio::AudioPlugin>(),
        );
    }
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .insert_resource(Stats::default())
        .add_plugins(SkinPlugin)
        .init_resource::<Demo>()
        .add_systems(Startup, (camera, build).chain())
        .add_systems(Update, react.after(super::SkinSet))
        .add_systems(Last, drive)
        .insert_resource(cfg);
    crate::outcome::finish(app.run())
}

/// The demo's handles and progress.
#[derive(Resource, Default)]
struct Demo {
    tick: u32,
    hold: u32,
    step: usize,
    hover_btn: Option<Entity>,
    modal: Option<Entity>,
    close_nub: Option<Entity>,
    pressed_events: u32,
    hit_corner: Option<bool>,
    hit_centre: Option<bool>,
}

fn camera(mut commands: Commands, cfg: Res<Config>, mut images: ResMut<Assets<Image>>, mut stats: ResMut<Stats>) {
    let mut cam = commands.spawn((Camera2d, IsDefaultUiCamera, Camera { clear_color: ClearColorConfig::Custom(Color::srgb_u8(0x0c, 0x12, 0x22)), ..default() }));
    crate::attach_offscreen_target(&mut cam, &cfg, &mut images, &mut stats);
}

/// A 32 px grid tile for the backdrop (the "desktop" behind the shells).
fn grid_tile() -> Image {
    let n = 32u32;
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let line = x == 0 || y == 0;
            let dot = x % 8 == 0 && y % 8 == 0;
            let a = if line { 60 } else if dot { 40 } else { 0 };
            data.extend_from_slice(&[120, 170, 255, a]);
        }
    }
    Image::new(Extent3d { width: n, height: n, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

fn build(mut kit: SkinKit, mut images: ResMut<Assets<Image>>, mut demo: ResMut<Demo>, mut focus: ResMut<SkinFocus>) {
    // Backdrop: deep blue with a fine grid.
    let grid = images.add(grid_tile());
    kit.commands.spawn((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        BackgroundColor(Color::srgb_u8(0x12, 0x1c, 0x34)),
        ImageNode { image: grid, image_mode: NodeImageMode::Tiled { tile_x: true, tile_y: true, stretch_value: 1.0 }, ..default() },
        GlobalZIndex(-10),
    ));

    // ---- the main shell ----
    let main = kit.shell(None, ShellKind::Main, Node { left: Val::Px(20.0), top: Val::Px(40.0), width: Val::Px(790.0), height: Val::Px(620.0), ..default() }, Some("Ringer 3D // Skin Lab"));
    kit.tabs(main.content, &["Play", "Garage", "Tune", "Online"], 0, "demo.tab");
    let cols = kit.row(main.content, 26.0);
    kit.commands.entity(cols).insert(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(26.0), align_items: AlignItems::Start, margin: UiRect::top(Val::Px(8.0)), ..default() });
    let a = kit.col(cols, 4.0);
    let race = kit.button_with(a, "Quick Race", "demo.race", Some(230.0), false);
    let tower = kit.button_with(a, "Tower", "demo.tower", Some(230.0), false);
    let shop = kit.button_with(a, "Shop", "demo.shop", Some(230.0), false);
    kit.button_with(a, "Locked", "demo.locked", Some(230.0), true);
    let options = kit.button_with(a, "Options", "demo.options", Some(230.0), false);
    kit.commands.entity(tower).insert(SkinState { force: Some(Look::Hover), ..default() });
    kit.commands.entity(shop).insert(SkinState { force: Some(Look::Pressed), ..default() });
    focus.focused = Some(options);
    demo.hover_btn = Some(race);

    let b = kit.col(cols, 10.0);
    kit.readout(b, "SCORE 004250", 12);
    kit.readout_scaled(b, "LAP 2/3 01:23.45", 16, 0.6);
    kit.slider_row(b, "Volume", 0.8, 0.0, 1.0, 0.05, "demo.volume");
    kit.slider_row(b, "Sens", 0.35, 0.0, 1.0, 0.05, "demo.sens");
    kit.toggle_row(b, "V-Sync", true, "demo.vsync");
    kit.toggle_row(b, "Rumble", false, "demo.rumble");

    // ---- the side pod: controller glyphs ----
    let pod = kit.shell(None, ShellKind::Pod, Node { left: Val::Px(826.0), top: Val::Px(30.0), width: Val::Px(434.0), height: Val::Px(470.0), ..default() }, Some("Pad Map"));
    let grid = kit.row(pod.content, 6.0);
    for g in [
        "face_a", "face_b", "face_x", "face_y", "face_cross", "face_circle", "face_square", "face_triangle", "lb", "rb", "lt", "rt", "dpad", "dpad_up",
        "dpad_down", "dpad_left", "dpad_right", "stick_l", "stick_r", "start", "select",
    ] {
        kit.pad_glyph(grid, g, 46.0);
    }
    let r = kit.row(pod.content, 8.0);
    kit.pad_glyph(r, "face_a", 40.0);
    kit.readout_scaled(r, "SELECT", 7, 0.6);
    kit.pad_glyph(r, "face_b", 40.0);
    kit.readout_scaled(r, "BACK", 4, 0.6);

    // ---- a modal ----
    let modal = kit.shell(None, ShellKind::Modal, Node { left: Val::Px(830.0), top: Val::Px(520.0), width: Val::Px(430.0), height: Val::Px(260.0), ..default() }, Some("Save Tune?"));
    let nubs = kit.shell_nubs(modal.root, "demo.modal.close", Some("demo.modal.min"));
    let _ = nubs;
    kit.readout_scaled(modal.content, "OVERWRITE SLOT 2", 16, 0.6);
    let row = kit.row(modal.content, 6.0);
    kit.button_with(row, "Yes", "demo.yes", Some(150.0), false);
    kit.button_with(row, "No", "demo.no", Some(150.0), false);
    // A showcase, not a real modal: keep the main shell live for the pointer walk.
    kit.commands.entity(modal.root).insert(super::SkinShell { kind: ShellKind::Modal, modal: false });
    demo.modal = Some(modal.root);

    kit.cursor();
}

/// Events from the widgets: count presses; the close nub folds the modal.
fn react(mut ev: MessageReader<SkinEvent>, mut demo: ResMut<Demo>, mut commands: Commands) {
    for e in ev.read() {
        info!("ringer: skin event {} {:?}", e.action, e.value);
        if e.action == "demo.race" && e.value == SkinValue::Pressed {
            demo.pressed_events += 1;
        }
        if e.action == "demo.modal.close" {
            if let Some(m) = demo.modal {
                close_shell(&mut commands, m);
            }
        }
    }
}

fn shot(world: &mut World, name: &str) {
    info!("ringer: moment {name}");
    let (out, target) = (world.resource::<Config>().out.clone(), world.resource::<Stats>().target.clone());
    if let (Some(out), Some(target)) = (out, target) {
        world.spawn(Screenshot::image(target)).observe(save_to_disk(format!("{out}/{name}-native.png")));
    }
    // Freeze the clock while the shot is taken (the web page shoots asynchronously).
    let hold = if world.resource::<Config>().out.is_some() { 4 } else { 90 };
    world.resource_mut::<Demo>().hold = hold;
    world.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
}

/// A node's box in window logical px: (top-left, size).
fn node_box(world: &mut World, e: Entity) -> Option<(Vec2, Vec2)> {
    let mut q = world.query::<(&ComputedNode, &UiGlobalTransform)>();
    let (n, t) = q.get(world, e).ok()?;
    let isf = n.inverse_scale_factor();
    let size = n.size() * isf;
    Some((t.translation * isf - size * 0.5, size))
}

fn pointer_to(world: &mut World, at: Vec2) {
    world.write_message(CursorMoved { window: Entity::PLACEHOLDER, position: at, delta: None });
}

fn mouse(world: &mut World, down: bool) {
    let state = if down { ButtonState::Pressed } else { ButtonState::Released };
    world.write_message(MouseButtonInput { button: MouseButton::Left, state, window: Entity::PLACEHOLDER });
}

fn set_theme(world: &mut World, name: &str) {
    let skin = world.resource::<Skin>().clone();
    world.resource_mut::<SkinTheme>().set(&skin, name);
    // Restart the hovered button's glint so each colourway is shot mid-sweep.
    let mut q = world.query::<&mut SkinState>();
    for mut s in q.iter_mut(world) {
        if s.hovered || s.force == Some(Look::Hover) || s.focused {
            s.glint = 0.0;
        }
    }
}

/// The walk, on unfrozen ticks (60 per second).
fn drive(world: &mut World) {
    {
        let mut d = world.resource_mut::<Demo>();
        if d.hold > 0 {
            d.hold -= 1;
            if d.hold == 0 {
                world.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)));
            }
            return;
        }
        d.tick += 1;
    }
    let (tick, step) = {
        let d = world.resource::<Demo>();
        (d.tick, d.step)
    };
    // (tick, action) in order; each runs once.
    let plan: &[u32] = &[16, 44, 52, 70, 78, 96, 104, 122, 126, 132, 140, 146, 152, 158, 170, 182, 200];
    let Some(&at) = plan.get(step) else { return };
    if tick < at {
        return;
    }
    world.resource_mut::<Demo>().step += 1;
    let hover = world.resource::<Demo>().hover_btn;
    match step {
        0 => shot(world, "skin-unfold"),
        1 => {
            // Hover the first button with the (synthetic) mouse: the glint starts.
            if let Some((p, s)) = hover.and_then(|e| node_box(world, e)) {
                pointer_to(world, p + s * Vec2::new(0.5, 0.45));
            }
        }
        2 => shot(world, "skin-chrome-blue"),
        3 => set_theme(world, "candy-orange"),
        4 => shot(world, "skin-candy-orange"),
        5 => set_theme(world, "carbon-lime"),
        6 => shot(world, "skin-carbon-lime"),
        7 => set_theme(world, "chrome-blue"),
        8 => mouse(world, true),
        9 => shot(world, "skin-press"),
        10 => mouse(world, false),
        11 => {
            // Alpha-mask picking through the real input road: the button's clipped bottom-right
            // corner (inside its node, outside its body) must not hover it.
            if let Some((p, s)) = hover.and_then(|e| node_box(world, e)) {
                pointer_to(world, p + s - Vec2::new(5.0, 5.0));
            }
        }
        12 => {
            let h = world.resource::<SkinPointer>().hovered;
            world.resource_mut::<Demo>().hit_corner = Some(h == hover);
            if let Some((p, s)) = hover.and_then(|e| node_box(world, e)) {
                pointer_to(world, p + s * Vec2::new(0.5, 0.45));
            }
        }
        13 => {
            let h = world.resource::<SkinPointer>().hovered;
            world.resource_mut::<Demo>().hit_centre = Some(h == hover);
            let d = world.resource::<Demo>();
            let line = format!("corner_hits={} centre_hits={} race_presses={}", d.hit_corner.unwrap_or(true), d.hit_centre.unwrap_or(false), d.pressed_events);
            info!("ringer: skin hit {line}");
            if let Some(out) = world.resource::<Config>().out.clone() {
                let _ = std::fs::write(format!("{out}/skin-hit.txt"), format!("{line}\n"));
            }
        }
        14 => {
            // Close the modal with its nub, from code (the controller road).
            let mut q = world.query::<(Entity, &super::SkinWidget)>();
            let nub = q.iter(world).find(|(_, w)| w.kind == super::SkinKind::Nub(NubKind::Close)).map(|(e, _)| e);
            if let Some(n) = nub {
                world.resource_mut::<Demo>().close_nub = Some(n);
                world.write_message(SkinCommand::Activate(n));
            }
        }
        15 => shot(world, "skin-fold"),
        _ => {
            info!("ringer: tour done");
            if world.resource::<Config>().out.is_some() {
                world.write_message(AppExit::Success);
            }
        }
    }
}
