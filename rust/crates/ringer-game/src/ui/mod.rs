//! The script-drawn UI kit every screen is built from: screens, panels, buttons, big menu
//! cards, chips (tabs and choices), toggles, sliders and labels, in the HUD's art (art.rs
//! 9-slice panels, Bricolage Grotesque / Manrope). One input road for all of them: mouse, touch,
//! keyboard and gamepad, read from the engine's input messages (so injected input in tests and
//! the screenshot tour works offscreen, with no window).
//!
//! Using it from a screen's build system:
//! ```ignore
//! fn build(mut ui: UiKit) {
//!     let body = ui.screen(Screen::Ext("race"), "Marble Mountain");
//!     ui.button(body, "Start", "race.start");
//!     ui.slider(body, "Laps", 3.0, 1.0, 9.0, 1.0, "race.laps");
//! }
//! fn react(mut ev: MessageReader<UiEvent>) {
//!     for e in ev.read() { if e.action == "race.start" { /* ... */ } }
//! }
//! ```
//! Every widget sends a [`UiEvent`] (its action string and value) when used. Focus moves with
//! the arrow keys / WASD / d-pad / left stick to the nearest widget in that direction; Enter,
//! Space or the gamepad's south button presses; left/right change a focused slider or chip
//! row; Esc or the east button sends [`NavBack`]. An [`overlay`](UiKit::overlay) (pause menu,
//! result card, dialog) is modal: only its widgets take focus and pointer.

use bevy::{
    ecs::system::SystemParam,
    input::{
        ButtonState,
        gamepad::{Gamepad, GamepadButton},
        keyboard::{KeyCode, KeyboardInput},
        mouse::{MouseButton, MouseButtonInput},
        touch::{TouchInput, TouchPhase},
    },
    prelude::*,
    sprite::{BorderRect, SliceScaleMode, TextureSlicer},
    text::{FontSize, FontSource, FontWeight},
    ui::{
        ComputedNode, UiGlobalTransform, VisualBox,
        widget::{NodeImageMode, TextShadow},
    },
    window::CursorMoved,
};

use crate::art::{self, INK};
use crate::hud::HudFonts;

/// No text smaller than this (readable on a Steam Deck at 1280x800).
pub const MIN_TEXT: f32 = 18.0;
pub const CREAM: u32 = 0xfff4df;
pub const SUN: u32 = 0xffd23f;
pub const ORANGE: u32 = 0xff7a2a;

pub fn rgb(h: u32) -> Color {
    Color::srgb_u8((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

/// Fonts and the script-drawn 9-slice art, made once at start-up.
#[derive(Resource, Clone)]
pub struct UiTheme {
    pub fonts: HudFonts,
    pub panel: Handle<Image>,
    pub panel_dark: Handle<Image>,
    pub button: Handle<Image>,
    pub button_quiet: Handle<Image>,
    pub button_danger: Handle<Image>,
    pub chip: Handle<Image>,
    pub chip_on: Handle<Image>,
    pub well: Handle<Image>,
    pub fill: Handle<Image>,
}

/// What a widget is and its current value.
#[derive(Clone, Debug, PartialEq)]
pub enum WidgetKind {
    Button,
    Toggle(bool),
    Slider { value: f64, min: f64, max: f64, step: f64 },
    /// One chip of a row: `idx` of the row's options; the row's widget id is `group`.
    Chip { group: Entity, idx: usize },
}

#[derive(Component, Clone, Debug)]
pub struct Widget {
    pub kind: WidgetKind,
    pub action: String,
}

/// A chip row's selection (on the row entity).
#[derive(Component, Clone, Debug)]
pub struct ChipRow {
    pub selected: usize,
    pub action: String,
}

/// Sent when a widget is used.
#[derive(Message, Clone, Debug)]
pub struct UiEvent {
    pub action: String,
    pub value: UiValue,
    pub entity: Entity,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiValue {
    Pressed,
    Toggle(bool),
    Slider(f64),
    Choice(usize),
}

/// Esc / gamepad east / a screen's back button.
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct NavBack;

/// A modal layer (overlay root): widgets inside one only take input while it is the top one.
#[derive(Component, Clone, Copy, Debug)]
pub struct Layer(pub u8);

/// Text that shows a widget's value (slider %, toggle On/Off).
#[derive(Component)]
pub struct ValueText(pub Entity);
#[derive(Component)]
struct SliderFill(Entity);

/// Who has focus, and whether the pointer is busy with the UI (input.rs leaves it alone then).
#[derive(Resource, Default)]
pub struct UiFocus {
    pub focused: Option<Entity>,
    pressed: Option<Entity>,
    cursor: Vec2,
    touch: Option<u64>,
    dragging: Option<Entity>,
    stick_ready: bool,
    /// A press landed on a widget, or a modal layer is up: the game must not aim with it.
    pub block_game: bool,
    /// Set by screens while a modal layer is open (pause menu, result card).
    pub modal: bool,
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct UiSet;

pub struct UiKitPlugin;

impl Plugin for UiKitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiFocus>()
            .add_message::<UiEvent>()
            .add_message::<NavBack>()
            .add_systems(PreStartup, make_theme)
            .add_systems(Update, (ui_pointer, ui_keys, ui_visuals).chain().in_set(UiSet));
    }
}

fn make_theme(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut fonts: ResMut<Assets<Font>>) {
    let t = UiTheme {
        fonts: crate::hud::font(&mut fonts),
        panel: images.add(art::panel(CREAM)),
        panel_dark: images.add(art::panel(0x2a2236)),
        button: images.add(art::panel(ORANGE)),
        button_quiet: images.add(art::panel(0x8b5cff)),
        button_danger: images.add(art::panel(0xe0453a)),
        chip: images.add(art::panel(0xe9dcc4)),
        chip_on: images.add(art::panel(SUN)),
        well: images.add(art::well()),
        fill: images.add(art::meter_fill()),
    };
    commands.insert_resource(t);
}

pub fn sliced(image: Handle<Image>) -> ImageNode {
    ImageNode {
        image,
        image_mode: NodeImageMode::Sliced(TextureSlicer {
            border: BorderRect::all(art::SLICE),
            center_scale_mode: SliceScaleMode::Stretch,
            sides_scale_mode: SliceScaleMode::Stretch,
            max_corner_scale: 1.0,
        }),
        visual_box: VisualBox::BorderBox,
        ..default()
    }
}

pub fn ink() -> Color {
    rgb(INK)
}

/// Spawns widgets. A `SystemParam`, so any system can take `mut ui: UiKit`.
#[derive(SystemParam)]
pub struct UiKit<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub theme: Res<'w, UiTheme>,
}

impl UiKit<'_, '_> {
    pub fn text(&mut self, parent: Entity, s: &str, size: f32, title: bool, color: Color) -> Entity {
        let font = if title { self.theme.fonts.title.clone() } else { self.theme.fonts.body.clone() };
        let e = self
            .commands
            .spawn((
                Text::new(s),
                TextFont { font: FontSource::Handle(font), font_size: FontSize::Px(size.max(MIN_TEXT)), weight: FontWeight(if title { 800 } else { 600 }), ..default() },
                TextColor(color),
            ))
            .id();
        self.commands.entity(parent).add_child(e);
        e
    }
    pub fn label(&mut self, parent: Entity, s: &str) -> Entity {
        self.text(parent, s, 20.0, false, ink())
    }
    pub fn heading(&mut self, parent: Entity, s: &str) -> Entity {
        self.text(parent, s, 30.0, true, ink())
    }
    /// Title type in cream with the ink drop shadow (on the field or a dark panel).
    pub fn title(&mut self, parent: Entity, s: &str, size: f32) -> Entity {
        let e = self.text(parent, s, size, true, rgb(CREAM));
        self.commands.entity(e).insert(TextShadow { offset: Vec2::new(2.0, 4.0), color: ink() });
        e
    }

    pub fn node(&mut self, parent: Entity, node: Node) -> Entity {
        let e = self.commands.spawn(node).id();
        self.commands.entity(parent).add_child(e);
        e
    }
    pub fn row(&mut self, parent: Entity, gap: f32) -> Entity {
        self.node(parent, Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(gap), row_gap: Val::Px(gap), align_items: AlignItems::Center, flex_wrap: FlexWrap::Wrap, ..default() })
    }
    pub fn col(&mut self, parent: Entity, gap: f32) -> Entity {
        self.node(parent, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(gap), align_items: AlignItems::Stretch, ..default() })
    }

    /// A cream card.
    pub fn panel(&mut self, parent: Entity) -> Entity {
        let e = self
            .commands
            .spawn((
                Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), padding: UiRect::new(Val::Px(30.0), Val::Px(34.0), Val::Px(22.0), Val::Px(28.0)), ..default() },
                sliced(self.theme.panel.clone()),
            ))
            .id();
        self.commands.entity(parent).add_child(e);
        e
    }

    pub fn image(&mut self, parent: Entity, image: Handle<Image>, size: f32) -> Entity {
        let e = self.commands.spawn((Node { width: Val::Px(size), height: Val::Px(size), flex_shrink: 0.0, ..default() }, ImageNode::new(image))).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    fn widget(&mut self, parent: Entity, art: Handle<Image>, node: Node, w: Widget) -> Entity {
        let e = self.commands.spawn((node, sliced(art), w, Outline::new(Val::Px(4.0), Val::Px(3.0), Color::NONE))).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    /// An orange button with a title-type label.
    pub fn button(&mut self, parent: Entity, label: &str, action: &str) -> Entity {
        let art = self.theme.button.clone();
        self.button_with(parent, label, action, art)
    }
    pub fn button_quiet(&mut self, parent: Entity, label: &str, action: &str) -> Entity {
        let art = self.theme.button_quiet.clone();
        self.button_with(parent, label, action, art)
    }
    pub fn button_danger(&mut self, parent: Entity, label: &str, action: &str) -> Entity {
        let art = self.theme.button_danger.clone();
        self.button_with(parent, label, action, art)
    }
    fn button_with(&mut self, parent: Entity, label: &str, action: &str, art: Handle<Image>) -> Entity {
        let node = Node { padding: UiRect::axes(Val::Px(34.0), Val::Px(14.0)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() };
        let b = self.widget(parent, art, node, Widget { kind: WidgetKind::Button, action: action.into() });
        self.title(b, label, 28.0);
        b
    }

    /// A big menu card: icon, title, sub-line (the home screen's cards, list rows).
    pub fn card(&mut self, parent: Entity, icon: Option<Handle<Image>>, title: &str, sub: &str, action: &str) -> Entity {
        let node = Node { padding: UiRect::new(Val::Px(22.0), Val::Px(28.0), Val::Px(14.0), Val::Px(18.0)), column_gap: Val::Px(16.0), align_items: AlignItems::Center, ..default() };
        let art = self.theme.panel.clone();
        let c = self.widget(parent, art, node, Widget { kind: WidgetKind::Button, action: action.into() });
        if let Some(i) = icon {
            self.image(c, i, 58.0);
        }
        let col = self.col(c, 2.0);
        self.text(col, title, 30.0, true, ink());
        if !sub.is_empty() {
            self.text(col, sub, 18.0, false, ink().with_alpha(0.8));
        }
        c
    }

    /// A row of chips (tabs, or one-of-n choices); sends `Choice(i)` with the row's action.
    pub fn chips(&mut self, parent: Entity, options: &[&str], selected: usize, action: &str) -> Entity {
        let row = self.row(parent, 8.0);
        self.commands.entity(row).insert(ChipRow { selected, action: action.into() });
        for (i, o) in options.iter().enumerate() {
            let art = if i == selected { self.theme.chip_on.clone() } else { self.theme.chip.clone() };
            let node = Node { padding: UiRect::axes(Val::Px(18.0), Val::Px(9.0)), ..default() };
            let c = self.widget(row, art, node, Widget { kind: WidgetKind::Chip { group: row, idx: i }, action: action.into() });
            self.text(c, o, 19.0, true, ink());
        }
        row
    }

    /// "Label ........ [ On ]": a toggle.
    pub fn toggle(&mut self, parent: Entity, label: &str, on: bool, action: &str) -> Entity {
        let row = self.setting_row(parent, label);
        let art = if on { self.theme.chip_on.clone() } else { self.theme.chip.clone() };
        let node = Node { padding: UiRect::axes(Val::Px(18.0), Val::Px(9.0)), min_width: Val::Px(88.0), justify_content: JustifyContent::Center, ..default() };
        let t = self.widget(row, art, node, Widget { kind: WidgetKind::Toggle(on), action: action.into() });
        let v = self.text(t, if on { "On" } else { "Off" }, 19.0, true, ink());
        self.commands.entity(v).insert(ValueText(t));
        t
    }

    /// "Label ...... [=====      ] 80%": a slider.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, parent: Entity, label: &str, value: f64, min: f64, max: f64, step: f64, action: &str) -> Entity {
        let row = self.setting_row(parent, label);
        let node = Node { width: Val::Px(260.0), height: Val::Px(34.0), padding: UiRect::all(Val::Px(9.0)), ..default() };
        let well = self.theme.well.clone();
        let s = self.widget(row, well, node, Widget { kind: WidgetKind::Slider { value, min, max, step }, action: action.into() });
        let k = ((value - min) / (max - min)).clamp(0.0, 1.0);
        let fill = self.commands.spawn((Node { width: Val::Percent((k * 100.0) as f32), height: Val::Percent(100.0), ..default() }, ImageNode { image: self.theme.fill.clone(), image_mode: NodeImageMode::Stretch, ..default() }, SliderFill(s))).id();
        self.commands.entity(s).add_child(fill);
        let v = self.text(row, &slider_text(value, min, max), 19.0, true, ink());
        self.commands.entity(v).insert((ValueText(s), Node { min_width: Val::Px(64.0), ..default() }));
        s
    }

    /// A labelled row of chips.
    pub fn choice(&mut self, parent: Entity, label: &str, options: &[&str], selected: usize, action: &str) -> Entity {
        let row = self.setting_row(parent, label);
        self.chips(row, options, selected, action)
    }

    fn setting_row(&mut self, parent: Entity, label: &str) -> Entity {
        let row = self.node(parent, Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(16.0), align_items: AlignItems::Center, justify_content: JustifyContent::SpaceBetween, ..default() });
        let l = self.label(row, label);
        self.commands.entity(l).insert(Node { min_width: Val::Px(190.0), ..default() });
        row
    }

    /// A full-screen screen root (despawned when `state` is left), with a title bar and, if
    /// `back`, a back button. Returns the content column.
    pub fn screen_root<S: States + Clone>(&mut self, state: S, title: &str, back: bool) -> Entity {
        let root = self
            .commands
            .spawn((
                Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, padding: UiRect::all(Val::Px(22.0)), row_gap: Val::Px(14.0), ..default() },
                BackgroundColor(ink().with_alpha(0.35)),
                DespawnOnExit(state),
                ScreenRoot,
            ))
            .id();
        let bar = self.node(root, Node { width: Val::Percent(100.0), flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(18.0), ..default() });
        if back {
            let art = self.theme.panel.clone();
            let node = Node { padding: UiRect::axes(Val::Px(20.0), Val::Px(10.0)), ..default() };
            let b = self.widget(bar, art, node, Widget { kind: WidgetKind::Button, action: "nav.back".into() });
            self.text(b, "Back", 22.0, true, ink());
        }
        if !title.is_empty() {
            self.title(bar, title, 46.0);
        }
        self.node(root, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), align_items: AlignItems::Center, flex_grow: 1.0, justify_content: JustifyContent::Center, ..default() })
    }

    /// A modal layer over everything: dimmed backdrop and a centred cream card (returned).
    /// Despawn the returned card's parent (`OverlayRoot`) to close it.
    pub fn overlay<S: States + Clone>(&mut self, state: S) -> Entity {
        let root = self
            .commands
            .spawn((
                Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
                BackgroundColor(ink().with_alpha(0.5)),
                GlobalZIndex(10),
                Layer(1),
                OverlayRoot,
                DespawnOnExit(state),
            ))
            .id();
        let card = self.panel(root);
        self.commands.entity(card).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), align_items: AlignItems::Center, padding: UiRect::new(Val::Px(56.0), Val::Px(56.0), Val::Px(30.0), Val::Px(36.0)), min_width: Val::Px(420.0), ..default() });
        card
    }
}

/// The root of a screen built with `UiKit::screen_root`.
#[derive(Component)]
pub struct ScreenRoot;
/// The root of an `UiKit::overlay`.
#[derive(Component)]
pub struct OverlayRoot;

pub fn slider_text(v: f64, min: f64, max: f64) -> String {
    if min >= 0.0 && max <= 1.0 { format!("{}%", (v * 100.0).round() as i64) } else { format!("{v:.2}") }
}

// ---- input --------------------------------------------------------------------------------

/// Widget layout for hit testing (`With<Widget>`, so the same systems may also write `Widget`).
type WidgetQ<'w, 's> = Query<'w, 's, (Entity, (), &'static ComputedNode, &'static UiGlobalTransform, &'static InheritedVisibility), With<Widget>>;

/// The modal layer that is up (0 = the screen itself).
fn top_layer(widgets: &WidgetQ, layers: &Query<(&Layer, &InheritedVisibility)>) -> u8 {
    let _ = widgets;
    layers.iter().filter(|(_, v)| v.get()).map(|(l, _)| l.0).max().unwrap_or(0)
}

fn layer_of(e: Entity, parents: &Query<&ChildOf>, layers: &Query<(&Layer, &InheritedVisibility)>) -> u8 {
    let mut cur = e;
    for _ in 0..64 {
        if let Ok((l, _)) = layers.get(cur) {
            return l.0;
        }
        match parents.get(cur) {
            Ok(p) => cur = p.parent(),
            Err(_) => return 0,
        }
    }
    0
}

/// The widgets that can take input now: visible, in the top layer, with a size.
fn live(widgets: &WidgetQ, parents: &Query<&ChildOf>, layers: &Query<(&Layer, &InheritedVisibility)>) -> Vec<(Entity, Vec2, Vec2)> {
    let top = top_layer(widgets, layers);
    widgets
        .iter()
        .filter(|(_, _, n, _, v)| v.get() && n.size().x > 0.0)
        .filter(|(e, ..)| layer_of(*e, parents, layers) == top)
        .map(|(e, _, n, t, _)| (e, t.translation * n.inverse_scale_factor(), n.size() * n.inverse_scale_factor()))
        .collect()
}

fn hit(live: &[(Entity, Vec2, Vec2)], p: Vec2) -> Option<Entity> {
    live.iter()
        .filter(|(_, c, s)| (p - *c).abs().cmplt(*s * 0.5).all())
        .min_by(|a, b| (a.2.x * a.2.y).partial_cmp(&(b.2.x * b.2.y)).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(e, ..)| *e)
}

#[derive(Clone, Copy)]
enum P {
    Down(Vec2),
    Move(Vec2),
    Up(Vec2),
}

#[allow(clippy::too_many_arguments)]
fn ui_pointer(
    mut cursor: MessageReader<CursorMoved>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut touches: MessageReader<TouchInput>,
    mut f: ResMut<UiFocus>,
    widgets: WidgetQ,
    parents: Query<&ChildOf>,
    layers: Query<(&Layer, &InheritedVisibility)>,
    mut ws: Query<&mut Widget>,
    mut rows: Query<&mut ChipRow>,
    mut out: MessageWriter<UiEvent>,
) {
    let mut evs = Vec::new();
    for c in cursor.read() {
        f.cursor = c.position;
        evs.push(P::Move(c.position));
    }
    for b in buttons.read() {
        if b.button == MouseButton::Left {
            evs.push(if b.state == ButtonState::Pressed { P::Down(f.cursor) } else { P::Up(f.cursor) });
        }
    }
    for t in touches.read() {
        match t.phase {
            TouchPhase::Started if f.touch.is_none() => {
                f.touch = Some(t.id);
                evs.push(P::Down(t.position));
            }
            TouchPhase::Moved if f.touch == Some(t.id) => evs.push(P::Move(t.position)),
            TouchPhase::Ended | TouchPhase::Canceled if f.touch == Some(t.id) => {
                f.touch = None;
                evs.push(P::Up(t.position));
            }
            _ => {}
        }
    }
    let modal = f.modal || top_layer(&widgets, &layers) > 0;
    if evs.is_empty() {
        if f.pressed.is_none() {
            f.block_game = modal;
        }
        return;
    }
    let live = live(&widgets, &parents, &layers);
    for ev in evs {
        match ev {
            P::Down(p) => {
                let h = hit(&live, p);
                f.pressed = h;
                if let Some(e) = h {
                    f.focused = Some(e);
                    if ws.get(e).is_ok_and(|w| matches!(w.kind, WidgetKind::Slider { .. })) {
                        f.dragging = Some(e);
                        slide_to(e, p, &live, &mut ws, &mut out);
                    }
                }
                f.block_game = h.is_some() || modal;
            }
            P::Move(p) => {
                if let Some(e) = f.dragging {
                    slide_to(e, p, &live, &mut ws, &mut out);
                }
            }
            P::Up(p) => {
                if let Some(e) = f.pressed.take() {
                    if f.dragging.take().is_none() && hit(&live, p) == Some(e) {
                        activate(e, &mut ws, &mut rows, &mut out);
                    }
                }
                f.block_game = modal;
            }
        }
    }
}

fn slide_to(e: Entity, p: Vec2, live: &[(Entity, Vec2, Vec2)], ws: &mut Query<&mut Widget>, out: &mut MessageWriter<UiEvent>) {
    let Some((_, c, s)) = live.iter().find(|l| l.0 == e) else { return };
    let Ok(mut w) = ws.get_mut(e) else { return };
    let action = w.action.clone();
    if let WidgetKind::Slider { value, min, max, step } = &mut w.kind {
        let k = (((p.x - (c.x - s.x * 0.5 + 9.0)) / (s.x - 18.0)) as f64).clamp(0.0, 1.0);
        let v = snap(*min + k * (*max - *min), *min, *max, *step);
        if v != *value {
            *value = v;
            out.write(UiEvent { action, value: UiValue::Slider(v), entity: e });
        }
    }
}

fn snap(v: f64, min: f64, max: f64, step: f64) -> f64 {
    let v = if step > 0.0 { min + ((v - min) / step).round() * step } else { v };
    (v.clamp(min, max) * 1e6).round() / 1e6
}

/// Press a widget (pointer release, Enter, gamepad south).
fn activate(e: Entity, ws: &mut Query<&mut Widget>, rows: &mut Query<&mut ChipRow>, out: &mut MessageWriter<UiEvent>) {
    let Ok(mut w) = ws.get_mut(e) else { return };
    let action = w.action.clone();
    let value = match &mut w.kind {
        WidgetKind::Button => UiValue::Pressed,
        WidgetKind::Toggle(on) => {
            *on = !*on;
            UiValue::Toggle(*on)
        }
        WidgetKind::Slider { .. } => return,
        WidgetKind::Chip { group, idx } => {
            if let Ok(mut r) = rows.get_mut(*group) {
                r.selected = *idx;
            }
            UiValue::Choice(*idx)
        }
    };
    out.write(UiEvent { action, value, entity: e });
}

/// Left/right on a focused slider or chip.
fn nudge(e: Entity, dir: i32, ws: &mut Query<&mut Widget>, rows: &mut Query<&mut ChipRow>, out: &mut MessageWriter<UiEvent>) -> bool {
    let Ok(mut w) = ws.get_mut(e) else { return false };
    let action = w.action.clone();
    match &mut w.kind {
        WidgetKind::Slider { value, min, max, step } => {
            let st = if *step > 0.0 { *step } else { (*max - *min) / 20.0 };
            let v = snap(*value + st * dir as f64, *min, *max, *step);
            if v != *value {
                *value = v;
                out.write(UiEvent { action, value: UiValue::Slider(v), entity: e });
            }
            true
        }
        _ => {
            let _ = rows;
            false
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Key {
    Dir(Vec2),
    Press,
    Back,
}

#[allow(clippy::too_many_arguments)]
fn ui_keys(
    mut keys: MessageReader<KeyboardInput>,
    pads: Query<&Gamepad>,
    mut f: ResMut<UiFocus>,
    widgets: WidgetQ,
    parents: Query<&ChildOf>,
    layers: Query<(&Layer, &InheritedVisibility)>,
    mut ws: Query<&mut Widget>,
    mut rows: Query<&mut ChipRow>,
    mut out: MessageWriter<UiEvent>,
    mut back: MessageWriter<NavBack>,
) {
    let mut got = Vec::new();
    for k in keys.read() {
        if k.state != ButtonState::Pressed {
            continue;
        }
        got.push(match k.key_code {
            KeyCode::ArrowUp | KeyCode::KeyW => Key::Dir(Vec2::new(0.0, -1.0)),
            KeyCode::ArrowDown | KeyCode::KeyS => Key::Dir(Vec2::new(0.0, 1.0)),
            KeyCode::ArrowLeft | KeyCode::KeyA => Key::Dir(Vec2::new(-1.0, 0.0)),
            KeyCode::ArrowRight | KeyCode::KeyD => Key::Dir(Vec2::new(1.0, 0.0)),
            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space => Key::Press,
            KeyCode::Escape | KeyCode::Backspace => Key::Back,
            _ => continue,
        });
    }
    let mut stick = Vec2::ZERO;
    for pad in &pads {
        for (b, k) in [
            (GamepadButton::DPadUp, Key::Dir(Vec2::new(0.0, -1.0))),
            (GamepadButton::DPadDown, Key::Dir(Vec2::new(0.0, 1.0))),
            (GamepadButton::DPadLeft, Key::Dir(Vec2::new(-1.0, 0.0))),
            (GamepadButton::DPadRight, Key::Dir(Vec2::new(1.0, 0.0))),
            (GamepadButton::South, Key::Press),
            (GamepadButton::East, Key::Back),
            (GamepadButton::Start, Key::Back),
        ] {
            if pad.just_pressed(b) {
                got.push(k);
            }
        }
        stick += pad.left_stick();
    }
    // The stick moves focus once per push past half-way.
    if stick.length() > 0.6 {
        if f.stick_ready {
            f.stick_ready = false;
            let d = if stick.x.abs() > stick.y.abs() { Vec2::new(stick.x.signum(), 0.0) } else { Vec2::new(0.0, -stick.y.signum()) };
            got.push(Key::Dir(d));
        }
    } else if stick.length() < 0.3 {
        f.stick_ready = true;
    }
    if got.is_empty() {
        return;
    }
    let live = live(&widgets, &parents, &layers);
    // Focus lost (screen changed, widget gone): start at the first widget, top-left.
    if f.focused.is_none_or(|e| !live.iter().any(|l| l.0 == e)) {
        f.focused = None;
    }
    for k in got {
        match k {
            Key::Back => {
                back.write(NavBack);
            }
            Key::Press => {
                if let Some(e) = f.focused {
                    activate(e, &mut ws, &mut rows, &mut out);
                } else {
                    f.focused = first(&live);
                }
            }
            Key::Dir(d) => {
                let Some(cur) = f.focused else {
                    f.focused = first(&live);
                    continue;
                };
                if d.y == 0.0 && nudge(cur, d.x as i32, &mut ws, &mut rows, &mut out) {
                    continue;
                }
                if let Some(n) = neighbour(&live, cur, d) {
                    f.focused = Some(n);
                }
            }
        }
    }
}

fn first(live: &[(Entity, Vec2, Vec2)]) -> Option<Entity> {
    live.iter().min_by(|a, b| (a.1.y, a.1.x).partial_cmp(&(b.1.y, b.1.x)).unwrap_or(std::cmp::Ordering::Equal)).map(|l| l.0)
}

/// The nearest widget in direction `d` (a cone around it, distance weighted off-axis).
pub fn neighbour(live: &[(Entity, Vec2, Vec2)], cur: Entity, d: Vec2) -> Option<Entity> {
    let (_, c, _) = *live.iter().find(|l| l.0 == cur)?;
    live.iter()
        .filter(|l| l.0 != cur)
        .filter_map(|(e, p, _)| {
            let v = *p - c;
            let along = v.dot(d);
            if along <= 4.0 {
                return None;
            }
            let side = (v - d * along).length();
            Some((*e, along + side * 2.5))
        })
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|x| x.0)
}

/// Focus ring, chip and toggle art, slider fill and value text follow the widgets' state.
#[allow(clippy::type_complexity)]
fn ui_visuals(
    f: Res<UiFocus>,
    theme: Option<Res<UiTheme>>,
    mut ws: Query<(Entity, &Widget, &mut Outline, &mut ImageNode), Changed<Widget>>,
    mut outlines: Query<(Entity, &mut Outline), With<Widget>>,
    all: Query<&Widget>,
    rows: Query<&ChipRow, Changed<ChipRow>>,
    mut chip_art: Query<(&Widget, &mut ImageNode), Without<Outline>>,
    mut texts: Query<(&ValueText, &mut Text)>,
    mut fills: Query<(&SliderFill, &mut Node)>,
) {
    let Some(theme) = theme else { return };
    let _ = &mut chip_art;
    for (e, mut o) in &mut outlines {
        let want = if f.focused == Some(e) { rgb(SUN) } else { Color::NONE };
        if o.color != want {
            o.color = want;
        }
    }
    for (_, w, _, mut img) in &mut ws {
        if let WidgetKind::Toggle(on) = w.kind {
            let want = if on { &theme.chip_on } else { &theme.chip };
            if img.image != *want {
                img.image = want.clone();
            }
        }
    }
    for (vt, mut t) in &mut texts {
        let Ok(w) = all.get(vt.0) else { continue };
        let s = match w.kind {
            WidgetKind::Toggle(on) => (if on { "On" } else { "Off" }).to_string(),
            WidgetKind::Slider { value, min, max, .. } => slider_text(value, min, max),
            _ => continue,
        };
        if t.0 != s {
            t.0 = s;
        }
    }
    for (sf, mut n) in &mut fills {
        if let Ok(Widget { kind: WidgetKind::Slider { value, min, max, .. }, .. }) = all.get(sf.0) {
            let w = Val::Percent((((value - min) / (max - min)).clamp(0.0, 1.0) * 100.0) as f32);
            if n.width != w {
                n.width = w;
            }
        }
    }
    if !rows.is_empty() {
        for (_e, w, _, mut img) in &mut ws.iter_mut().filter(|_| false) {
            let _ = (w, &mut img);
        }
    }
    let _ = rows;
}

/// Chip rows repaint their chips when the selection changes.
pub fn chip_visuals(theme: Option<Res<UiTheme>>, rows: Query<(&ChipRow, &Children), Changed<ChipRow>>, mut chips: Query<(&Widget, &mut ImageNode)>) {
    let Some(theme) = theme else { return };
    for (row, children) in &rows {
        for c in children.iter() {
            if let Ok((w, mut img)) = chips.get_mut(c) {
                if let WidgetKind::Chip { idx, .. } = w.kind {
                    let want = if idx == row.selected { &theme.chip_on } else { &theme.chip };
                    if img.image != *want {
                        img.image = want.clone();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_moves_to_the_nearest_widget_in_a_direction() {
        let mut w = World::new();
        let a = w.spawn_empty().id();
        let b = w.spawn_empty().id();
        let c = w.spawn_empty().id();
        let d = w.spawn_empty().id();
        // a b
        // c   d (d further right)
        let live = vec![(a, Vec2::new(100.0, 100.0), Vec2::splat(50.0)), (b, Vec2::new(300.0, 100.0), Vec2::splat(50.0)), (c, Vec2::new(100.0, 250.0), Vec2::splat(50.0)), (d, Vec2::new(500.0, 260.0), Vec2::splat(50.0))];
        assert_eq!(neighbour(&live, a, Vec2::X), Some(b));
        assert_eq!(neighbour(&live, a, Vec2::Y), Some(c));
        assert_eq!(neighbour(&live, c, Vec2::X), Some(d));
        assert_eq!(neighbour(&live, b, Vec2::NEG_Y), None);
        assert_eq!(snap(0.8 + 0.05, 0.0, 1.0, 0.05), 0.85);
        assert_eq!(snap(1.2, 0.0, 1.0, 0.05), 1.0);
    }
}
