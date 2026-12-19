//! Widget constructors. `SkinKit` is a `SystemParam`: any system can take `mut kit: SkinKit`.
//! Every constructor parents the new node under `parent` and returns its entity.

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    text::{FontSize, FontSource, FontWeight},
    ui::{UiTransform, widget::TextShadow},
};

use super::{
    NubKind, Role, Skin, SkinFocusRect, SkinImage, SkinKind, SkinOpen, SkinReadout, SkinShell, SkinState, SkinTabs, SkinText, SkinTheme,
    SkinValueReadout, SkinWidget,
};

/// The three shell shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    /// The main menu shell: grille hood top-left, spoiler top-right, fin bottom-right.
    Main,
    /// The tall side pod: antenna, spine vents, sub-woofer grille.
    Pod,
    /// The modal: chamfered corners, racing stripes, a nub socket top-right.
    Modal,
}

impl ShellKind {
    pub fn piece(self) -> &'static str {
        match self {
            ShellKind::Main => "frame/main",
            ShellKind::Pod => "frame/pod",
            ShellKind::Modal => "frame/modal",
        }
    }
    /// Where a title plate sits on the frame (left, top), clear of the corner decorations.
    fn title_at(self) -> (f32, f32) {
        match self {
            ShellKind::Main => (170.0, 4.0),
            ShellKind::Pod => (66.0, 14.0),
            ShellKind::Modal => (66.0, 0.0),
        }
    }
}

/// A shell's parts: the frame root and the content column inside its face.
#[derive(Clone, Copy, Debug)]
pub struct Shell {
    pub root: Entity,
    pub content: Entity,
    pub title: Option<Entity>,
}

#[derive(SystemParam)]
pub struct SkinKit<'w, 's> {
    pub commands: Commands<'w, 's>,
    pub skin: Res<'w, Skin>,
    pub theme: Res<'w, SkinTheme>,
}

impl SkinKit<'_, '_> {
    fn cw(&self) -> usize {
        self.theme.colourway
    }
    fn attach(&mut self, parent: Option<Entity>, e: Entity) -> Entity {
        if let Some(p) = parent {
            self.commands.entity(p).add_child(e);
        }
        e
    }
    /// Any piece as a plain node (decor, a custom frame).
    pub fn piece(&mut self, parent: Option<Entity>, piece: &str, node: Node) -> Entity {
        let img = self.skin.image_node(self.cw(), piece);
        let e = self.commands.spawn((node, img, SkinImage::new(piece))).id();
        self.attach(parent, e)
    }

    /// Label text in the display face (upper-cased, the skin's voice), coloured by role.
    pub fn text(&mut self, parent: Entity, s: &str, size: f32, role: Role) -> Entity {
        let color = self.skin.colour(self.cw(), role);
        let e = self
            .commands
            .spawn((
                Text::new(s.to_uppercase()),
                TextFont { font: FontSource::Handle(self.skin.fonts.title.clone()), font_size: FontSize::Px(size), weight: FontWeight(800), ..default() },
                TextColor(color),
                TextShadow { offset: Vec2::new(1.5, 2.5), color: Color::BLACK.with_alpha(0.85) },
                SkinText(role),
            ))
            .id();
        self.commands.entity(parent).add_child(e);
        e
    }
    pub fn label(&mut self, parent: Entity, s: &str) -> Entity {
        self.text(parent, s, 20.0, Role::Text)
    }

    pub fn row(&mut self, parent: Entity, gap: f32) -> Entity {
        let e = self.commands.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(gap), row_gap: Val::Px(gap), align_items: AlignItems::Center, flex_wrap: FlexWrap::Wrap, ..default() }).id();
        self.commands.entity(parent).add_child(e);
        e
    }
    pub fn col(&mut self, parent: Entity, gap: f32) -> Entity {
        let e = self.commands.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(gap), align_items: AlignItems::Stretch, ..default() }).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    /// A window shell. `node` positions and sizes it (absolute when `parent` is None); padding is
    /// set from the frame's face so content sits inside the glass. It unfolds when spawned.
    pub fn shell(&mut self, parent: Option<Entity>, kind: ShellKind, mut node: Node, title: Option<&str>) -> Shell {
        let p = self.skin.piece(kind.piece()).cloned().expect("shell piece");
        let [fl, ft, fr, fb] = p.face;
        let title_room = if title.is_some() { 66.0f32 } else { 0.0 };
        node.padding = UiRect::new(Val::Px(fl + 12.0), Val::Px(fr + 12.0), Val::Px((ft + 10.0).max(title_room)), Val::Px(fb + 12.0));
        node.min_width = Val::Px(p.min[0]);
        node.min_height = Val::Px(p.min[1]);
        node.flex_direction = FlexDirection::Column;
        if parent.is_none() {
            node.position_type = PositionType::Absolute;
        }
        let img = self.skin.image_node(self.cw(), kind.piece());
        let root = self
            .commands
            .spawn((node, img, SkinImage::new(kind.piece()), SkinShell { kind, modal: kind == ShellKind::Modal }, SkinOpen { t: 0.0, dur: 0.5, closing: false }, UiTransform::from_scale(Vec2::new(0.1, 0.03))))
            .id();
        self.attach(parent, root);
        let content = self.commands.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), flex_grow: 1.0, ..default() }).id();
        self.commands.entity(root).add_child(content);
        let title = title.map(|t| {
            let (x, y) = kind.title_at();
            self.plate(root, t, Node { position_type: PositionType::Absolute, left: Val::Px(x), top: Val::Px(y), ..default() })
        });
        Shell { root, content, title }
    }

    /// A slanted chrome title plate with an inlay; the label sits in the inlay.
    pub fn title_plate(&mut self, parent: Entity, label: &str) -> Entity {
        self.plate(parent, label, Node::default())
    }
    fn plate(&mut self, parent: Entity, label: &str, node: Node) -> Entity {
        let img = self.skin.image_node(self.cw(), "title_plate");
        let node = Node { padding: UiRect::new(Val::Px(42.0), Val::Px(48.0), Val::Px(11.0), Val::Px(19.0)), min_height: Val::Px(56.0), min_width: Val::Px(160.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..node };
        let e = self.commands.spawn((node, img, SkinImage::new("title_plate"))).id();
        self.commands.entity(parent).add_child(e);
        self.text(e, label, 24.0, Role::Text);
        e
    }

    fn widget(&mut self, parent: Entity, piece: &str, node: Node, w: SkinWidget) -> Entity {
        let img = self.skin.image_node(self.cw(), piece);
        let e = self.commands.spawn((node, img, SkinImage::new(piece), w, SkinState::default(), SkinFocusRect::default(), UiTransform::IDENTITY)).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    /// A gel button with a chrome rim. `width` None = sized by its label.
    pub fn button(&mut self, parent: Entity, label: &str, action: &str) -> Entity {
        self.button_with(parent, label, action, None, false)
    }
    pub fn button_with(&mut self, parent: Entity, label: &str, action: &str, width: Option<f32>, disabled: bool) -> Entity {
        // The pill is y 8..46 of the 60 px piece (the rest is shadow): pad so the label centres on it.
        let node = Node {
            padding: UiRect::new(Val::Px(30.0), Val::Px(36.0), Val::Px(8.0), Val::Px(14.0)),
            height: Val::Px(60.0),
            min_width: Val::Px(120.0),
            width: width.map(Val::Px).unwrap_or(Val::Auto),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        };
        let b = self.widget(parent, "button/idle", node, SkinWidget { kind: SkinKind::Button, action: action.into(), disabled });
        self.text(b, label, 22.0, if disabled { Role::TextDark } else { Role::Text });
        b
    }

    /// A chrome rocker toggle with an LED.
    pub fn toggle(&mut self, parent: Entity, on: bool, action: &str) -> Entity {
        let node = Node { width: Val::Px(88.0), height: Val::Px(44.0), flex_shrink: 0.0, ..default() };
        self.widget(parent, if on { "toggle/on" } else { "toggle/off" }, node, SkinWidget { kind: SkinKind::Toggle(on), action: action.into(), disabled: false })
    }

    /// A fader: chrome groove, lit fill, a chrome cap. `width` of the track in px.
    #[allow(clippy::too_many_arguments)]
    pub fn slider(&mut self, parent: Entity, value: f64, min: f64, max: f64, step: f64, action: &str, width: f32) -> Entity {
        let p = self.skin.piece("slider/track").cloned().expect("slider/track");
        let node = Node { width: Val::Px(width), height: Val::Px(34.0), flex_shrink: 0.0, ..default() };
        let s = self.widget(parent, "slider/track", node, SkinWidget { kind: SkinKind::Slider { value, min, max, step }, action: action.into(), disabled: false });
        let [l, t, r, b] = p.face;
        let channel = self
            .commands
            .spawn(Node { position_type: PositionType::Absolute, left: Val::Px(l), right: Val::Px(r), top: Val::Px(t), bottom: Val::Px(b), ..default() })
            .id();
        self.commands.entity(s).add_child(channel);
        let k = ((value - min) / (max - min)).clamp(0.0, 1.0) as f32;
        let fill_img = self.skin.image_node(self.cw(), "slider/fill");
        let fill = self.commands.spawn((Node { width: Val::Percent(k * 100.0), height: Val::Percent(100.0), ..default() }, fill_img, SkinImage::new("slider/fill"))).id();
        let knob_img = self.skin.image_node(self.cw(), "slider/knob_idle");
        let knob = self
            .commands
            .spawn((
                Node { position_type: PositionType::Absolute, left: Val::Percent(k * 100.0), top: Val::Px(-17.0), width: Val::Px(34.0), height: Val::Px(46.0), margin: UiRect::left(Val::Px(-15.0)), ..default() },
                knob_img,
                SkinImage::new("slider/knob_idle"),
            ))
            .id();
        self.commands.entity(channel).add_children(&[fill, knob]);
        self.commands.entity(s).insert(super::systems::SliderParts { fill, knob });
        s
    }

    /// A labelled slider with an LCD value readout: "VOLUME [=====|   ] 080%".
    #[allow(clippy::too_many_arguments)]
    pub fn slider_row(&mut self, parent: Entity, label: &str, value: f64, min: f64, max: f64, step: f64, action: &str) -> Entity {
        let row = self.row(parent, 14.0);
        let l = self.label(row, label);
        self.commands.entity(l).insert(Node { min_width: Val::Px(96.0), ..default() });
        let s = self.slider(row, value, min, max, step, action, 170.0);
        let ro = self.readout_scaled(row, &super::systems::slider_text(value, min, max), 4, 0.6);
        self.commands.entity(ro).insert(SkinValueReadout(s));
        s
    }

    /// A labelled toggle: "SOUND ........ [rocker]".
    pub fn toggle_row(&mut self, parent: Entity, label: &str, on: bool, action: &str) -> Entity {
        let row = self.row(parent, 14.0);
        let l = self.label(row, label);
        self.commands.entity(l).insert(Node { min_width: Val::Px(96.0), ..default() });
        self.toggle(row, on, action)
    }

    /// A row of tabs; sends `Choice(i)` with `action`.
    pub fn tabs(&mut self, parent: Entity, labels: &[&str], selected: usize, action: &str) -> Entity {
        let row = self.commands.spawn((Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(0.0), align_items: AlignItems::End, ..default() }, SkinTabs { selected, action: action.into() })).id();
        self.commands.entity(parent).add_child(row);
        for (i, l) in labels.iter().enumerate() {
            let node = Node { padding: UiRect::new(Val::Px(28.0), Val::Px(30.0), Val::Px(6.0), Val::Px(10.0)), height: Val::Px(42.0), min_width: Val::Px(112.0), margin: UiRect::left(Val::Px(if i == 0 { 0.0 } else { -14.0 })), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() };
            let t = self.widget(row, if i == selected { "tab/active" } else { "tab/idle" }, node, SkinWidget { kind: SkinKind::Tab { group: row, idx: i }, action: action.into(), disabled: false });
            self.text(t, l, 17.0, Role::Text);
        }
        row
    }

    /// A round window nub (close or minimise).
    pub fn nub(&mut self, parent: Entity, kind: NubKind, action: &str) -> Entity {
        let piece = match kind {
            NubKind::Close => "nub/close_idle",
            NubKind::Min => "nub/min_idle",
        };
        let node = Node { width: Val::Px(28.0), height: Val::Px(28.0), flex_shrink: 0.0, ..default() };
        self.widget(parent, piece, node, SkinWidget { kind: SkinKind::Nub(kind), action: action.into(), disabled: false })
    }

    /// Close and minimise nubs in a modal shell's socket (top-right).
    pub fn shell_nubs(&mut self, shell: Entity, close: &str, min: Option<&str>) -> Entity {
        let row = self.commands.spawn(Node { position_type: PositionType::Absolute, right: Val::Px(30.0), top: Val::Px(8.0), column_gap: Val::Px(-2.0), flex_direction: FlexDirection::Row, ..default() }).id();
        self.commands.entity(shell).add_child(row);
        if let Some(m) = min {
            self.nub(row, NubKind::Min, m);
        }
        self.nub(row, NubKind::Close, close);
        row
    }

    /// An LCD readout `chars` wide in the dot-matrix font (scale 0.75: 18x24 px cells, legible
    /// on a 1280x800 Deck screen; 0.5 is the floor).
    pub fn readout(&mut self, parent: Entity, text: &str, chars: usize) -> Entity {
        self.readout_scaled(parent, text, chars, 2.0 / 3.0)
    }
    pub fn readout_scaled(&mut self, parent: Entity, text: &str, chars: usize, scale: f32) -> Entity {
        let p = self.skin.piece("lcd").cloned().expect("lcd");
        let [fl, ft, fr, fb] = p.face;
        let cell = self.skin.manifest.font.cell;
        let (gw, gh) = (cell[0] as f32 * scale, cell[1] as f32 * scale);
        let w = chars as f32 * gw + fl + fr + 10.0;
        let h = (gh + ft + fb + 6.0).max(64.0);
        let img = self.skin.image_node(self.cw(), "lcd");
        let root = self.commands.spawn((Node { width: Val::Px(w), height: Val::Px(h), flex_shrink: 0.0, ..default() }, img, SkinImage::new("lcd"))).id();
        self.commands.entity(parent).add_child(root);
        let face_h = h - ft - fb;
        let row = self
            .commands
            .spawn(Node {
                position_type: PositionType::Absolute,
                left: Val::Px(fl + 5.0),
                top: Val::Px(ft + (face_h - gh) * 0.5),
                height: Val::Px(gh),
                flex_direction: FlexDirection::Row,
                ..default()
            })
            .id();
        // CRT scanlines and a slow refresh bar over the face.
        let scan = self
            .commands
            .spawn((
                Node { position_type: PositionType::Absolute, left: Val::Px(fl - 2.0), right: Val::Px(fr - 2.0), top: Val::Px(ft - 2.0), bottom: Val::Px(fb - 2.0), overflow: Overflow::clip(), ..default() },
                ImageNode { image: self.skin.scanlines.clone(), image_mode: bevy::ui::widget::NodeImageMode::Tiled { tile_x: true, tile_y: true, stretch_value: 1.0 }, ..default() },
                super::systems::Scanlines,
            ))
            .id();
        let bar = self.commands.spawn((Node { position_type: PositionType::Absolute, left: Val::Px(0.0), right: Val::Px(0.0), height: Val::Px(7.0), top: Val::Px(0.0), ..default() }, BackgroundColor(Color::WHITE.with_alpha(0.07)), super::systems::RefreshBar)).id();
        self.commands.entity(scan).add_child(bar);
        self.commands.entity(scan).insert(Visibility::Hidden);
        self.commands.entity(root).add_children(&[row, scan]);
        self.commands.entity(root).insert(SkinReadout { text: text.into(), scale, row, built: None });
        root
    }

    /// A controller button glyph (`pad/<name>`: face_a, face_cross, lb, rt, dpad_up, stick_l,
    /// start, ... see `assets/skin/skin.json`). Sized `size` px square.
    pub fn pad_glyph(&mut self, parent: Entity, name: &str, size: f32) -> Entity {
        let piece = format!("pad/{name}");
        let img = self.skin.image_node(self.cw(), &piece);
        let e = self.commands.spawn((Node { width: Val::Px(size), height: Val::Px(size), flex_shrink: 0.0, ..default() }, img, SkinImage::new(piece))).id();
        self.commands.entity(parent).add_child(e);
        e
    }

    /// The skinned pointer (top of everything).
    pub fn cursor(&mut self) -> Entity {
        let img = self.skin.image_node(self.cw(), "cursor");
        self.commands
            .spawn((Node { position_type: PositionType::Absolute, width: Val::Px(32.0), height: Val::Px(36.0), ..default() }, img, SkinImage::new("cursor"), GlobalZIndex(100), Visibility::Hidden, super::SkinCursor))
            .id()
    }
}
