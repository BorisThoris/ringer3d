//! Leaderboards (Roblox's global wins board, made Steam's): pick a board and Global, Friends or
//! Around me; the rows come back from `Platform::fetch_scores` as `PlatformMsg` answers. Offline
//! the null platform is the mock backend (it ranks what this player submitted).
//!
//! Also submits the Tower board (best floor), which the platform's award pipeline doesn't cover
//! yet; the board belongs in `catalog::BOARDS` (adoption note in the hand-back).

use bevy::prelude::*;
use ringer_steam::catalog::{BOARD_AURA, BOARD_CAPTURES, BOARD_COLLECTION, BOARD_RACE, BOARD_WINS, Board};
use ringer_steam::{BoardDisplay, BoardEntry, BoardScope, BoardSpec, PlatformEvent, RequestId};

use super::text;
use crate::platform::{PlatformMsg, PlatformRes};
use crate::screens::{Screen, ScreenAppExt};
use crate::ui::{UiEvent, UiKit, UiTheme, UiValue, ink, rgb};

pub const SCREEN: Screen = Screen::Ext("boards");

/// The Tower board: highest floor reached with any fighter (more is better, keep the best).
pub const BOARD_TOWER: Board = Board { api: "ringer_tower", title: "Tower (highest floor)", spec: BoardSpec::MOST, keep_best: true, details: &["best floor (1..8)", "fighters who cleared the Tower"] };

/// The boards the screen offers, in chip order.
pub const SHOWN: [Board; 6] = [BOARD_WINS, BOARD_AURA, BOARD_TOWER, BOARD_RACE, BOARD_CAPTURES, BOARD_COLLECTION];
pub const SCOPES: [(BoardScope, &str); 3] = [(BoardScope::Global, "Global"), (BoardScope::Friends, "Friends"), (BoardScope::AroundMe, "Around me")];

/// The rank range to ask for.
pub fn range(scope: BoardScope) -> (i32, i32) {
    match scope {
        BoardScope::Global => (1, 10),
        BoardScope::Friends => (1, 50),
        BoardScope::AroundMe => (-4, 5),
    }
}

/// A score as the board shows it.
pub fn score_text(b: &Board, score: i32) -> String {
    match b.spec.display {
        BoardDisplay::TimeMilliseconds => ringer_core::profile::race_time(score as f64 / 1000.0),
        BoardDisplay::TimeSeconds => ringer_core::profile::race_time(score as f64),
        BoardDisplay::Numeric if b.api == BOARD_AURA.api => format!("{} · {}", ringer_core::profile::short(score.max(0) as u64), ringer_core::flex::rank(score.max(0) as u64)),
        BoardDisplay::Numeric if b.api == BOARD_TOWER.api => format!("floor {score}"),
        BoardDisplay::Numeric => ringer_core::profile::short(score.max(0) as u64),
    }
}

#[derive(Resource, Default, Debug)]
pub struct BoardsView {
    pub board: usize,
    pub scope: usize,
    pub asked: Option<RequestId>,
    pub rows: Option<Result<Vec<BoardEntry>, String>>,
    dirty: bool,
}

#[derive(Component)]
struct BoardRows;

pub struct BoardsPlugin {
    pub shell: bool,
}

impl Plugin for BoardsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, submit_tower.in_set(super::HooksSet));
        if self.shell {
            app.init_resource::<BoardsView>()
                .add_screen("boards", build)
                .add_systems(OnEnter(SCREEN), |mut v: ResMut<BoardsView>| {
                    v.asked = None;
                    v.dirty = true;
                })
                .add_systems(Update, (react, fetch, answers, rows).chain().run_if(in_state(SCREEN)));
        }
    }
}

/// Upload the Tower best when it rises (keep-best, so a lower number never replaces it).
fn submit_tower(tower: Option<Res<crate::tower::TowerRecords>>, platform: Res<PlatformRes>, mut sent: Local<Option<(usize, usize)>>) {
    let Some(t) = tower else { return };
    let best = t.progress.best.values().copied().max().unwrap_or(0);
    let cleared = t.progress.cleared.len();
    let now = (best, cleared);
    if best == 0 || *sent == Some(now) {
        return;
    }
    // The first look only records what is saved; uploads follow a change.
    if sent.is_some() {
        let b = BOARD_TOWER;
        platform.get().submit_score(b.api, b.spec, best.min(8) as i32, b.keep_best, &[best.min(8) as i32, cleared as i32]);
        info!("ringer: tower board {best} ({cleared} cleared)");
    }
    *sent = Some(now);
}

fn build(mut ui: UiKit, v: Res<BoardsView>) {
    let body = ui.screen_root(SCREEN, "Leaderboards", true);
    let names: Vec<&str> = SHOWN.iter().map(|b| b.title).collect();
    ui.chips(body, &names, v.board, "boards.board");
    let scopes: Vec<&str> = SCOPES.iter().map(|s| s.1).collect();
    ui.chips(body, &scopes, v.scope, "boards.scope");
    let panel = ui.panel(body);
    ui.commands.entity(panel).insert((Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), width: Val::Px(760.0), min_height: Val::Px(420.0), padding: UiRect::new(Val::Px(30.0), Val::Px(34.0), Val::Px(20.0), Val::Px(24.0)), ..default() }, BoardRows));
}

fn react(mut ev: MessageReader<UiEvent>, mut v: ResMut<BoardsView>) {
    for e in ev.read() {
        match (e.action.as_str(), &e.value) {
            ("boards.board", UiValue::Choice(i)) => {
                v.board = (*i).min(SHOWN.len() - 1);
                v.dirty = true;
            }
            ("boards.scope", UiValue::Choice(i)) => {
                v.scope = (*i).min(SCOPES.len() - 1);
                v.dirty = true;
            }
            _ => {}
        }
    }
}

fn fetch(mut v: ResMut<BoardsView>, platform: Res<PlatformRes>) {
    if !v.dirty {
        return;
    }
    v.dirty = false;
    let b = SHOWN[v.board];
    let scope = SCOPES[v.scope].0;
    let (a, z) = range(scope);
    v.asked = Some(platform.get().fetch_scores(b.api, scope, a, z));
    v.rows = None;
}

fn answers(mut msgs: MessageReader<PlatformMsg>, mut v: ResMut<BoardsView>) {
    for m in msgs.read() {
        if let PlatformEvent::BoardEntries { request, result } = &m.0 {
            if Some(*request) == v.asked {
                v.rows = Some(result.clone());
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rows(mut commands: Commands, v: Res<BoardsView>, theme: Option<Res<UiTheme>>, platform: Res<PlatformRes>, panels: Query<(Entity, Option<&Children>), With<BoardRows>>, mut shown: Local<Option<(usize, usize, bool, usize)>>) {
    let Some(theme) = theme else { return };
    let Some((panel, kids)) = panels.iter().next() else { return };
    let key = (v.board, v.scope, v.rows.is_some(), v.rows.as_ref().and_then(|r| r.as_ref().ok()).map(|r| r.len()).unwrap_or(0));
    if *shown == Some(key) && kids.is_some_and(|k| !k.is_empty()) {
        return;
    }
    *shown = Some(key);
    if let Some(k) = kids {
        for c in k.iter() {
            commands.entity(c).despawn();
        }
    }
    let b = SHOWN[v.board];
    let me = platform.get().user().map(|u| u.id);
    let mut lines: Vec<Entity> = Vec::new();
    let head = commands.spawn(text(&theme, format!("{} · {}", b.title, SCOPES[v.scope].1), 26.0, true, ink())).id();
    lines.push(head);
    match &v.rows {
        None => lines.push(commands.spawn(text(&theme, "Asking Steam...", 20.0, false, ink().with_alpha(0.7))).id()),
        // Steam (and the offline mock) answer "no leaderboard" for a board nobody has posted to yet.
        Some(Err(e)) if e.contains("no leaderboard") => lines.push(commands.spawn(text(&theme, "No scores here yet. Play a match and yours goes up first.", 20.0, false, ink().with_alpha(0.7))).id()),
        Some(Err(e)) => lines.push(commands.spawn(text(&theme, format!("Couldn't load the board: {e}"), 20.0, false, rgb(0xb02a20))).id()),
        Some(Ok(r)) if r.is_empty() => lines.push(commands.spawn(text(&theme, "No scores here yet. Play a match and yours goes up first.", 20.0, false, ink().with_alpha(0.7))).id()),
        Some(Ok(r)) => {
            for e in r.iter().take(12) {
                let mine = Some(e.user) == me && e.user != 0;
                let row = commands.spawn((Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(18.0), padding: UiRect::axes(Val::Px(12.0), Val::Px(4.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..default() }, BackgroundColor(if mine { rgb(0xffd23f) } else { Color::NONE }))).id();
                let rank = commands.spawn((text(&theme, format!("#{}", e.rank), 22.0, true, ink()), Node { width: Val::Px(70.0), ..default() })).id();
                let name = commands.spawn((text(&theme, if e.name.is_empty() { "Player".to_string() } else { e.name.clone() }, 22.0, false, ink()), Node { width: Val::Px(400.0), ..default() })).id();
                let score = commands.spawn(text(&theme, score_text(&b, e.score), 22.0, true, ink())).id();
                commands.entity(row).add_children(&[rank, name, score]);
                lines.push(row);
            }
        }
    }
    commands.entity(panel).add_children(&lines);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ringer_steam::{NullPlatform, Platform};

    #[test]
    fn scores_print_per_board_and_the_mock_answers() {
        assert_eq!(score_text(&BOARD_RACE, 39_500), "0:39.50");
        assert_eq!(score_text(&BOARD_AURA, 2500), "2.5K · Main Character");
        assert_eq!(score_text(&BOARD_TOWER, 4), "floor 4");
        assert_eq!(score_text(&BOARD_WINS, 12), "12");
        assert_eq!(range(BoardScope::AroundMe), (-4, 5));
        // The null platform is the offline mock: submit, then every scope answers.
        let p = NullPlatform::default();
        p.submit_score(BOARD_TOWER.api, BOARD_TOWER.spec, 4, true, &[4, 0]);
        for (s, _) in SCOPES {
            let (a, z) = range(s);
            let id = p.fetch_scores(BOARD_TOWER.api, s, a, z);
            let got = p.poll().into_iter().find_map(|e| match e {
                PlatformEvent::BoardEntries { request, result } if request == id => Some(result),
                _ => None,
            });
            let rows = got.expect("answered").expect("the board exists once posted to");
            assert_eq!(rows.len(), 1, "{s:?}");
            assert_eq!((rows[0].rank, rows[0].score), (1, 4), "{s:?}");
        }
        // Every board shown has a distinct name.
        let mut n: Vec<&str> = SHOWN.iter().map(|b| b.api).collect();
        n.dedup();
        assert_eq!(n.len(), SHOWN.len());
    }
}
