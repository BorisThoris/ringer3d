//! Juice (Roblox `Juice.luau`, itself from the web game's juice.ts): camera trauma that grows
//! with the square of a hit, shockwave rings where hard hits land, sparks at every clack, a
//! capture celebration ("+1" rising, a burst ring) and the combo call for doubles and more
//! ("TRIPLE KNOCKOUT +250 AURA"). All cosmetic: it reads the session's events and never writes
//! the session, so the sim and its determinism are untouched. The shake is applied after the
//! camera rig and taken off again before it runs, so it never accumulates.

use bevy::{light::NotShadowCaster, prelude::*, ui::UiTransform};
use ringer_core::{ImpactKind, MatchEvent};

use super::{abs, text};
use crate::platform::{PlayContext, ShotResolved};
use crate::screens::Screen;
use crate::session::{Session, SessionSet};
use crate::ui::{UiTheme, rgb};
use crate::view::MainCam;

/// Above this an impact throws sparks; above HARD a shockwave ring too (audio.rs scale).
pub const SPARK_AT: f64 = 150.0;
pub const HARD: f64 = 700.0;

/// Camera trauma, 0..1; the shake is trauma squared.
#[derive(Resource, Default, Debug)]
pub struct Trauma {
    pub t: f32,
    applied: Vec3,
}

impl Trauma {
    pub fn add(&mut self, k: f32) {
        self.t = (self.t + k).min(1.0);
    }
}

/// Trauma for an impact of this strength.
pub fn trauma_for(strength: f64, kind: ImpactKind) -> f32 {
    let k = if kind == ImpactKind::Marble { 1.0 } else { 0.6 };
    ((strength / 1500.0).min(1.0) * 0.45 * k) as f32
}

/// The combo call for one shot's knockouts, from the aura rules (None under two).
pub fn combo_call(took: u32, shooter_out: bool) -> Option<String> {
    let g = ringer_core::flex::for_shot(took, shooter_out)?;
    (g.amount > 0).then(|| format!("{}  +{} AURA", g.reason, g.amount))
}

#[derive(Resource)]
struct JuiceArt {
    ring: Handle<Mesh>,
    spark: Handle<Mesh>,
    spark_mat: Handle<StandardMaterial>,
}

#[derive(Component)]
struct Fx {
    born: f32,
    life: f32,
    kind: FxKind,
}

enum FxKind {
    Ring { mat: Handle<StandardMaterial>, to: f32 },
    Spark { vel: Vec3 },
    Word { from: Vec2 },
}

pub struct JuicePlugin;

impl Plugin for JuicePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Trauma>()
            .add_systems(Startup, make_art)
            .add_systems(First, unshake)
            .add_systems(Update, (events, combos, animate).chain().after(SessionSet).run_if(in_state(Screen::Match)))
            .add_systems(PostUpdate, shake.before(bevy::transform::TransformSystems::Propagate))
            .add_systems(OnExit(Screen::Match), |mut tr: ResMut<Trauma>| tr.t = 0.0);
    }
}

fn make_art(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    commands.insert_resource(JuiceArt {
        ring: meshes.add(Annulus::new(0.86, 1.0).mesh().resolution(48)),
        spark: meshes.add(Sphere::new(0.025).mesh().uv(6, 4)),
        spark_mat: mats.add(StandardMaterial { base_color: Color::srgb(1.0, 0.92, 0.6), emissive: LinearRgba::rgb(6.0, 4.5, 1.6), unlit: true, ..default() }),
    });
}

fn h(i: u32, k: u32) -> f32 {
    ((i as f32 * 12.9898 + k as f32 * 78.233).sin() * 43_758.547).fract().abs()
}

#[allow(clippy::too_many_arguments)]
fn events(
    mut commands: Commands,
    s: Res<Session>,
    ctx: Res<PlayContext>,
    art: Option<Res<JuiceArt>>,
    theme: Option<Res<UiTheme>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut trauma: ResMut<Trauma>,
    time: Res<Time>,
    cams: Query<(&Camera, &GlobalTransform), With<MainCam>>,
    mut n: Local<u32>,
) {
    let (Some(art), Some(theme)) = (art, theme) else { return };
    let now = time.elapsed_secs();
    let cam = cams.iter().next();
    for e in &s.events {
        match e {
            MatchEvent::Shot { shot, .. } => trauma.add((shot.power * 0.18) as f32),
            MatchEvent::Impact { strength, pos, kind } => {
                let p = Vec3::new(pos.x as f32, pos.y as f32, pos.z as f32);
                trauma.add(trauma_for(*strength, *kind));
                if *strength > SPARK_AT {
                    let count = ((*strength / 200.0) as u32).clamp(3, 10);
                    for i in 0..count {
                        *n = n.wrapping_add(1);
                        let a = h(*n, 1) * std::f32::consts::TAU;
                        let up = 0.6 + h(*n, 2) * 1.4;
                        let sp = 1.2 + h(*n, 3) * (*strength as f32 / 300.0).min(3.0);
                        let _ = i;
                        commands.spawn((Mesh3d(art.spark.clone()), MeshMaterial3d(art.spark_mat.clone()), Transform::from_translation(p), NotShadowCaster, Fx { born: now, life: 0.35 + h(*n, 4) * 0.2, kind: FxKind::Spark { vel: Vec3::new(a.cos() * sp, up, a.sin() * sp) } }, DespawnOnExit(Screen::Match)));
                    }
                }
                if *strength > HARD {
                    ring(&mut commands, &art, &mut mats, p, Color::srgb(0.6, 0.95, 1.0), 0.9, now);
                }
            }
            MatchEvent::Capture { player, pos, .. } => {
                let p = Vec3::new(pos.x as f32, 0.05, pos.z as f32);
                let mine = *player == ctx.local_seat;
                trauma.add(0.3);
                ring(&mut commands, &art, &mut mats, p, if mine { rgb(0xffd23f) } else { rgb(0xff7a7a) }, 1.4, now);
                if let Some((c, gt)) = cam {
                    let word = if mine { "+1" } else { "+1 THEM" };
                    let placed = c.world_to_viewport(gt, p + Vec3::Y * 0.3).ok().zip(c.logical_viewport_size()).map(|(sp, view)| word_at(sp, view, word, 44.0));
                    if let Some(sp) = placed {
                        commands.spawn((
                            abs(Some(sp.x - 30.0), Some(sp.y - 40.0), None, None),
                            text(&theme, word, 44.0, true, if mine { rgb(0xffd23f) } else { rgb(0xff9a9a) }),
                            bevy::ui::widget::TextShadow { offset: Vec2::new(3.0, 5.0), color: crate::ui::ink() },
                            UiTransform::IDENTITY,
                            GlobalZIndex(13),
                            Fx { born: now, life: 1.1, kind: FxKind::Word { from: sp } },
                            DespawnOnExit(Screen::Match),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

/// Where a capture's word pops: over the capture point, kept whole on screen (a marble knocked
/// out past the view's edge still gets its "+1 THEM", at the edge, never a stray letter). The
/// word's node sits at `x - 30` and rises 110 px from `y - 40` (animate).
pub fn word_at(sp: Vec2, view: Vec2, word: &str, size: f32) -> Vec2 {
    let w = word.chars().count() as f32 * size * 0.62;
    let x = sp.x.clamp(30.0 + 8.0, (view.x - w + 30.0 - 8.0).max(38.0));
    let y = sp.y.clamp(118.0, (view.y - 20.0).max(118.0));
    Vec2::new(x, y)
}

fn ring(commands: &mut Commands, art: &JuiceArt, mats: &mut Assets<StandardMaterial>, p: Vec3, col: Color, to: f32, now: f32) {
    let mat = mats.add(StandardMaterial { base_color: col.with_alpha(0.9), emissive: LinearRgba::from(col) * 2.0, unlit: true, alpha_mode: AlphaMode::Blend, ..default() });
    commands.spawn((
        Mesh3d(art.ring.clone()),
        MeshMaterial3d(mat.clone()),
        Transform::from_translation(p.with_y(0.03)).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)).with_scale(Vec3::splat(0.05)),
        NotShadowCaster,
        Fx { born: now, life: 0.5, kind: FxKind::Ring { mat, to } },
        DespawnOnExit(Screen::Match),
    ));
}

fn combos(mut commands: Commands, mut shots: MessageReader<ShotResolved>, ctx: Res<PlayContext>, theme: Option<Res<UiTheme>>, time: Res<Time>, mut trauma: ResMut<Trauma>) {
    let Some(theme) = theme else { return };
    for r in shots.read() {
        if r.seat != ctx.local_seat || r.took < 2 {
            continue;
        }
        let Some(call) = combo_call(r.took, r.shooter_out) else { continue };
        trauma.add(0.25 + 0.1 * r.took as f32);
        let root = commands
            .spawn((
                Node { width: Val::Percent(100.0), top: Val::Percent(30.0), justify_content: JustifyContent::Center, ..abs(Some(0.0), None, None, None) },
                UiTransform::from_scale(Vec2::splat(0.2)),
                GlobalZIndex(13),
                Fx { born: time.elapsed_secs(), life: 1.6, kind: FxKind::Word { from: Vec2::ZERO } },
                DespawnOnExit(Screen::Match),
            ))
            .id();
        let t = commands.spawn((text(&theme, call, 64.0, true, rgb(0xffd23f)), bevy::ui::widget::TextShadow { offset: Vec2::new(4.0, 7.0), color: crate::ui::ink() })).id();
        commands.entity(root).add_child(t);
    }
}

fn animate(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut Fx, Option<&mut Transform>, Option<&mut UiTransform>, Option<&mut Node>)>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let now = time.elapsed_secs();
    let dt = time.delta_secs().min(0.1);
    for (e, mut fx, tf, ui, node) in &mut q {
        let age = now - fx.born;
        if age > fx.life {
            commands.entity(e).despawn();
            continue;
        }
        let k = age / fx.life;
        match &mut fx.kind {
            FxKind::Ring { mat, to } => {
                if let Some(mut tf) = tf {
                    tf.scale = Vec3::splat(0.05 + *to * (1.0 - (1.0 - k).powi(3)));
                }
                if let Some(mut m) = mats.get_mut(&*mat) {
                    m.base_color = m.base_color.with_alpha(0.9 * (1.0 - k));
                }
            }
            FxKind::Spark { vel } => {
                vel.y -= 9.0 * dt;
                if let Some(mut tf) = tf {
                    tf.translation += *vel * dt;
                    tf.translation.y = tf.translation.y.max(0.02);
                    tf.scale = Vec3::splat(1.0 - k);
                }
            }
            FxKind::Word { from } => {
                if let Some(mut ui) = ui {
                    let pop = if k < 0.15 { 0.2 + 0.8 * (k / 0.15) * 1.15 } else if k < 0.25 { 1.15 - (k - 0.15) * 1.5 } else { 1.0 };
                    ui.scale = Vec2::splat(pop * (1.0 - ((k - 0.8) / 0.2).max(0.0)).max(0.001));
                }
                if let (Some(mut n), true) = (node, *from != Vec2::ZERO) {
                    n.top = Val::Px(from.y - 40.0 - 70.0 * k);
                }
            }
        }
    }
}

/// Take last frame's shake off before the camera rig runs (it may not rewrite the camera).
fn unshake(mut tr: ResMut<Trauma>, mut cams: Query<&mut Transform, With<MainCam>>) {
    if tr.applied == Vec3::ZERO {
        return;
    }
    for mut c in &mut cams {
        c.translation -= tr.applied;
    }
    tr.applied = Vec3::ZERO;
}

fn shake(time: Res<Time>, mut tr: ResMut<Trauma>, mut cams: Query<&mut Transform, With<MainCam>>) {
    let dt = time.delta_secs().min(0.1);
    tr.t = (tr.t - dt * 1.6).max(0.0);
    if tr.t <= 0.0 {
        return;
    }
    let s = tr.t * tr.t * 0.16;
    let t = time.elapsed_secs() * 31.0;
    let off = Vec3::new((t * 1.3).sin() + (t * 2.9).sin() * 0.5, (t * 1.7 + 1.0).sin() * 0.6, (t * 1.1 + 2.0).sin() + (t * 3.3).sin() * 0.4) * s;
    for mut c in &mut cams {
        c.translation += off;
    }
    tr.applied = off;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_words_stay_on_screen() {
        let view = Vec2::new(1280.0, 800.0);
        let size = 44.0;
        let word = "+1 THEM";
        let w = word.chars().count() as f32 * size * 0.62;
        for sp in [Vec2::new(-150.0, 500.0), Vec2::new(1500.0, 500.0), Vec2::new(640.0, -90.0), Vec2::new(640.0, 900.0), Vec2::new(640.0, 400.0)] {
            let p = word_at(sp, view, word, size);
            let (left, top) = (p.x - 30.0, p.y - 40.0);
            assert!(left >= 0.0 && left + w <= view.x, "{sp:?} -> left {left}");
            assert!(top - 70.0 >= 0.0 && top + size <= view.y, "{sp:?} -> top {top}");
        }
        // On screen it stays where the capture was.
        assert_eq!(word_at(Vec2::new(640.0, 400.0), view, word, size), Vec2::new(640.0, 400.0));
    }

    #[test]
    fn trauma_and_calls() {
        assert!(trauma_for(3000.0, ImpactKind::Marble) <= 0.45 + 1e-6);
        assert!(trauma_for(300.0, ImpactKind::Kerb) < trauma_for(300.0, ImpactKind::Marble));
        assert_eq!(combo_call(1, false), None);
        assert_eq!(combo_call(3, false).as_deref(), Some("TRIPLE KNOCKOUT  +250 AURA"));
        assert_eq!(combo_call(0, true), None, "a loss of aura is not a call");
    }
}
