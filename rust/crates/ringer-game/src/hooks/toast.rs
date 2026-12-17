//! Toasts: a short line that drops in at the top of the screen and goes, on any screen. Roblox's
//! server-wide announcement banner, for your own big moments. Not modal: no widget, no layer, so
//! it never takes focus, never pauses a match and never blocks a click.

use bevy::{prelude::*, ui::UiTransform};

use super::{abs, text};
use crate::ui::{UiTheme, rgb, sliced};

/// How long a toast stays (s).
pub const TOAST_SECS: f64 = 3.6;
/// At most this many at once (older ones go first).
pub const TOAST_MAX: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct ToastLine {
    pub text: String,
    /// Accent colour of the edge stripe (0xrrggbb).
    pub accent: u32,
}

/// Lines waiting to show; anything may push.
#[derive(Resource, Default, Debug)]
pub struct Toasts {
    pub queue: Vec<ToastLine>,
    /// Everything shown this run (tests and the tour read it).
    pub log: Vec<String>,
}

impl Toasts {
    pub fn push(&mut self, text: impl Into<String>, accent: u32) {
        self.queue.push(ToastLine { text: text.into(), accent });
    }
}

#[derive(Component)]
struct ToastRoot;

#[derive(Component)]
struct ToastItem {
    born: f64,
}

pub struct ToastPlugin;

impl Plugin for ToastPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Toasts>().add_systems(Update, (show, animate).chain().after(super::HooksSet));
    }
}

fn show(mut commands: Commands, theme: Option<Res<UiTheme>>, mut toasts: ResMut<Toasts>, time: Res<Time<Real>>, roots: Query<Entity, With<ToastRoot>>, items: Query<(Entity, &ToastItem)>) {
    let Some(theme) = theme else { return };
    if toasts.queue.is_empty() {
        return;
    }
    let root = match roots.iter().next() {
        Some(r) => r,
        None => commands
            .spawn((
                Node { width: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(8.0), padding: UiRect::top(Val::Px(118.0)), ..abs(Some(0.0), Some(0.0), None, None) },
                GlobalZIndex(40),
                ToastRoot,
            ))
            .id(),
    };
    let now = time.elapsed_secs_f64();
    let lines: Vec<ToastLine> = toasts.queue.drain(..).collect();
    let mut live: Vec<(Entity, f64)> = items.iter().map(|(e, i)| (e, i.born)).collect();
    live.sort_by(|a, b| a.1.total_cmp(&b.1));
    let over = (live.len() + lines.len()).saturating_sub(TOAST_MAX);
    for (e, _) in live.iter().take(over) {
        commands.entity(*e).despawn();
    }
    for l in lines {
        info!("ringer: toast {}", l.text);
        toasts.log.push(l.text.clone());
        let card = commands
            .spawn((
                Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(14.0), padding: UiRect::new(Val::Px(26.0), Val::Px(30.0), Val::Px(12.0), Val::Px(14.0)), ..default() },
                sliced(theme.panel_dark.clone()),
                UiTransform::IDENTITY,
                ToastItem { born: now },
            ))
            .id();
        let stripe = commands.spawn((Node { width: Val::Px(10.0), height: Val::Px(30.0), border_radius: BorderRadius::all(Val::Px(5.0)), ..default() }, BackgroundColor(rgb(l.accent)))).id();
        let t = commands.spawn(text(&theme, l.text, 24.0, true, rgb(crate::ui::CREAM))).id();
        commands.entity(card).add_children(&[stripe, t]);
        commands.entity(root).add_child(card);
    }
}

fn animate(mut commands: Commands, time: Res<Time<Real>>, mut items: Query<(Entity, &ToastItem, &mut UiTransform)>) {
    let now = time.elapsed_secs_f64();
    for (e, it, mut tr) in &mut items {
        let age = now - it.born;
        if age > TOAST_SECS {
            commands.entity(e).despawn();
            continue;
        }
        // Drop in with a little overshoot, then lift away at the end.
        let k = (age / 0.35).min(1.0) as f32;
        let back = 1.0 + 2.2 * (k - 1.0).powi(3) + 1.2 * (k - 1.0).powi(2);
        let out = ((age - (TOAST_SECS - 0.3)) / 0.3).clamp(0.0, 1.0) as f32;
        let s = (back * (1.0 - out)).max(0.0);
        tr.scale = Vec2::splat(s.max(0.001));
    }
}
