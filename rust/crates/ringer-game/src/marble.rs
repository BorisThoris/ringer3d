//! Glass marbles: one analytic-sphere material (shaders/marble.wesl) plus the cel-world kit
//! around each marble (ink hull, contact shadow, coloured ground caustic), as marble.ts builds.

use bevy::{
    light::NotShadowCaster,
    prelude::*,
    render::render_resource::{AsBindGroup, Face, ShaderType},
    shader::ShaderRef,
};

use ringer_core::forge::{CloudColour, Effect, MarbleLook, Pattern, marble_body};
use ringer_core::rng::hash_string;

use crate::field::{hex, lin};

/// The renderer's reading of a `MarbleLook` (ringer-core's forge, every id via premium::look_for).
#[derive(Clone, Debug)]
pub struct Look {
    pub id: String,
    pub core: Pattern,
    pub base: u32,
    pub accent: u32,
    pub accent2: u32,
    pub clarity: f32,
    pub glow: f32,
    /// Only the phenomena the shader draws (inferno); the rest read as plain glass for now.
    pub inferno: bool,
    pub effect_color: u32,
    /// The interface colour (forge::ui_color).
    pub ui: u32,
}

impl Look {
    pub fn of(l: &MarbleLook) -> Self {
        Look {
            id: l.id.clone(),
            core: l.core,
            base: hex(&l.base),
            accent: hex(&l.accent),
            accent2: hex(&l.accent2),
            clarity: l.clarity as f32,
            glow: l.glow as f32,
            inferno: l.effect == Some(Effect::Inferno),
            effect_color: l.effect_color.as_deref().map(hex).unwrap_or(hex(&l.accent)),
            ui: hex(&ringer_core::forge::ui_color(Some(l))),
        }
    }
    /// Any marble id, premium ones included.
    pub fn for_id(id: &str) -> Self {
        Look::of(&ringer_core::premium::look_for(Some(id)))
    }
}

pub const SHADER: &str = "embedded://ringer_game/shaders/marble.wesl";
/// marble-forge ink.ts INK.
pub const INK: u32 = 0x17121f;

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct MarbleUniform {
    pub center: Vec4,
    pub rot_x: Vec4,
    pub rot_y: Vec4,
    pub rot_z: Vec4,
    pub base: Vec4,
    pub accent: Vec4,
    pub accent2: Vec4,
    pub absorb: Vec4,
    pub fx: Vec4,
    pub fx2: Vec4,
    pub shape: Vec4,
    pub vanes: Vec4,
    pub rib_turns: Vec4,
    pub rib_tilt: Vec4,
    pub rib_width: Vec4,
    pub sun: Vec4,
    pub sun_col: Vec4,
    pub sky_up: Vec4,
    pub sky_down: Vec4,
    pub ground_light: Vec4,
    pub body: Vec4,
    pub body2: Vec4,
    pub cloud_col: Vec4,
    pub milk_col: Vec4,
    pub fire_col: Vec4,
    pub seed_off: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct MarbleMaterial {
    #[uniform(0)]
    pub u: MarbleUniform,
    #[texture(1)]
    #[sampler(2)]
    pub sky: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub ground: Handle<Image>,
}

impl Material for MarbleMaterial {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// Lighting shared by every marble (the field's key light and sky).
#[derive(Resource, Clone, Copy, Debug)]
pub struct MarbleLighting {
    pub sun_dir: Vec3,
    pub sun_color: Vec3,
    pub sun_strength: f32,
    pub sky_up: Vec3,
    pub sky_down: Vec3,
    pub reflect: f32,
    pub ground_light: Vec3,
    pub ground_tile: f32,
}

/// The marble a material belongs to; its uniform follows the transform every frame.
#[derive(Component)]
pub struct MarbleBody {
    pub material: Handle<MarbleMaterial>,
    pub radius: f32,
}

/// Phenomenon clock (seconds). Fixed for captures so every renderer shows the same frame.
#[derive(Resource, Clone, Copy, Debug)]
pub struct FxClock {
    pub t: f32,
    pub fixed: bool,
}

/// xorshift as marble.ts `rng(seed)`.
struct Rand(u32);
impl Rand {
    fn new(seed: f64) -> Self {
        let s = ((seed * 2654435761.0).floor() as u64 & 0xffff_ffff) as u32;
        Rand(if s == 0 { 1 } else { s })
    }
    fn next(&mut self) -> f32 {
        let mut s = self.0;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.0 = s;
        s as f32 / 4294967296.0
    }
}

fn v3(c: [f32; 3]) -> Vec3 {
    Vec3::from_array(c)
}

/// Build the material parameters for a look, following marble.ts' glass shell recipe.
pub fn uniform_for(look: &Look, radius: f32, seed: f64, lit: &MarbleLighting) -> MarbleUniform {
    let mut rand = Rand::new(seed + look.id.len() as f64 * 0.37);
    let tint = v3(lin(look.base));
    let accent = v3(lin(look.accent));
    let accent2 = v3(lin(look.accent2));
    let lum = tint.dot(Vec3::new(0.2126, 0.7152, 0.0722));
    let dark = lum < 0.05;
    let has_fx = look.inferno;
    let clarity = if has_fx { look.clarity.max(0.72) } else if dark { look.clarity.max(0.5) } else { look.clarity };
    let absorb = if dark { tint.lerp(accent, 0.45) } else { tint };
    let shell = if dark {
        absorb.lerp(Vec3::ONE, 0.22)
    } else if clarity < 0.5 {
        tint
    } else {
        Vec3::ONE.lerp(tint, 1.0 - clarity)
    };
    let bd = marble_body(&look.id);
    let atten = bd.depth as f32 * match (look.core, dark, clarity < 0.5) {
        (Pattern::Clearie, _, _) => radius * 2.6,
        (_, true, _) => radius * 4.5,
        (_, _, true) => radius * 2.2,
        _ => radius * 7.0,
    };
    let sigma = Vec3::new(
        -absorb.x.max(1e-3).ln() / atten,
        -absorb.y.max(1e-3).ln() / atten,
        -absorb.z.max(1e-3).ln() / atten,
    );
    let irid = match look.core {
        Pattern::Opal => 1.0,
        Pattern::Galaxy => 0.4,
        _ => 0.0,
    };
    let glow_k = look.glow.max(0.25);
    // Shader cores: 0 clearie, 1 cat's-eye, 2 swirl, 3 galaxy, 4 onionskin, 5 opal, 6 neon.
    // Solid, steelie and onyx have no interior of their own yet: an opaque opal-style core
    // (solid, steelie) or a galaxy nebula (onyx) stand in.
    let (core_id, ribbons, core_r) = match look.core {
        Pattern::Clearie => (0.0, 0.0, 0.0),
        Pattern::Catseye => (1.0, 0.0, 0.0),
        Pattern::Swirl => (2.0, 4.0, 0.0),
        Pattern::Galaxy | Pattern::Onyx => (3.0, 1.0, if has_fx { 0.0 } else { 0.55 }),
        Pattern::Onionskin => (4.0, 7.0, if has_fx { 0.0 } else { 0.55 }),
        Pattern::Opal | Pattern::Solid | Pattern::Steelie => (5.0, 0.0, if has_fx { 0.38 } else { 0.7 }),
        Pattern::Neon => (6.0, 3.0, 0.5),
    };
    let blades = if look.core == Pattern::Catseye { 3 + (rand.next() * 2.0).floor() as i32 } else { 0 };
    let mut vanes = [0.0f32; 4];
    for (i, v) in vanes.iter_mut().enumerate() {
        if (i as i32) < blades {
            *v = i as f32 / blades as f32 * std::f32::consts::PI + rand.next() * 0.15;
        }
    }
    let onion = look.core == Pattern::Onionskin;
    let mut turns = [0.0f32; 4];
    let mut tilt = [0.0f32; 4];
    let mut width = [0.0f32; 4];
    for i in 0..4 {
        turns[i] = 0.6 + rand.next() * 0.8;
        tilt[i] = (rand.next() - 0.5) * 0.6;
        width[i] = if onion { 0.15 } else { 0.07 + rand.next() * 0.05 };
    }
    if look.core == Pattern::Galaxy {
        turns[0] = 1.2;
        tilt[0] = 0.4;
        width[0] = 0.09;
    }
    // Galaxy and onyx: a deep glowing interior (nebula) in the marble's own colours.
    let (fx_kind, fx_col, fx_col2) = if look.inferno {
        (1.0, v3(lin(look.effect_color)), Vec3::ONE)
    } else if matches!(look.core, Pattern::Galaxy | Pattern::Onyx) {
        (3.0, accent, accent2)
    } else {
        (0.0, Vec3::ZERO, Vec3::ZERO)
    };
    // The body's veil, as marble.ts picks it per pattern.
    let (bm, bc) = (bd.milk as f32, bd.clouds as f32);
    let (milk, clouds, thin) = if has_fx {
        (0.0, bc * 0.5, 0.2)
    } else {
        match look.core {
            Pattern::Clearie => (bm, bc, 1.0),
            Pattern::Opal => (0.0, bc, 0.4),
            _ => (bm * 0.25, bc, 0.25),
        }
    };
    let cloud_col = match bd.cloud_colour {
        CloudColour::White => Vec3::ONE,
        CloudColour::Base => Vec3::ONE.lerp(tint, bd.cloud_tint as f32),
        CloudColour::Accent => Vec3::ONE.lerp(accent, bd.cloud_tint as f32),
        CloudColour::Accent2 => Vec3::ONE.lerp(accent2, bd.cloud_tint as f32),
    };
    let milk_col = if bd.opalescent { Vec3::new(0.72, 0.84, 1.0) } else { tint.lerp(Vec3::ONE, 0.55) };
    let fire_col = if bd.opalescent { Vec3::new(1.0, 0.72, 0.42) } else { tint.lerp(Vec3::ONE, 0.3) };
    let cs = hash_string(&format!("cloud:{}", look.id));
    let axis = Vec3::new(bd.cloud_axis[0] as f32, bd.cloud_axis[1] as f32, bd.cloud_axis[2] as f32);
    let seed_off = Vec3::new((cs % 1000) as f32 / 1000.0 * 50.0, ((cs >> 10) % 1000) as f32 / 20.0, ((cs >> 20) % 1000) as f32 / 20.0);
    MarbleUniform {
        body: Vec4::new(milk, clouds, bd.cloud_scale as f32, bd.cloud_soft as f32),
        body2: axis.extend(bd.cloud_stretch as f32),
        cloud_col: cloud_col.extend(bd.drift as f32),
        milk_col: milk_col.extend(3.2 * thin),
        fire_col: fire_col.extend(0.0),
        seed_off: seed_off.extend(0.0),
        center: Vec4::new(0.0, radius, 0.0, radius),
        rot_x: Vec4::X,
        rot_y: Vec4::Y,
        rot_z: Vec4::Z,
        base: shell.extend(clarity),
        accent: accent.extend(glow_k),
        accent2: accent2.extend(irid),
        absorb: sigma.extend(bd.ior as f32),
        fx: fx_col.extend(fx_kind),
        fx2: fx_col2.extend(core_id),
        shape: Vec4::new(blades as f32, ribbons, (hash_string(&look.id) % 1000) as f32 / 1000.0, 0.0),
        vanes: Vec4::from_array(vanes),
        rib_turns: Vec4::from_array(turns),
        rib_tilt: Vec4::from_array(tilt),
        rib_width: Vec4::from_array(width),
        sun: lit.sun_dir.normalize().extend(lit.sun_strength),
        sun_col: lit.sun_color.extend(lit.ground_tile),
        sky_up: lit.sky_up.extend(lit.reflect),
        sky_down: lit.sky_down.extend(core_r),
        ground_light: lit.ground_light.extend(0.0),
    }
}

/// Shared meshes and kit materials.
#[derive(Resource)]
pub struct MarbleKit {
    pub proxy: Handle<Mesh>,
    pub hull: Handle<Mesh>,
    pub quad: Handle<Mesh>,
    pub ink: Handle<StandardMaterial>,
    pub contact_tex: Handle<Image>,
    pub caustic_tex: Handle<Image>,
}

pub fn make_kit(
    meshes: &mut Assets<Mesh>,
    std_mats: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> MarbleKit {
    let ink = std_mats.add(StandardMaterial {
        base_color: Color::srgb_u8((INK >> 16) as u8, (INK >> 8) as u8, INK as u8),
        unlit: true,
        cull_mode: Some(Face::Front),
        ..default()
    });
    MarbleKit {
        // Unit spheres, scaled per marble. The proxy is 3% oversize: the shader finds the edge.
        proxy: meshes.add(Sphere::new(1.03).mesh().uv(40, 28)),
        hull: meshes.add(Sphere::new(1.0).mesh().uv(32, 22)),
        quad: meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(0.5)).mesh()),
        ink,
        contact_tex: images.add(crate::field::radial_texture(64, &[(0.0, 1.0), (0.35, 0.75), (0.7, 0.22), (1.0, 0.0)], false)),
        caustic_tex: images.add(crate::field::radial_texture(128, &[(0.0, 1.0), (0.18, 0.75), (0.45, 0.18), (1.0, 0.0)], false)),
    }
}

/// A marble's ground decal (contact shadow or caustic): follows its marble across the table.
#[derive(Component)]
pub struct Decal {
    pub of: Entity,
    pub offset: Vec2,
    pub y: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_marble(
    commands: &mut Commands,
    kit: &MarbleKit,
    marble_mats: &mut Assets<MarbleMaterial>,
    std_mats: &mut Assets<StandardMaterial>,
    look: &Look,
    pos: Vec2,
    radius: f32,
    seed: f64,
    lit: &MarbleLighting,
    sky: Handle<Image>,
    ground: Handle<Image>,
    ink: bool,
) -> Entity {
    let u = uniform_for(look, radius, seed, lit);
    let material = marble_mats.add(MarbleMaterial { u, sky, ground });
    let center = Vec3::new(pos.x, radius, pos.y);
    let id = commands
        .spawn((Transform::from_translation(center), Visibility::default(), MarbleBody { material: material.clone(), radius }))
        .with_children(|p| {
            p.spawn((Mesh3d(kit.proxy.clone()), MeshMaterial3d(material), Transform::from_scale(Vec3::splat(radius))));
            if ink {
                // The ink line: a back-face hull 0.14 r out (marble.ts inkHull).
                p.spawn((
                    Mesh3d(kit.hull.clone()),
                    MeshMaterial3d(kit.ink.clone()),
                    Transform::from_scale(Vec3::splat(radius * 1.14)),
                    NotShadowCaster,
                ));
            }
        })
        .id();
    // Contact shadow: soft dark disc right under the marble (GameView.updateCaustics).
    let contact = std_mats.add(StandardMaterial {
        base_color: Color::srgba(0.0, 0.0, 0.0, 0.72),
        base_color_texture: Some(kit.contact_tex.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    commands.spawn((
        Mesh3d(kit.quad.clone()),
        MeshMaterial3d(contact),
        Transform::from_xyz(pos.x, 0.008, pos.y).with_scale(Vec3::new(radius * 2.8, 1.0, radius * 2.8)),
        NotShadowCaster,
        Decal { of: id, offset: Vec2::ZERO, y: 0.008 },
    ));
    // Coloured caustic: the light focused through the glass, thrown away from the sun.
    if look.clarity > 0.05 {
        let src = if look.core == Pattern::Clearie { look.base } else { look.accent };
        let cc = v3(lin(src)).lerp(Vec3::ONE, 0.35) * 0.32 * (lit.sun_strength / 3.0).min(1.0) * 0.55;
        let caustic = std_mats.add(StandardMaterial {
            base_color: Color::linear_rgb(cc.x, cc.y, cc.z),
            base_color_texture: Some(kit.caustic_tex.clone()),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            ..default()
        });
        let d = lit.sun_dir.normalize();
        let (sx, sz) = if d.y > 0.05 { (-d.x / d.y, -d.z / d.y) } else { (0.0, 0.0) };
        let slen = (sx * sx + sz * sz).sqrt().min(1.6);
        let ang = sz.atan2(sx);
        let off = radius * (0.55 + slen * 0.6);
        let offset = Vec2::new(ang.cos(), ang.sin()) * off;
        commands.spawn((
            Mesh3d(kit.quad.clone()),
            MeshMaterial3d(caustic),
            Transform::from_xyz(pos.x + offset.x, 0.012, pos.y + offset.y)
                .with_rotation(Quat::from_rotation_y(-ang))
                .with_scale(Vec3::new(radius * 3.2 * (1.0 + slen * 0.35), 1.0, radius * 3.2)),
            NotShadowCaster,
            Decal { of: id, offset, y: 0.012 },
        ));
    }
    id
}

/// Decals follow their marble on the ground and fade out while it is lifted (or hidden).
pub fn follow_decals(
    mut decals: Query<(&Decal, &mut Transform, &mut Visibility), Without<MarbleBody>>,
    marbles: Query<(&Transform, &Visibility), With<MarbleBody>>,
) {
    for (d, mut t, mut vis) in &mut decals {
        let Ok((mt, mv)) = marbles.get(d.of) else { continue };
        t.translation = Vec3::new(mt.translation.x + d.offset.x, d.y, mt.translation.z + d.offset.y);
        let lifted = mt.translation.y > 0.6;
        let show = *mv != Visibility::Hidden && !lifted;
        let want = if show { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
    }
}

/// Runs [`sync_marbles`] once this frame's transforms are final and before the changed materials
/// are sent to the renderer. Any earlier and the uniform holds last frame's centre: the shader's
/// sphere trails its proxy mesh, and a fast marble shows only its black ink hull.
pub struct MarbleSyncPlugin;

impl Plugin for MarbleSyncPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            sync_marbles.after(bevy::transform::TransformSystems::Propagate).before(bevy::asset::AssetEventSystems),
        );
    }
}

/// Keep each marble's uniform on its body (position, spin) and the shared phenomenon clock.
pub fn sync_marbles(
    clock: Res<FxClock>,
    bodies: Query<(&MarbleBody, &GlobalTransform)>,
    mut mats: ResMut<Assets<MarbleMaterial>>,
) {
    for (body, gt) in &bodies {
        let (_, rot, pos) = gt.to_scale_rotation_translation();
        let m = Mat3::from_quat(rot);
        let center = pos.extend(body.radius);
        // Only touch (and so re-upload) a material whose marble moved or whose clock ran.
        let stale = match mats.get(&body.material) {
            Some(mat) => mat.u.center != center || mat.u.shape.w != clock.t || mat.u.rot_x.truncate() != m.x_axis,
            None => false,
        };
        if !stale {
            continue;
        }
        if let Some(mut mat) = mats.get_mut(&body.material) {
            let u = &mut mat.u;
            u.center = center;
            u.rot_x = m.x_axis.extend(0.0);
            u.rot_y = m.y_axis.extend(0.0);
            u.rot_z = m.z_axis.extend(0.0);
            u.shape.w = clock.t;
        }
    }
}
