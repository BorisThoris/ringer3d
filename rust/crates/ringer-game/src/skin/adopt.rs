//! The skin takes over the house art: any node drawn with a registered house image (the
//! collection kit's, the UI theme's) is redrawn with the skin piece for that surface, padded
//! onto the piece's face, and ink text becomes the skin's light text. Screens keep building
//! with their own helpers; with the skin loaded they all wear it.

use bevy::{platform::collections::HashMap, prelude::*, ui::widget::NodeImageMode};

use super::{Role, Skin, SkinImage, SkinText, Surface};
use crate::art::INK;

/// House images and the surface each stands for. Register handles when you make them.
#[derive(Resource, Default)]
pub struct HouseArt(HashMap<AssetId<Image>, Surface>);

impl HouseArt {
    pub fn register(&mut self, h: &Handle<Image>, s: Surface) {
        self.0.insert(h.id(), s);
    }
}

/// Register house art if the skin is loaded (a no-op without it).
pub fn register(house: &mut Option<ResMut<HouseArt>>, pairs: &[(&Handle<Image>, Surface)]) {
    if let Some(h) = house {
        for (img, s) in pairs {
            h.register(img, *s);
        }
    }
}

fn px(v: Val) -> f32 {
    if let Val::Px(p) = v { p } else { 0.0 }
}

/// A big card (a column, a screen card) gets the chrome frame; small ones the LCD strip.
fn big(n: &Node) -> bool {
    n.flex_grow > 0.0 || px(n.width) >= 480.0 || px(n.min_width) >= 480.0
}

/// A cell of a grid or strip (a marble in the collection, a daily-reward day): sized by its
/// screen, unlike tabs and buttons, which size to their label.
fn cell(n: &Node) -> bool {
    matches!(n.width, Val::Px(_))
}

/// A narrow cell keeps its own side padding (the piece's face insets would squeeze its text).
fn narrow(n: &Node) -> bool {
    matches!(n.width, Val::Px(w) if w < 120.0)
}

/// The skin surface a house image becomes on this node.
pub fn surface_for(house: Surface, n: &Node) -> Surface {
    match house {
        Surface::Strip | Surface::Panel if big(n) => Surface::Panel,
        Surface::Panel => Surface::Strip,
        // A highlighted cell (the picked marble, today's reward) is not a tab: the lit gel.
        Surface::ChipOn if cell(n) => Surface::Selected,
        s => s,
    }
}

#[allow(clippy::type_complexity)]
pub fn adopt_house(skin: Res<Skin>, house: Res<HouseArt>, mut q: Query<(Entity, &mut ImageNode, &mut Node), (Changed<ImageNode>, Without<SkinImage>)>, mut commands: Commands) {
    for (e, mut img, mut node) in &mut q {
        let Some(&s0) = house.0.get(&img.image.id()) else { continue };
        let s = surface_for(s0, &node);
        let thin = narrow(&node);
        let (mut look, marker) = skin.surface(0, s);
        if s == Surface::Fill {
            look.image_mode = NodeImageMode::Stretch;
        }
        // Content stays on the piece's face.
        if let Some(p) = skin.piece(s.piece()) {
            let [l, t, r, b] = p.face;
            let grow = |v: &mut Val, min: f32| {
                if px(*v) < min {
                    *v = Val::Px(min);
                }
            };
            let k = if s == Surface::Panel { 8.0 } else { 4.0 };
            if !matches!(s, Surface::Fill) {
                if !thin {
                    grow(&mut node.padding.left, l + k);
                    grow(&mut node.padding.right, r + k);
                }
                grow(&mut node.padding.top, t + k);
                grow(&mut node.padding.bottom, b + k);
            }
        }
        *img = look;
        commands.entity(e).insert(marker);
    }
}

fn is_ink(c: Color) -> bool {
    let a = c.to_srgba();
    let i = Color::srgb_u8((INK >> 16) as u8, (INK >> 8) as u8, INK as u8).to_srgba();
    (a.red - i.red).abs() + (a.green - i.green).abs() + (a.blue - i.blue).abs() < 0.02
}

/// Ink text (any alpha) reads as the skin's light text where it sits on a skinned (dark)
/// surface. The nearest ancestor that draws something decides: a skin piece (light text), a
/// plain image such as a keycap glyph or icon (stays ink), or an opaque background (light
/// text only on a dark one, so a gold pill keeps its ink).
#[allow(clippy::type_complexity)]
pub fn ink_text(
    skin: Res<Skin>,
    mut q: Query<(Entity, &mut TextColor), (Changed<TextColor>, Without<SkinText>)>,
    up: Query<&ChildOf>,
    looks: Query<(Option<&SkinImage>, Option<&ImageNode>, Option<&BackgroundColor>)>,
) {
    let light = skin.colour(0, Role::Text);
    for (e, mut c) in &mut q {
        if !is_ink(c.0) {
            continue;
        }
        let mut dark = true;
        let mut at = e;
        for _ in 0..6 {
            let Ok(p) = up.get(at) else { break };
            at = p.parent();
            let Ok((si, img, bg)) = looks.get(at) else { continue };
            if si.is_some_and(|s| !s.piece.is_empty()) {
                break;
            }
            if img.is_some() {
                dark = false;
                break;
            }
            if let Some(b) = bg {
                let l = b.0.to_srgba();
                if l.alpha > 0.5 {
                    dark = 0.299 * l.red + 0.587 * l.green + 0.114 * l.blue < 0.55;
                    break;
                }
            }
        }
        if dark {
            c.0 = light.with_alpha(c.0.alpha());
        }
    }
}

/// Content on a skinned surface stays on its face, whatever padding the screen gave the node
/// (screens often re-insert their own `Node` after the kit made it).
#[allow(clippy::type_complexity)]
pub fn pad_to_face(skin: Res<Skin>, mut q: Query<(&SkinImage, &mut Node), Or<(Changed<SkinImage>, Changed<Node>)>>) {
    for (si, mut node) in &mut q {
        let piece = si.piece.as_str();
        // (The slider track is padded by its owners: its fill needs the room.)
        if piece.is_empty() || !(piece.starts_with("frame/") || piece == "lcd" || piece.starts_with("button/") || piece.starts_with("tab/") || piece == "title_plate") {
            continue;
        }
        let Some(p) = skin.piece(piece) else { continue };
        let k = if piece.starts_with("frame/") { 8.0 } else { 2.0 };
        let [mut l, t, mut r, b] = p.face.map(|v| v + k);
        // Narrow cells (a daily-reward day, a book slot) keep their own side padding.
        if narrow(&node) {
            (l, r) = (0.0, 0.0);
        }
        let pad = node.padding;
        let low = |v: Val, min: f32| px(v) < min;
        if low(pad.left, l) || low(pad.top, t) || low(pad.right, r) || low(pad.bottom, b) {
            let up = |v: Val, min: f32| if px(v) < min { Val::Px(min) } else { v };
            node.padding = UiRect::new(up(pad.left, l), up(pad.right, r), up(pad.top, t), up(pad.bottom, b));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlighted_cells_are_lit_gel_and_tabs_stay_tabs() {
        let tab = Node { padding: UiRect::axes(Val::Px(22.0), Val::Px(9.0)), ..default() };
        let day = Node { width: Val::Px(74.0), flex_direction: FlexDirection::Column, ..default() };
        let marble = Node { width: Val::Px(112.0), ..default() };
        assert_eq!(surface_for(Surface::ChipOn, &tab), Surface::ChipOn);
        assert_eq!(surface_for(Surface::ChipOn, &day), Surface::Selected);
        assert_eq!(surface_for(Surface::ChipOn, &marble), Surface::Selected);
        assert_ne!(Surface::Selected.piece(), Surface::ChipOn.piece());
        assert!(!Surface::Selected.piece().starts_with("tab/"));
        // A plain day is a strip, and narrow: it keeps its own side padding.
        assert_eq!(surface_for(Surface::Panel, &day), Surface::Strip);
        let wide = Node { width: Val::Px(300.0), ..default() };
        assert!(narrow(&day) && narrow(&marble) && !narrow(&wide) && !narrow(&tab));
    }
}
