//! The 90s pixel view: every 3D camera draws into one small image (about 320x200 on a
//! 1280x800 screen, the DOS resolution), and a present camera shows it full-screen with hard
//! nearest-neighbour pixels, then draws the UI on top at full resolution.
//!
//! The small image carries a scale factor (window scale / pixel size), so a 3D camera's logical
//! viewport is still the window's: `viewport_to_world`, `world_to_viewport` and every screen-space
//! sum in input, autoplay, HUD and juice keep working in window coordinates unchanged.

use bevy::{
    camera::{ImageRenderTarget, RenderTarget},
    image::ImageSampler,
    prelude::*,
    render::render_resource::{Extent3d, TextureFormat, TextureUsages},
    window::PrimaryWindow,
};

/// Rows of 3D pixels to aim for: DOS's 200 (a 1280x800 window gets 4x4 screen pixels each).
pub const TARGET_ROWS: f32 = 200.0;

/// The pixel view: the small image the 3D cameras draw into, its pixel size, the present camera.
#[derive(Resource, Clone, Debug)]
pub struct PixelView {
    pub low: Handle<Image>,
    /// Screen pixels per 3D pixel.
    pub k: u32,
    /// The physical size the low image was made for (window or offscreen target).
    pub screen: UVec2,
    /// The window's scale factor (1 offscreen).
    pub scale: f32,
    pub present: Entity,
}

/// The full-screen node that shows the low image.
#[derive(Component)]
pub struct PixelScreen;

/// Screen pixels per 3D pixel for a screen `h` physical pixels tall (at least 2): the DOS mode.
pub fn pixel_size(h: u32) -> u32 {
    ((h as f32 / TARGET_ROWS).round() as u32).max(2)
}

/// The pixel size in use: 1 (full resolution, the default: the pixel art is in the textures),
/// or `RINGER_PIXEL=dos` for the 320x200 look, or `RINGER_PIXEL=<n>` for n x n.
pub fn chosen_size(h: u32) -> u32 {
    match std::env::var("RINGER_PIXEL").ok().as_deref().map(str::trim) {
        Some("dos") => pixel_size(h),
        Some(n) => n.parse::<u32>().ok().filter(|v| *v >= 1).unwrap_or(1),
        None => 1,
    }
}

/// The low image's size for a `screen` of physical pixels and pixel size `k`.
pub fn low_size(screen: UVec2, k: u32) -> UVec2 {
    UVec2::new(screen.x.div_ceil(k).max(1), screen.y.div_ceil(k).max(1))
}

impl PixelView {
    /// The render target for a 3D camera: the low image, scaled so its logical size is the screen's.
    pub fn target(&self) -> RenderTarget {
        RenderTarget::Image(ImageRenderTarget { handle: self.low.clone(), scale_factor: self.scale / self.k as f32 })
    }
}

fn low_image(size: UVec2) -> Image {
    let mut img = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    img.sampler = ImageSampler::nearest();
    img
}

/// Makes the low image and the present camera (the UI's camera, and the screenshots' in
/// offscreen runs). Runs before the 3D cameras spawn.
pub fn setup(mut commands: Commands, cfg: Res<crate::Config>, mut images: ResMut<Assets<Image>>, mut stats: ResMut<crate::Stats>, window: Query<&Window, With<PrimaryWindow>>) {
    let (screen, scale) = match window.single() {
        Ok(w) if cfg.out.is_none() => (UVec2::new(w.resolution.physical_width(), w.resolution.physical_height()), w.resolution.scale_factor()),
        _ => (UVec2::new(cfg.width, cfg.height), 1.0),
    };
    let k = chosen_size(screen.y);
    let low = images.add(low_image(low_size(screen, k)));
    let mut cam = commands.spawn((
        Camera2d,
        Camera { order: 10, clear_color: ClearColorConfig::Custom(crate::ui::ink()), ..default() },
        Msaa::Off,
        IsDefaultUiCamera,
    ));
    crate::attach_offscreen_target(&mut cam, &cfg, &mut images, &mut stats);
    let present = cam.id();
    commands.spawn((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        ImageNode { image: low.clone(), image_mode: bevy::ui::widget::NodeImageMode::Stretch, ..default() },
        GlobalZIndex(-1000),
        PixelScreen,
    ));
    info!("ringer: pixel view {}x{} ({k} screen px per pixel)", low_size(screen, k).x, low_size(screen, k).y);
    commands.insert_resource(PixelView { low, k, screen, scale, present });
}

/// Follows window resizes: a new low image size, and the 3D cameras' target scale.
pub fn follow_window(
    cfg: Res<crate::Config>,
    mut view: ResMut<PixelView>,
    mut images: ResMut<Assets<Image>>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut targets: Query<&mut RenderTarget, With<Camera3d>>,
) {
    if cfg.out.is_some() {
        return;
    }
    let Ok(w) = window.single() else { return };
    let screen = UVec2::new(w.resolution.physical_width(), w.resolution.physical_height());
    let scale = w.resolution.scale_factor();
    if screen == view.screen && scale == view.scale || screen.x == 0 || screen.y == 0 {
        return;
    }
    let k = chosen_size(screen.y);
    let size = low_size(screen, k);
    if let Some(mut img) = images.get_mut(&view.low) {
        img.resize(Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 });
    }
    view.screen = screen;
    view.scale = scale;
    view.k = k;
    let want = view.target();
    for mut t in &mut targets {
        if matches!(&*t, RenderTarget::Image(i) if i.handle == view.low) {
            *t = want.clone();
        }
    }
}

pub struct PixelViewPlugin;

impl Plugin for PixelViewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, setup).add_systems(PostUpdate, follow_window.before(bevy::camera::CameraUpdateSystems));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dos_resolution_on_a_deck_sized_screen() {
        assert_eq!(pixel_size(800), 4);
        assert_eq!(low_size(UVec2::new(1280, 800), 4), UVec2::new(320, 200));
        assert_eq!(pixel_size(1080), 5);
        assert_eq!(pixel_size(300), 2, "never finer than 2x2");
    }
}
