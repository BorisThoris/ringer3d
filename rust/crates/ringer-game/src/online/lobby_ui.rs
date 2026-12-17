//! The online screen (TS online.tsx's wording): host a room or join with a code, then the room:
//! the code (relay) or Steam's invite dialog, the roster with who is ready, "Add a bot", "Start
//! match" / "I'm ready", Leave. During a match it shows the session's notices ("Resyncing",
//! "... left: a bot takes over") over the table, and after it: Rematch / Leave.
//!
//! Open it with [`open`] (or set [`OnlineScreen::open`]). The room code is typed through
//! `nav::request_text` (the keyboard, or the Deck on-screen keyboard).

use bevy::{
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform},
};
use ringer_steam::presence::Presence;

use super::{Backend, OnlineCmd, OnlinePhase, OnlineSettings, OnlineState};
use crate::collection::kit::{self, Kit, UiPointer, body, button, color, ink, title};
use crate::collection::nav::{self, Allow, TextEntry, request_text};
use crate::collection::thumb::Thumbs;
use crate::platform::{PlatformRes, PresenceState};

#[derive(Resource, Default, Debug)]
pub struct OnlineScreen {
    pub open: bool,
    /// The room code being typed.
    pub code: String,
    built: Option<String>,
}

pub fn open(screen: &mut OnlineScreen, presence: &mut PresenceState) {
    screen.open = true;
    presence.set(Presence::Browsing);
}

#[derive(Component, Clone, Debug, PartialEq)]
pub enum LobbyAct {
    Cmd(OnlineCmd),
    JoinTyped,
    /// Edit the room code (the keyboard, or the Deck's on-screen keyboard).
    EditCode,
    Close,
}

#[derive(Component)]
struct LobbyRoot;

pub struct LobbyUiPlugin;

impl Plugin for LobbyUiPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<kit::KitPlugin>() {
            app.add_plugins(kit::KitPlugin);
        }
        app.init_resource::<OnlineScreen>()
            .init_resource::<Thumbs>()
            .add_systems(Update, (taps, typing, rebuild).chain().after(super::online_post).after(nav::NavSet))
            .add_systems(Update, nav::mark_controls::<LobbyAct>);
    }
}

/// The room code is edited through nav::request_text (keyboard, or the Deck's on-screen one).
fn typing(mut screen: ResMut<OnlineScreen>, st: Res<OnlineState>, mut entry: ResMut<TextEntry>) {
    if let Some(t) = entry.text_of(CODE_FIELD) {
        let t = t.to_ascii_uppercase();
        if screen.code != t {
            screen.code = t;
        }
        if entry.active.as_ref().is_some_and(|r| r.done) || !screen.open || st.phase != OnlinePhase::Off {
            entry.active = None;
        }
    }
}

/// The room-code text field.
pub const CODE_FIELD: &str = "room-code";

fn taps(
    p: Option<Res<UiPointer>>,
    mut screen: ResMut<OnlineScreen>,
    mut presence: ResMut<PresenceState>,
    q: Query<(&LobbyAct, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    mut cmds: MessageWriter<OnlineCmd>,
    st: Res<OnlineState>,
    mut entry: ResMut<TextEntry>,
) {
    let Some(p) = p else { return };
    let Some(act) = q.iter().find(|(_, n, t, v)| kit::tapped(&p, n, t, v)).map(|(a, ..)| a.clone()) else { return };
    match act {
        LobbyAct::Cmd(c) => {
            if c == OnlineCmd::Host {
                presence.set(Presence::Lobby);
            }
            cmds.write(c);
        }
        LobbyAct::JoinTyped => {
            if screen.code.len() == 4 {
                presence.set(Presence::Lobby);
                cmds.write(OnlineCmd::Join(screen.code.clone()));
            }
        }
        LobbyAct::EditCode => request_text(&mut entry, CODE_FIELD, &screen.code, 4, Allow::Letters),
        LobbyAct::Close => {
            if st.phase != OnlinePhase::Off {
                cmds.write(OnlineCmd::Leave);
            }
            screen.open = false;
            presence.set(Presence::Menu);
        }
    }
}

fn spawn(c: &mut Commands, parent: Entity, b: impl Bundle) -> Entity {
    let e = c.spawn(b).id();
    c.entity(parent).add_child(e);
    e
}

#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    kit: Option<Res<Kit>>,
    mut screen: ResMut<OnlineScreen>,
    st: Res<OnlineState>,
    set: Res<OnlineSettings>,
    p: Res<PlatformRes>,
    time: Res<Time>,
    roots: Query<Entity, With<LobbyRoot>>,
    mut thumbs: ResMut<Thumbs>,
    mut images: ResMut<Assets<Image>>,
    entry: Res<TextEntry>,
) {
    let Some(kit) = kit else { return };
    let now = time.elapsed_secs_f64();
    let notices: Vec<&str> = st.notices.iter().filter(|(_, until)| *until > now).map(|(t, _)| t.as_str()).collect();
    let key = format!(
        "{}|{:?}|{:?}|{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}",
        screen.open,
        st.phase,
        st.roster.iter().map(|r| (&r.name, r.ready, r.is_bot, &r.tag)).collect::<Vec<_>>(),
        st.can_start,
        st.ready,
        st.code,
        st.reason,
        notices,
        st.rematch_votes,
        screen.code,
    ) + if entry.text_of(CODE_FIELD).is_some() { "|edit" } else { "" };
    if screen.built.as_deref() == Some(key.as_str()) {
        return;
    }
    screen.built = Some(key);
    for r in &roots {
        commands.entity(r).despawn();
    }
    let c = &mut commands;
    let playing = matches!(st.phase, OnlinePhase::Playing | OnlinePhase::Over);
    // Over the table during a match: notices, and Rematch / Leave after it.
    if playing {
        let root = c.spawn((LobbyRoot, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, GlobalZIndex(15))).id();
        // Who you are playing: their level and title, and their rarest marble in its tier's colour.
        for r in st.roster.iter().filter(|r| r.peer_id != st.my_id && !r.is_bot) {
            let Some(t) = r.tag.as_deref().and_then(ringer_core::profile::Tag::decode) else { continue };
            let pill = spawn(c, root, (Node { position_type: PositionType::Absolute, right: Val::Px(24.0), top: Val::Px(96.0), flex_direction: FlexDirection::Column, align_items: AlignItems::End, padding: UiRect::axes(Val::Px(20.0), Val::Px(10.0)), row_gap: Val::Px(2.0), ..default() }, kit::sliced(kit.dark.clone())));
            spawn(c, pill, title(&kit, 20.0, color(kit::CREAM), &r.name));
            spawn(c, pill, body(&kit, 18.0, color(kit::CREAM), &format!("{}Lv {} - {}", if t.supporter { "Supporter - " } else { "" }, t.level, t.title())));
            if let Some((name, tier)) = t.best_marble() {
                spawn(c, pill, body(&kit, 18.0, crate::hooks::tier_rgb(tier), &name));
            }
        }
        if !notices.is_empty() {
            let wrap = spawn(c, root, Node { position_type: PositionType::Absolute, top: Val::Px(118.0), width: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(6.0), ..default() });
            for n in &notices {
                let pill = spawn(c, wrap, (Node { padding: UiRect::axes(Val::Px(22.0), Val::Px(10.0)), ..default() }, kit::sliced(kit.dark.clone())));
                spawn(c, pill, title(&kit, 20.0, color(kit::CREAM), n));
            }
        }
        if st.phase == OnlinePhase::Over {
            let wrap = spawn(c, root, Node { position_type: PositionType::Absolute, bottom: Val::Px(28.0), width: Val::Percent(100.0), justify_content: JustifyContent::Center, column_gap: Val::Px(14.0), align_items: AlignItems::Center, ..default() });
            let humans = st.roster.iter().filter(|r| !r.is_bot).count().max(1);
            let votes = st.rematch_votes.len();
            let b = button(c, &kit, &kit.orange, &format!("Rematch ({votes}/{humans})"), 26.0, LobbyAct::Cmd(OnlineCmd::Rematch));
            c.entity(wrap).add_child(b);
            let b = button(c, &kit, &kit.grey, "Leave", 22.0, LobbyAct::Close);
            c.entity(wrap).add_child(b);
        }
        return;
    }
    if !screen.open {
        return;
    }
    let root = c
        .spawn((
            LobbyRoot,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            ImageNode { image: kit.backdrop.clone(), image_mode: bevy::ui::widget::NodeImageMode::Stretch, ..default() },
            GlobalZIndex(20),
        ))
        .id();
    let card = spawn(c, root, (Node { width: Val::Px(720.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), padding: UiRect::all(Val::Px(30.0)), ..default() }, kit::sliced(kit.panel.clone())));
    let head = spawn(c, card, Node { align_items: AlignItems::Center, column_gap: Val::Px(14.0), ..default() });
    spawn(c, head, title(&kit, 42.0, ink(), "Play online"));
    spawn(c, head, Node { flex_grow: 1.0, ..default() });
    let steam = super::backend(&set, &p) == Backend::Platform;
    spawn(c, head, body(&kit, 15.0, ink(), if steam { "Steam lobbies" } else { "Lobby server" }));
    match st.phase {
        OnlinePhase::Off => {
            spawn(c, card, body(&kit, 18.0, ink(), "Host one and share the code with a friend."));
            let r = spawn(c, card, Node { column_gap: Val::Px(12.0), align_items: AlignItems::Center, ..default() });
            let b = button(c, &kit, &kit.orange, "Host a room", 26.0, LobbyAct::Cmd(OnlineCmd::Host));
            c.entity(r).add_child(b);
            if !steam {
                spawn(c, card, title(&kit, 20.0, ink(), "Room code"));
                let r = spawn(c, card, Node { column_gap: Val::Px(12.0), align_items: AlignItems::Center, ..default() });
                let editing = entry.text_of(CODE_FIELD).is_some();
                let field = spawn(c, r, (Node { width: Val::Px(220.0), padding: UiRect::axes(Val::Px(22.0), Val::Px(12.0)), ..default() }, kit::sliced(if editing { kit.dark.clone() } else { kit.well.clone() }), LobbyAct::EditCode, crate::controls::TextField { mode: ringer_steam::input::KeyboardMode::SingleLine }));
                let shown = format!("{:_<4}", screen.code);
                spawn(c, field, title(&kit, 32.0, color(kit::CREAM), &shown));
                let img = if screen.code.len() == 4 { &kit.blue } else { &kit.grey };
                let b = button(c, &kit, img, "Join", 24.0, LobbyAct::JoinTyped);
                c.entity(r).add_child(b);
            } else {
                spawn(c, card, body(&kit, 16.0, ink(), "Friends join from your invite, or with \"Join game\" in Steam."));
            }
        }
        OnlinePhase::Connecting => {
            spawn(c, card, title(&kit, 26.0, ink(), "Connecting..."));
        }
        OnlinePhase::Closed => {
            spawn(c, card, title(&kit, 26.0, ink(), "The room is closed"));
            if let Some(r) = &st.reason {
                spawn(c, card, body(&kit, 18.0, ink(), r));
            }
        }
        OnlinePhase::Lobby => {
            let r = spawn(c, card, Node { align_items: AlignItems::Center, column_gap: Val::Px(14.0), ..default() });
            if let Some(code) = &st.code {
                spawn(c, r, body(&kit, 18.0, ink(), "Room code"));
                let chip = spawn(c, r, (Node { padding: UiRect::axes(Val::Px(18.0), Val::Px(8.0)), ..default() }, kit::sliced(kit.panel_hi.clone())));
                spawn(c, chip, title(&kit, 34.0, ink(), code));
            } else {
                spawn(c, r, body(&kit, 18.0, ink(), "Steam lobby"));
            }
            spawn(c, r, Node { flex_grow: 1.0, ..default() });
            let b = button(c, &kit, &kit.blue, "Invite", 20.0, LobbyAct::Cmd(OnlineCmd::Invite));
            c.entity(r).add_child(b);
            if st.roster.len() < 2 {
                spawn(c, card, body(&kit, 17.0, ink(), "Waiting for a player — share the code"));
            }
            spawn(c, card, title(&kit, 20.0, ink(), "Players"));
            for (i, e) in st.roster.iter().enumerate() {
                let rowe = spawn(c, card, (Node { align_items: AlignItems::Center, column_gap: Val::Px(14.0), padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)), ..default() }, kit::sliced(kit.panel.clone())));
                let th = thumbs.get(&e.marble, 96, &mut images);
                spawn(c, rowe, (Node { width: Val::Px(46.0), height: Val::Px(46.0), ..default() }, ImageNode::new(th)));
                let who = spawn(c, rowe, Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, ..default() });
                let me = e.peer_id == st.my_id;
                spawn(c, who, title(&kit, 22.0, ink(), &format!("{}{}", e.name, if me { " (you)" } else { "" })));
                let role = if e.is_host { "Host".to_string() } else if e.is_bot { format!("Bot · {}", e.bot_profile.as_deref().unwrap_or("casual")) } else { format!("Player {}", i + 1) };
                spawn(c, who, body(&kit, 14.0, ink(), &role));
                let pill = spawn(c, rowe, (Node { padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)), ..default() }, kit::sliced(if e.ready { kit.green.clone() } else { kit.grey.clone() })));
                spawn(c, pill, title(&kit, 16.0, ink(), if e.ready { "Ready" } else { "Not ready" }));
            }
            let r = spawn(c, card, Node { column_gap: Val::Px(12.0), align_items: AlignItems::Center, margin: UiRect::top(Val::Px(6.0)), ..default() });
            if st.is_host {
                if st.roster.len() < set.max_players {
                    let b = button(c, &kit, &kit.panel, "Add a bot", 20.0, LobbyAct::Cmd(OnlineCmd::AddBot));
                    c.entity(r).add_child(b);
                }
                let label = if st.roster.len() < 2 { "Waiting for players" } else if st.can_start { "Start match" } else { "Waiting for everyone to be ready" };
                let b = button(c, &kit, if st.can_start { &kit.orange } else { &kit.grey }, label, 24.0, LobbyAct::Cmd(OnlineCmd::Start));
                c.entity(r).add_child(b);
            } else {
                let b = button(c, &kit, if st.ready { &kit.grey } else { &kit.green }, if st.ready { "Not ready" } else { "I'm ready" }, 24.0, LobbyAct::Cmd(OnlineCmd::Ready(!st.ready)));
                c.entity(r).add_child(b);
            }
        }
        OnlinePhase::Playing | OnlinePhase::Over => {}
    }
    for n in &notices {
        spawn(c, card, body(&kit, 16.0, color(0x2a6fd6), n));
    }
    let r = spawn(c, card, Node { justify_content: JustifyContent::FlexEnd, ..default() });
    let b = button(c, &kit, &kit.grey, if st.phase == OnlinePhase::Off { "Back" } else { "Leave" }, 20.0, LobbyAct::Close);
    c.entity(r).add_child(b);
}

/// For the tour and tests: the tap target of an action, in logical px.
pub fn find_act(world: &mut World, want: &LobbyAct) -> Option<Vec2> {
    let mut q = world.query::<(&LobbyAct, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>();
    q.iter(world).find(|(a, _, _, v)| *a == want && v.get()).map(|(_, n, t, _)| kit::centre(n, t))
}
