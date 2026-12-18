//! UI focus for pad and keyboard: any UI node with [`Focusable`] takes part. Directions
//! (d-pad, left stick, arrows/WASD, with repeat) move focus to the nearest focusable that way
//! (a spatial search over focus rects, [`nearest`]); `Confirm` sends [`FocusActivated`], `Back`
//! sends [`FocusBack`], the shoulder buttons send [`TabStep`]. A script-drawn ring follows the
//! focused rect.
//!
//! Irregular widgets (the skin's drawn shapes) give a [`Focusable::rect`]: the box the ring and
//! the search use, in the node's own pixels around its centre, so a skewed or star-shaped widget
//! is navigated by its visual core rather than its alpha shape or bounding box.
//! Scopes are modal: only the highest scope on screen takes focus, and any scope above 0 puts
//! the controls in the Menu action set while it is up.

use bevy::{
    prelude::*,
    ui::{ComputedNode, ComputedUiRenderTargetInfo, ComputedUiTargetCamera, OverflowAxis, UiGlobalTransform},
};

use super::actions::{Action, ActionSetKind, ActionState, ActiveActionSet, InputDevice, LastDevice};
use super::deck::{OnScreenKeyboard, TextField};
use crate::art::{self, Canvas, Rgba};

#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Focusable {
    /// Focus rect in logical px relative to the node's centre (None: the node's box).
    pub rect: Option<Rect>,
    /// Point navigation measures from, relative to the node's centre (None: the rect's centre).
    pub anchor: Option<Vec2>,
    /// Modal scope: 0 = the screen, 1+ = overlays (pause menu, result card, dialogs).
    pub scope: u8,
    /// First focus goes to the lowest `order`, then top-left.
    pub order: i32,
    /// Left/right change this widget (slider, chip row) instead of moving focus: they arrive as
    /// [`FocusNudge`].
    pub claims_left_right: bool,
}

impl Focusable {
    pub fn scope(scope: u8) -> Self {
        Focusable { scope, ..default() }
    }
}

/// Who has focus. `ring` is shown for pad and keyboard users (hidden after mouse or touch use).
#[derive(Resource, Default, Debug)]
pub struct FocusState {
    pub focused: Option<Entity>,
    pub ring: bool,
    /// The focusables on screen this frame (screen rects, top scope only).
    pub live: Vec<FocusRect>,
    /// Widget actions (`ui::Widget::action`) confirmed with pad or keys, most recent last: a
    /// screen that comes back (Home after a race) focuses the card that left it.
    pub memory: Vec<String>,
    /// Focus given by default ([`first`]) rather than by the person: while it is still there, a
    /// remembered widget that appears in a later frame (a rebuilt screen lays out over a few
    /// frames) takes it over.
    pub default_pick: Option<Entity>,
}

/// How many confirmed widget actions focus remembers.
const MEMORY: usize = 8;

impl FocusState {
    /// Remember a confirmed widget action (most recent last, no repeats).
    pub fn remember(&mut self, action: &str) {
        self.memory.retain(|a| a != action);
        self.memory.push(action.to_string());
        if self.memory.len() > MEMORY {
            self.memory.remove(0);
        }
    }

    /// The most recently remembered widget among `live`.
    pub fn recall(&self, live: &[FocusRect], action_of: impl Fn(Entity) -> Option<String>) -> Option<Entity> {
        self.memory.iter().rev().find_map(|a| live.iter().find(|l| action_of(l.entity).as_deref() == Some(a.as_str())).map(|l| l.entity))
    }
}

#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusActivated(pub Entity);
#[derive(Message, Clone, Copy, Debug, Default)]
pub struct FocusBack;
/// Left (-1) / right (+1) on a focused widget that claims them (sliders, chip rows).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusNudge {
    pub entity: Entity,
    pub dir: i32,
}
/// -1 = previous tab, +1 = next.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TabStep(pub i32);

/// A focusable's rect on screen (logical px, y down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusRect {
    pub entity: Entity,
    pub rect: Rect,
    pub anchor: Vec2,
    pub order: i32,
    pub claims_left_right: bool,
}

/// The nearest focusable from `from` in direction `dir` (unit, y down). Candidates must lie
/// ahead of `from`'s anchor; the score is the edge-to-edge gap along `dir` plus three times the
/// sideways gap (zero when the rects overlap sideways) plus a quarter of the anchors' offset.
pub fn nearest(cands: &[FocusRect], from: Entity, dir: Vec2) -> Option<Entity> {
    let cur = cands.iter().find(|c| c.entity == from)?;
    let side = Vec2::new(-dir.y, dir.x);
    let span = |r: &Rect, axis: Vec2| {
        let a = r.min.dot(axis);
        let b = r.max.dot(axis);
        let c = Vec2::new(r.min.x, r.max.y).dot(axis);
        let d = Vec2::new(r.max.x, r.min.y).dot(axis);
        (a.min(b).min(c).min(d), a.max(b).max(c).max(d))
    };
    let (_, cur_far) = span(&cur.rect, dir);
    let cur_side = span(&cur.rect, side);
    cands
        .iter()
        .filter(|c| c.entity != from)
        .filter_map(|c| {
            let ahead = (c.anchor - cur.anchor).dot(dir);
            if ahead <= 4.0 {
                return None;
            }
            let (near, _) = span(&c.rect, dir);
            let gap = (near - cur_far).max(0.0);
            let cs = span(&c.rect, side);
            let side_gap = (cs.0 - cur_side.1).max(cur_side.0 - cs.1).max(0.0);
            let off = (c.anchor - cur.anchor).dot(side).abs();
            Some((c.entity, gap + 3.0 * side_gap + 0.25 * off))
        })
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
        .map(|x| x.0)
}

/// First focus on a screen: lowest order, then top-most, then left-most.
pub fn first(cands: &[FocusRect]) -> Option<Entity> {
    cands
        .iter()
        .min_by(|a, b| (a.order, a.anchor.y as i32, a.anchor.x as i32).cmp(&(b.order, b.anchor.y as i32, b.anchor.x as i32)))
        .map(|c| c.entity)
}

/// The script-drawn ring that follows focus.
#[derive(Component)]
pub struct FocusRing;

/// Ring margin around the focus rect (logical px).
const RING_PAD: f32 = 7.0;

/// A wobbly sun-yellow ring with an ink line and four corner ticks: 96 px, 9-slice at 30.
pub fn ring_image() -> Image {
    let mut c = Canvas::new(96, 96);
    let mid = Vec2::splat(48.0);
    let half = Vec2::splat(40.0);
    let outer = move |p: Vec2| art::rbox(p, mid, half, 16.0);
    let band = move |p: Vec2| outer(p).max(-(outer(p) + 7.0));
    c.inked(band, 2.5, Vec2::new(1.5, 2.5), |_| Rgba::hex(crate::ui::SUN));
    for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let a = mid + Vec2::new(sx * 44.0, sy * 44.0);
        let tick = move |p: Vec2| art::segment(p, a, a + Vec2::new(-sx * 9.0, sy * 3.0), 2.6).min(art::segment(p, a, a + Vec2::new(sx * 3.0, -sy * 9.0), 2.6));
        c.inked(tick, 1.5, Vec2::ZERO, |_| Rgba::hex(crate::ui::ORANGE));
    }
    c.image()
}

/// The one focus ring: the skin's chrome focus brackets when the skin is loaded (they follow
/// the colourway), else the drawn sun-yellow ring.
fn make_ring(mut commands: Commands, images: Option<ResMut<Assets<Image>>>, skin: Option<Res<crate::skin::Skin>>) {
    let Some(mut images) = images else { return };
    let ring = commands.spawn((FocusRing, Node { position_type: PositionType::Absolute, ..default() }, GlobalZIndex(90), Visibility::Hidden)).id();
    match skin {
        Some(k) => {
            commands.entity(ring).insert((k.image_node(0, "focus/0"), crate::skin::SkinImage::new("focus/0")));
        }
        None => {
            let h = images.add(ring_image());
            commands.entity(ring).insert(crate::ui::sliced(h));
        }
    }
}

type FocusQ<'w, 's> = Query<'w, 's, (Entity, &'static Focusable, &'static ComputedNode, &'static UiGlobalTransform, &'static InheritedVisibility)>;

/// Screen rects of the visible focusables of the top scope; and whether that scope is modal.
pub fn gather(q: &FocusQ) -> (Vec<FocusRect>, u8) {
    let vis: Vec<_> = q.iter().filter(|(_, _, n, _, v)| v.get() && n.size().x > 0.0).collect();
    let top = vis.iter().map(|(_, f, ..)| f.scope).max().unwrap_or(0);
    let list = vis
        .iter()
        .filter(|(_, f, ..)| f.scope == top)
        .map(|(e, f, n, t, _)| {
            let s = n.inverse_scale_factor();
            let c = t.translation * s;
            let rect = f.rect.map(|r| Rect::from_corners(c + r.min, c + r.max)).unwrap_or_else(|| Rect::from_center_size(c, n.size() * s));
            FocusRect { entity: *e, rect, anchor: c + f.anchor.unwrap_or(f.rect.map(|r| r.center()).unwrap_or(Vec2::ZERO)), order: f.order, claims_left_right: f.claims_left_right }
        })
        .collect();
    (list, top)
}

/// Menu directions repeat after this hold (s), then every `NAV_EVERY`.
pub const NAV_DELAY: f32 = 0.38;
pub const NAV_EVERY: f32 = 0.11;

#[allow(clippy::too_many_arguments)]
pub fn focus_nav(
    q: FocusQ,
    actions: Res<ActionState>,
    time: Res<Time<Real>>,
    last: Res<LastDevice>,
    mut set: ResMut<ActiveActionSet>,
    mut f: ResMut<FocusState>,
    fields: Query<&TextField>,
    mut activated: MessageWriter<FocusActivated>,
    mut back: MessageWriter<FocusBack>,
    mut tabs: MessageWriter<TabStep>,
    mut nudge: MessageWriter<FocusNudge>,
    mut osk: MessageWriter<OnScreenKeyboard>,
    ui: Option<Res<crate::ui::UiFocus>>,
    widgets: Query<&crate::ui::Widget>,
    mut seen_device_changes: Local<u32>,
) {
    let (live, top) = gather(&q);
    let action_of = |e: Entity| widgets.get(e).ok().map(|w| w.action.clone());
    let modal = top > 0 && !live.is_empty();
    if set.menu_override != modal {
        set.menu_override = modal;
    }
    if f.focused.is_some_and(|e| !live.iter().any(|l| l.entity == e)) {
        f.focused = None;
    }
    // Pointer users don't see the ring until they press a direction again.
    if *seen_device_changes != last.changes {
        *seen_device_changes = last.changes;
        f.ring = last.device == InputDevice::Gamepad;
    }
    let menu = set.current() == ActionSetKind::Menu;
    // A text field has the keyboard: WASD, Backspace and Enter are typing, not navigation.
    let typing = ui.as_ref().is_some_and(|u| u.editing);
    if live.is_empty() || !menu || typing {
        f.live = live;
        return;
    }
    // A pad user always has something focused: the widget that left this screen if it is back
    // (Home after a race), else the first. A default pick gives way to a remembered widget that
    // lays out a frame or two later.
    if f.focused.is_none() && last.device == InputDevice::Gamepad {
        f.focused = f.recall(&live, action_of).or_else(|| first(&live));
        f.default_pick = f.focused;
    } else if f.default_pick.is_some() && f.default_pick == f.focused {
        if let Some(e) = f.recall(&live, action_of).filter(|e| Some(*e) != f.focused) {
            f.focused = Some(e);
            f.default_pick = Some(e);
        }
    }
    let dt = time.delta_secs();
    for (a, d) in [(Action::Up, Vec2::NEG_Y), (Action::Down, Vec2::Y), (Action::Left, Vec2::NEG_X), (Action::Right, Vec2::X)] {
        if actions.pulse(a, NAV_DELAY, NAV_EVERY, dt) {
            f.ring = last.device != InputDevice::Touch;
            let claimed = f.focused.and_then(|e| live.iter().find(|l| l.entity == e)).filter(|l| l.claims_left_right && d.y == 0.0);
            if let Some(l) = claimed {
                nudge.write(FocusNudge { entity: l.entity, dir: d.x as i32 });
                continue;
            }
            f.focused = match f.focused {
                None => f.recall(&live, action_of).or_else(|| first(&live)),
                Some(cur) => nearest(&live, cur, d).or(Some(cur)),
            };
            f.default_pick = None;
        }
    }
    if actions.just_pressed(Action::Confirm) {
        f.default_pick = None;
        match f.focused {
            Some(e) => {
                activated.write(FocusActivated(e));
                if let Some(a) = action_of(e) {
                    f.remember(&a);
                }
                if let (Ok(tf), Some(r)) = (fields.get(e), live.iter().find(|l| l.entity == e)) {
                    osk.write(OnScreenKeyboard { rect: r.rect, mode: tf.mode });
                }
            }
            None => f.focused = first(&live),
        }
    }
    if actions.just_pressed(Action::Back) {
        back.write(FocusBack);
    }
    if actions.just_pressed(Action::TabLeft) {
        tabs.write(TabStep(-1));
    }
    if actions.just_pressed(Action::TabRight) {
        tabs.write(TabStep(1));
    }
    f.live = live;
}

/// The ring's rect around a focus rect: inflated by `pad`, kept inside the view (`view` in
/// logical px) so a card at the screen's edge never has its ring cut off.
pub fn ring_rect(focus: Rect, pad: f32, view: Option<Vec2>) -> Rect {
    let r = focus.inflate(pad);
    match view {
        Some(v) if v.x > 0.0 && v.y > 0.0 => Rect::from_corners(r.min.max(Vec2::ZERO), r.max.min(v)),
        _ => r,
    }
}

type RingQ<'w, 's> = Query<'w, 's, (Entity, &'static mut Node, &'static mut Visibility, Option<&'static UiTargetCamera>), With<FocusRing>>;

/// The ring follows the focused rect with a little breathing, on the focused node's camera (the
/// race draws its HUD with its own), clamped to that camera's view.
pub fn place_ring(
    mut commands: Commands,
    f: Res<FocusState>,
    time: Res<Time<Real>>,
    mut ring: RingQ,
    targets: Query<(Option<&ComputedUiTargetCamera>, Option<&ComputedUiRenderTargetInfo>)>,
    cams: Query<(), With<Camera>>,
) {
    let Ok((ring_e, mut node, mut vis, ring_cam)) = ring.single_mut() else { return };
    let r = f.focused.filter(|_| f.ring).and_then(|e| f.live.iter().find(|l| l.entity == e));
    let Some(r) = r else {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
        // Its camera went (the race closed): back to the default camera.
        if ring_cam.is_some_and(|c| !cams.contains(c.0)) {
            commands.entity(ring_e).remove::<UiTargetCamera>();
        }
        return;
    };
    let (cam, info) = targets.get(r.entity).unwrap_or((None, None));
    let want = cam.and_then(|c| c.get());
    if want.is_some() && ring_cam.map(|c| c.0) != want {
        commands.entity(ring_e).insert(UiTargetCamera(want.unwrap()));
    }
    let pad = RING_PAD + (time.elapsed_secs() * 5.0).sin() * 1.5;
    let rect = ring_rect(r.rect, pad, info.map(|i| i.logical_size()));
    node.left = Val::Px(rect.min.x);
    node.top = Val::Px(rect.min.y);
    node.width = Val::Px(rect.width());
    node.height = Val::Px(rect.height());
    if *vis != Visibility::Inherited {
        *vis = Visibility::Inherited;
    }
}

/// Margin kept between a focused widget and the edge of the list it scrolls in.
const SCROLL_MARGIN: f32 = RING_PAD + 6.0;

/// How far a scroll list (top..bottom, logical px) must move so `item` sits inside it with a
/// margin: + scrolls down, - up, 0 when it already fits (a taller item shows its top).
pub fn scroll_delta(list_top: f32, list_bottom: f32, item_top: f32, item_bottom: f32) -> f32 {
    let (lo, hi) = (list_top + SCROLL_MARGIN, list_bottom - SCROLL_MARGIN);
    if item_top < lo || item_bottom - item_top > hi - lo {
        item_top - lo
    } else if item_bottom > hi {
        item_bottom - hi
    } else {
        0.0
    }
}

/// A pad or keys moving focus into a widget that a vertical scroll list (`Overflow::scroll_y`)
/// has clipped scroll the list until it shows, ring included.
fn scroll_into_view(
    f: Res<FocusState>,
    parents: Query<&ChildOf>,
    mut lists: Query<(&Node, &ComputedNode, &UiGlobalTransform, &mut ScrollPosition)>,
) {
    let Some(r) = f.focused.filter(|_| f.ring).and_then(|e| f.live.iter().find(|l| l.entity == e)) else { return };
    let mut at = r.entity;
    while let Ok(p) = parents.get(at) {
        at = p.parent();
        let Ok((node, cn, gt, mut pos)) = lists.get_mut(at) else { continue };
        if node.overflow.y != OverflowAxis::Scroll {
            continue;
        }
        let s = cn.inverse_scale_factor();
        let mid = gt.translation.y * s;
        let half = cn.size().y * s * 0.5;
        let d = scroll_delta(mid - half, mid + half, r.rect.min.y, r.rect.max.y);
        if d.abs() > 0.5 {
            pos.y = (pos.y + d).max(0.0);
        }
        return;
    }
}

/// The match HUD's "Play again" (hud.rs) joins focus as a modal result button.
fn adopt_play_again(mut commands: Commands, q: Query<Entity, (With<crate::hud::PlayAgainButton>, Without<Focusable>)>) {
    for e in &q {
        commands.entity(e).insert(Focusable::scope(1));
    }
}

fn press_play_again(mut msgs: MessageReader<FocusActivated>, q: Query<(), With<crate::hud::PlayAgainButton>>, mut restart: MessageWriter<crate::session::Restart>) {
    for m in msgs.read() {
        if q.contains(m.0) {
            restart.write(crate::session::Restart);
        }
    }
}

#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct FocusSet;

pub struct FocusPlugin;

impl Plugin for FocusPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FocusState>()
            .add_message::<FocusActivated>()
            .add_message::<FocusBack>()
            .add_message::<TabStep>()
            .add_message::<FocusNudge>()
            .add_systems(Startup, make_ring)
            .add_systems(Update, (adopt_play_again, focus_nav, place_ring, scroll_into_view).chain().in_set(FocusSet))
            .add_systems(Update, press_play_again.after(FocusSet).run_if(resource_exists::<Messages<crate::session::Restart>>));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ring_stays_on_screen() {
        let view = Vec2::new(1280.0, 720.0);
        // A card flush with the top edge: the ring is clipped to the view, not drawn above it.
        let r = ring_rect(Rect::new(700.0, 2.0, 1170.0, 90.0), 7.0, Some(view));
        assert!(r.min.y >= 0.0 && r.min.x == 693.0 && r.max.y == 97.0);
        let r = ring_rect(Rect::new(700.0, 640.0, 1278.0, 719.0), 7.0, Some(view));
        assert!(r.max.x <= view.x && r.max.y <= view.y);
        // Unknown view: just inflated.
        assert_eq!(ring_rect(Rect::new(0.0, 0.0, 10.0, 10.0), 2.0, None), Rect::new(-2.0, -2.0, 12.0, 12.0));
    }

    #[test]
    fn scroll_brings_a_clipped_item_in() {
        // List 0..700; an item below the bottom scrolls down, above the top scrolls up.
        assert!(scroll_delta(0.0, 700.0, 650.0, 750.0) > 50.0);
        assert!(scroll_delta(0.0, 700.0, -40.0, 60.0) < -40.0);
        assert_eq!(scroll_delta(0.0, 700.0, 100.0, 200.0), 0.0);
    }

    #[test]
    fn focus_recalls_the_most_recent_widget_on_screen() {
        let mut f = FocusState::default();
        f.remember("home:race");
        f.remember("play:go");
        f.remember("home:race");
        assert_eq!(f.memory, vec!["play:go".to_string(), "home:race".to_string()]);
        let e = |i: u32| Entity::from_raw_u32(i).unwrap();
        let rect = |i: u32| FocusRect { entity: e(i), rect: Rect::new(0.0, i as f32 * 100.0, 10.0, i as f32 * 100.0 + 90.0), anchor: Vec2::ZERO, order: 0, claims_left_right: false };
        let live = [rect(1), rect(2), rect(3)];
        let names = |x: Entity| Some(["home:tower", "home:quick", "home:race"][x.index_u32() as usize - 1].to_string());
        assert_eq!(f.recall(&live, names), Some(e(3)));
        assert_eq!(f.recall(&live[..2], names), None);
    }

    #[test]
    fn ring_art_is_a_96px_nine_slice() {
        let img = ring_image();
        assert_eq!((img.width(), img.height()), (96, 96));
    }
}
