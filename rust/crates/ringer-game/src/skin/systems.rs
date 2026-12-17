//! The skin's systems: pointer (alpha-mask picking), commands, looks, juice, sliders, LCD
//! readouts, shell open/close, focus rects and brackets, cursor, theme swaps.

use bevy::{
    math::Affine2,
    input::{
        ButtonState,
        mouse::{MouseButton, MouseButtonInput},
        touch::{TouchInput, TouchPhase},
    },
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform, UiStack, UiTransform, widget::NodeImageMode},
    window::CursorMoved,
};

use super::{
    Look, NubKind, Skin, SkinCommand, SkinCursor, SkinEvent, SkinFocus, SkinFocusRect, SkinImage, SkinKind, SkinOpen, SkinPointer, SkinReadout,
    SkinShell, SkinState, SkinTabs, SkinText, SkinTheme, SkinValue, SkinValueReadout, SkinWidget,
};

#[derive(Component, Clone, Copy)]
pub struct SliderParts {
    pub fill: Entity,
    pub knob: Entity,
}
#[derive(Component)]
pub struct Scanlines;
#[derive(Component)]
pub struct RefreshBar;
#[derive(Component)]
pub struct FocusRing;
#[derive(Component)]
pub struct Glyph;

pub fn slider_text(v: f64, min: f64, max: f64) -> String {
    if min >= 0.0 && max <= 1.0 { format!("{:03}%", (v * 100.0).round() as i64) } else { format!("{v:.0}") }
}

fn snap(v: f64, min: f64, max: f64, step: f64) -> f64 {
    let v = if step > 0.0 { min + ((v - min) / step).round() * step } else { v };
    (v.clamp(min, max) * 1e6).round() / 1e6
}

// ---- pointer ------------------------------------------------------------------------------

/// A widget's window-space box: centre, size (logical px) and the inverse of its transform.
struct Live {
    e: Entity,
    piece: String,
    size: Vec2,
    inv: Affine2,
    isf: f32,
    mask: bool,
}

impl Live {
    fn local(&self, p: Vec2) -> Vec2 {
        // UI transforms are in physical px; the pointer is logical.
        let lp = self.inv.transform_point2(p / self.isf);
        lp * self.isf + self.size * 0.5
    }
}

type WidgetQ<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static SkinImage, &'static ComputedNode, &'static UiGlobalTransform, &'static InheritedVisibility, Has<SliderParts>),
    With<SkinWidget>,
>;

fn live_widgets(widgets: &WidgetQ, shells: &Query<(Entity, &SkinShell, &InheritedVisibility, Option<&SkinOpen>)>, parents: &Query<&ChildOf>, stack: &UiStack) -> Vec<Live> {
    // The top visible modal shell (by stack order), if any: only its widgets are live.
    let modal = shells
        .iter()
        .filter(|(_, s, v, o)| s.modal && v.get() && !o.is_some_and(|o| o.closing))
        .max_by_key(|(e, ..)| stack.uinodes.iter().position(|u| u == e).unwrap_or(0))
        .map(|(e, ..)| e);
    widgets
        .iter()
        .filter(|(_, _, n, _, v, _)| v.get() && n.size().x > 0.0)
        .filter(|(e, ..)| modal.is_none_or(|m| descends(*e, m, parents)))
        .filter_map(|(e, img, n, t, _, slider)| {
            let isf = n.inverse_scale_factor();
            Some(Live { e, piece: img.piece.clone(), size: n.size() * isf, inv: t.try_inverse()?, isf, mask: !slider })
        })
        .collect()
}

fn descends(mut e: Entity, root: Entity, parents: &Query<&ChildOf>) -> bool {
    for _ in 0..64 {
        if e == root {
            return true;
        }
        match parents.get(e) {
            Ok(p) => e = p.parent(),
            Err(_) => return false,
        }
    }
    false
}

/// The topmost live widget whose body (alpha mask) is under `p`.
fn hit(live: &[Live], skin: &Skin, stack: &UiStack, p: Vec2) -> Option<Entity> {
    let hits: Vec<Entity> = live
        .iter()
        .filter(|l| {
            let q = l.local(p);
            let inside = q.x >= 0.0 && q.y >= 0.0 && q.x < l.size.x && q.y < l.size.y;
            // Sliders take the whole groove plus slack above and below (the cap overhangs it).
            if !l.mask {
                let slack = l.local(p);
                return slack.x >= 0.0 && slack.x < l.size.x && slack.y >= -10.0 && slack.y < l.size.y + 6.0;
            }
            inside && skin.hit(&l.piece, l.size, q)
        })
        .map(|l| l.e)
        .collect();
    if hits.len() <= 1 {
        return hits.first().copied();
    }
    stack.uinodes.iter().rev().find(|u| hits.contains(u)).copied().or(hits.first().copied())
}

#[derive(Clone, Copy)]
enum P {
    Down(Vec2),
    Move(Vec2),
    Up(Vec2),
}

#[allow(clippy::too_many_arguments)]
pub fn pointer(
    mut cursor: MessageReader<CursorMoved>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut touches: MessageReader<TouchInput>,
    mut ptr: ResMut<SkinPointer>,
    skin: Res<Skin>,
    stack: Res<UiStack>,
    widgets: WidgetQ,
    shells: Query<(Entity, &SkinShell, &InheritedVisibility, Option<&SkinOpen>)>,
    parents: Query<&ChildOf>,
    mut ws: Query<&mut SkinWidget>,
    mut tabs: Query<&mut SkinTabs>,
    mut states: Query<&mut SkinState>,
    mut out: MessageWriter<SkinEvent>,
) {
    let mut evs = Vec::new();
    for c in cursor.read() {
        ptr.pos = Some(c.position);
        evs.push(P::Move(c.position));
    }
    for b in buttons.read() {
        if b.button == MouseButton::Left {
            if let Some(p) = ptr.pos {
                evs.push(if b.state == ButtonState::Pressed { P::Down(p) } else { P::Up(p) });
            }
        }
    }
    for t in touches.read() {
        match t.phase {
            TouchPhase::Started if ptr.touch.is_none() => {
                ptr.touch = Some(t.id);
                ptr.pos = Some(t.position);
                evs.push(P::Down(t.position));
            }
            TouchPhase::Moved if ptr.touch == Some(t.id) => evs.push(P::Move(t.position)),
            TouchPhase::Ended | TouchPhase::Canceled if ptr.touch == Some(t.id) => {
                ptr.touch = None;
                evs.push(P::Up(t.position));
            }
            _ => {}
        }
    }
    if evs.is_empty() {
        return;
    }
    let live = live_widgets(&widgets, &shells, &parents, &stack);
    for ev in evs {
        match ev {
            P::Move(p) => {
                ptr.hovered = hit(&live, &skin, &stack, p).filter(|e| ws.get(*e).is_ok_and(|w| !w.disabled));
                if let Some(e) = ptr.dragging {
                    slide_to(e, p, &live, &skin, &mut ws, &mut out);
                }
            }
            P::Down(p) => {
                let h = hit(&live, &skin, &stack, p).filter(|e| ws.get(*e).is_ok_and(|w| !w.disabled));
                ptr.hovered = h;
                ptr.pressed = h;
                ptr.over_ui = h.is_some();
                if let Some(e) = h {
                    if ws.get(e).is_ok_and(|w| matches!(w.kind, SkinKind::Slider { .. })) {
                        ptr.dragging = Some(e);
                        slide_to(e, p, &live, &skin, &mut ws, &mut out);
                    }
                }
            }
            P::Up(p) => {
                if let Some(e) = ptr.pressed.take() {
                    if ptr.dragging.take().is_none() && hit(&live, &skin, &stack, p) == Some(e) {
                        activate(e, &mut ws, &mut tabs, &mut out);
                    }
                }
                ptr.over_ui = false;
            }
        }
    }
    let (hovered, pressed) = (ptr.hovered, ptr.pressed);
    for (e, ..) in &widgets {
        if let Ok(mut s) = states.get_mut(e) {
            let h = hovered == Some(e);
            let p = pressed == Some(e);
            if s.hovered != h {
                s.hovered = h;
                if h {
                    s.glint = 0.0;
                }
            }
            if s.pressed != p {
                s.pressed = p;
            }
        }
    }
}

fn slide_to(e: Entity, p: Vec2, live: &[Live], skin: &Skin, ws: &mut Query<&mut SkinWidget>, out: &mut MessageWriter<SkinEvent>) {
    let Some(l) = live.iter().find(|l| l.e == e) else { return };
    let Ok(mut w) = ws.get_mut(e) else { return };
    let [fl, _, fr, _] = skin.piece("slider/track").map(|p| p.face).unwrap_or([13.0, 0.0, 15.0, 0.0]);
    let q = l.local(p);
    let action = w.action.clone();
    if let SkinKind::Slider { value, min, max, step } = &mut w.kind {
        let k = ((q.x - fl) / (l.size.x - fl - fr).max(1.0)).clamp(0.0, 1.0) as f64;
        let v = snap(*min + k * (*max - *min), *min, *max, *step);
        if v != *value {
            *value = v;
            out.write(SkinEvent { action, value: SkinValue::Slider(v), entity: e });
        }
    }
}

fn activate(e: Entity, ws: &mut Query<&mut SkinWidget>, tabs: &mut Query<&mut SkinTabs>, out: &mut MessageWriter<SkinEvent>) {
    let Ok(mut w) = ws.get_mut(e) else { return };
    if w.disabled {
        return;
    }
    let action = w.action.clone();
    let value = match &mut w.kind {
        SkinKind::Button | SkinKind::Nub(_) => SkinValue::Pressed,
        SkinKind::Toggle(on) => {
            *on = !*on;
            SkinValue::Toggle(*on)
        }
        SkinKind::Slider { .. } => return,
        SkinKind::Tab { group, idx } => {
            if let Ok(mut t) = tabs.get_mut(*group) {
                t.selected = *idx;
            }
            SkinValue::Choice(*idx)
        }
    };
    out.write(SkinEvent { action, value, entity: e });
}

/// `SkinCommand`s from code: activate, nudge, focus. Focus also mirrors onto `SkinState`.
#[allow(clippy::too_many_arguments)]
pub fn commands(
    mut cmds: MessageReader<SkinCommand>,
    mut focus: ResMut<SkinFocus>,
    mut ws: Query<&mut SkinWidget>,
    mut tabs: Query<&mut SkinTabs>,
    children: Query<&Children>,
    mut states: Query<(Entity, &mut SkinState)>,
    mut out: MessageWriter<SkinEvent>,
) {
    for c in cmds.read() {
        match *c {
            SkinCommand::Focus(e) => focus.focused = e,
            SkinCommand::Activate(e) => {
                if let Ok((_, mut s)) = states.get_mut(e) {
                    // A visible press for controller activation too.
                    s.squash_v += Vec2::new(1.6, -3.2);
                }
                activate(e, &mut ws, &mut tabs, &mut out)
            }
            SkinCommand::Nudge(e, dir) => {
                let Ok(mut w) = ws.get_mut(e) else { continue };
                let action = w.action.clone();
                match &mut w.kind {
                    SkinKind::Slider { value, min, max, step } => {
                        let st = if *step > 0.0 { *step } else { (*max - *min) / 20.0 };
                        let v = snap(*value + st * dir as f64, *min, *max, *step);
                        if v != *value {
                            *value = v;
                            out.write(SkinEvent { action, value: SkinValue::Slider(v), entity: e });
                        }
                    }
                    SkinKind::Tab { group, idx } => {
                        let (group, idx) = (*group, *idx);
                        let n = children.get(group).map(|c| c.len()).unwrap_or(1).max(1);
                        let next = (idx as i64 + dir as i64).rem_euclid(n as i64) as usize;
                        if let Ok(mut t) = tabs.get_mut(group) {
                            t.selected = next;
                        }
                        out.write(SkinEvent { action, value: SkinValue::Choice(next), entity: e });
                    }
                    _ => {}
                }
            }
        }
    }
    let f = focus.focused;
    for (e, mut s) in &mut states {
        let want = f == Some(e);
        if s.focused != want {
            s.focused = want;
            if want {
                s.glint = 0.0;
            }
        }
    }
}

// ---- looks --------------------------------------------------------------------------------

pub fn look(w: &SkinWidget, s: &SkinState) -> Look {
    if w.disabled {
        Look::Disabled
    } else if let Some(f) = s.force {
        f
    } else if s.pressed {
        Look::Pressed
    } else if s.hovered {
        Look::Hover
    } else if s.focused {
        Look::Focus
    } else {
        Look::Idle
    }
}

const GLINT_FRAME: f32 = 0.045;
const GLINT_EVERY: f32 = 2.6;

/// The piece a widget shows for its kind and look.
pub fn piece_for(w: &SkinWidget, s: &SkinState, tabs: &Query<&SkinTabs>) -> String {
    let lk = look(w, s);
    let st = match lk {
        Look::Idle => "idle",
        Look::Hover => "hover",
        Look::Pressed => "pressed",
        Look::Focus => "focus",
        Look::Disabled => "disabled",
    };
    match &w.kind {
        SkinKind::Button => {
            if matches!(lk, Look::Hover | Look::Focus) && s.glint >= 0.0 {
                let f = (s.glint / GLINT_FRAME) as usize;
                if f < 6 {
                    return format!("button/glint{f}");
                }
            }
            format!("button/{st}")
        }
        SkinKind::Toggle(on) => (if *on { "toggle/on" } else { "toggle/off" }).into(),
        SkinKind::Slider { .. } => "slider/track".into(),
        SkinKind::Tab { group, idx } => {
            if tabs.get(*group).is_ok_and(|t| t.selected == *idx) {
                "tab/active".into()
            } else {
                match lk {
                    Look::Hover | Look::Pressed => "tab/hover".into(),
                    Look::Focus => "tab/focus".into(),
                    _ => "tab/idle".into(),
                }
            }
        }
        SkinKind::Nub(k) => {
            let k = if *k == NubKind::Close { "close" } else { "min" };
            let st = if st == "disabled" { "idle" } else { st };
            format!("nub/{k}_{st}")
        }
    }
}

/// Widgets pick their piece from their state; glints run; toggles brighten on hover.
pub fn looks(time: Res<Time>, tabs: Query<&SkinTabs>, mut q: Query<(&SkinWidget, &mut SkinState, &mut SkinImage, &mut ImageNode)>) {
    let dt = time.delta_secs();
    for (w, mut s, mut img, mut node) in &mut q {
        if s.glint >= 0.0 {
            s.glint += dt;
            let lk = look(w, &s);
            if !matches!(lk, Look::Hover | Look::Focus) {
                s.glint = -1.0;
            } else if s.glint > GLINT_EVERY {
                s.glint = 0.0;
            }
        } else if matches!(look(w, &s), Look::Hover | Look::Focus) && s.force.is_some() {
            s.glint = 0.0;
        }
        let want = piece_for(w, &s, &tabs);
        if img.piece != want {
            img.piece = want;
        }
        let tint = match (&w.kind, look(w, &s)) {
            (SkinKind::Toggle(_), Look::Hover) => Color::linear_rgb(1.25, 1.25, 1.3),
            (SkinKind::Toggle(_), Look::Pressed) => Color::linear_rgb(0.8, 0.8, 0.85),
            _ => Color::WHITE,
        };
        if node.color != tint {
            node.color = tint;
        }
    }
}

/// Press squash: a spring on `UiTransform::scale`.
pub fn juice(time: Res<Time>, mut q: Query<(&SkinWidget, &mut SkinState, &mut UiTransform)>) {
    let dt = time.delta_secs().min(1.0 / 30.0);
    if dt <= 0.0 {
        return;
    }
    for (w, mut s, mut t) in &mut q {
        let target = match look(w, &s) {
            Look::Pressed => Vec2::new(1.05, 0.86),
            Look::Hover => Vec2::splat(1.025),
            _ => Vec2::ONE,
        };
        let a = (target - s.squash) * 900.0 - s.squash_v * 26.0;
        s.squash_v += a * dt;
        let v = s.squash_v;
        s.squash += v * dt;
        if t.scale != s.squash {
            t.scale = s.squash;
        }
    }
}

/// Slider fill, cap and value readouts follow the value.
pub fn sliders(
    q: Query<(Entity, &SkinWidget, &SkinState, &SliderParts)>,
    mut nodes: Query<&mut Node>,
    mut imgs: Query<&mut SkinImage>,
    mut readouts: Query<(&SkinValueReadout, &mut SkinReadout)>,
) {
    for (_, w, s, parts) in &q {
        let SkinKind::Slider { value, min, max, .. } = w.kind else { continue };
        let k = (((value - min) / (max - min)).clamp(0.0, 1.0) * 100.0) as f32;
        if let Ok(mut n) = nodes.get_mut(parts.fill) {
            if n.width != Val::Percent(k) {
                n.width = Val::Percent(k);
            }
        }
        if let Ok(mut n) = nodes.get_mut(parts.knob) {
            if n.left != Val::Percent(k) {
                n.left = Val::Percent(k);
            }
        }
        let st = match look(w, s) {
            Look::Pressed => "pressed",
            Look::Hover => "hover",
            Look::Focus => "focus",
            _ => "idle",
        };
        if let Ok(mut i) = imgs.get_mut(parts.knob) {
            let want = format!("slider/knob_{st}");
            if i.piece != want {
                i.piece = want;
            }
        }
    }
    for (vr, mut ro) in &mut readouts {
        if let Ok((_, w, ..)) = q.get(vr.0) {
            if let SkinKind::Slider { value, min, max, .. } = w.kind {
                ro.set(slider_text(value, min, max));
            }
        }
    }
}

/// LCD readouts: rebuild the glyph row when the text or theme changes; scanline flicker and the
/// refresh bar.
#[allow(clippy::too_many_arguments)]
pub fn readouts(
    mut commands: Commands,
    skin: Res<Skin>,
    theme: Res<SkinTheme>,
    time: Res<Time>,
    mut q: Query<&mut SkinReadout>,
    mut scans: Query<&mut ImageNode, With<Scanlines>>,
    mut bars: Query<(&mut Node, &ChildOf), With<RefreshBar>>,
    sizes: Query<&ComputedNode>,
) {
    let cw = theme.colourway;
    for mut r in &mut q {
        if r.built.as_ref().is_some_and(|(t, c)| *t == r.text && *c == cw) {
            continue;
        }
        let row = r.row;
        commands.entity(row).despawn_related::<Children>();
        let cell = skin.manifest.font.cell;
        let (gw, gh) = (cell[0] as f32 * r.scale, cell[1] as f32 * r.scale);
        let tint = skin.colour(cw, super::Role::Lcd);
        for ch in r.text.chars() {
            let [x, y, w, h] = skin.manifest.glyph(ch).map(|v| v as f32);
            let g = commands
                .spawn((
                    Node { width: Val::Px(gw), height: Val::Px(gh), flex_shrink: 0.0, ..default() },
                    ImageNode { image: skin.atlases[cw].clone(), rect: Some(Rect::new(x, y, x + w, y + h)), color: tint, image_mode: NodeImageMode::Stretch, ..default() },
                    Glyph,
                ))
                .id();
            commands.entity(row).add_child(g);
        }
        let text = r.text.clone();
        r.built = Some((text, cw));
    }
    let t = time.elapsed_secs();
    let flick = 0.82 + 0.1 * (t * 47.0).sin() * (t * 13.0).cos();
    for mut img in &mut scans {
        let c = Color::WHITE.with_alpha(flick);
        if img.color != c {
            img.color = c;
        }
    }
    for (mut n, parent) in &mut bars {
        let h = sizes.get(parent.parent()).map(|c| c.size().y * c.inverse_scale_factor()).unwrap_or(30.0);
        let y = ((t / 2.8).fract() * (h + 14.0)) - 7.0;
        n.top = Val::Px(y);
    }
}

fn ease_out_back(x: f32) -> f32 {
    let c1 = 1.9;
    let c3 = c1 + 1.0;
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

/// Shells unfold: a thin bar zips out sideways, then the frame drops open with an overshoot.
/// Closing runs it backwards and despawns.
pub fn shell_scale(p: f32) -> Vec2 {
    let p = p.clamp(0.0, 1.0);
    if p < 0.4 {
        let k = p / 0.4;
        let k = 1.0 - (1.0 - k).powi(3);
        Vec2::new(0.1 + 0.9 * k, 0.03)
    } else {
        let k = (p - 0.4) / 0.6;
        Vec2::new(1.0, 0.03 + 0.97 * ease_out_back(k))
    }
}

pub fn open_close(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut SkinOpen, &mut UiTransform)>) {
    let dt = time.delta_secs();
    for (e, mut o, mut t) in &mut q {
        o.t += dt;
        let p = (o.t / o.dur).min(1.0);
        let s = shell_scale(if o.closing { 1.0 - p } else { p });
        t.scale = s;
        if p >= 1.0 {
            if o.closing {
                commands.entity(e).despawn();
            } else {
                commands.entity(e).remove::<SkinOpen>();
                t.scale = Vec2::ONE;
            }
        }
    }
}

/// Every widget's face rect in window logical px (controller navigation reads it).
pub fn focus_rects(skin: Res<Skin>, mut q: Query<(&SkinImage, &ComputedNode, &UiGlobalTransform, &mut SkinFocusRect)>) {
    for (img, n, t, mut fr) in &mut q {
        let isf = n.inverse_scale_factor();
        let size = n.size() * isf;
        let centre = t.translation * isf;
        let face = skin.piece(&img.piece).map(|p| {
            let (pw, ph) = p.size();
            let k = (size.x / pw).min(size.y / ph).min(1.0);
            p.face.map(|v| v * if p.slice.is_some() { k } else { 1.0 })
        });
        let [l, tp, r, b] = match (face, skin.piece(&img.piece)) {
            (Some(f), Some(p)) if p.slice.is_none() => {
                let (pw, ph) = p.size();
                [f[0] * size.x / pw, f[1] * size.y / ph, f[2] * size.x / pw, f[3] * size.y / ph]
            }
            (Some(f), _) => f,
            _ => [0.0; 4],
        };
        let min = centre - size * 0.5 + Vec2::new(l, tp);
        let max = centre + size * 0.5 - Vec2::new(r, b);
        let rect = Rect::from_corners(min, max.max(min));
        if fr.0 != rect {
            fr.0 = rect;
        }
    }
}

pub fn spawn_focus_ring(mut commands: Commands, skin: Res<Skin>, theme: Res<SkinTheme>) {
    commands.spawn((
        Node { position_type: PositionType::Absolute, ..default() },
        skin.image_node(theme.colourway, "focus/0"),
        SkinImage::new("focus/0"),
        GlobalZIndex(90),
        Visibility::Hidden,
        FocusRing,
    ));
}

/// The focus brackets frame the focused widget's rect; the sparks run round (4 frames).
pub fn focus_ring(
    time: Res<Time>,
    focus: Res<SkinFocus>,
    rects: Query<(&SkinFocusRect, &InheritedVisibility)>,
    mut ring: Query<(&mut Node, &mut SkinImage, &mut Visibility), With<FocusRing>>,
) {
    let Ok((mut n, mut img, mut vis)) = ring.single_mut() else { return };
    let target = focus.focused.and_then(|e| rects.get(e).ok()).filter(|(_, v)| v.get()).map(|(r, _)| r.0);
    let Some(r) = target else {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
        return;
    };
    let pulse = 7.0 + 2.0 * (time.elapsed_secs() * 5.0).sin();
    let r = r.inflate(pulse);
    n.left = Val::Px(r.min.x);
    n.top = Val::Px(r.min.y);
    n.width = Val::Px(r.width().max(48.0));
    n.height = Val::Px(r.height().max(48.0));
    let f = ((time.elapsed_secs() * 8.0) as usize) % 4;
    let want = format!("focus/{f}");
    if img.piece != want {
        img.piece = want;
    }
    if *vis != Visibility::Inherited {
        *vis = Visibility::Inherited;
    }
}

pub fn cursor(ptr: Res<SkinPointer>, skin: Res<Skin>, mut q: Query<(&mut Node, &mut Visibility), With<SkinCursor>>) {
    let hot = skin.piece("cursor").and_then(|p| p.hotspot).unwrap_or([0.0, 0.0]);
    for (mut n, mut v) in &mut q {
        match ptr.pos {
            Some(p) => {
                n.left = Val::Px(p.x - hot[0]);
                n.top = Val::Px(p.y - hot[1]);
                if *v != Visibility::Inherited {
                    *v = Visibility::Inherited;
                }
            }
            None => {
                if *v != Visibility::Hidden {
                    *v = Visibility::Hidden;
                }
            }
        }
    }
}

/// Skinned nodes follow their piece and the colourway (a handle swap: same layout).
pub fn theme_images(skin: Res<Skin>, theme: Res<SkinTheme>, mut q: Query<(Ref<SkinImage>, &mut ImageNode)>, mut glyphs: Query<&mut ImageNode, (With<Glyph>, Without<SkinImage>)>) {
    let changed = theme.is_changed();
    for (si, mut node) in &mut q {
        // An empty piece: a house-art node that only carries the marker (no skin loaded then).
        if !(changed || si.is_changed()) || si.piece.is_empty() {
            continue;
        }
        let fresh = skin.image_node(theme.colourway, &si.piece);
        let color = node.color;
        *node = ImageNode { color, ..fresh };
    }
    if changed {
        let tint = skin.colour(theme.colourway, super::Role::Lcd);
        for mut g in &mut glyphs {
            g.image = skin.atlases[theme.colourway].clone();
            g.color = tint;
        }
    }
}

pub fn theme_text(skin: Res<Skin>, theme: Res<SkinTheme>, mut q: Query<(Ref<SkinText>, &mut TextColor)>) {
    let changed = theme.is_changed();
    for (st, mut c) in &mut q {
        if changed || st.is_added() {
            c.0 = skin.colour(theme.colourway, st.0);
        }
    }
}
