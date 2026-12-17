//! Script-drawn art for the economy screens (no AI art, nothing loaded): marble thumbnails, a
//! cheap 2D reading of a `MarbleLook` (body shading, the core pattern in its accents, finish,
//! the Shiny glints and a phenomenon's halo, all in the house ink style), the Marble Bag, the
//! reveal's rays, glow and twinkle, and the daily wheel.

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use bevy::prelude::*;
use ringer_core::flex::{Prize, WHEEL};
use ringer_core::forge::{Effect, Finish, MarbleLook, Pattern};

use crate::art::{Canvas, INK, Rgba, circle, rbox, segment};
use crate::field::hex;

fn rgba(s: &str) -> Rgba {
    Rgba::hex(hex(s))
}

/// A cheap hash noise in 0..1 for flecks.
fn hash2(x: f32, y: f32) -> f32 {
    let v = (x * 127.1 + y * 311.7).sin() * 43_758.547;
    v - v.floor()
}

/// One marble, `size` px square.
pub fn marble_image(l: &MarbleLook, size: u32) -> Image {
    let s = size as f32;
    let mut c = Canvas::new(size, size);
    let ctr = Vec2::splat(s * 0.48);
    let r = s * 0.38;
    let base = rgba(&l.base);
    let acc = rgba(&l.accent);
    let acc2 = rgba(&l.accent2);
    let white = Rgba::hex(0xffffff);
    let ink = Rgba::hex(INK);
    let effect = l.effect.unwrap_or(Effect::None);

    // A phenomenon glows round the glass.
    if effect != Effect::None {
        let fx = l.effect_color.as_deref().map(rgba).unwrap_or(acc);
        c.fill(move |p| circle(p, ctr, r * 1.28), move |p| fx.a((1.0 - ((p - ctr).length() - r) / (r * 0.28)).clamp(0.0, 1.0).powf(1.6) * 0.75));
    }
    let line = (s * 0.045).max(2.0);
    let shadow = Vec2::splat(s * 0.03);
    let clarity = l.clarity as f32;
    let dark = base.mix(ink, 0.45);
    let light = base.mix(white, 0.45);
    c.inked(move |p| circle(p, ctr, r), line, shadow, move |p| {
        let q = (p - ctr) / r;
        let lit = (1.0 - (q - Vec2::new(-0.35, -0.4)).length() / 1.6).clamp(0.0, 1.0);
        let body = dark.mix(light, lit);
        // Clear glass: darker middle, bright rim.
        let rim = q.length().powf(3.0);
        body.mix(base.mix(white, 0.2), clarity * rim * 0.5)
    });
    let inside = move |p: Vec2, d: f32| d.max(circle(p, ctr, r * 0.94));
    let k = r / 40.0;
    match l.core {
        Pattern::Solid => {}
        Pattern::Swirl => {
            for (i, col) in [acc, acc2, acc].into_iter().enumerate() {
                let ph = i as f32 * TAU / 3.0;
                c.fill(
                    move |p| {
                        let q = p - ctr;
                        let a = q.y.atan2(q.x);
                        let band = ((a + ph + q.length() / (r * 0.35)).sin() - 0.55) * -6.0 * k;
                        inside(p, band)
                    },
                    move |_| col.a(0.9),
                );
            }
        }
        Pattern::Catseye => {
            c.fill(move |p| inside(p, segment(p, ctr + Vec2::new(-r * 0.75, r * 0.45), ctr + Vec2::new(r * 0.75, -r * 0.45), 5.0 * k)), move |_| acc);
            c.fill(move |p| inside(p, segment(p, ctr + Vec2::new(-r * 0.45, -r * 0.7), ctr + Vec2::new(r * 0.45, r * 0.7), 3.0 * k)), move |_| acc2.a(0.85));
        }
        Pattern::Onionskin => {
            c.fill(
                move |p| {
                    let q = p - ctr;
                    let a = q.y.atan2(q.x);
                    inside(p, ((a * 7.0).sin() * 0.5 + (a * 3.0 + 1.0).sin() * 0.5 - 0.2) * -5.0 * k)
                },
                move |p| acc.mix(acc2, ((p - ctr).length() / r).clamp(0.0, 1.0)).a(0.8),
            );
        }
        Pattern::Opal => {
            for (i, col) in [acc, acc2, acc.mix(acc2, 0.5)].into_iter().enumerate() {
                let o = Vec2::new((i as f32 * 2.1).cos(), (i as f32 * 2.1).sin()) * r * 0.38;
                c.fill(move |p| inside(p, circle(p, ctr + o, r * 0.42)), move |p| col.a(0.55 * (1.0 - ((p - ctr - o).length() / (r * 0.42))).clamp(0.0, 1.0) + 0.15));
            }
        }
        Pattern::Steelie => {
            c.fill(move |p| inside(p, circle(p, ctr, r)), move |p| {
                let q = (p - ctr) / r;
                let a = q.y.atan2(q.x);
                light.mix(dark, (a * 3.0).sin().abs() * 0.5 + q.length() * 0.3).a(0.85)
            });
        }
        Pattern::Clearie => {
            for i in 0..5 {
                let o = Vec2::new(hash2(i as f32, 1.0) - 0.5, hash2(i as f32, 2.0) - 0.5) * r * 1.2;
                let rr = r * (0.05 + 0.07 * hash2(i as f32, 3.0));
                c.fill(move |p| inside(p, circle(p, ctr + o, rr).abs() - k * 1.2), move |_| white.a(0.6));
            }
            c.fill(move |p| inside(p, segment(p, ctr + Vec2::new(-r * 0.3, r * 0.2), ctr + Vec2::new(r * 0.35, -r * 0.1), 2.5 * k)), move |_| acc.a(0.8));
        }
        Pattern::Galaxy => {
            c.fill(move |p| inside(p, circle(p, ctr, r)), move |p| ink.mix(base, 0.35 + 0.3 * (1.0 - (p - ctr).length() / r)).a(0.8));
            c.fill(
                move |p| {
                    let q = p - ctr;
                    let a = q.y.atan2(q.x);
                    inside(p, ((2.0 * a + q.length() / (r * 0.22)).sin() - 0.7) * -5.0 * k)
                },
                move |_| acc.a(0.7),
            );
            for i in 0..18 {
                let o = Vec2::new(hash2(i as f32, 7.0) - 0.5, hash2(i as f32, 9.0) - 0.5) * r * 1.5;
                let rr = k * (0.8 + 1.4 * hash2(i as f32, 4.0));
                c.fill(move |p| inside(p, circle(p, ctr + o, rr)), move |_| acc2.mix(white, 0.5));
            }
        }
        Pattern::Neon => {
            c.fill(move |p| inside(p, ((p - ctr).length() - r * 0.58).abs() - 4.0 * k), move |_| acc);
            c.fill(move |p| inside(p, ((p - ctr).length() - r * 0.58).abs() - 9.0 * k), move |_| acc.a(0.35));
            c.fill(move |p| inside(p, circle(p, ctr, r * 0.22)), move |_| acc2.a(0.9));
        }
        Pattern::Onyx => {
            c.fill(
                move |p| {
                    let q = p - ctr;
                    inside(p, ((q.y + q.x * 0.35) / (r * 0.16)).sin().abs() * 4.0 * k - 2.5 * k)
                },
                move |_| acc.mix(ink, 0.3).a(0.85),
            );
        }
    }
    // Finish: glitter flecks, a pearl sheen, holo/prism bands.
    let sparkle = l.sparkle.unwrap_or(0.0) as f32;
    match l.finish {
        Some(Finish::Glitter) | Some(Finish::Holo) | Some(Finish::Prism) => {
            let n = (10.0 + 30.0 * sparkle) as i32;
            for i in 0..n {
                let o = Vec2::new(hash2(i as f32, 11.0) - 0.5, hash2(i as f32, 13.0) - 0.5) * r * 1.6;
                c.fill(move |p| inside(p, circle(p, ctr + o, k * 1.1)), move |_| white.a(0.9));
            }
            if l.finish != Some(Finish::Glitter) {
                c.fill(move |p| inside(p, circle(p, ctr, r)), move |p| {
                    let t = ((p.x + p.y - 2.0 * ctr.x) / r * 2.0).sin() * 0.5 + 0.5;
                    Rgba::hex(0xff5adc).mix(Rgba::hex(0x7af0ff), t).a(0.22)
                });
            }
        }
        Some(Finish::Pearl) | Some(Finish::Frosted) => {
            c.fill(move |p| inside(p, circle(p, ctr, r)), move |_| white.a(0.18));
        }
        _ => {}
    }
    // The window highlight.
    c.fill(move |p| circle(p, ctr + Vec2::new(-r * 0.38, -r * 0.42), r * 0.2), move |_| white.a(0.92));
    c.fill(move |p| circle(p, ctr + Vec2::new(-r * 0.12, -r * 0.6), r * 0.08), move |_| white.a(0.7));
    if l.shiny == Some(true) {
        for (o, sz) in [(Vec2::new(0.62, -0.72), 1.0), (Vec2::new(0.85, 0.3), 0.6), (Vec2::new(-0.8, 0.7), 0.5)] {
            let at = ctr + o * r;
            let rr = r * 0.22 * sz;
            c.fill(move |p| star4(p - at, rr), move |_| Rgba::hex(0xfffbd0));
        }
    }
    c.image()
}

/// A four-point twinkle, `r` tip to centre.
pub fn star4(q: Vec2, r: f32) -> f32 {
    let a = q.abs();
    let d = (a.x * a.y).sqrt() * 2.2 + a.x.max(a.y) * 0.35;
    d - r * 0.35
}

/// Thumbnails by marble id and size, made on first use.
#[derive(Resource, Default)]
pub struct Thumbs(pub HashMap<(String, u32), Handle<Image>>);

impl Thumbs {
    pub fn get(&mut self, id: &str, size: u32, images: &mut Assets<Image>) -> Handle<Image> {
        self.0.entry((id.to_string(), size)).or_insert_with(|| images.add(marble_image(&ringer_core::premium::look_for(Some(id)), size))).clone()
    }
}

/// A drawstring Marble Bag: cloth body, a gold tie, a ruffled top and a stitched star.
pub fn bag_image() -> Image {
    let (w, h) = (256u32, 288u32);
    let mut c = Canvas::new(w, h);
    let cloth = Rgba::hex(0x8b5cff);
    let deep = Rgba::hex(0x5a2fc0);
    let body = |p: Vec2| circle(p, Vec2::new(128.0, 180.0), 92.0).min(rbox(p, Vec2::new(128.0, 104.0), Vec2::new(46.0, 34.0), 18.0));
    c.inked(body, 7.0, Vec2::new(6.0, 8.0), move |p| {
        let t = ((p.y - 70.0) / 200.0).clamp(0.0, 1.0);
        let side = ((p.x - 128.0).abs() / 100.0).clamp(0.0, 1.0);
        cloth.mix(Rgba::hex(0xffffff), 0.25 * (1.0 - t)).mix(deep, side * side * 0.6 + t * 0.25)
    });
    for (x, r) in [(96.0, 24.0), (128.0, 28.0), (160.0, 24.0)] {
        c.inked(move |p| circle(p, Vec2::new(x, 62.0), r), 6.0, Vec2::ZERO, move |p| cloth.mix(Rgba::hex(0xffffff), 0.3 * (1.0 - ((p.y - 40.0) / 40.0).clamp(0.0, 1.0))));
    }
    let gold = Rgba::hex(0xffc83c);
    c.inked(|p| rbox(p, Vec2::new(128.0, 96.0), Vec2::new(54.0, 9.0), 8.0), 5.0, Vec2::ZERO, move |_| gold);
    c.inked(|p| circle(p, Vec2::new(150.0, 112.0), 10.0), 5.0, Vec2::ZERO, move |_| gold);
    c.inked(|p| segment(p, Vec2::new(150.0, 118.0), Vec2::new(162.0, 146.0), 4.0), 4.0, Vec2::ZERO, move |_| gold);
    let star = |p: Vec2| {
        let q = p - Vec2::new(128.0, 190.0);
        let a = q.y.atan2(q.x) + PI / 2.0;
        let r = 40.0 * (0.55 + 0.45 * ((2.5 * a).cos().abs()).powf(2.2));
        q.length() - r
    };
    c.inked(star, 5.0, Vec2::ZERO, |_| Rgba::hex(0xffd23f));
    c.fill(|p| circle(p, Vec2::new(98.0, 150.0), 14.0), |_| Rgba::hex(0xffffff).a(0.25));
    c.image()
}

/// Light rays: 14 soft wedges (white; tint with the node colour).
pub fn rays_image() -> Image {
    let s = 512u32;
    let mut c = Canvas::new(s, s);
    let ctr = Vec2::splat(s as f32 / 2.0);
    c.fill(
        |_| -1.0,
        move |p| {
            let q = p - ctr;
            let a = q.y.atan2(q.x);
            let band = ((a * 7.0).sin() * 0.5 + 0.5).powf(3.0);
            let fall = (1.0 - q.length() / (s as f32 / 2.0)).clamp(0.0, 1.0);
            Rgba::hex(0xffffff).a(band * fall * 0.85)
        },
    );
    c.image()
}

/// A round glow (white; tint it).
pub fn glow_image() -> Image {
    let s = 256u32;
    let mut c = Canvas::new(s, s);
    let ctr = Vec2::splat(s as f32 / 2.0);
    c.fill(|_| -1.0, move |p| Rgba::hex(0xffffff).a((1.0 - (p - ctr).length() / (s as f32 / 2.0)).clamp(0.0, 1.0).powf(2.0)));
    c.image()
}

pub fn twinkle_image() -> Image {
    let s = 64u32;
    let mut c = Canvas::new(s, s);
    let ctr = Vec2::splat(32.0);
    c.fill(move |p| star4(p - ctr, 30.0), |_| Rgba::hex(0xffffff));
    c.image()
}

/// Slice colours of the daily wheel.
pub const WHEEL_COLOURS: [u32; 8] = [0xff7a2a, 0xffd23f, 0x3d9bff, 0x3ddc84, 0xb05cff, 0xff5aa0, 0x00c8d0, 0xffb81f];

/// The daily wheel: eight slices in the WHEEL order, clockwise from the top.
pub fn wheel_image() -> Image {
    let s = 400u32;
    let mut c = Canvas::new(s, s);
    let ctr = Vec2::splat(196.0);
    let r = 180.0;
    c.inked(move |p| circle(p, ctr, r), 8.0, Vec2::new(5.0, 7.0), move |p| {
        let q = p - ctr;
        // Angle clockwise from the top, 0..1.
        let a = (q.x.atan2(-q.y) / TAU).rem_euclid(1.0);
        let i = ((a * WHEEL.len() as f32) as usize).min(WHEEL.len() - 1);
        Rgba::hex(WHEEL_COLOURS[i]).mix(Rgba::hex(0xffffff), 0.25 * (1.0 - q.length() / r))
    });
    let ink = Rgba::hex(INK);
    for i in 0..WHEEL.len() {
        let a = i as f32 / WHEEL.len() as f32 * TAU;
        let d = Vec2::new(a.sin(), -a.cos());
        c.fill(move |p| segment(p, ctr, ctr + d * r, 2.5), move |_| ink);
    }
    c.inked(move |p| circle(p, ctr, 26.0), 6.0, Vec2::ZERO, |_| Rgba::hex(0xfff4df));
    c.image()
}

/// The wheel's pointer: an inked wedge pointing down.
pub fn wheel_pointer() -> Image {
    let mut c = Canvas::new(64, 72);
    let tri = |p: Vec2| {
        let q = p - Vec2::new(32.0, 30.0);
        (q.x.abs() * 0.87 + q.y * 0.5).max(-q.y - 22.0) - 12.0
    };
    c.inked(tri, 5.0, Vec2::new(3.0, 4.0), |_| Rgba::hex(0xff3d3d));
    c.image()
}

/// The prize label for a wheel slot.
pub fn prize_label(p: Prize) -> String {
    match p {
        Prize::Coins(c) => format!("{c}"),
        Prize::Double(s) => format!("2x {}m", s / 60),
        Prize::Bag => "BAG".into(),
    }
}
