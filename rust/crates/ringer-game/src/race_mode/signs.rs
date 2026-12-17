//! Words on the course: section signs at the roadside and the text on the gate banners
//! ("START", "CHECKPOINT 3", "FINISH"). Bevy has no 3D text, so the letters are a chunky 5x7
//! pixel font drawn by script into a small texture (ink outline, nearest sampling: the blocky
//! arcade look), put on a quad facing the oncoming marble. Cheap on WebGL2: one tiny texture and
//! two triangles a label.

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};

use super::view::RaceEntity;

/// A word on the course: a flat quad at `center` spanning `right` x `up` (half extents
/// `half`), its face toward `-right.cross(up)` side the marble comes from.
#[derive(Clone, Debug)]
pub struct Label {
    pub text: String,
    pub center: Vec3,
    /// Unit vectors in the quad's plane.
    pub right: Vec3,
    pub up: Vec3,
    pub half: Vec2,
    /// sRGB letters; the board behind them (None: letters only, cut out).
    pub fg: [u8; 3],
    pub bg: Option<[u8; 3]>,
}

/// 5x7 glyph rows, top to bottom, bit 4 = left column.
fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1e],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0a],
        'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '-' => [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        _ => [0; 7],
    }
}

/// Pixels per font cell, and the margin (cells) round the text.
const CELL: usize = 4;
const PAD: usize = 2;

/// Width over height of a label's texture (and so of its quad).
pub fn aspect(text: &str) -> f32 {
    let n = text.chars().count().max(1);
    let (w, h) = (n * 6 - 1 + 2 * PAD, 7 + 2 * PAD);
    w as f32 / h as f32
}

/// Whether the cell (col, row) of the text is lit (pure; for tests too).
pub fn lit(text: &str, col: isize, row: isize) -> bool {
    if !(0..7).contains(&row) || col < 0 {
        return false;
    }
    let (ch, x) = (col as usize / 6, col as usize % 6);
    if x == 5 {
        return false;
    }
    text.chars().nth(ch).is_some_and(|c| glyph(c)[row as usize] & (0x10 >> x) != 0)
}

/// The label's texture: letters in `fg` with a one-cell ink outline, on `bg` (or clear).
pub fn label_image(text: &str, fg: [u8; 3], bg: Option<[u8; 3]>) -> Image {
    let n = text.chars().count().max(1);
    let (cw, ch) = (n * 6 - 1 + 2 * PAD, 7 + 2 * PAD);
    let (w, h) = (cw * CELL, ch * CELL);
    let ink = [24u8, 20, 36];
    let mut data = vec![0u8; w * h * 4];
    for cy in 0..ch {
        for cx in 0..cw {
            let (tx, ty) = (cx as isize - PAD as isize, cy as isize - PAD as isize);
            let on = lit(text, tx, ty);
            let edge = !on && (-1..=1).any(|dy| (-1..=1).any(|dx| lit(text, tx + dx, ty + dy)));
            let px: Option<[u8; 3]> = if on {
                Some(fg)
            } else if edge {
                Some(ink)
            } else {
                bg
            };
            let Some(c) = px else { continue };
            for y in 0..CELL {
                for x in 0..CELL {
                    let i = ((cy * CELL + y) * w + cx * CELL + x) * 4;
                    data[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                }
            }
        }
    }
    let mut img = Image::new(
        Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

fn quad(l: &Label) -> Mesh {
    let (r, u) = (l.right * l.half.x, l.up * l.half.y);
    let n = l.right.cross(l.up).normalize_or(Vec3::Z);
    let p = [l.center - r - u, l.center + r - u, l.center + r + u, l.center - r + u];
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.iter().map(|v| v.to_array()).collect::<Vec<_>>());
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![n.to_array(); 4]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    m
}

/// Spawn the labels (unlit, double-sided, no shadows), tagged [`RaceEntity`].
pub fn spawn_labels(commands: &mut Commands, labels: &[Label], meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, images: &mut Assets<Image>) {
    for l in labels {
        let tex = images.add(label_image(&l.text, l.fg, l.bg));
        let mat = mats.add(StandardMaterial {
            base_color_texture: Some(tex),
            unlit: true,
            cull_mode: None,
            double_sided: true,
            alpha_mode: if l.bg.is_some() { AlphaMode::Opaque } else { AlphaMode::Mask(0.5) },
            ..default()
        });
        commands.spawn((Mesh3d(meshes.add(quad(l))), MeshMaterial3d(mat), NotShadowCaster, NotShadowReceiver, RaceEntity));
    }
}
