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
//! Every widget sends a [`UiEvent`] (its action string and value) when used. Pad and keyboard
//! focus is the controls layer's (`crate::controls::focus`): every widget is a `Focusable`
//! (scope = its overlay layer, sliders claim left/right), so there is one focus and one ring
//! for every screen; Confirm presses, Back sends [`NavBack`]. An [`overlay`](UiKit::overlay)
//! (pause menu, result card, dialog) is modal: only its widgets take focus and pointer.

use bevy::{
    ecs::system::SystemParam,
    input::{
        ButtonState,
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
pub use crate::skin::Surface;
use crate::skin::{Role, Skin, SkinImage};

/// No text smaller than this (readable on a Steam Deck at 1280x800).
pub const MIN_TEXT: f32 = 18.0;
pub const CREAM: u32 = 0xfff4df;
pub const SUN: u32 = 0xffd23f;
pub const ORANGE: u32 = 0xff7a2a;
/// The wordmark's letters (R i n g e r): the house palette. scripts/ui-skin/build.py draws with the same six.
pub const HUES: [u32; 6] = [0xff5a2a, 0xffd23f, 0x14c06c, 0x1a7cff, 0x8b5cff, 0x00d8ff];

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
    /// A stepper's pixel arrow (pointing right; flipped for left).
    pub arrow: Handle<Image>,
    /// The skin, when loaded: every surface is drawn with it (chrome 2000s shells, gel
    /// buttons, LCD strips) and text on it is light.
    pub skin: Option<Skin>,
}

impl UiTheme {
    /// The house art for a surface (no skin).
    fn house(&self, s: Surface) -> Handle<Image> {
        match s {
            Surface::Panel | Surface::Pod => self.panel.clone(),
            Surface::Strip => self.panel_dark.clone(),
            Surface::Button | Surface::ButtonGo => self.button.clone(),
            Surface::ButtonQuiet => self.button_quiet.clone(),
            Surface::ButtonDanger => self.button_danger.clone(),
            Surface::Chip | Surface::ToggleOff => self.chip.clone(),
            Surface::ChipOn | Surface::Selected | Surface::ToggleOn | Surface::TitlePlate => self.chip_on.clone(),
            Surface::Well => self.well.clone(),
            Surface::Fill => self.fill.clone(),
        }
    }
    /// A surface for a node: the skin's piece (and the marker that keeps it on the colourway),
    /// else the house art. Spawn the pair on the node.
    pub fn surface(&self, s: Surface) -> (ImageNode, SkinImage) {
        match &self.skin {
            Some(k) => k.surface(0, s),
            None if s == Surface::Fill => (ImageNode { image: self.fill.clone(), image_mode: NodeImageMode::Stretch, ..default() }, SkinImage::new("")),
            None => (sliced(self.house(s)), SkinImage::new("")),
        }
    }
    /// Padding that keeps content on a surface's face (the house art's when there is no skin).
    pub fn pad(&self, s: Surface, house: UiRect) -> UiRect {
        if self.skin.is_some() { s.padding() } else { house }
    }
    pub fn skinned(&self) -> bool {
        self.skin.is_some()
    }
    /// The colour for body text on a surface: the skin's light text, else ink.
    pub fn ink(&self) -> Color {
        match &self.skin {
            Some(k) => k.colour(0, Role::Text),
            None => ink(),
        }
    }
    /// `c` as it should read on a surface: ink (any alpha) becomes the skin's text colour.
    pub fn on_surface(&self, c: Color) -> Color {
        let (Some(_), Srgba { red, green, blue, alpha }) = (&self.skin, c.to_srgba()) else { return c };
        let i = ink().to_srgba();
        if (red - i.red).abs() + (green - i.green).abs() + (blue - i.blue).abs() < 0.02 { self.ink().with_alpha(alpha) } else { c }
    }
}

/// What a widget is and its current value.
#[derive(Clone, Debug, PartialEq)]
pub enum WidgetKind {
    Button,
    Toggle(bool),
    Slider { value: f64, min: f64, max: f64, step: f64 },
    /// One chip of a row: `idx` of the row's options; the row's widget id is `group`.
    Chip { group: Entity, idx: usize },
    /// "‹ Tide ›": one of `len` options (named in its [`StepperOptions`]); arrows, left/right
    /// or a press step through them.
    Stepper { idx: usize, len: usize },
}

/// A stepper's option names.
#[derive(Component, Clone, Debug)]
pub struct StepperOptions(pub Vec<String>);

/// Select option `idx` of the stepper or chip row with `action` (the tour, scripted input), as
/// if picked by hand.
#[derive(Message, Clone, Debug)]
pub struct UiSelect {
    pub action: String,
    pub idx: usize,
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
    /// A press landed on a widget, or a modal layer is up: the game must not aim with it.
    pub block_game: bool,
    /// Set by screens while a modal layer is open (pause menu, result card).
    pub modal: bool,
    /// A text field has the keyboard (and the pad's confirm/back): navigation keys pause.
    pub editing: bool,
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct UiSet;

pub struct UiKitPlugin;

impl Plugin for UiKitPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<UiFocus>()
            .add_message::<UiEvent>()
            .add_message::<NavBack>()
            .add_message::<UiSelect>()
            .add_systems(PreStartup, make_theme.after(crate::skin::load_skin))
            .add_systems(Update, (adopt_focus, ui_pointer, focus_events, ui_visuals).chain().in_set(UiSet).after(crate::controls::focus::FocusSet));
    }
}

fn make_theme(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut fonts: ResMut<Assets<Font>>, skin: Option<Res<Skin>>, mut house: Option<ResMut<crate::skin::adopt::HouseArt>>) {
    let t = UiTheme {
        skin: skin.map(|s| s.clone()),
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
        arrow: images.add(arrow_image()),
    };
    // Hooks and screens that draw with these handles directly wear the skin too.
    crate::skin::adopt::register(
        &mut house,
        &[
            (&t.panel, Surface::Panel),
            (&t.panel_dark, Surface::Strip),
            (&t.button, Surface::Button),
            (&t.button_quiet, Surface::ButtonQuiet),
            (&t.button_danger, Surface::ButtonDanger),
            (&t.chip, Surface::Chip),
            (&t.chip_on, Surface::ChipOn),
            (&t.well, Surface::Well),
            (&t.fill, Surface::Fill),
        ],
    );
    commands.insert_resource(t);
}

/// A chunky pixel arrow, 7x9 texels drawn nearest: ink outline, orange body, a sun highlight.
fn arrow_image() -> Image {
    use bevy::image::{ImageSampler, ImageSamplerDescriptor, ImageFilterMode};
    const ROWS: [&str; 9] = ["#......", "##.....", "#o#....", "#so#...", "#soo#..", "#so#...", "#o#....", "##.....", "#......"];
    let mut data = Vec::with_capacity(7 * 9 * 4);
    for r in ROWS {
        for ch in r.chars() {
            let c: [u8; 4] = match ch {
                '#' => [0x1d, 0x17, 0x2a, 255],
                'o' => [0xff, 0x6a, 0x2a, 255],
                's' => [0xff, 0xd2, 0x3f, 255],
                _ => [0, 0, 0, 0],
            };
            data.extend_from_slice(&c);
        }
    }
    let mut img = Image::new(
        bevy::render::render_resource::Extent3d { width: 7, height: 9, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { mag_filter: ImageFilterMode::Nearest, min_filter: ImageFilterMode::Nearest, ..default() });
    img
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
        // Ink becomes the skin's light text where it sits on a skinned surface (skin::adopt).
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
        self.title_hues(parent, s, 30.0, 0)
    }
    /// Title type with each letter in the next of the wordmark's hues and the wordmark's hard
    /// ink shadow: headings in the title's own style. `start` picks the first hue.
    pub fn title_hues(&mut self, parent: Entity, s: &str, size: f32, start: usize) -> Entity {
        let font = self.theme.fonts.title.clone();
        let tf = |size: f32| TextFont { font: FontSource::Handle(font.clone()), font_size: FontSize::Px(size.max(MIN_TEXT)), weight: FontWeight(800), ..default() };
        let e = self.commands.spawn((Text::new(""), tf(size), TextColor(rgb(HUES[start % HUES.len()])), TextShadow { offset: Vec2::new((size / 16.0).round().max(2.0), (size / 10.0).round().max(3.0)), color: ink() })).id();
        let mut k = start;
        for ch in s.chars() {
            let col = rgb(HUES[k % HUES.len()]);
            if !ch.is_whitespace() {
                k += 1;
            }
            let span = self.commands.spawn((TextSpan::new(ch.to_string()), tf(size), TextColor(col))).id();
            self.commands.entity(e).add_child(span);
        }
        self.commands.entity(parent).add_child(e);
        e
    }
    /// Text in the skin's pixel font (upper case), `px` screen pixels per font pixel (whole
    /// numbers keep it crisp), each letter tinted with the next of `colors`. Falls back to
    /// title type without the skin.
    pub fn pixel_text(&mut self, parent: Entity, s: &str, px: f32, colors: &[u32]) -> Entity {
        let Some(skin) = self.theme.skin.clone() else {
            return self.title(parent, s, 10.0 * px);
        };
        let f = &skin.manifest.font;
        let k = px / skin.manifest.font.pitch as f32;
        let (cw, ch) = (f.cell[0] as f32 * k, f.cell[1] as f32 * k);
        // Glyphs are 5 dots wide plus outline and shadow: advance by 6 dots, overlapping the rest.
        let adv = 6.0 * px;
        let row = self.commands.spawn(Node { flex_direction: FlexDirection::Row, height: Val::Px(ch), flex_shrink: 0.0, ..default() }).id();
        let mut i = 0;
        for c in s.chars() {
            let [x, y, w, h] = skin.manifest.glyph(c).map(|v| v as f32);
            let mut img = skin.image_node(0, "font");
            img.rect = Some(Rect::new(x, y, x + w, y + h));
            img.image_mode = NodeImageMode::Stretch;
            img.color = rgb(colors[i % colors.len().max(1)]);
            if !c.is_whitespace() {
                i += 1;
            }
            let g = self.commands.spawn((Node { width: Val::Px(cw), height: Val::Px(ch), margin: UiRect::right(Val::Px(adv - cw)), flex_shrink: 0.0, ..default() }, img)).id();
            self.commands.entity(row).add_child(g);
        }
        self.commands.entity(parent).add_child(row);
        row
    }
    /// The pixel wordmark (the skin's `logo`), `scale` x its drawn size. None without the skin.
    pub fn logo(&mut self, parent: Entity, scale: f32) -> Option<Entity> {
        let skin = self.theme.skin.clone()?;
        let p = skin.piece("logo")?.clone();
        let (w, h) = p.size();
        let e = self.commands.spawn((Node { width: Val::Px(w * scale), height: Val::Px(h * scale), flex_shrink: 0.0, ..default() }, skin.image_node(0, "logo"))).id();
        self.commands.entity(parent).add_child(e);
        Some(e)
    }
    /// A home card with the skin's pixel marble tinted `hue` (else the house `icon`).
    pub fn card_marble(&mut self, parent: Entity, hue: u32, icon: Handle<Image>, title: &str, sub: &str, action: &str) -> Entity {
        let Some(skin) = self.theme.skin.clone() else {
            return self.card(parent, Some(icon), title, sub, action);
        };
        let c = self.card(parent, None, title, sub, action);
        let mut img = skin.image_node(0, "icon/marble");
        img.color = rgb(hue);
        let m = self.commands.spawn((Node { width: Val::Px(54.0), height: Val::Px(54.0), flex_shrink: 0.0, ..default() }, img)).id();
        self.commands.entity(c).insert_children(0, &[m]);
        c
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

    /// A surface node (the skin's piece, or the house art), padded onto its face.
    pub fn surface(&mut self, parent: Entity, s: Surface, mut node: Node) -> Entity {
        if self.theme.skinned() {
            node.padding = s.padding();
        }
        let look = self.theme.surface(s);
        let e = self.commands.spawn((node, look)).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    /// A card: the skin's chamfered chrome frame (the house's cream card without a skin).
    pub fn panel(&mut self, parent: Entity) -> Entity {
        let node = Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), padding: UiRect::new(Val::Px(30.0), Val::Px(34.0), Val::Px(22.0), Val::Px(28.0)), ..default() };
        self.surface(parent, Surface::Panel, node)
    }

    pub fn image(&mut self, parent: Entity, image: Handle<Image>, size: f32) -> Entity {
        let e = self.commands.spawn((Node { width: Val::Px(size), height: Val::Px(size), flex_shrink: 0.0, ..default() }, ImageNode::new(image))).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    fn widget(&mut self, parent: Entity, s: Surface, mut node: Node, w: Widget) -> Entity {
        if self.theme.skinned() && !matches!(s, Surface::ToggleOn | Surface::ToggleOff | Surface::Well) {
            node.padding = s.padding();
        }
        let look = self.theme.surface(s);
        let e = self.commands.spawn((node, look, w)).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    /// A gel button (orange without the skin) with a title-type label.
    pub fn button(&mut self, parent: Entity, label: &str, action: &str) -> Entity {
        self.button_with(parent, label, action, Surface::Button)
    }
    pub fn button_quiet(&mut self, parent: Entity, label: &str, action: &str) -> Entity {
        self.button_with(parent, label, action, Surface::ButtonQuiet)
    }
    pub fn button_danger(&mut self, parent: Entity, label: &str, action: &str) -> Entity {
        self.button_with(parent, label, action, Surface::ButtonDanger)
    }
    fn button_with(&mut self, parent: Entity, label: &str, action: &str, s: Surface) -> Entity {
        let node = Node { padding: UiRect::axes(Val::Px(34.0), Val::Px(14.0)), min_height: Val::Px(if self.theme.skinned() { 60.0 } else { 0.0 }), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() };
        let b = self.widget(parent, s, node, Widget { kind: WidgetKind::Button, action: action.into() });
        let size = if self.theme.skinned() { 24.0 } else { 28.0 };
        self.title(b, label, size);
        b
    }

    /// A big menu card: icon, title, sub-line (the home screen's cards, list rows).
    pub fn card(&mut self, parent: Entity, icon: Option<Handle<Image>>, title: &str, sub: &str, action: &str) -> Entity {
        let node = Node { padding: UiRect::new(Val::Px(22.0), Val::Px(28.0), Val::Px(14.0), Val::Px(18.0)), column_gap: Val::Px(16.0), align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
        let s = if self.theme.skinned() { Surface::Strip } else { Surface::Panel };
        let c = self.widget(parent, s, node, Widget { kind: WidgetKind::Button, action: action.into() });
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
        let row = self.row(parent, if self.theme.skinned() { 2.0 } else { 8.0 });
        self.commands.entity(row).insert(ChipRow { selected, action: action.into() });
        for (i, o) in options.iter().enumerate() {
            let s = if i == selected { Surface::ChipOn } else { Surface::Chip };
            let node = Node { padding: UiRect::axes(Val::Px(18.0), Val::Px(9.0)), min_height: Val::Px(if self.theme.skinned() { 42.0 } else { 0.0 }), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() };
            let c = self.widget(row, s, node, Widget { kind: WidgetKind::Chip { group: row, idx: i }, action: action.into() });
            self.text(c, o, 19.0, true, ink());
        }
        row
    }

    /// "Label ........ [ On ]": a toggle (the skin's chrome rocker with an LED).
    pub fn toggle(&mut self, parent: Entity, label: &str, on: bool, action: &str) -> Entity {
        let row = self.setting_row(parent, label);
        let s = if on { Surface::ToggleOn } else { Surface::ToggleOff };
        if self.theme.skinned() {
            let node = Node { width: Val::Px(88.0), height: Val::Px(44.0), flex_shrink: 0.0, ..default() };
            return self.widget(row, s, node, Widget { kind: WidgetKind::Toggle(on), action: action.into() });
        }
        let node = Node { padding: UiRect::axes(Val::Px(18.0), Val::Px(9.0)), min_width: Val::Px(88.0), justify_content: JustifyContent::Center, ..default() };
        let t = self.widget(row, if on { Surface::ChipOn } else { Surface::Chip }, node, Widget { kind: WidgetKind::Toggle(on), action: action.into() });
        let v = self.text(t, if on { "On" } else { "Off" }, 19.0, true, ink());
        self.commands.entity(v).insert(ValueText(t));
        t
    }

    /// "Label ...... [=====      ] 80%": a slider.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, parent: Entity, label: &str, value: f64, min: f64, max: f64, step: f64, action: &str) -> Entity {
        let row = self.setting_row(parent, label);
        let pad = if self.theme.skinned() { Surface::Well.padding() } else { UiRect::all(Val::Px(9.0)) };
        let node = Node { width: Val::Px(260.0), height: Val::Px(34.0), padding: pad, ..default() };
        let s = self.widget(row, Surface::Well, node, Widget { kind: WidgetKind::Slider { value, min, max, step }, action: action.into() });
        let k = ((value - min) / (max - min)).clamp(0.0, 1.0);
        let fill_look = self.theme.surface(Surface::Fill);
        let fill = self.commands.spawn((Node { width: Val::Percent((k * 100.0) as f32), height: Val::Percent(100.0), ..default() }, fill_look, SliderFill(s))).id();
        self.commands.entity(s).add_child(fill);
        let v = self.text(row, &slider_text(value, min, max), 19.0, true, ink());
        self.commands.entity(v).insert((ValueText(s), Node { min_width: Val::Px(64.0), ..default() }));
        s
    }

    /// "Label ...... ‹ Tide ›": one of `options`, a single control in place of a chip row.
    /// Sends `Choice(i)` with `action`, as chips do.
    pub fn stepper(&mut self, parent: Entity, label: &str, options: &[&str], selected: usize, action: &str) -> Entity {
        let row = if label.is_empty() { self.row(parent, 0.0) } else { self.setting_row(parent, label) };
        let node = Node { width: Val::Px(300.0), min_height: Val::Px(if self.theme.skinned() { 48.0 } else { 0.0 }), padding: UiRect::axes(Val::Px(14.0), Val::Px(9.0)), column_gap: Val::Px(10.0), justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Center, flex_shrink: 0.0, ..default() };
        let len = options.len().max(1);
        let selected = selected.min(len - 1);
        let w = self.widget(row, Surface::Chip, node, Widget { kind: WidgetKind::Stepper { idx: selected, len }, action: action.into() });
        self.commands.entity(w).insert(StepperOptions(options.iter().map(|o| o.to_string()).collect()));
        let arrow = self.theme.arrow.clone();
        let l = self.commands.spawn((Node { width: Val::Px(14.0), height: Val::Px(18.0), flex_shrink: 0.0, ..default() }, ImageNode { image: arrow.clone(), flip_x: true, ..default() })).id();
        self.commands.entity(w).add_child(l);
        let v = self.text(w, options.get(selected).copied().unwrap_or(""), 22.0, true, ink());
        self.commands.entity(v).insert((ValueText(w), Node { flex_grow: 1.0, ..default() }, TextLayout::justify(Justify::Center)));
        let r = self.commands.spawn((Node { width: Val::Px(14.0), height: Val::Px(18.0), flex_shrink: 0.0, ..default() }, ImageNode::new(arrow))).id();
        self.commands.entity(w).add_child(r);
        w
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
            if self.theme.skinned() {
                self.button_with(bar, "Back", "nav.back", Surface::ButtonQuiet);
            } else {
                let node = Node { padding: UiRect::axes(Val::Px(20.0), Val::Px(10.0)), ..default() };
                let b = self.widget(bar, Surface::Panel, node, Widget { kind: WidgetKind::Button, action: "nav.back".into() });
                self.text(b, "Back", 22.0, true, ink());
            }
        }
        if !title.is_empty() {
            if self.theme.skinned() {
                // The slanted chrome title plate.
                let plate = self.surface(bar, Surface::TitlePlate, Node { min_height: Val::Px(56.0), min_width: Val::Px(200.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() });
                self.pixel_text(plate, &title.to_uppercase(), 3.0, &HUES);
            } else {
                self.title_hues(bar, title, 46.0, 0);
            }
        }
        self.node(root, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), align_items: AlignItems::Center, flex_grow: 1.0, justify_content: JustifyContent::Center, ..default() })
    }

    /// A modal layer over everything: dimmed backdrop and a centred card (returned).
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
        let pad = self.theme.pad(Surface::Panel, UiRect::new(Val::Px(56.0), Val::Px(56.0), Val::Px(30.0), Val::Px(36.0)));
        self.commands.entity(card).insert(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), align_items: AlignItems::Center, padding: pad, min_width: Val::Px(420.0), ..default() });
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
    mut focus: Option<ResMut<crate::controls::FocusState>>,
    widgets: WidgetQ,
    parents: Query<&ChildOf>,
    layers: Query<(&Layer, &InheritedVisibility)>,
    mut ws: Query<&mut Widget>,
    mut rows: Query<&mut ChipRow>,
    mut out: MessageWriter<UiEvent>,
) {
    if let Some(fs) = &focus {
        f.focused = fs.focused;
    }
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
                    if let Some(fs) = focus.as_mut() {
                        fs.focused = Some(e);
                    }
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
                        // A stepper's left part steps back, the rest forward.
                        let back = live.iter().find(|l| l.0 == e).is_some_and(|(_, c, s)| p.x < c.x - s.x * 0.15);
                        if !(back && nudge(e, -1, &mut ws, &mut rows, &mut out)) {
                            activate(e, &mut ws, &mut rows, &mut out);
                        }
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
        WidgetKind::Stepper { idx, len } => {
            *idx = (*idx + 1) % *len;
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
        WidgetKind::Stepper { idx, len } => {
            *idx = (*idx as i32 + dir).rem_euclid(*len as i32) as usize;
            out.write(UiEvent { action, value: UiValue::Choice(*idx), entity: e });
            true
        }
        _ => {
            let _ = rows;
            false
        }
    }
}

/// Every widget joins the controls layer's focus: scope = its overlay layer, sliders claim
/// left/right (they arrive as `FocusNudge`).
fn adopt_focus(mut commands: Commands, q: Query<(Entity, &Widget), Without<crate::controls::Focusable>>, parents: Query<&ChildOf>, layers: Query<(&Layer, &InheritedVisibility)>) {
    for (e, w) in &q {
        let scope = layer_of(e, &parents, &layers);
        let claims_left_right = matches!(w.kind, WidgetKind::Slider { .. } | WidgetKind::Stepper { .. });
        commands.entity(e).insert(crate::controls::Focusable { scope, claims_left_right, ..default() });
    }
}

/// The controls layer's focus messages on UiKit widgets: Confirm presses, left/right nudge a
/// slider, Back is [`NavBack`]. Nothing while a text field has the keyboard.
#[allow(clippy::too_many_arguments)]
fn focus_events(
    activated: Option<MessageReader<crate::controls::FocusActivated>>,
    nudges: Option<MessageReader<crate::controls::FocusNudge>>,
    backs: Option<MessageReader<crate::controls::FocusBack>>,
    f: Res<UiFocus>,
    mut ws: Query<&mut Widget>,
    mut rows: Query<&mut ChipRow>,
    mut out: MessageWriter<UiEvent>,
    mut back: MessageWriter<NavBack>,
    mut selects: MessageReader<UiSelect>,
    ents: Query<Entity, With<Widget>>,
) {
    for sel in selects.read() {
        for e in &ents {
            let Ok(mut w) = ws.get_mut(e) else { continue };
            if w.action != sel.action {
                continue;
            }
            let action = w.action.clone();
            let chip = match &mut w.kind {
                WidgetKind::Stepper { idx, len } if sel.idx < *len => {
                    *idx = sel.idx;
                    out.write(UiEvent { action, value: UiValue::Choice(sel.idx), entity: e });
                    false
                }
                WidgetKind::Chip { idx, .. } => *idx == sel.idx,
                _ => false,
            };
            if chip {
                activate(e, &mut ws, &mut rows, &mut out);
            }
        }
    }
    let (Some(mut activated), Some(mut nudges), Some(mut backs)) = (activated, nudges, backs) else { return };
    if f.editing {
        activated.clear();
        nudges.clear();
        backs.clear();
        return;
    }
    for a in activated.read() {
        activate(a.0, &mut ws, &mut rows, &mut out);
    }
    for n in nudges.read() {
        nudge(n.entity, n.dir, &mut ws, &mut rows, &mut out);
    }
    if backs.read().count() > 0 {
        back.write(NavBack);
    }
}

/// Toggle and button looks, slider fill and value text follow the widgets' state (the focus
/// ring is the controls layer's).
#[allow(clippy::type_complexity)]
fn ui_visuals(
    f: Res<UiFocus>,
    theme: Option<Res<UiTheme>>,
    mut looks: Query<(Entity, Ref<Widget>, &mut ImageNode, &mut SkinImage)>,
    all: Query<&Widget>,
    mut texts: Query<(&ValueText, &mut Text)>,
    mut fills: Query<(&SliderFill, &mut Node)>,
    options: Query<&StepperOptions>,
) {
    let Some(theme) = theme else { return };
    for (e, w, mut img, mut si) in &mut looks {
        match w.kind {
            WidgetKind::Toggle(on) if w.is_changed() => {
                let s = match (theme.skinned(), on) {
                    (true, true) => Surface::ToggleOn,
                    (true, false) => Surface::ToggleOff,
                    (false, true) => Surface::ChipOn,
                    (false, false) => Surface::Chip,
                };
                set_look(&theme, s, &mut img, &mut si);
            }
            // Gel buttons press in (skin only; the tint stays).
            WidgetKind::Button if theme.skinned() && si.piece.starts_with("button/") => {
                let want = if f.pressed == Some(e) { "button/pressed" } else { "button/idle" };
                if si.piece != want {
                    si.piece = want.into();
                }
            }
            _ => {}
        }
    }
    for (vt, mut t) in &mut texts {
        let Ok(w) = all.get(vt.0) else { continue };
        let s = match w.kind {
            WidgetKind::Toggle(on) => (if on { "On" } else { "Off" }).to_string(),
            WidgetKind::Slider { value, min, max, .. } => slider_text(value, min, max),
            WidgetKind::Stepper { idx, .. } => match options.get(vt.0).ok().and_then(|o| o.0.get(idx)) {
                Some(o) => o.clone(),
                None => continue,
            },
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
}

/// Switch a node to surface `s` (the skin's piece by name, else the house art's image).
fn set_look(theme: &UiTheme, s: Surface, img: &mut ImageNode, si: &mut SkinImage) {
    if theme.skinned() {
        if si.piece != s.piece() {
            si.piece = s.piece().into();
        }
    } else {
        let want = theme.house(s);
        if img.image != want {
            img.image = want;
        }
    }
}

/// Chip rows repaint their chips when the selection changes.
pub fn chip_visuals(theme: Option<Res<UiTheme>>, rows: Query<(&ChipRow, &Children), Changed<ChipRow>>, mut chips: Query<(&Widget, &mut ImageNode, &mut SkinImage)>) {
    let Some(theme) = theme else { return };
    for (row, children) in &rows {
        for c in children.iter() {
            if let Ok((w, mut img, mut si)) = chips.get_mut(c) {
                if let WidgetKind::Chip { idx, .. } = w.kind {
                    set_look(&theme, if idx == row.selected { Surface::ChipOn } else { Surface::Chip }, &mut img, &mut si);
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
        use crate::controls::focus::{FocusRect, nearest};
        let mut w = World::new();
        let a = w.spawn_empty().id();
        let b = w.spawn_empty().id();
        let c = w.spawn_empty().id();
        let d = w.spawn_empty().id();
        // a b
        // c   d (d further right)
        let r = |e: Entity, x: f32, y: f32| FocusRect { entity: e, rect: Rect::from_center_size(Vec2::new(x, y), Vec2::splat(50.0)), anchor: Vec2::new(x, y), order: 0, claims_left_right: false };
        let live = vec![r(a, 100.0, 100.0), r(b, 300.0, 100.0), r(c, 100.0, 250.0), r(d, 500.0, 260.0)];
        assert_eq!(nearest(&live, a, Vec2::X), Some(b));
        assert_eq!(nearest(&live, a, Vec2::Y), Some(c));
        assert_eq!(nearest(&live, c, Vec2::X), Some(d));
        assert_eq!(nearest(&live, b, Vec2::NEG_Y), None);
        assert_eq!(snap(0.8 + 0.05, 0.0, 1.0, 0.05), 0.85);
        assert_eq!(snap(1.2, 0.0, 1.0, 0.05), 1.0);
    }
}
