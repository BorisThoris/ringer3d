//! The screens' small UI kit: the house fonts and script-drawn panels/buttons (art.rs), a
//! backdrop, a coin, and pointer taps hit-tested against UI nodes the way input.rs does it
//! (so synthetic input and real input take the same road, with or without a window).

use bevy::{
    input::{
        ButtonState, InputSystems,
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

use crate::art::{self, Canvas, INK, Rgba, circle, ring};

pub const CREAM: u32 = 0xfff4df;
pub const YELLOW: u32 = 0xffd23f;
pub const ORANGE: u32 = 0xff7a2a;
pub const BLUE: u32 = 0x3d9bff;
pub const GREEN: u32 = 0x3ddc84;
pub const GREY: u32 = 0xb9c1d0;
pub const PLUM: u32 = 0x3a2c52;

pub fn color(hex: u32) -> Color {
    Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub fn ink() -> Color {
    color(INK)
}

/// Pointer taps for the screens, read once per frame before anyone swallows them.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct UiPointerSet;

#[derive(Resource, Default, Debug)]
pub struct UiPointer {
    pub cursor: Vec2,
    pub press: Option<Vec2>,
    /// A release this frame: (pressed at, released at), logical px.
    pub tap: Option<(Vec2, Vec2)>,
    touch: Option<u64>,
}

pub struct KitPlugin;

impl Plugin for KitPlugin {
    fn build(&self, app: &mut App) {
        if app.world().contains_resource::<UiPointer>() {
            return;
        }
        app.init_resource::<UiPointer>().add_systems(
            PreUpdate,
            read_pointer
                .in_set(UiPointerSet)
                .after(InputSystems)
                .run_if(resource_exists::<Messages<CursorMoved>>).run_if(resource_exists::<Messages<MouseButtonInput>>).run_if(resource_exists::<Messages<TouchInput>>),
        );
        app.add_systems(Startup, make_kit).add_plugins(super::nav::NavPlugin);
    }
}

fn read_pointer(mut p: ResMut<UiPointer>, mut cursor: MessageReader<CursorMoved>, mut buttons: MessageReader<MouseButtonInput>, mut touches: MessageReader<TouchInput>) {
    p.tap = None;
    for c in cursor.read() {
        p.cursor = c.position;
    }
    for b in buttons.read() {
        if b.button != MouseButton::Left {
            continue;
        }
        match b.state {
            ButtonState::Pressed => p.press = Some(p.cursor),
            ButtonState::Released => {
                if let Some(from) = p.press.take() {
                    p.tap = Some((from, p.cursor));
                }
            }
        }
    }
    for t in touches.read() {
        match t.phase {
            TouchPhase::Started if p.touch.is_none() => {
                p.touch = Some(t.id);
                p.press = Some(t.position);
            }
            TouchPhase::Ended if p.touch == Some(t.id) => {
                p.touch = None;
                if let Some(from) = p.press.take() {
                    p.tap = Some((from, t.position));
                }
            }
            TouchPhase::Canceled if p.touch == Some(t.id) => {
                p.touch = None;
                p.press = None;
            }
            _ => {}
        }
    }
}

/// Whether this frame's tap pressed and released on this node.
pub fn tapped(p: &UiPointer, node: &ComputedNode, t: &UiGlobalTransform, vis: &InheritedVisibility) -> bool {
    let Some((a, b)) = p.tap else { return false };
    let inside = |q: Vec2| node.contains_point(*t, q / node.inverse_scale_factor());
    vis.get() && inside(a) && inside(b)
}

/// A node's centre in logical px (for synthetic taps).
pub fn centre(node: &ComputedNode, t: &UiGlobalTransform) -> Vec2 {
    t.translation * node.inverse_scale_factor()
}

/// SKIN: every look the economy and online screens use comes from this resource (panels,
/// buttons, wells, meter, coin, backdrop, fonts) and the `button`/`sliced`/`title`/`body` helpers
/// below. A skin replaces these handles / helpers; the screens only lay them out.
#[derive(Resource, Clone)]
pub struct Kit {
    pub title: Handle<Font>,
    pub body: Handle<Font>,
    pub panel: Handle<Image>,
    pub panel_hi: Handle<Image>,
    pub dark: Handle<Image>,
    pub orange: Handle<Image>,
    pub blue: Handle<Image>,
    pub green: Handle<Image>,
    pub grey: Handle<Image>,
    pub coin: Handle<Image>,
    pub backdrop: Handle<Image>,
    pub well: Handle<Image>,
    pub meter: Handle<Image>,
}

pub fn make_kit(mut commands: Commands, images: Option<ResMut<Assets<Image>>>, fonts: Option<ResMut<Assets<Font>>>, have: Option<Res<Kit>>, mut house: Option<ResMut<crate::skin::adopt::HouseArt>>) {
    let (Some(mut images), Some(mut fonts)) = (images, fonts) else { return };
    if have.is_some() {
        return;
    }
    let f = crate::hud::font(&mut fonts);
    let kit = Kit {
        title: f.title,
        body: f.body,
        panel: images.add(art::panel(CREAM)),
        panel_hi: images.add(art::panel(YELLOW)),
        dark: images.add(art::panel(PLUM)),
        orange: images.add(art::panel(ORANGE)),
        blue: images.add(art::panel(BLUE)),
        green: images.add(art::panel(GREEN)),
        grey: images.add(art::panel(GREY)),
        coin: images.add(coin_icon()),
        backdrop: images.add(backdrop()),
        well: images.add(art::well()),
        meter: images.add(art::meter_fill()),
    };
    use crate::skin::Surface as S;
    crate::skin::adopt::register(
        &mut house,
        &[(&kit.panel, S::Panel), (&kit.panel_hi, S::ChipOn), (&kit.dark, S::Strip), (&kit.orange, S::Button), (&kit.blue, S::Button), (&kit.green, S::ButtonGo), (&kit.grey, S::ButtonQuiet), (&kit.well, S::Well), (&kit.meter, S::Fill)],
    );
    commands.insert_resource(kit);
}

pub fn sliced(image: Handle<Image>) -> ImageNode {
    ImageNode {
        image,
        image_mode: NodeImageMode::Sliced(TextureSlicer { border: BorderRect::all(art::SLICE), center_scale_mode: SliceScaleMode::Stretch, sides_scale_mode: SliceScaleMode::Stretch, max_corner_scale: 1.0 }),
        visual_box: VisualBox::BorderBox,
        ..default()
    }
}

pub fn title(kit: &Kit, size: f32, col: Color, s: &str) -> impl Bundle {
    (Text::new(s), TextFont { font: FontSource::Handle(kit.title.clone()), font_size: FontSize::Px(size), weight: FontWeight(800), ..default() }, TextColor(col))
}

pub fn body(kit: &Kit, size: f32, col: Color, s: &str) -> impl Bundle {
    (Text::new(s), TextFont { font: FontSource::Handle(kit.body.clone()), font_size: FontSize::Px(size), weight: FontWeight(700), ..default() }, TextColor(col))
}

pub fn shadow() -> TextShadow {
    TextShadow { offset: Vec2::new(2.0, 3.0), color: ink() }
}

/// A script-drawn button with a label; `marker` says what it does.
pub fn button(commands: &mut Commands, kit: &Kit, img: &Handle<Image>, label: &str, size: f32, marker: impl Bundle) -> Entity {
    let light = *img == kit.panel || *img == kit.panel_hi || *img == kit.grey;
    let b = commands.spawn((Node { padding: UiRect::axes(Val::Px(size * 1.1), Val::Px(size * 0.45)), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }, sliced(img.clone()), marker)).id();
    let t = if light { commands.spawn(title(kit, size, ink(), label)).id() } else { commands.spawn((title(kit, size, color(CREAM), label), shadow())).id() };
    commands.entity(b).add_child(t);
    b
}

/// A coin: gold disc, inner ring, a struck star.
pub fn coin_icon() -> Image {
    let mut c = Canvas::new(96, 96);
    let ctr = Vec2::new(46.0, 46.0);
    let gold = Rgba::hex(0xffc83c);
    let deep = Rgba::hex(0xe8961e);
    c.inked(move |p| circle(p, ctr, 36.0), 5.0, Vec2::new(3.0, 4.0), move |p| gold.mix(deep, ((p.y - 12.0) / 70.0).clamp(0.0, 1.0)));
    c.fill(move |p| ring(p, ctr, 26.0, 2.5), move |_| deep);
    let star = move |p: Vec2| {
        let q = p - ctr;
        let a = q.y.atan2(q.x);
        let r = 15.0 * (0.62 + 0.38 * (2.5 * a + 1.57).cos().abs().powf(0.6));
        q.length() - r
    };
    c.fill(star, |_| Rgba::hex(0xfff0a0));
    c.fill(move |p| circle(p, ctr + Vec2::new(-14.0, -16.0), 6.0), |_| Rgba::hex(0xffffff).a(0.8));
    c.image()
}

/// The screens' backdrop: a warm plum-to-violet wash with soft polka dots (16:9, stretched).
pub fn backdrop() -> Image {
    let (w, h) = (320u32, 180u32);
    let mut c = Canvas::new(w, h);
    let top = Rgba::hex(0x4b2f6e);
    let bottom = Rgba::hex(0x1f1633);
    let warm = Rgba::hex(0xff7a2a);
    c.fill(
        |_| -1.0,
        move |p| {
            let t = (p.y / h as f32).clamp(0.0, 1.0);
            let base = top.mix(bottom, t);
            let glow = (1.0 - (p - Vec2::new(w as f32 * 0.5, h as f32 * 1.05)).length() / 220.0).clamp(0.0, 1.0);
            base.mix(warm, glow * glow * 0.35)
        },
    );
    for i in 0..60 {
        let x = ((i * 53) % w as i32) as f32 + 0.5 * (i % 3) as f32;
        let y = ((i * 97 + (i / 7) * 31) % h as i32) as f32;
        let r = 2.0 + (i % 4) as f32;
        c.fill(move |p| circle(p, Vec2::new(x, y), r), move |_| Rgba::hex(0xffffff).a(0.05 + 0.02 * (i % 3) as f32));
    }
    c.image()
}
