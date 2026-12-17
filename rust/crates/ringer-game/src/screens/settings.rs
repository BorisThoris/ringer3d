//! Settings (screens.tsx `settings`), bound to `save::Settings` and saved on every change:
//! aim guide, graphics quality, effects and music volume, aim sensitivity, vibration, and
//! "Reset Tower progress" behind a confirm. (The online connection choice is the online
//! screen's: it can add its own row with the kit.)

use bevy::prelude::*;
use ringer_core::save::{GuideMode, Quality};

use super::Screen;
use crate::persist::GameSettings;
use crate::ui::{OverlayRoot, UiEvent, UiKit, UiValue};

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Settings), build).add_systems(Update, react.run_if(in_state(Screen::Settings)));
    }
}

pub const GUIDES: [GuideMode; 3] = [GuideMode::Full, GuideMode::Short, GuideMode::Off];
pub const QUALITIES: [Quality; 3] = [Quality::Low, Quality::Medium, Quality::High];

fn build(mut ui: UiKit, gs: Res<GameSettings>) {
    let s = &gs.s;
    let body = ui.screen_root(Screen::Settings, "Settings", true);
    let p = ui.panel(body);
    ui.commands.entity(p).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), width: Val::Px(720.0), padding: UiRect::new(Val::Px(34.0), Val::Px(34.0), Val::Px(20.0), Val::Px(26.0)), ..default() });
    let name = format!("Your name: {}   ·   Shooter: {}", s.player_name, super::play::marble_name(&s.marble));
    ui.label(p, &name);
    ui.choice(p, "Aim guide", &["Full", "Short", "Off"], GUIDES.iter().position(|g| *g == s.guide).unwrap_or(0), "set.guide");
    ui.heading(p, "Graphics");
    ui.choice(p, "Graphics quality", &["Battery saver", "Balanced", "Best"], QUALITIES.iter().position(|q| *q == s.quality).unwrap_or(2), "set.quality");
    ui.heading(p, "Sound & feel");
    ui.slider(p, "Effects volume", s.sfx, 0.0, 1.0, 0.05, "set.sfx");
    ui.slider(p, "Music volume", s.music, 0.0, 1.0, 0.05, "set.music");
    ui.slider(p, "Aim sensitivity", s.aim_sensitivity, 0.4, 2.0, 0.05, "set.aim");
    ui.toggle(p, "Vibration", s.haptics, "set.haptics");
    let row = ui.row(p, 12.0);
    ui.button_danger(row, "Reset Tower progress", "set.reset");
}

fn react(mut ev: MessageReader<UiEvent>, mut gs: ResMut<GameSettings>, mut ui: UiKit, overlays: Query<Entity, With<OverlayRoot>>, mut tower: crate::tower::TowerWriter) {
    for e in ev.read() {
        let s = &mut gs.s;
        match (e.action.as_str(), &e.value) {
            ("set.guide", UiValue::Choice(i)) => s.guide = GUIDES[*i],
            ("set.quality", UiValue::Choice(i)) => s.quality = QUALITIES[*i],
            ("set.sfx", UiValue::Slider(v)) => s.sfx = *v,
            ("set.music", UiValue::Slider(v)) => s.music = *v,
            ("set.aim", UiValue::Slider(v)) => s.aim_sensitivity = *v,
            ("set.haptics", UiValue::Toggle(on)) => s.haptics = *on,
            ("set.reset", UiValue::Pressed) => {
                let card = ui.overlay(Screen::Settings);
                ui.heading(card, "Reset the Tower?");
                let t = ui.label(card, "Your climb, cleared fighters and unlocked fighters start over. Coins and marbles stay.");
                ui.commands.entity(t).insert(Node { max_width: Val::Px(440.0), ..default() });
                let row = ui.row(card, 14.0);
                ui.button_danger(row, "Reset", "set.reset.yes");
                ui.button_quiet(row, "Cancel", "set.reset.no");
                continue;
            }
            ("set.reset.yes", UiValue::Pressed) | ("set.reset.no", UiValue::Pressed) => {
                if e.action == "set.reset.yes" {
                    tower.reset();
                }
                for o in &overlays {
                    ui.commands.entity(o).despawn();
                }
                continue;
            }
            _ => continue,
        }
        gs.changed();
    }
}
