//! Photo mode (pause menu, "Photo mode"; offline matches only): the match holds still, the HUD
//! and menus hide, and the camera is free: orbit and tilt (arrows / WASD, either stick, a mouse
//! drag), zoom (R / F, the d-pad, the mouse wheel). Shoot (Space, pad A) saves a PNG without the
//! hint bar into the save folder's `photos/`; Back, Cancel or Pause (Esc, X, pad B / Start) goes
//! back to the pause menu.
//!
//! The hint bar is an [`OverlayRoot`], so the shell's own rules hold the match: the session is
//! paused and pointer and pad shots are blocked while it is up. It has no widgets, so the match's
//! action set stays live and its Camera / Zoom actions (Steam Input's too) drive the view.

use bevy::{
    input::mouse::{MouseMotion, MouseWheel},
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};

use crate::controls::{Action, ActionState};
use crate::screens::Screen;
use crate::ui::{OverlayRoot, ink};
use crate::view::{CamRig, MainCam};

/// The photo overlay (its presence is photo mode).
#[derive(Component)]
pub struct PhotoOverlay;

/// The hint text (hidden for the frames a photo is taken).
#[derive(Component)]
struct PhotoHint;

/// The free camera and the save in flight.
#[derive(Resource, Default)]
pub struct PhotoCam {
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub target: Vec3,
    /// Frames until the shot is taken (the hint hides first), then frames until it shows again.
    take_in: u32,
    show_in: u32,
    pub saved: u32,
    /// The last file written (for the hint line).
    pub last: Option<String>,
}

pub struct PhotoPlugin;

impl Plugin for PhotoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PhotoCam>().add_systems(Update, (drive, hide_chrome).chain().run_if(in_state(Screen::Match)));
    }
}

/// True while photo mode is up.
pub fn active(q: &Query<(), With<PhotoOverlay>>) -> bool {
    !q.is_empty()
}

/// Enter photo mode from the pause menu: the free camera starts where the game's camera is.
pub fn enter(ui: &mut crate::ui::UiKit, cam: &mut PhotoCam, rig: &CamRig, cams: &Query<&Transform, With<MainCam>>) {
    let eye = cams.single().map(|t| t.translation).unwrap_or(rig.target + Vec3::new(0.0, 4.0, 6.0));
    let off = eye - rig.target;
    let dist = off.length().max(1.0);
    *cam = PhotoCam { yaw: off.z.atan2(off.x), pitch: (off.y / dist).clamp(-1.0, 1.0).asin(), dist, target: rig.target, ..default() };
    let root = ui
        .commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::FlexEnd, padding: UiRect::bottom(Val::Px(22.0)), ..default() },
            GlobalZIndex(10),
            OverlayRoot,
            PhotoOverlay,
            DespawnOnExit(Screen::Match),
        ))
        .id();
    let bar = ui.commands.spawn((Node { padding: UiRect::axes(Val::Px(18.0), Val::Px(9.0)), ..default() }, BackgroundColor(ink().with_alpha(0.62)), PhotoHint)).id();
    ui.commands.entity(root).add_child(bar);
    let text = ui.text(bar, &hint_line(None), 18.0, false, Color::WHITE);
    ui.commands.entity(text).insert((PhotoHintText, TextLayout::justify(Justify::Center)));
}

/// The hint's text (the saved file's name goes under it).
#[derive(Component)]
struct PhotoHintText;

fn hint_line(last: Option<&str>) -> String {
    let base = "Photo mode   Move: arrows / sticks / drag   Zoom: R F / wheel   Space / A: save   Esc / B: back";
    match last {
        Some(p) => format!("{base}\nSaved {p}"),
        None => base.to_string(),
    }
}

/// Where photos go: the save folder's `photos/` (`--data DIR` or the OS data folder).
#[cfg(not(target_arch = "wasm32"))]
fn photo_dir(cfg: Option<&crate::Config>) -> Option<std::path::PathBuf> {
    let base = cfg.and_then(|c| c.data.clone()).map(std::path::PathBuf::from).or_else(crate::persist::data_dir)?;
    Some(base.join("photos"))
}

#[allow(clippy::too_many_arguments)]
fn drive(
    mut commands: Commands,
    overlay: Query<Entity, With<PhotoOverlay>>,
    mut hint: Query<&mut Visibility, With<PhotoHint>>,
    mut hint_text: Query<&mut Text, With<PhotoHintText>>,
    mut cam: ResMut<PhotoCam>,
    mut cams: Query<&mut Transform, With<MainCam>>,
    actions: Option<Res<ActionState>>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    time: Res<Time<Real>>,
    cfg: Option<Res<crate::Config>>,
    stats: Option<Res<crate::Stats>>,
    (mut ui, s): (crate::ui::UiKit, Res<crate::session::Session>),
) {
    let Ok(root) = overlay.single() else {
        motion.clear();
        wheel.clear();
        return;
    };
    let dt = time.delta_secs().min(0.1);
    let held = |k: &[KeyCode]| k.iter().any(|c| keys.pressed(*c));
    let mut turn = Vec2::new((held(&[KeyCode::ArrowRight, KeyCode::KeyD]) as i32 - held(&[KeyCode::ArrowLeft, KeyCode::KeyA]) as i32) as f32, (held(&[KeyCode::ArrowUp, KeyCode::KeyW]) as i32 - held(&[KeyCode::ArrowDown, KeyCode::KeyS]) as i32) as f32);
    let mut zoom = (held(&[KeyCode::KeyR]) as i32 - held(&[KeyCode::KeyF]) as i32) as f32;
    let (mut save, mut back) = (keys.just_pressed(KeyCode::Space) || keys.just_pressed(KeyCode::Enter), keys.just_pressed(KeyCode::Escape) || keys.just_pressed(KeyCode::KeyX) || keys.just_pressed(KeyCode::KeyP));
    if let Some(a) = actions.as_ref() {
        // Sticks (and Steam Input's camera): either stick turns; the keyboard is read above.
        turn += a.axis(Action::Camera);
        if !keys.get_pressed().any(|_| true) {
            turn += a.axis(Action::Aim).with_y(0.0);
            zoom += a.value(Action::Zoom);
            save |= a.just_pressed(Action::Shoot);
            back |= a.just_pressed(Action::Cancel) || a.just_pressed(Action::Pause);
        }
    }
    cam.yaw += turn.x.clamp(-1.0, 1.0) * 1.4 * dt;
    cam.pitch = (cam.pitch + turn.y.clamp(-1.0, 1.0) * 0.8 * dt).clamp(0.08, 1.45);
    let drag: Vec2 = motion.read().map(|m| m.delta).sum();
    if mouse.pressed(MouseButton::Left) {
        cam.yaw += drag.x * 0.006;
        cam.pitch = (cam.pitch + drag.y * 0.004).clamp(0.08, 1.45);
    }
    let scroll: f32 = wheel.read().map(|w| w.y.signum()).sum();
    cam.dist = (cam.dist * (1.0 - zoom.clamp(-1.0, 1.0) * 0.9 * dt) * (1.0 - scroll * 0.08)).clamp(1.5, 26.0);
    if let Ok(mut t) = cams.single_mut() {
        let (y, p, d) = (cam.yaw, cam.pitch, cam.dist);
        *t = Transform::from_translation(cam.target + Vec3::new(y.cos() * p.cos(), p.sin(), y.sin() * p.cos()) * d).looking_at(cam.target, Vec3::Y);
    }

    // The save: hide the hint, wait two frames, take the shot, show the hint again.
    if save && cam.take_in == 0 && cam.show_in == 0 {
        cam.take_in = 3;
        for mut v in &mut hint {
            *v = Visibility::Hidden;
        }
    }
    if cam.take_in > 0 {
        cam.take_in -= 1;
        if cam.take_in == 0 {
            take(&mut commands, &mut cam, cfg.as_deref(), stats.as_deref());
            cam.show_in = 4;
        }
    } else if cam.show_in > 0 {
        cam.show_in -= 1;
        if cam.show_in == 0 {
            let line = hint_line(cam.last.as_deref());
            for mut t in &mut hint_text {
                t.0 = line.clone();
            }
            for mut v in &mut hint {
                *v = Visibility::Inherited;
            }
        }
    }

    if back && cam.take_in == 0 {
        commands.entity(root).despawn();
        crate::screens::table::open_pause(&mut ui, false, &s);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn take(commands: &mut Commands, cam: &mut PhotoCam, cfg: Option<&crate::Config>, stats: Option<&crate::Stats>) {
    let Some(dir) = photo_dir(cfg) else {
        warn!("ringer: photo mode has no folder to save in");
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        warn!("ringer: photo folder {}: {e}", dir.display());
        return;
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    cam.saved += 1;
    let path = dir.join(format!("ringer3d-{stamp}-{}.png", cam.saved));
    let shown = path.display().to_string();
    info!("ringer: photo {shown}");
    // Offscreen runs (tours) draw into an image; a window is captured as the player sees it.
    let shot = match stats.and_then(|s| s.target.clone()) {
        Some(target) => Screenshot::image(target),
        None => Screenshot::primary_window(),
    };
    commands.spawn(shot).observe(save_to_disk(path));
    cam.last = Some(shown);
}

#[cfg(target_arch = "wasm32")]
fn take(_: &mut Commands, cam: &mut PhotoCam, _: Option<&crate::Config>, _: Option<&crate::Stats>) {
    cam.last = Some("(the browser build keeps no photos: use a screenshot)".into());
}

/// The Pause button hides while photo mode is up (the HUD: `screens::hud_follow`).
fn hide_chrome(overlay: Query<(), With<PhotoOverlay>>, mut chrome: Query<&mut Visibility, With<crate::screens::table::PauseButton>>) {
    let want = if overlay.is_empty() { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut chrome {
        if *v != want {
            *v = want;
        }
    }
}
