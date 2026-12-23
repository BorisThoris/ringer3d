//! The match screen's own UI over the HUD: a Pause button, the pause menu (Hud.tsx: "Paused",
//! "Resume", "Quit to menu"; Esc / gamepad east toggles it) and, for a quick match, the result
//! card (App.tsx: "You win" / "{bot} wins" / "Draw", "Rematch", "Menu"). The Tower draws its
//! own result card (tower.rs).

use bevy::prelude::*;
use ringer_core::Phase;

use super::{Go, MatchKind, Screen};
use crate::session::{BOT, HUMAN, Restart, Session};
use crate::ui::{NavBack, OverlayRoot, UiEvent, UiKit, UiValue};

#[derive(Component)]
pub struct PauseMenu;
/// The corner Pause button's row (hidden in photo mode).
#[derive(Component)]
pub struct PauseButton;
#[derive(Component)]
pub struct ResultCard(pub u32);

pub struct TablePlugin;

impl Plugin for TablePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Screen::Match), build).add_systems(Update, (pause, quick_result, react).run_if(in_state(Screen::Match)));
    }
}

fn build(mut ui: UiKit) {
    let root = ui.commands.spawn((Node { position_type: PositionType::Absolute, left: Val::Px(18.0), bottom: Val::Px(18.0), ..default() }, PauseButton, DespawnOnExit(Screen::Match))).id();
    ui.button_quiet(root, "Pause", "match.pause");
}

/// "Map code B7K2Q": what a friend types in Quick match to play this very map (offline maps only).
fn code_line(ui: &mut UiKit, card: Entity, s: &Session) {
    if let Some(code) = s.map.spec.code() {
        ui.label(card, &format!("Map code  {code}"));
    }
}

pub fn open_pause(ui: &mut UiKit, online: bool, s: &Session) {
    let card = ui.overlay(Screen::Match);
    ui.commands.entity(card).insert(PauseMenu);
    ui.heading(card, "Paused");
    ui.button(card, "Resume", "pause.resume");
    // Offline only: an online match cannot hold still for a photo.
    if !online {
        ui.button_quiet(card, "Photo mode", "pause.photo");
        code_line(ui, card, s);
    }
    ui.button_danger(card, "Quit to menu", "pause.quit");
}

fn close(ui: &mut UiKit, overlays: &Query<(Entity, &Children), With<OverlayRoot>>, which: &Query<(), With<PauseMenu>>) {
    for (o, kids) in overlays {
        if kids.iter().any(|k| which.contains(k)) {
            ui.commands.entity(o).despawn();
        }
    }
}

/// Back (keyboard Esc in menus, pad B) toggles the pause menu; the controls layer's
/// `PauseRequest` (Esc / Start in play, focus lost, Steam overlay) opens it.
fn pause(
    mut back: MessageReader<NavBack>,
    req: Option<MessageReader<crate::controls::PauseRequest>>,
    mut ui: UiKit,
    s: Res<Session>,
    overlays: Query<(Entity, &Children), With<OverlayRoot>>,
    menus: Query<(), With<PauseMenu>>,
    photo: Query<(), With<crate::photo::PhotoOverlay>>,
    ctx: Option<Res<crate::platform::PlayContext>>,
) {
    let toggle = back.read().count() > 0;
    let open = req.map(|mut r| r.read().count() > 0).unwrap_or(false);
    // Photo mode answers its own Back / Pause (it returns to this menu).
    if !(toggle || open) || s.m.phase == Phase::GameOver || !photo.is_empty() {
        return;
    }
    if menus.is_empty() {
        open_pause(&mut ui, ctx.as_ref().is_some_and(|c| c.online), &s);
    } else if toggle && !open {
        close(&mut ui, &overlays, &menus);
    }
}

#[allow(clippy::too_many_arguments)]
fn react(
    mut ev: MessageReader<UiEvent>,
    mut ui: UiKit,
    s: Res<Session>,
    overlays: Query<(Entity, &Children), With<OverlayRoot>>,
    menus: Query<(), With<PauseMenu>>,
    mut go: MessageWriter<Go>,
    mut restart: MessageWriter<Restart>,
    ctx: Option<Res<crate::platform::PlayContext>>,
    online: Option<ResMut<Messages<crate::online::OnlineCmd>>>,
    mut photo_cam: ResMut<crate::photo::PhotoCam>,
    rig: Res<crate::view::CamRig>,
    cams: Query<&Transform, With<crate::view::MainCam>>,
) {
    let mut online = online;
    for e in ev.read() {
        if e.value != UiValue::Pressed {
            continue;
        }
        match e.action.as_str() {
            "match.pause" => {
                if menus.is_empty() {
                    open_pause(&mut ui, ctx.as_ref().is_some_and(|c| c.online), &s);
                }
            }
            "pause.resume" => close(&mut ui, &overlays, &menus),
            "pause.photo" => {
                close(&mut ui, &overlays, &menus);
                crate::photo::enter(&mut ui, &mut photo_cam, &rig, &cams);
            }
            "pause.quit" | "result.menu" => {
                go.write(Go::home());
            }
            // Online, a rematch is a vote: the host starts it when everyone agrees.
            "result.rematch" => match (ctx.as_ref().is_some_and(|c| c.online), online.as_mut()) {
                (true, Some(cmds)) => {
                    cmds.write(crate::online::OnlineCmd::Rematch);
                }
                _ => {
                    restart.write(Restart);
                }
            },
            _ => {}
        }
    }
}

/// The quick match's result card, a beat after the last marble (App.tsx results).
#[allow(clippy::too_many_arguments)]
fn quick_result(
    mut ui: UiKit,
    s: Res<Session>,
    kind: Res<MatchKind>,
    time: Res<Time>,
    mut over_at: Local<Option<(u32, f64)>>,
    cards: Query<(Entity, &ResultCard)>,
    parents: Query<&ChildOf>,
    mut icons: ResMut<super::home::Icons>,
    ctx: Option<Res<crate::platform::PlayContext>>,
) {
    // A new match (rematch) clears the old card.
    for (e, c) in &cards {
        if c.0 != s.generation {
            if let Ok(p) = parents.get(e) {
                ui.commands.entity(p.parent()).despawn();
            }
        }
    }
    if *kind != MatchKind::Quick || s.m.phase != Phase::GameOver {
        return;
    }
    let now = time.elapsed_secs_f64();
    match *over_at {
        Some((g, _)) if g == s.generation => {}
        _ => *over_at = Some((s.generation, now)),
    }
    let (g, at) = over_at.unwrap();
    if now - at < 1.6 || cards.iter().any(|(_, c)| c.0 == g) {
        return;
    }
    let m = &s.m;
    let names: Vec<String> = m.config.players.iter().map(|p| p.name.clone()).collect();
    let won = m.winners == vec![HUMAN];
    let title = if m.winners.len() > 1 {
        "Draw".to_string()
    } else if s.setup.hotseat {
        format!("{} wins", names[m.winners.first().copied().unwrap_or(HUMAN)])
    } else if won {
        "You win".to_string()
    } else {
        format!("{} wins", names[BOT])
    };
    let card = ui.overlay(Screen::Match);
    ui.commands.entity(card).insert(ResultCard(g));
    let icon = if won { icons.trophy.clone() } else { icons.crack.clone() };
    let _ = &mut icons;
    ui.image(card, icon, 104.0);
    ui.text(card, &title, 60.0, true, crate::ui::ink());
    ui.label(card, &format!("{}  {} : {}  {}", names[HUMAN], m.scores[HUMAN], m.scores[BOT], names[BOT]));
    if !ctx.is_some_and(|c| c.online) {
        code_line(&mut ui, card, &s);
    }
    let row = ui.row(card, 14.0);
    ui.button(row, "Rematch", "result.rematch");
    ui.button_quiet(row, "Menu", "result.menu");
}
