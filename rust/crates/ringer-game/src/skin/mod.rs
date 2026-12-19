//! The authored UI skin: riced-out 2000s shells (irregular chrome frames with fins, notches,
//! screws, grilles, LEDs and light pipes), gel buttons, an LCD readout with a dot-matrix font,
//! slider, toggle, tabs, window nubs, focus brackets, a cursor and controller glyphs. All of it
//! is drawn by `scripts/ui-skin/build.py` (Pillow + numpy, no image models, no downloaded art)
//! into one atlas per colourway plus a body mask and a manifest, compiled in.
//!
//! ```ignore
//! fn build(mut kit: SkinKit) {
//!     let shell = kit.shell(None, ShellKind::Main, Node { left: Val::Px(40.0), top: Val::Px(60.0), width: Val::Px(760.0), ..default() }, Some("Garage"));
//!     kit.button(shell.content, "Race", "garage.race");
//!     kit.readout(shell.content, "LAP 1/3", 10);
//! }
//! fn react(mut ev: MessageReader<SkinEvent>) {
//!     for e in ev.read() { if e.action == "garage.race" { /* ... */ } }
//! }
//! ```
//! * Pointer input (mouse, touch) is hit-tested against each piece's alpha mask, so the
//!   transparent corners, notches and shadows of an irregular shape don't take clicks.
//! * Controllers: every interactive widget carries a [`SkinFocusRect`] (window logical px, the
//!   piece's face, not its alpha) for directional navigation; set focus with [`SkinFocus`] or a
//!   [`SkinCommand`], press with `SkinCommand::Activate`, nudge sliders/tabs with `Nudge`.
//! * [`SkinTheme`] switches the colourway at runtime (a handle swap: same layout in every atlas).
//! * Juice: a glint sweeps a button on hover, presses squash on a spring, readouts carry CRT
//!   scanlines and a refresh bar, shells unfold when opened and fold away on [`close_shell`].
//! * WebGL2-safe: no compute, no custom shaders; atlases are 1024 px wide (<= 2048 tall).

pub mod adopt;
pub mod demo;
pub mod kit;
pub mod manifest;
pub mod mask;
mod systems;

use bevy::{
    asset::RenderAssetUsages,
    image::{CompressedImageFormats, ImageSampler, ImageType},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    sprite::{BorderRect, SliceScaleMode, TextureSlicer},
    ui::{VisualBox, widget::NodeImageMode},
};

pub use kit::{Shell, ShellKind, SkinKit};
pub use manifest::{Manifest, Piece};
pub use mask::{AlphaMask, node_to_piece, piece_to_node};

use crate::hud::HudFonts;

/// The loaded skin: manifest, one atlas per colourway, the body mask, fonts.
#[derive(Resource, Clone)]
pub struct Skin {
    pub manifest: Manifest,
    pub atlases: Vec<Handle<Image>>,
    pub mask: AlphaMask,
    /// A 4x4 scanline tile for the LCD overlay.
    pub scanlines: Handle<Image>,
    pub fonts: HudFonts,
}

impl Skin {
    pub fn piece(&self, name: &str) -> Option<&Piece> {
        self.manifest.piece(name)
    }
    /// An `ImageNode` that draws `piece` from colourway `cw`'s atlas: 9-sliced when the piece
    /// has insets, stretched otherwise. The drop-in for `ui::sliced(handle)`.
    pub fn image_node(&self, cw: usize, piece: &str) -> ImageNode {
        let Some(p) = self.manifest.piece(piece) else {
            warn!("skin: no piece {piece}");
            return ImageNode::default();
        };
        let [x, y, w, h] = p.rect.map(|v| v as f32);
        let image_mode = match p.slice {
            Some([l, t, r, b]) => NodeImageMode::Sliced(TextureSlicer {
                border: BorderRect { min_inset: Vec2::new(l, t), max_inset: Vec2::new(r, b) },
                center_scale_mode: SliceScaleMode::Stretch,
                sides_scale_mode: SliceScaleMode::Stretch,
                max_corner_scale: 1.0,
            }),
            None => NodeImageMode::Stretch,
        };
        ImageNode {
            image: self.atlases[cw.min(self.atlases.len() - 1)].clone(),
            rect: Some(Rect::new(x, y, x + w, y + h)),
            image_mode,
            visual_box: VisualBox::BorderBox,
            ..default()
        }
    }
    /// Alpha-mask hit test: `local` is logical px from the top-left of a node of `size`.
    pub fn hit(&self, piece: &str, size: Vec2, local: Vec2) -> bool {
        self.manifest.piece(piece).is_some_and(|p| self.mask.hit(p, size, local))
    }
    /// A colour of the colourway by role.
    pub fn colour(&self, cw: usize, role: Role) -> Color {
        let c = &self.manifest.colourways[cw.min(self.manifest.colourways.len() - 1)];
        let h = match role {
            Role::Text => &c.text,
            Role::TextDark => &c.text_dark,
            Role::Lcd => &c.lcd,
            Role::LcdBg => &c.lcd_bg,
            Role::Accent => &c.accent,
            Role::Accent2 => &c.accent2,
            Role::Led => &c.led,
            Role::Glass => &c.glass,
        };
        let [r, g, b] = manifest::hex_rgb(h);
        Color::srgb_u8(r, g, b)
    }
}

/// The game's surfaces, every screen's and HUD's: what each is drawn with from the skin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    /// A card / window: the chamfered modal frame with racing stripes.
    Panel,
    /// A small dark strip (scores, banners, toasts, status lines): the LCD bezel.
    Strip,
    /// The tall side pod (big side panels).
    Pod,
    /// Gel buttons: the main one and tinted kinds.
    Button,
    ButtonQuiet,
    ButtonDanger,
    ButtonGo,
    /// Tabs / chips.
    Chip,
    ChipOn,
    /// A highlighted cell of a grid or strip (the picked marble, today's reward): the lit gel.
    Selected,
    /// A meter or slider groove and its lit fill.
    Well,
    Fill,
    ToggleOn,
    ToggleOff,
    TitlePlate,
}

impl Surface {
    pub fn piece(self) -> &'static str {
        match self {
            Surface::Panel => "frame/modal",
            Surface::Strip => "lcd",
            Surface::Pod => "frame/pod",
            Surface::Button | Surface::ButtonQuiet | Surface::ButtonDanger | Surface::ButtonGo => "button/idle",
            Surface::Chip => "tab/idle",
            Surface::ChipOn => "tab/active",
            Surface::Selected => "button/focus",
            Surface::Well => "slider/track",
            Surface::Fill => "slider/fill",
            Surface::ToggleOn => "toggle/on",
            Surface::ToggleOff => "toggle/off",
            Surface::TitlePlate => "title_plate",
        }
    }
    /// The tint a kind of button gets over the gel (white = as drawn).
    pub fn tint(self) -> Color {
        match self {
            // The title's letters: R for the main button, e for quiet, n for go.
            Surface::Button => crate::ui::rgb(crate::ui::HUES[0]),
            Surface::ButtonQuiet => crate::ui::rgb(crate::ui::HUES[4]),
            Surface::ButtonDanger => crate::ui::rgb(0xff3b5c),
            Surface::ButtonGo => crate::ui::rgb(crate::ui::HUES[2]),
            Surface::Selected => crate::ui::rgb(crate::ui::HUES[1]),
            _ => Color::WHITE,
        }
    }
    /// Padding that keeps content on the piece's face (clear of chrome, fins and shadow).
    pub fn padding(self) -> UiRect {
        let px = |l: f32, r: f32, t: f32, b: f32| UiRect::new(Val::Px(l), Val::Px(r), Val::Px(t), Val::Px(b));
        match self {
            Surface::Panel => px(28.0, 32.0, 48.0, 32.0),
            Surface::Pod => px(32.0, 30.0, 48.0, 32.0),
            Surface::Strip => px(26.0, 20.0, 12.0, 18.0),
            Surface::Button | Surface::ButtonQuiet | Surface::ButtonDanger | Surface::ButtonGo | Surface::Selected => px(26.0, 30.0, 9.0, 15.0),
            Surface::Chip | Surface::ChipOn => px(22.0, 24.0, 6.0, 9.0),
            Surface::Well => px(9.0, 9.0, 9.0, 12.0),
            Surface::TitlePlate => px(84.0, 30.0, 9.0, 15.0),
            _ => UiRect::ZERO,
        }
    }
}

impl Skin {
    /// A surface in colourway `cw`: its image (tinted) and the `SkinImage` that keeps it on the
    /// theme. Spawn both on the node.
    pub fn surface(&self, cw: usize, s: Surface) -> (ImageNode, SkinImage) {
        let mut img = self.image_node(cw, s.piece());
        img.color = s.tint();
        (img, SkinImage::new(s.piece()))
    }
}

/// Colour roles of a colourway (text and tints follow the theme).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Text,
    TextDark,
    Lcd,
    LcdBg,
    Accent,
    Accent2,
    Led,
    Glass,
}

/// The active colourway (index into `Skin::manifest.colourways`). Change it at runtime; every
/// skinned node, text and readout follows.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkinTheme {
    pub colourway: usize,
}

impl SkinTheme {
    pub fn next(&mut self, skin: &Skin) {
        self.colourway = (self.colourway + 1) % skin.manifest.colourways.len();
    }
    pub fn set(&mut self, skin: &Skin, name: &str) -> bool {
        match skin.manifest.colourway_index(name) {
            Some(i) => {
                self.colourway = i;
                true
            }
            None => false,
        }
    }
}

/// A node drawn with a skin piece; the `ImageNode` follows the piece and the theme.
#[derive(Component, Clone, Debug)]
pub struct SkinImage {
    pub piece: String,
}

impl SkinImage {
    pub fn new(piece: impl Into<String>) -> Self {
        Self { piece: piece.into() }
    }
}

/// Text that takes a colourway colour.
#[derive(Component, Clone, Copy, Debug)]
pub struct SkinText(pub Role);

/// An interactive skin widget.
#[derive(Component, Clone, Debug)]
pub struct SkinWidget {
    pub kind: SkinKind,
    pub action: String,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SkinKind {
    Button,
    Toggle(bool),
    Slider { value: f64, min: f64, max: f64, step: f64 },
    /// One tab of a [`SkinTabs`] row (`group`), index `idx`.
    Tab { group: Entity, idx: usize },
    Nub(NubKind),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NubKind {
    Close,
    Min,
}

/// How a widget looks right now. `force` pins a look (demos, tutorials, screenshots).
#[derive(Component, Clone, Debug)]
pub struct SkinState {
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub force: Option<Look>,
    /// Seconds since the glint started (negative: none running).
    pub glint: f32,
    /// Squash spring: current scale and velocity.
    pub squash: Vec2,
    pub squash_v: Vec2,
}

impl Default for SkinState {
    fn default() -> Self {
        Self { hovered: false, pressed: false, focused: false, force: None, glint: -1.0, squash: Vec2::ONE, squash_v: Vec2::ZERO }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Idle,
    Hover,
    Pressed,
    Focus,
    Disabled,
}

/// A tab row's selection.
#[derive(Component, Clone, Debug)]
pub struct SkinTabs {
    pub selected: usize,
    pub action: String,
}

/// The rect controller navigation uses: the piece's face in window logical px (no shadow,
/// glow or fins). Updated every frame for every visible [`SkinWidget`].
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct SkinFocusRect(pub Rect);

/// Which widget has focus (controller / keyboard). Set it from code; the widget shows its
/// focus look and the focus brackets frame its [`SkinFocusRect`].
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct SkinFocus {
    pub focused: Option<Entity>,
}

impl SkinFocus {
    pub fn set(&mut self, e: Option<Entity>) {
        self.focused = e;
    }
}

/// An LCD readout: text in the dot-matrix font at `scale` (1.0 = 24x32 px cells).
#[derive(Component, Clone, Debug)]
pub struct SkinReadout {
    pub text: String,
    pub scale: f32,
    pub(crate) row: Entity,
    pub(crate) built: Option<(String, usize)>,
}

impl SkinReadout {
    pub fn set(&mut self, s: impl Into<String>) {
        let s = s.into();
        if s != self.text {
            self.text = s;
        }
    }
}

/// A readout that shows a slider's value.
#[derive(Component, Clone, Copy, Debug)]
pub struct SkinValueReadout(pub Entity);

/// A shell (window frame) root.
#[derive(Component, Clone, Copy, Debug)]
pub struct SkinShell {
    pub kind: ShellKind,
    /// While visible, only widgets inside the top modal shell take pointer input.
    pub modal: bool,
}

/// The unfold (open) / fold (close) animation of a shell.
#[derive(Component, Clone, Copy, Debug)]
pub struct SkinOpen {
    pub t: f32,
    pub dur: f32,
    pub closing: bool,
}

/// The skinned cursor (follows the pointer; hidden with no pointer).
#[derive(Component)]
pub struct SkinCursor;

/// Sent when a widget is used (pointer, `SkinCommand::Activate`, `Nudge`).
#[derive(Message, Clone, Debug)]
pub struct SkinEvent {
    pub action: String,
    pub value: SkinValue,
    pub entity: Entity,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SkinValue {
    Pressed,
    Toggle(bool),
    Slider(f64),
    Choice(usize),
}

/// Drive widgets from code (controller layer, tests).
#[derive(Message, Clone, Copy, Debug)]
pub enum SkinCommand {
    /// Press it (button, nub), flip it (toggle), select it (tab).
    Activate(Entity),
    /// Left/right on a slider (a step) or a tab (the neighbour tab).
    Nudge(Entity, i32),
    Focus(Option<Entity>),
}

/// The pointer as the skin sees it.
#[derive(Resource, Default, Debug)]
pub struct SkinPointer {
    /// Last pointer position (window logical px).
    pub pos: Option<Vec2>,
    pub hovered: Option<Entity>,
    pub pressed: Option<Entity>,
    pub dragging: Option<Entity>,
    /// A press landed on a skin widget (the game should not take it).
    pub over_ui: bool,
    touch: Option<u64>,
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct SkinSet;

/// Loads the skin and runs its widgets.
pub struct SkinPlugin;

impl Plugin for SkinPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SkinTheme>()
            .init_resource::<adopt::HouseArt>()
            .add_systems(PostUpdate, (adopt::adopt_house, adopt::pad_to_face, adopt::ink_text, adopt::pixel_shapes).chain().before(bevy::ui::UiSystems::Prepare))
            .init_resource::<SkinFocus>()
            .init_resource::<SkinPointer>()
            .add_message::<SkinEvent>()
            .add_message::<SkinCommand>()
            .add_systems(PreStartup, load_skin)
            // The skin's own focus brackets only where nothing else draws focus: in the game the
            // controls layer's ring (controls/focus.rs, drawn with these brackets) is the one.
            .add_systems(Startup, systems::spawn_focus_ring.run_if(not(resource_exists::<crate::controls::focus::FocusState>)))
            .add_systems(
                Update,
                (
                    systems::pointer,
                    systems::commands,
                    systems::looks,
                    systems::juice,
                    systems::sliders,
                    systems::readouts,
                    systems::open_close,
                    systems::focus_rects,
                    systems::focus_ring,
                    systems::cursor,
                    systems::theme_images,
                    systems::theme_text,
                )
                    .chain()
                    .in_set(SkinSet),
            );
    }
}

/// Decode a PNG into an sRGB texture for the renderer.
pub fn decode_png(bytes: &[u8]) -> Image {
    Image::from_buffer(bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::nearest(), RenderAssetUsages::RENDER_WORLD).expect("skin atlas png")
}

fn scanline_tile() -> Image {
    // Rows: clear, clear, dark, half-dark. Tiled over the LCD face.
    let mut data = Vec::with_capacity(4 * 4 * 4);
    for row in 0..4 {
        let a = [0u8, 0, 110, 45][row];
        for _ in 0..4 {
            data.extend_from_slice(&[0, 0, 0, a]);
        }
    }
    let mut img = Image::new(Extent3d { width: 4, height: 4, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    img.sampler = ImageSampler::nearest();
    img
}

pub fn load_skin(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut fonts: ResMut<Assets<Font>>) {
    let manifest = Manifest::embedded();
    let atlases = manifest
        .colourways
        .iter()
        .map(|c| {
            let bytes = manifest::ATLASES.iter().find(|(n, _)| *n == c.name).map(|(_, b)| *b).expect("atlas for colourway");
            images.add(decode_png(bytes))
        })
        .collect();
    let skin = Skin { atlases, mask: AlphaMask::embedded(), scanlines: images.add(scanline_tile()), fonts: crate::hud::font(&mut fonts), manifest };
    commands.insert_resource(skin);
}

/// Fold a shell away and despawn it when the animation ends.
pub fn close_shell(commands: &mut Commands, shell: Entity) {
    commands.entity(shell).insert(SkinOpen { t: 0.0, dur: 0.28, closing: true });
}
