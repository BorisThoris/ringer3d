//! The profile card (Roblox's nameplate, made a screen): name, level and XP bar, title, aura and
//! rank, your rarest marble in its rarity's colour, the numbers, the Tower and Marble Mountain
//! bests, and the supporter crown. Your equipped marble floats beside it. Buttons: Leaderboards,
//! and the Supporter Pack (Steam store overlay once the DLC exists).

use bevy::prelude::*;
use ringer_core::premium::{SUPPORTER_DLC_APP_ID, SUPPORTER_PERKS};
use ringer_core::profile::{race_time, short};

use super::home::{spawn_pet, xp_bar};
use super::toast::Toasts;
use super::{ProfileNow, text, tier_rgb, title_text};
use crate::marble::{MarbleKit, MarbleMaterial};
use crate::platform::PlatformRes;
use crate::screens::{Go, Screen, ScreenAppExt};
use crate::ui::{UiEvent, UiKit, UiValue, ink, rgb, sliced};
use crate::view::{MainCam, SceneAssets, ViewOptions};

pub const SCREEN: Screen = Screen::Ext("profile");

pub struct ProfilePlugin;

impl Plugin for ProfilePlugin {
    fn build(&self, app: &mut App) {
        app.add_screen("profile", build).add_systems(Update, react.run_if(in_state(SCREEN)));
    }
}

/// The card's lines of numbers (tests read them).
pub fn numbers(c: &ringer_core::profile::Card) -> Vec<(String, String)> {
    let mut v = vec![
        ("Matches".to_string(), format!("{} played, {} won", short(c.played), short(c.won))),
        ("Marbles knocked out".to_string(), short(c.captured)),
        ("Best win streak".to_string(), c.best_streak.to_string()),
        ("Tower".to_string(), if c.tower_best == 0 { "Not climbed yet".into() } else { format!("Best floor {} of 8, cleared with {} fighter{}", c.tower_best.min(8), c.towers_cleared, if c.towers_cleared == 1 { "" } else { "s" }) }),
        ("Marble Mountain".to_string(), c.race_best.map(race_time).unwrap_or_else(|| "No run yet".into())),
        ("Coins".to_string(), short(c.coins)),
    ];
    if c.supporter {
        v.push(("Supporter".to_string(), "Thank you!".into()));
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn build(
    mut ui: UiKit,
    profile: Res<ProfileNow>,
    mut images: ResMut<Assets<Image>>,
    cams: Query<Entity, With<MainCam>>,
    assets: Option<Res<SceneAssets>>,
    kit: Option<Res<MarbleKit>>,
    opts: Option<Res<ViewOptions>>,
    mut marble_mats: ResMut<Assets<MarbleMaterial>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
) {
    let c = profile.card.clone();
    let body = ui.screen_root(SCREEN, "Profile", true);
    let row = ui.row(body, 28.0);
    ui.commands.entity(row).insert(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(28.0), align_items: AlignItems::FlexStart, ..default() });
    let card = ui.panel(row);
    if c.supporter {
        let gold = ui.theme.chip_on.clone();
        ui.commands.entity(card).insert(sliced(gold));
    }
    ui.commands.entity(card).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), width: Val::Px(560.0), padding: UiRect::new(Val::Px(30.0), Val::Px(34.0), Val::Px(22.0), Val::Px(26.0)), ..default() });
    // No crown glyph in either UI font: the gold card marks a supporter. A name in a script the
    // title font lacks (Cyrillic, Greek) draws in the label font (crate::font_cover).
    ui.text(card, &c.name, 40.0, crate::font_cover::face(&c.name) == crate::font_cover::Face::Title, ink());
    ui.text(card, &format!("Level {} · {}", c.level.level, c.title), 26.0, true, rgb(0x5a3cc8));
    let theme: crate::ui::UiTheme = (*ui.theme).clone();
    let bar = xp_bar(&mut ui.commands, &theme, c.xp_fraction(), &format!("{} / {} XP to level {}", c.level.into, c.level.need, c.level.level + 1), 490.0);
    ui.commands.entity(card).add_child(bar);
    ui.text(card, &format!("{} aura · {}", short(c.aura), c.rank), 24.0, true, rgb(if c.aura >= 2000 { 0xc88a00 } else { 0x7a4ad0 }));
    match &c.rarest {
        Some((id, name, tier)) => {
            let r = ui.row(card, 12.0);
            let look = ringer_core::premium::look_for(Some(id));
            let img = images.add(crate::collection::thumb::marble_image(&look, 96));
            ui.image(r, img, 56.0);
            let col = ui.col(r, 0.0);
            ui.text(col, "Rarest marble", 18.0, false, ink().with_alpha(0.75));
            ui.text(col, &format!("{name} · {}", tier.as_str()), 24.0, true, tier_rgb(*tier));
        }
        None => {
            ui.text(card, "Rarest marble: open a Marble Bag to start a collection", 18.0, false, ink().with_alpha(0.75));
        }
    }
    for (k, v) in numbers(&c) {
        let r = ui.row(card, 10.0);
        ui.commands.entity(r).insert(Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, width: Val::Percent(100.0), ..default() });
        ui.text(r, &k, 19.0, false, ink().with_alpha(0.8));
        ui.text(r, &v, 19.0, true, ink());
    }
    // Right: room for the floating marble, then the buttons.
    let side = ui.col(row, 14.0);
    ui.commands.entity(side).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), padding: UiRect::top(Val::Px(250.0)), width: Val::Px(340.0), align_items: AlignItems::Stretch, ..default() });
    let eq = ui.commands.spawn(title_text(&theme, format!("Playing with {}", ringer_core::premium::look_for(Some(&profile.equipped)).name), 22.0)).id();
    ui.commands.entity(side).add_child(eq);
    ui.button(side, "Leaderboards", "hooks.boards");
    ui.button_quiet(side, if c.supporter { "Supporter Pack: thanks!" } else { "Supporter Pack" }, "hooks.supporter");
    let perks = ui.commands.spawn(text(&theme, SUPPORTER_PERKS.iter().map(|p| p.name).collect::<Vec<_>>().join(" · "), 18.0, false, rgb(crate::ui::CREAM))).id();
    ui.commands.entity(side).add_child(perks);
    if let (Some(cam), Some(assets), Some(kit)) = (cams.iter().next(), assets, kit) {
        spawn_pet(&mut ui.commands, cam, &profile.equipped, Vec3::new(1.55, 0.6, -4.6), 0.42, &assets, &kit, opts.map(|o| o.ink).unwrap_or(true), &mut marble_mats, &mut std_mats, SCREEN);
    }
}

fn react(mut ev: MessageReader<UiEvent>, mut go: MessageWriter<Go>, platform: Res<PlatformRes>, mut toasts: Option<ResMut<Toasts>>) {
    for e in ev.read() {
        if e.value != UiValue::Pressed {
            continue;
        }
        match e.action.as_str() {
            "hooks.boards" => {
                go.write(Go::push(super::boards::SCREEN));
            }
            "hooks.supporter" => {
                if SUPPORTER_DLC_APP_ID != 0 {
                    platform.get().overlay_store(SUPPORTER_DLC_APP_ID);
                } else if let Some(t) = toasts.as_mut() {
                    t.push("The Supporter Pack isn't on the store yet. Thank you for asking!", 0xffc83c);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        let w = ringer_core::economy::fresh_wallet();
        let stats = ringer_core::save::Stats { played: 12, won: 7, captured: 1234, streak: Some(2), best_streak: Some(4) };
        let c = ringer_core::profile::Card::new("Vee", &stats, &w, 3, 1, Some(41.5), false);
        let n = numbers(&c);
        assert_eq!(n[0].1, "12 played, 7 won");
        assert_eq!(n[1].1, "1.2K");
        assert!(n[3].1.contains("floor 3 of 8") && n[3].1.ends_with("1 fighter"));
        assert_eq!(n[4].1, "0:41.50");
        assert!(!n.iter().any(|(k, _)| k == "Supporter"));
    }
}
