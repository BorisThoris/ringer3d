//! Home (screens.tsx `menu`): the coloured "Ringer" title, the tagline, and the cards: Tower,
//! Quick match, then every card other modules registered, then Settings.

use std::collections::HashMap;

use bevy::prelude::*;
use ringer_core::{progression::TOWER_FLOOR_COINS, story::fighter};

use super::{Go, HomeEntries, HomeEntry, Screen};
use crate::art;
use crate::marble::Look;
use crate::ui::{UiEvent, UiKit, UiValue, rgb};

/// Script-drawn icons the screens share; marble icons are drawn on first use.
#[derive(Resource)]
pub struct Icons {
    pub trophy: Handle<Image>,
    pub crack: Handle<Image>,
    pub person: Handle<Image>,
    pub bot: Handle<Image>,
    marbles: HashMap<String, Handle<Image>>,
}

impl Icons {
    pub fn marble(&mut self, id: &str, images: &mut Assets<Image>) -> Handle<Image> {
        self.marbles.entry(id.to_string()).or_insert_with(|| images.add(art::icon_marble(Look::for_id(id).ui))).clone()
    }
}

fn make_icons(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(Icons {
        trophy: images.add(art::icon_trophy()),
        crack: images.add(art::icon_crack()),
        person: images.add(art::icon_person()),
        bot: images.add(art::icon_bot()),
        marbles: HashMap::new(),
    });
}

pub struct HomePlugin;

impl Plugin for HomePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, make_icons).add_systems(OnEnter(Screen::Home), build).add_systems(Update, react.run_if(in_state(Screen::Home)));
    }
}

/// The built-in cards (registered ones slot in by `order`).
fn builtin(run: Option<(&str, usize)>) -> Vec<(HomeEntry, String)> {
    let tower_sub = match run {
        Some((f, stage)) => format!("Continue as {}, stage {} of {}", fighter(f).name, stage + 1, TOWER_FLOOR_COINS.len()),
        None => "Eight rings. One Black Taw.".to_string(),
    };
    vec![
        (HomeEntry { id: "tower", title: "Tower", sub: "", icon: "obsidian", order: 0, target: Screen::TowerSelect }, tower_sub),
        (HomeEntry { id: "quick", title: "Quick match", sub: "", icon: "ember", order: 10, target: Screen::Play }, "You against a bot, any field".into()),
        (HomeEntry { id: "settings", title: "Settings", sub: "", icon: "jade", order: 100, target: Screen::Settings }, "Aim guide, graphics, sound".into()),
    ]
}

fn build(mut ui: UiKit, entries: Res<HomeEntries>, tower: Res<crate::tower::TowerRecords>, mut icons: ResMut<Icons>, mut images: ResMut<Assets<Image>>) {
    let root = ui
        .commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Row, align_items: AlignItems::Center, justify_content: JustifyContent::SpaceEvenly, padding: UiRect::all(Val::Px(30.0)), ..default() },
            BackgroundColor(crate::ui::ink().with_alpha(0.3)),
            DespawnOnExit(Screen::Home),
            crate::ui::ScreenRoot,
        ))
        .id();
    // Title: one colour per letter, as screens.tsx draws it.
    let left = ui.col(root, 6.0);
    if ui.logo(left, 1.0).is_some() {
        // The skin's pixel wordmark and the tagline in the pixel font.
        ui.node(left, Node { height: Val::Px(8.0), ..default() });
        ui.pixel_text(left, "KNUCKLE DOWN. KNOCK 'EM OUT.", 2.0, &[crate::ui::CREAM]);
        ui.pixel_text(left, "KEEP WHAT YOU WIN.", 2.0, &[crate::ui::SUN]);
    } else {
        let word = ui.row(left, 0.0);
        for (ch, col) in [("R", 0xff5a2a), ("i", 0xffd23f), ("n", 0x14c06c), ("g", 0x1a7cff), ("e", 0x8b5cff), ("r", 0x00d8ff)] {
            let t = ui.text(word, ch, 128.0, true, rgb(col));
            ui.commands.entity(t).insert(bevy::ui::widget::TextShadow { offset: Vec2::new(4.0, 7.0), color: crate::ui::ink() });
        }
        ui.title(left, "Knuckle down. Knock 'em out. Keep what you win.", 24.0);
    }
    let run = tower.progress.run.as_ref().map(|r| (r.fighter.as_str(), r.stage));
    let mut cards = builtin(run);
    for e in &entries.0 {
        cards.push((e.clone(), e.sub.to_string()));
    }
    cards.sort_by_key(|(e, _)| e.order);
    let list = ui.col(root, 12.0);
    // Seven cards are taller than a 720 px window: the list scrolls (focus scrolls it to the
    // focused card) instead of running off the top and bottom edges.
    ui.commands.entity(list).insert((
        Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), width: Val::Px(470.0), max_height: Val::Percent(100.0), overflow: Overflow::scroll_y(), ..default() },
        ScrollPosition::default(),
    ));
    for (i, (e, sub)) in cards.into_iter().enumerate() {
        let icon = icons.marble(e.icon, &mut images);
        // Each card's marble takes the next letter colour of the wordmark.
        ui.card_marble(list, crate::ui::HUES[i % crate::ui::HUES.len()], icon, e.title, &sub, &format!("home:{}", e.id));
    }
}

fn react(mut ev: MessageReader<UiEvent>, entries: Res<HomeEntries>, tower: Res<crate::tower::TowerRecords>, mut go: MessageWriter<Go>) {
    for e in ev.read() {
        if e.value != UiValue::Pressed {
            continue;
        }
        let Some(id) = e.action.strip_prefix("home:") else { continue };
        let target = match id {
            // A saved climb goes straight back to the ladder (App.tsx continueStory).
            "tower" if tower.progress.run.is_some() => Screen::Tower,
            "tower" => Screen::TowerSelect,
            "quick" => Screen::Play,
            "settings" => Screen::Settings,
            other => match entries.0.iter().find(|x| x.id == other) {
                Some(x) => x.target,
                None => continue,
            },
        };
        go.write(Go::push(target));
    }
}
