//! The breakables demo/capture: `RINGER_BREAK_DEMO=1` (native, with `--out DIR` for PNGs) or
//! `?breakdemo=1` (web). On the match scene it measures frames with the props standing, then
//! rolls a cosmetic marble into one prop set and smashes another with an [`ImpactEvent`]
//! (camera parked beside them), then shatters a UI panel, taking a frame sequence of each, and
//! logs `ringer: breakdemo ...` lines (fps idle vs busy, step cost, body peaks). Native exits
//! when done. On the web every shot moment holds the cosmetic world for 0.7 s so a page
//! screenshot can land on it.

use bevy::{prelude::*, render::view::screenshot::{Screenshot, save_to_disk}, transform::TransformSystems};

use super::{BreakLevel, BreakPusher, Breakables, ImpactEvent, props::PropKind, smash_ui_at};
use crate::view::MainCam;

#[derive(Resource, Default)]
struct Demo {
    t: f64,
    started: bool,
    frames_idle: Vec<f64>,
    frames_busy: Vec<f64>,
    step_busy: Vec<f64>,
    last: Option<f64>,
    pusher: Option<Entity>,
    from: Vec3,
    to: Vec3,
    cam: Option<Transform>,
    taken: Vec<&'static str>,
    hold_until: f64,
    panel: Option<Entity>,
    second: Option<Vec3>,
    done: bool,
    hit_fired: bool,
}

fn active() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::env::var("RINGER_BREAK_DEMO").is_ok_and(|v| v != "0")
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.location().search().ok())
            .and_then(|s| web_sys::UrlSearchParams::new_with_str(&s).ok())
            .and_then(|p| p.get("breakdemo"))
            .is_some_and(|v| v != "0")
    }
}

pub fn add(app: &mut App) {
    if !active() || !app.world().contains_resource::<Assets<Mesh>>() {
        return;
    }
    // Offscreen match runs have no UiKit, but `audio::ui_sounds` reads `UiEvent` unguarded and
    // panics. Like controls::padplay, register the (empty) message for this test driver only;
    // the real fix is a run_if in audio.rs.
    if !app.world().contains_resource::<Messages<crate::ui::UiEvent>>() {
        app.add_message::<crate::ui::UiEvent>();
    }
    app.init_resource::<Demo>().add_systems(Update, run.after(super::BreakSet)).add_systems(PostUpdate, park_camera.before(TransformSystems::Propagate));
}

const SHOTS: [(f64, &str); 14] = [
    (5.05, "a0-before"),
    (5.22, "a1-impact"),
    (5.32, "a2"),
    (5.45, "a3"),
    (5.70, "a4"),
    (6.20, "a5"),
    (7.40, "a6-settled"),
    (7.95, "b0-before"),
    (8.10, "b1-smash"),
    (8.40, "b2"),
    (9.80, "u0-panel"),
    (10.06, "u1-smash"),
    (10.25, "u2"),
    (10.60, "u3"),
];

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut d: ResMut<Demo>,
    mut b: ResMut<Breakables>,
    time: Res<Time>,
    cfg: Res<crate::Config>,
    stats: Res<crate::Stats>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut tfs: Query<&mut Transform, With<BreakPusher>>,
    mut impacts: MessageWriter<ImpactEvent>,
    mut exit: MessageWriter<AppExit>,
) {
    if d.done {
        return;
    }
    let now_wall = crate::now_ms();
    let dt_wall = d.last.map(|l| now_wall - l).unwrap_or(16.7);
    d.last = Some(now_wall);
    if !d.started {
        // Start once the field is built and the props stand (or right away when Off).
        if stats.built_at.is_none() || (b.level != BreakLevel::Off && b.placed.is_empty()) || stats.frame < stats.built_frame + 90 {
            return;
        }
        d.started = true;
        info!("ringer: breakdemo start, level {:?}, {} sets, {} bodies", b.level, b.placed.len(), b.world.body_count());
    }
    let holding = time.elapsed_secs_f64() < d.hold_until;
    b.paused = holding;
    if holding {
        return;
    }
    d.t += time.delta_secs_f64().min(1.0 / 20.0);
    let t = d.t;
    if t < 5.0 {
        if t > 0.5 {
            d.frames_idle.push(dt_wall);
        }
        return;
    }
    if b.level != BreakLevel::Off && d.pusher.is_none() {
        // The first impact: a cosmetic marble rolls out of the ring into a tower or the mannequin.
        let pick = |want: &[PropKind]| b.placed.iter().find(|(k, _)| want.contains(k)).map(|(_, p)| *p);
        let target = pick(&[PropKind::BlockTower, PropKind::RoundTower, PropKind::Mannequin]).or(b.placed.first().map(|p| p.1)).unwrap_or(Vec3::new(10.0, 0.0, 0.0));
        d.second = b.placed.iter().map(|(_, p)| *p).find(|p| p.distance(target) > 1.0);
        let radial = Vec3::new(target.x, 0.0, target.z).normalize_or(Vec3::X);
        d.from = target - radial * 3.2 + Vec3::Y * 0.21;
        d.to = target + radial * 3.0 + Vec3::Y * 0.21;
        d.cam = Some(cam_for(target));
        let mesh = meshes.add(Sphere::new(0.21).mesh().ico(3).unwrap());
        let mat = mats.add(StandardMaterial { base_color: Color::srgb(0.85, 0.2, 0.15), perceptual_roughness: 0.15, reflectance: 0.6, ..default() });
        d.pusher = Some(commands.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::from_translation(d.from), BreakPusher { radius: 0.21 })).id());
    }
    if let Some(p) = d.pusher {
        let k = ((t - 5.0) * 12.0 / d.from.distance(d.to) as f64).min(1.0) as f32;
        if let Ok(mut tf) = tfs.get_mut(p) {
            tf.translation = d.from.lerp(d.to, k);
        }
    }
    if t >= 7.9 && !d.hit_fired {
        d.hit_fired = true;
        if let Some(p) = d.second {
            d.cam = Some(cam_for(p));
        }
    }
    if t >= 8.05 && d.second.is_some() {
        let p = d.second.take().unwrap();
        let radial = Vec3::new(p.x, 0.0, p.z).normalize_or(Vec3::X);
        impacts.write(ImpactEvent { pos: p - radial * 0.4 + Vec3::Y * 0.2, impulse: radial * 9.0 + Vec3::Y * 3.0, speed: 20.0, chips: 10, color: 0xf0c23a });
    }
    if t < 9.2 {
        d.frames_busy.push(dt_wall);
        d.step_busy.push(b.step_ms);
    }
    if t >= 9.5 && d.panel.is_none() {
        let panel = commands
            .spawn((
                Node { position_type: PositionType::Absolute, left: Val::Percent(30.0), top: Val::Percent(28.0), width: Val::Percent(40.0), height: Val::Percent(36.0), border: UiRect::all(Val::Px(6.0)), ..default() },
                BackgroundColor(Color::srgb_u8(0xf0, 0xc2, 0x3a)),
                BorderColor::all(Color::srgb_u8(0x17, 0x12, 0x1f)),
                GlobalZIndex(80),
            ))
            .with_children(|c| {
                c.spawn((Text::new("YOU WIN!"), TextFont { font_size: FontSize::Px(64.0), ..default() }, TextColor(Color::srgb_u8(0x17, 0x12, 0x1f)), Node { margin: UiRect::all(Val::Auto), ..default() }));
            })
            .id();
        d.panel = Some(panel);
    }
    if t >= 10.0 {
        if let Some(p) = d.panel.take() {
            smash_ui_at(&mut commands, p);
            d.panel = Some(Entity::PLACEHOLDER);
        }
    }
    for (at, name) in SHOTS {
        if t >= at && !d.taken.contains(&name) {
            d.taken.push(name);
            info!("ringer: breakdemo shot {name} t={t:.2} bodies {} debris {}", b.world.body_count(), b.world.count(super::world::Role::Debris));
            if let (Some(out), Some(target)) = (&cfg.out, &stats.target) {
                commands.spawn(Screenshot::image(target.clone())).observe(save_to_disk(format!("{out}/break-{name}-native.png")));
            }
            if cfg!(target_arch = "wasm32") {
                d.hold_until = time.elapsed_secs_f64() + 0.7;
            }
            break;
        }
    }
    if t >= 11.5 {
        d.done = true;
        b.paused = false;
        let mean = |v: &[f64]| if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 };
        let (idle, busy) = (mean(&d.frames_idle), mean(&d.frames_busy));
        let worst_busy = d.frames_busy.iter().copied().fold(0.0, f64::max);
        let line = format!(
            "level {:?} idle {:.2} ms ({:.1} fps, {} frames) busy {:.2} ms ({:.1} fps, worst {:.1} ms) step avg {:.3} ms worst {:.3} ms peak bodies {} breaks {} snapped {} evicted {} deferred {}",
            b.level,
            idle,
            1000.0 / idle.max(1e-3),
            d.frames_idle.len(),
            busy,
            1000.0 / busy.max(1e-3),
            worst_busy,
            mean(&d.step_busy),
            b.worst_step_ms,
            b.world.stats.peak_bodies,
            b.world.stats.breaks,
            b.world.stats.joints_snapped,
            b.world.stats.evicted,
            b.world.stats.deferred,
        );
        info!("ringer: breakdemo done {line}");
        if let Some(out) = &cfg.out {
            let _ = std::fs::write(format!("{out}/breakdemo-{:?}.txt", b.level).to_lowercase(), format!("{line}\n"));
            exit.write(AppExit::Success);
        }
    }
}

fn cam_for(p: Vec3) -> Transform {
    let radial = Vec3::new(p.x, 0.0, p.z).normalize_or(Vec3::X);
    let tangent = Vec3::Y.cross(radial);
    Transform::from_translation(p + tangent * 3.0 - radial * 0.6 + Vec3::Y * 1.5).looking_at(p + Vec3::Y * 0.35 - radial * 0.4, Vec3::Y)
}

/// Hold the main camera beside the props while the demo runs (after the camera rig).
fn park_camera(d: Res<Demo>, mut cams: Query<&mut Transform, With<MainCam>>) {
    if d.done || !d.started || d.t < 5.0 || d.t > 9.4 {
        return;
    }
    if let Some(c) = d.cam {
        for mut tf in &mut cams {
            *tf = c;
        }
    }
}
