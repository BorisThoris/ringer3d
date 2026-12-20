// Ringer 3D glass marble, one opaque pass, identical on Vulkan/DX12/Metal, WebGPU and WebGL2.
//
// The mesh is only a proxy (a sphere a touch larger than the marble). Per pixel the shader:
//   1. intersects the view ray with the true sphere (crisp silhouette, discard outside),
//   2. reflects: fresnel-weighted HDRI (equirect, mirror glass needs no prefilter) + key glint,
//   3. refracts into the glass and walks the chord through the interior in the marble's own
//      frame: analytic cat's-eye vanes, volumetric swirl ribbons, galaxy flecks, an opaque
//      inner core, and the ray-marched phenomena (inferno, nebula) ported from effects.ts,
//   4. refracts out the back and intersects the ground plane, so the wood seen through the
//      marble is a real (inverted, magnified) lens image, with Beer-Lambert tint on the way.
// No screen-space transmission, no sorting of transparent shells, no compute.

import bevy_pbr::render::{
    mesh_view_bindings::view,
    forward_io::VertexOutput,
};

struct Marble {
    center: vec4<f32>,   // xyz centre (world), w radius
    rot_x: vec4<f32>,    // local->world rotation columns
    rot_y: vec4<f32>,
    rot_z: vec4<f32>,
    base: vec4<f32>,     // rgb shell colour (linear), w clarity (transmission)
    accent: vec4<f32>,   // rgb, w inner glow
    accent2: vec4<f32>,  // rgb, w iridescence
    absorb: vec4<f32>,   // rgb absorption per world unit, w ior
    fx: vec4<f32>,       // rgb phenomenon colour, w kind (0 none, 1 inferno, 3 nebula)
    fx2: vec4<f32>,      // rgb second colour, w core (0 clear,1 catseye,2 swirl,3 galaxy,4 onion,5 opal,6 neon)
    shape: vec4<f32>,    // x blades, y ribbon count, z seed, w time (s)
    vanes: vec4<f32>,    // blade angles
    rib_turns: vec4<f32>,
    rib_tilt: vec4<f32>,
    rib_width: vec4<f32>,
    sun: vec4<f32>,      // xyz direction to the key light, w strength
    sun_col: vec4<f32>,  // rgb, w ground tile (world units per texture repeat)
    sky_up: vec4<f32>,   // rgb diffuse light from above, w reflection strength
    sky_down: vec4<f32>, // rgb diffuse light from below, w core radius (0 = none)
    ground_light: vec4<f32>, // rgb light on the ground seen through the glass, w ground y
    body: vec4<f32>,     // body.ts: milk, clouds, cloud scale, cloud softness
    body2: vec4<f32>,    // wisp axis xyz, stretch
    cloud_col: vec4<f32>,// rgb, w drift
    milk_col: vec4<f32>, // rgb, w cloud opacity (3.2 * thin)
    fire_col: vec4<f32>, // rgb forward-scatter colour
    seed_off: vec4<f32>, // cloud noise offset
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> m: Marble;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var sky_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var sky_smp: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var ground_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var ground_smp: sampler;

const PI: f32 = 3.14159265;
// Pixel art: the walk through the marble's inside snaps to a grid this many cells across its
// disc, so the pattern is flat pixels while the glass, its glint and what shows through stay smooth.
const PIXEL_CELLS: f32 = 14.0;
const STEPS: i32 = 56;

// ---- noise (effects.ts NOISE, verbatim maths) ------------------------------------------------
fn hash(p0: vec3<f32>) -> f32 {
    var p = fract(p0 * 0.3183099 + 0.1);
    p = p * 17.0;
    return fract(p.x * p.y * p.z * (p.x + p.y + p.z));
}
fn noise(x: vec3<f32>) -> f32 {
    let i = floor(x);
    var f = fract(x);
    f = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(mix(hash(i), hash(i + vec3(1.0, 0.0, 0.0)), f.x), mix(hash(i + vec3(0.0, 1.0, 0.0)), hash(i + vec3(1.0, 1.0, 0.0)), f.x), f.y),
        mix(mix(hash(i + vec3(0.0, 0.0, 1.0)), hash(i + vec3(1.0, 0.0, 1.0)), f.x), mix(hash(i + vec3(0.0, 1.0, 1.0)), hash(i + vec3(1.0, 1.0, 1.0)), f.x), f.y),
        f.z);
}
fn fbm(p0: vec3<f32>) -> f32 {
    var p = p0;
    var a = 0.5;
    var s = 0.0;
    for (var i = 0; i < 4; i++) {
        s += a * noise(p);
        p = p * 2.03 + vec3(1.7, 9.2, 3.1);
        a *= 0.5;
    }
    return s;
}

// ---- phenomena (effects.ts SAMPLERS) ------------------------------------------------------------
fn fx_inferno(q: vec3<f32>, rr: f32, t: f32) -> vec4<f32> {
    let w = vec3(fbm(q * 1.6 + t * 0.25), 0.0, fbm(q * 1.6 - t * 0.2));
    let n = fbm(q * 2.6 + w * 1.4 + vec3(0.0, -t * 1.3, 0.0));
    let rise = smoothstep(-1.0, 0.6, q.y * 0.6 + n * 0.9 - rr * 0.5);
    let d = smoothstep(0.42, 0.78, n) * smoothstep(0.95, 0.15, rr) * (0.4 + rise);
    var col = mix(m.fx.rgb * 0.8, vec3(1.0, 0.82, 0.38), smoothstep(0.55, 0.85, n));
    col = mix(col, vec3(1.0, 0.97, 0.85), smoothstep(0.78, 0.95, n) * smoothstep(0.6, 0.0, rr));
    return vec4(col * (2.2 + 3.0 * d), d * 1.8);
}
fn fx_nebula(q: vec3<f32>, rr: f32, t: f32) -> vec4<f32> {
    let n = fbm(q * 2.4 + vec3(t * 0.03, 0.0, -t * 0.02));
    let n2 = fbm(q * 4.5 - vec3(0.0, t * 0.02, 0.0));
    let d = smoothstep(0.42, 0.85, n) * smoothstep(1.0, 0.15, rr) * 0.55;
    let col = mix(m.fx.rgb, m.fx2.rgb, smoothstep(0.3, 0.8, n2));
    let star = step(0.992, hash(floor(q * 26.0))) * smoothstep(1.0, 0.6, rr);
    return vec4(col * 2.2 + vec3(star) * 9.0, d + star * 0.9);
}

// ---- environment ---------------------------------------------------------------------------
fn sky(d: vec3<f32>) -> vec3<f32> {
    let u = atan2(d.z, d.x) * (0.5 / PI) + 0.5;
    let v = 0.5 - asin(clamp(d.y, -1.0, 1.0)) / PI;
    return textureSampleLevel(sky_tex, sky_smp, vec2(u, v), 0.0).rgb;
}
fn ground(p: vec3<f32>) -> vec3<f32> {
    let uv = vec2(p.x, -p.z) / m.sun_col.w;
    let alb = textureSampleLevel(ground_tex, ground_smp, uv, 1.5).rgb;
    // The marble's own shadow and contact darken the boards right under it.
    let dxz = length(p.xz - m.center.xz) / m.center.w;
    let occl = mix(0.45, 1.0, smoothstep(0.2, 1.6, dxz));
    return alb * m.ground_light.rgb * occl;
}
fn hemi(n: vec3<f32>) -> vec3<f32> {
    return mix(m.sky_down.rgb, m.sky_up.rgb, n.y * 0.5 + 0.5);
}
/// Thin-film interference tint (opal, pearl, galaxy sheen).
fn film(cos_t: f32) -> vec3<f32> {
    let k = 2.2 * sqrt(max(0.0, 1.0 - (1.0 - cos_t * cos_t) / 2.56));
    return 0.55 + 0.45 * cos(2.0 * PI * (k + vec3(0.0, 0.33, 0.67)));
}

// ---- glass body (effects.ts buildBodyVolume) ------------------------------------------------
fn cloud(q: vec3<f32>, t: f32) -> f32 {
    if (m.body.y <= 0.0) { return 0.0; }
    let ax = m.body2.xyz;
    var p = q - ax * dot(q, ax) * (1.0 - 1.0 / m.body2.w);
    let dr = m.cloud_col.w;
    p = p * m.body.z + m.seed_off.xyz + vec3(t * dr, t * dr * 0.4, -t * dr * 0.7);
    let n = fbm(p);
    let th = 0.7 - m.body.y * 0.3;
    return smoothstep(th - m.body.w * 0.5, th + m.body.w * 0.5, n) * smoothstep(1.0, 0.72, length(q));
}

fn wrap_pi(a: f32) -> f32 {
    return a - 2.0 * PI * floor((a + PI) / (2.0 * PI));
}

/// Lit colour of an interior feature: banded like the cel world (soft), plus its own glow.
fn feature(col: vec3<f32>, n: vec3<f32>, l: vec3<f32>, glow: f32) -> vec3<f32> {
    let lam = abs(dot(n, l));
    let lit = m.sun_col.rgb * m.sun.w * (0.25 + 0.75 * lam) * 0.35 + hemi(n) * 0.8;
    return col * lit + col * glow;
}

struct Hit {
    t: f32,
    col: vec3<f32>,
    a: f32,
}

/// Cat's-eye blade i: the plane through the y axis at angle theta, twisted with height.
/// Solved by fixed-point iteration on the twist (converges in 3 steps for twist ~1 rad).
fn vane(qo: vec3<f32>, qd: vec3<f32>, theta: f32, t_max: f32, col: vec3<f32>, l: vec3<f32>) -> Hit {
    let L = 0.74;
    let W = 0.26;
    let twist = 1.1;
    var phi = theta;
    var t = -1.0;
    var nrm = vec3(0.0, 0.0, 1.0);
    for (var k = 0; k < 4; k++) {
        nrm = vec3(sin(phi), 0.0, cos(phi));
        let den = dot(qd, nrm);
        if (abs(den) < 1e-4) { return Hit(-1.0, vec3(0.0), 0.0); }
        t = -dot(qo, nrm) / den;
        let y = qo.y + qd.y * t;
        phi = theta - clamp(y / L, -1.0, 1.0) * twist;
    }
    if (t <= 0.0 || t >= t_max) { return Hit(-1.0, vec3(0.0), 0.0); }
    let hp = qo + qd * t;
    let s = dot(hp, vec3(cos(phi), 0.0, -sin(phi)));
    let tt = hp.y / L * 0.5 + 0.5;
    if (tt <= 0.0 || tt >= 1.0) { return Hit(-1.0, vec3(0.0), 0.0); }
    let w = (3.0 * (1.0 - tt) * (1.0 - tt) * tt + 3.45 * (1.0 - tt) * tt * tt) * W;
    let a = smoothstep(w, w - 0.02, abs(s));
    if (a <= 0.0) { return Hit(-1.0, vec3(0.0), 0.0); }
    let n = select(nrm, -nrm, dot(nrm, qd) > 0.0);
    return Hit(t, feature(col, n, l, m.accent.w), a);
}

/// Swirl / onionskin / galaxy ribbon i: density near a spiral strip (SpiralCurve in marble.ts).
fn ribbon(q: vec3<f32>, i: i32, R0: f32, turns: f32, tilt: f32, width: f32) -> f32 {
    let phase = f32(i) / max(m.shape.y, 1.0) * 2.0 * PI;
    // Undo the curve's tilt about x.
    let c = cos(-tilt);
    let s = sin(-tilt);
    let p = vec3(q.x, q.y * c - q.z * s, q.y * s + q.z * c);
    let ymax = 0.85 * R0;
    if (abs(p.y) >= ymax) { return 0.0; }
    let tt = (p.y / ymax + 1.0) * 0.5;
    let rad = sqrt(max(0.0, R0 * R0 * 0.72 - p.y * p.y)) * 0.85;
    let a = phase + tt * turns * 2.0 * PI;
    let rho = length(p.xz);
    let tang = wrap_pi(atan2(p.z, p.x) - a) * rho;
    let w = width * pow(sin(PI * tt), 0.6);
    let radial = abs(rho - rad);
    return exp(-(tang * tang) / (0.0011)) * smoothstep(w, w * 0.6, radial);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let c = m.center.xyz;
    let r = m.center.w;
    let ro = view.world_position;
    let oc = ro - c;
    // The true ray decides the (smooth) silhouette.
    let rd0 = normalize(in.world_position.xyz - ro);
    let b0 = dot(oc, rd0);
    let h0 = b0 * b0 - (dot(oc, oc) - r * r);
    if (h0 < 0.0) { discard; }
    // The glass itself (its surface, reflections, glint and the ground seen through it) follows
    // the true ray, so the marble stays clear and smooth.
    let rd = rd0;
    let p = ro + rd * (-b0 - sqrt(h0));
    let n = normalize(p - c);
    let cosi = clamp(-dot(rd, n), 0.0, 1.0);
    // The pixel-art look lives inside: the swirls, clouds and cores are walked along a ray snapped
    // to a grid on the disc facing the camera, so each cell of the pattern is one flat pixel.
    let px_fwd = normalize(c - ro);
    var px_side = cross(px_fwd, vec3(0.0, 1.0, 0.0));
    if (dot(px_side, px_side) < 1e-6) { px_side = vec3(1.0, 0.0, 0.0); }
    px_side = normalize(px_side);
    let px_up = cross(px_side, px_fwd);
    let d0 = (p - c) / r;
    let half_cells = PIXEL_CELLS * 0.5;
    var px_g = (floor(vec2(dot(d0, px_side), dot(d0, px_up)) * half_cells) + 0.5) / half_cells;
    let px_len = length(px_g);
    if (px_len > 0.97) { px_g = px_g * (0.97 / px_len); }
    let px_hit = c + r * (px_g.x * px_side + px_g.y * px_up - sqrt(max(1.0 - dot(px_g, px_g), 0.0)) * px_fwd);
    let rds = normalize(px_hit - ro);
    let bs = dot(oc, rds);
    let ps = ro + rds * (-bs - sqrt(max(bs * bs - (dot(oc, oc) - r * r), 0.0)));
    let ns = normalize(ps - c);
    let ior = m.absorb.w;
    let f0 = pow((ior - 1.0) / (ior + 1.0), 2.0);
    let F = f0 + (1.0 - f0) * pow(1.0 - cosi, 5.0);
    let l = m.sun.xyz;

    // ---- reflection -------------------------------------------------------------------------
    let rr = reflect(rd, n);
    var refl = sky(rr) * m.sky_up.w;
    let irid = m.accent2.w;
    refl = refl * mix(vec3(1.0), film(cosi) * 1.6, irid);
    let sl = max(dot(rr, l), 0.0);
    let glint = m.sun_col.rgb * m.sun.w * (pow(sl, 1500.0) * 90.0 + pow(sl, 120.0) * 1.2);

    // ---- into the glass ---------------------------------------------------------------------
    let R = mat3x3<f32>(m.rot_x.xyz, m.rot_y.xyz, m.rot_z.xyz);
    let Rt = transpose(R);
    // The true path through the glass (for the ground behind) ...
    let qo_t = Rt * (p - c) / r;
    let qd_t = normalize(Rt * refract(rd, n, 1.0 / ior));
    let t_exit_t = max(-2.0 * dot(qo_t, qd_t), 0.0);
    // ... and the snapped one, for the pattern inside.
    let qo = Rt * (ps - c) / r;
    let qd = normalize(Rt * refract(rds, ns, 1.0 / ior));
    let ql = Rt * l;
    var t_exit = max(-2.0 * dot(qo, qd), 0.0);

    let core = i32(m.fx2.w + 0.5);
    let fxk = i32(m.fx.w + 0.5);
    let t_fx = m.shape.w;

    // An opaque inner core (galaxy, onionskin, opal) stops the walk.
    var t_core = -1.0;
    let cr = m.sky_down.w;
    if (cr > 0.0) {
        let cb = dot(qo, qd);
        let ch = cb * cb - (dot(qo, qo) - cr * cr);
        if (ch > 0.0) { t_core = -cb - sqrt(ch); }
    }
    let t_end = select(t_exit, t_core, t_core > 0.0);

    // Cat's-eye blades, solved analytically (crisp at any size).
    var hits: array<Hit, 4>;
    let nb = i32(m.shape.x + 0.5);
    for (var i = 0; i < 4; i++) {
        hits[i] = Hit(-1.0, vec3(0.0), 0.0);
        if (core == 1 && i < nb) {
            let col = select(m.accent2.rgb, m.accent.rgb, (i % 2) == 0);
            hits[i] = vane(qo, qd, m.vanes[i], t_end, col, ql);
        }
    }

    // ---- interior walk, front to back -------------------------------------------------------
    let jitter = hash(vec3(in.position.xy, t_fx * 7.0));
    let dt = t_end / f32(STEPS);
    var acc = vec3(0.0);      // light from features (occludes what lies behind)
    var a = 0.0;
    var glow = vec3(0.0);     // light from phenomena (additive, effects.ts)
    var ga = 0.0;
    var bacc = vec3(0.0);     // the glass body: milk and clouds, drawn over the glass (premultiplied)
    var ba = 0.0;
    let key = normalize(Rt * vec3(2.0, 4.0, 3.0));
    let back = normalize(Rt * vec3(-2.5, 1.2, -2.0));
    let vd = qd;
    let fwd = pow(max(dot(vd, back), 0.0), 4.0) * 1.2 + pow(max(dot(vd, key), 0.0), 6.0) * 0.6;
    let has_body = m.body.x > 0.001 || m.body.y > 0.0;
    let nrib = i32(m.shape.y + 0.5);
    for (var s = 0; s < STEPS; s++) {
        let t0 = dt * f32(s);
        let t1 = t0 + dt;
        // Blades crossing this slab.
        for (var i = 0; i < 4; i++) {
            let hv = hits[i];
            if (hv.t >= t0 && hv.t < t1) {
                acc += (1.0 - a) * hv.col * hv.a;
                a += (1.0 - a) * hv.a;
            }
        }
        let q = qo + qd * (t0 + dt * jitter);
        let rq = length(q);
        // Ribbons.
        if (nrib > 0) {
            var R0 = 0.85;
            if (core == 4) { R0 = 0.95; }
            if (core == 3) { R0 = 0.8; }
            for (var i = 0; i < 8; i++) {
                if (i >= nrib) { break; }
                let j = i % 4;
                let d = ribbon(q, i, R0, m.rib_turns[j], m.rib_tilt[j], m.rib_width[j]);
                if (d > 0.002) {
                    var col = select(m.accent2.rgb, m.accent.rgb, (i % 2) == 0);
                    if (core == 3) { col = m.accent.rgb; }
                    let nn = normalize(vec3(q.x, 0.0, q.z) + 1e-4);
                    let k = clamp(d * dt * 40.0, 0.0, 1.0);
                    acc += (1.0 - a) * feature(col, nn, ql, m.accent.w) * k;
                    a += (1.0 - a) * k;
                }
            }
        }
        // Galaxy aventurine: flecks that catch the light.
        if (core == 3 && rq < 0.7) {
            let g = q * 16.0;
            let cell = floor(g);
            if (hash(cell + 3.1) > 0.9) {
                let fp = cell + 0.2 + 0.6 * vec3(hash(cell + 11.0), hash(cell + 23.0), hash(cell + 37.0));
                let dd = length(g - fp) / 16.0;
                let k = smoothstep(0.03, 0.0, dd);
                let tw = 0.4 + 0.6 * pow(hash(cell + 5.0), 3.0);
                glow += (1.0 - ga) * m.accent2.rgb * 6.0 * tw * k;
            }
        }
        // Phenomena and deep interiors, as effects.ts volumeMaterial (uR = 0.9 r).
        if (fxk != 0 && rq < 0.9) {
            let qf = q / 0.9;
            var sm: vec4<f32>;
            if (fxk == 1) { sm = fx_inferno(qf, length(qf), t_fx); } else { sm = fx_nebula(qf, length(qf), t_fx); }
            let k = clamp(sm.a * dt / 0.9 * 1.2, 0.0, 1.0);
            glow += (1.0 - ga) * sm.rgb * k;
            ga += (1.0 - ga) * k;
        }
        // Milk and clouds (uR = 0.97 r).
        if (has_body && ba < 0.97 && rq < 0.97) {
            let qb = q / 0.97;
            let cl = cloud(qb, t_fx);
            let mk = m.body.x * 0.75 * smoothstep(1.0, 0.8, length(qb));
            let dens = mk + cl * m.milk_col.w;
            if (dens > 0.001) {
                var shade = 1.0;
                if (cl > 0.01) { shade = exp(-cloud(qb + key * 0.22, t_fx) * 2.2); }
                let lam = 0.55 + 0.45 * dot(normalize(qb + 1e-4), key);
                let cc = m.cloud_col.rgb * mix(0.42, 1.08, shade) * (0.75 + 0.25 * lam);
                let mc = m.milk_col.rgb * (0.55 + 0.45 * lam) + m.fire_col.rgb * fwd;
                let bc = (cc * cl * m.milk_col.w + mc * mk) / dens;
                let k = clamp(dens * dt / 0.97, 0.0, 1.0);
                bacc += (1.0 - ba) * bc * k;
                ba += (1.0 - ba) * k;
            }
        }
        if (a > 0.98 && (ba > 0.97 || !has_body)) { break; }
    }

    // The inner core, if the walk reached it.
    if (t_core > 0.0 && a < 0.98) {
        let cp = normalize(qo + qd * t_core);
        var ccol = m.base.rgb;
        if (core == 4) { ccol = vec3(0.92, 0.88, 0.79); }
        var cc = feature(ccol, cp, ql, 0.05);
        if (core == 5) { cc = feature(m.accent.rgb * film(abs(dot(cp, qd))) * 1.3, cp, ql, m.accent.w); }
        acc += (1.0 - a) * cc;
        a = 1.0;
    }

    // ---- out the back: the ground through the lens ------------------------------------------
    var bg = vec3(0.0);
    if (a < 0.999) {
        let qe = qo_t + qd_t * t_exit_t;
        var od = refract(qd_t, -normalize(qe), ior);
        if (dot(od, od) < 1e-6) { od = reflect(qd_t, -normalize(qe)); }
        let pe = c + R * qe * r;
        let wd = normalize(R * od);
        let gy = m.ground_light.w;
        if (wd.y < -0.01) {
            bg = ground(pe + wd * ((gy - pe.y) / wd.y));
        } else {
            bg = sky(wd);
        }
    }
    let T = exp(-m.absorb.rgb * t_exit_t * r);
    let transmitted = (bg * (1.0 - a) + acc) * T * m.base.rgb;

    // The part of the glass that is not transmitted shows the shell colour, lit.
    let lam = max(dot(n, l), 0.0);
    let diffuse = m.base.rgb * (m.sun_col.rgb * m.sun.w * lam * 0.32 + hemi(n));
    let clarity = m.base.w;
    let body = mix(diffuse, transmitted, clarity);

    var col = (1.0 - F) * body + F * refl + glint;
    col = bacc + (1.0 - ba) * col;
    // Phenomena glow through the glass like effects.ts' additive shell (acc * 0.55).
    col += glow * 0.55 * mix(vec3(1.0), sqrt(T), 0.5);
    return vec4(col * view.exposure, 1.0);
}
