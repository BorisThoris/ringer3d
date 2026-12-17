//! First-game coaching (Roblox `Coach.luau`): a friendly card low on the match screen with a
//! bobbing pointer, each tip once, ever (saved in the hooks save). Not a widget and not an
//! overlay, so it never takes focus and never pauses the match.

use bevy::{prelude::*, ui::UiTransform};
use ringer_core::coach::Moment;
use ringer_core::{MatchEvent, Phase};

use super::{Hooks, abs, text};
use crate::platform::PlayContext;
use crate::screens::Screen;
use crate::session::{Session, SessionSet};
use crate::ui::{UiTheme, ink, rgb, sliced};

#[derive(Component)]
struct CoachCard {
    born: f32,
    secs: f32,
}

#[derive(Component)]
struct CoachHand;

/// The tip on screen now (tests and the tour read it).
#[derive(Resource, Default, Debug)]
pub struct CoachNow(pub Option<&'static str>);

pub struct CoachPlugin;

impl Plugin for CoachPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CoachNow>()
            .add_systems(Update, (watch, bob).chain().after(SessionSet).run_if(in_state(Screen::Match)))
            .add_systems(OnExit(Screen::Match), |mut now: ResMut<CoachNow>| now.0 = None);
    }
}

/// The moments in this frame's events (and the turn), for the local seat.
pub fn moments(s: &Session, me: usize, last_turn: &mut Option<(u32, usize)>) -> Vec<Moment> {
    let mut out = Vec::new();
    for e in &s.events {
        match e {
            MatchEvent::Capture { player, .. } if *player == me => out.push(Moment::Captured),
            MatchEvent::ShootAgain { player } if *player == me => out.push(Moment::ShootAgain),
            MatchEvent::ShooterOut { player } if *player == me => out.push(Moment::ShooterOut),
            MatchEvent::GameOver { winners } => out.push(Moment::GameOver { won: winners.contains(&me) }),
            _ => {}
        }
    }
    let turn = (s.m.shots_taken, s.m.current);
    if s.m.phase == Phase::Aim && s.m.current == me && *last_turn != Some(turn) {
        *last_turn = Some(turn);
        out.push(Moment::Aim { first_of_turn: s.m.first_shot_of_turn });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn watch(
    mut commands: Commands,
    s: Res<Session>,
    ctx: Res<PlayContext>,
    theme: Option<Res<UiTheme>>,
    mut hooks: ResMut<Hooks>,
    mut now: ResMut<CoachNow>,
    time: Res<Time<Real>>,
    cards: Query<(Entity, &CoachCard)>,
    mut last_turn: Local<Option<(u32, usize)>>,
    mut generation: Local<Option<u32>>,
) {
    let Some(theme) = theme else { return };
    if *generation != Some(s.generation) {
        *generation = Some(s.generation);
        *last_turn = None;
    }
    let t = time.elapsed_secs();
    // A shot under way hides an "until replaced" tip; timed ones run out.
    for (e, c) in &cards {
        let gone = if c.secs > 0.0 { t - c.born > c.secs } else { s.m.phase == Phase::Rolling };
        if gone {
            commands.entity(e).despawn();
            now.0 = None;
        }
    }
    if hooks.save.coached.done() {
        return;
    }
    for m in moments(&s, ctx.local_seat, &mut last_turn) {
        let Some(tip) = hooks.save.coached.on(m) else { continue };
        hooks.changed();
        for (e, _) in &cards {
            commands.entity(e).despawn();
        }
        info!("ringer: coach tip {}", tip.key);
        now.0 = Some(tip.key);
        let card = commands
            .spawn((
                Node {
                    left: Val::Percent(50.0),
                    width: Val::Px(640.0),
                    margin: UiRect::left(Val::Px(-320.0)),
                    column_gap: Val::Px(16.0),
                    align_items: AlignItems::Center,
                    padding: UiRect::new(Val::Px(22.0), Val::Px(30.0), Val::Px(14.0), Val::Px(18.0)),
                    ..abs(None, None, None, Some(150.0))
                },
                sliced(theme.panel.clone()),
                GlobalZIndex(14),
                CoachCard { born: t, secs: tip.secs },
                DespawnOnExit(Screen::Match),
            ))
            .id();
        let hand = commands.spawn((Node { width: Val::Px(34.0), height: Val::Px(34.0), border_radius: BorderRadius::all(Val::Px(17.0)), border: UiRect::all(Val::Px(4.0)), flex_shrink: 0.0, ..default() }, BorderColor::all(ink()), BackgroundColor(rgb(0xffbe28)), UiTransform::IDENTITY, CoachHand)).id();
        let words = commands.spawn(text(&theme, tip.text, 22.0, true, ink())).id();
        commands.entity(card).add_children(&[hand, words]);
    }
}

fn bob(time: Res<Time<Real>>, mut q: Query<&mut UiTransform, With<CoachHand>>) {
    let y = (time.elapsed_secs() * std::f32::consts::TAU / 0.8).sin() * 6.0;
    for mut tr in &mut q {
        tr.translation = bevy::ui::Val2::px(0.0, y);
    }
}
