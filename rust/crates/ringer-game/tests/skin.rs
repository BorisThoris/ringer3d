//! The UI skin's data: the manifest parses, every piece is in every atlas, 9-slice and face
//! insets fit and the stretch bands are uniform (decorations sit in the corners), the alpha
//! hit test rejects transparent corners/notches/shadows and accepts bodies (also on stretched
//! nodes), and the generator is deterministic and matches the checked-in files.
//!
//! The generator test runs `python3 scripts/ui-skin/build.py` twice (needs numpy + Pillow). Set
//! `RINGER_SKIP_GENERATOR=1` to skip it explicitly; a missing python fails the test.

use std::{collections::BTreeMap, path::PathBuf, process::Command};

use bevy::math::Vec2;
use ringer_game::skin::{AlphaMask, Manifest, Piece, decode_png, manifest::ATLASES, node_to_piece, piece_to_node};

fn man() -> Manifest {
    Manifest::embedded()
}

#[test]
fn manifest_parses_and_lists_the_colourways() {
    let m = man();
    assert_eq!(m.version, 1);
    assert_eq!(m.colourways.len(), 3, "three colourways");
    assert!(m.atlas_size[0] <= 2048 && m.atlas_size[1] <= 2048, "WebGL2-safe atlas size: {:?}", m.atlas_size);
    for (c, (name, _)) in m.colourways.iter().zip(ATLASES.iter()) {
        assert_eq!(&c.name, name, "embedded atlases follow manifest order");
        assert_eq!(c.atlas, format!("atlas-{name}.png"));
    }
    assert_eq!(m.font.count, 64);
    assert_eq!(m.glyph('a'), m.glyph('A'), "lowercase shows as uppercase");
    assert_ne!(m.glyph('A'), m.glyph('B'));
}

const REQUIRED: &[&str] = &[
    "frame/main", "frame/pod", "frame/modal", "title_plate", "lcd", "slider/track", "slider/fill", "slider/knob_idle", "slider/knob_hover",
    "slider/knob_pressed", "slider/knob_focus", "toggle/on", "toggle/off", "tab/idle", "tab/hover", "tab/active", "tab/focus", "nub/close_idle",
    "nub/close_hover", "nub/close_pressed", "nub/close_focus", "nub/min_idle", "button/idle", "button/hover", "button/pressed", "button/disabled",
    "button/focus", "button/glint0", "button/glint5", "cursor", "focus/0", "focus/3", "font", "pad/face_a", "pad/face_b", "pad/face_x", "pad/face_y",
    "pad/face_cross", "pad/face_circle", "pad/face_square", "pad/face_triangle", "pad/lb", "pad/rb", "pad/lt", "pad/rt", "pad/dpad", "pad/dpad_up",
    "pad/dpad_down", "pad/dpad_left", "pad/dpad_right", "pad/stick_l", "pad/stick_r", "pad/start", "pad/select",
];

fn alpha_sum(data: &[u8], aw: u32, r: [u32; 4]) -> u64 {
    let mut s = 0u64;
    for y in r[1]..r[1] + r[3] {
        for x in r[0]..r[0] + r[2] {
            s += data[((y * aw + x) * 4 + 3) as usize] as u64;
        }
    }
    s
}

#[test]
fn every_piece_exists_in_every_atlas() {
    let m = man();
    for name in REQUIRED {
        assert!(m.piece(name).is_some(), "piece {name} missing from the manifest");
    }
    for (cw, bytes) in ATLASES {
        let img = decode_png(bytes);
        assert_eq!([img.width(), img.height()], m.atlas_size, "{cw} atlas size");
        let data = img.data.as_ref().expect("atlas data");
        for (name, p) in &m.pieces {
            let [x, y, w, h] = p.rect;
            assert!(x + w <= img.width() && y + h <= img.height(), "{cw}: {name} rect {:?} outside the atlas", p.rect);
            let a = alpha_sum(data, img.width(), p.rect);
            // Something is drawn: at least 3% coverage of the rect.
            assert!(a > (w * h) as u64 * 255 * 3 / 100, "{cw}: {name} is (nearly) empty");
        }
    }
    // Pieces don't overlap.
    let rects: Vec<(&String, [u32; 4])> = m.pieces.iter().map(|(n, p)| (n, p.rect)).collect();
    for (i, (na, a)) in rects.iter().enumerate() {
        for (nb, b) in &rects[i + 1..] {
            let apart = a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1];
            assert!(apart, "{na} overlaps {nb}");
        }
    }
}

/// Uniform stretch bands: rows across the middle columns, and columns down the middle rows, of
/// the body mask are constant, so stretching never smears a decoration's silhouette.
fn band_uniform(mask: &AlphaMask, p: &Piece, horizontal: bool) -> Result<(), String> {
    let [l, t, r, b] = p.slice.unwrap();
    let [px, py, w, h] = p.rect;
    let (l, t, r, b) = (l as u32, t as u32, r as u32, b as u32);
    if horizontal {
        for y in 0..h {
            let v0 = mask.at((px + l) as i64, (py + y) as i64) as i32;
            for x in l..w - r {
                let v = mask.at((px + x) as i64, (py + y) as i64) as i32;
                if (v - v0).abs() > 24 {
                    return Err(format!("row {y}: x {x} = {v}, x {l} = {v0}"));
                }
            }
        }
    } else {
        for x in 0..w {
            let v0 = mask.at((px + x) as i64, (py + t) as i64) as i32;
            for y in t..h - b {
                let v = mask.at((px + x) as i64, (py + y) as i64) as i32;
                if (v - v0).abs() > 24 {
                    return Err(format!("col {x}: y {y} = {v}, y {t} = {v0}"));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn insets_are_inside_bounds_and_stretch_bands_are_uniform() {
    let m = man();
    let mask = AlphaMask::embedded();
    assert_eq!([mask.w, mask.h], m.atlas_size);
    // Slanted shapes (trapezoid tabs, the italic title plate) only promise horizontal stretching.
    let slanted = ["title_plate", "tab/idle", "tab/hover", "tab/active", "tab/focus"];
    for (name, p) in &m.pieces {
        let (w, h) = p.size();
        let [fl, ft, fr, fb] = p.face;
        assert!(fl >= 0.0 && ft >= 0.0 && fr >= 0.0 && fb >= 0.0, "{name}: negative face inset");
        assert!(fl + fr < w && ft + fb < h, "{name}: face insets {:?} don't fit {w}x{h}", p.face);
        assert!(p.min[0] <= w * 2.0 && p.min[1] <= h * 2.0, "{name}: min size");
        if let Some([l, t, r, b]) = p.slice {
            assert!(l >= 0.0 && t >= 0.0 && r >= 0.0 && b >= 0.0, "{name}: negative slice");
            assert!(l + r < w && t + b < h, "{name}: slice {:?} doesn't fit {w}x{h}", p.slice);
            band_uniform(&mask, p, true).unwrap_or_else(|e| panic!("{name}: horizontal stretch band not uniform: {e}"));
            if !slanted.contains(&name.as_str()) {
                band_uniform(&mask, p, false).unwrap_or_else(|e| panic!("{name}: vertical stretch band not uniform: {e}"));
            }
        }
        if let Some([hx, hy]) = p.hotspot {
            assert!(hx < w && hy < h, "{name}: hotspot outside");
        }
    }
}

#[test]
fn alpha_hit_test_rejects_transparent_corners_and_accepts_bodies() {
    let m = man();
    let mask = AlphaMask::embedded();
    let main = m.piece("frame/main").unwrap();
    for node in [Vec2::new(400.0, 300.0), Vec2::new(790.0, 620.0), Vec2::new(320.0, 240.0)] {
        assert!(!mask.hit(main, node, Vec2::new(2.0, 2.0)), "main {node}: top-left corner is transparent");
        assert!(!mask.hit(main, node, Vec2::new(node.x - 3.0, 3.0)), "main {node}: top-right corner is transparent");
        assert!(!mask.hit(main, node, Vec2::new(6.0, node.y - 6.0)), "main {node}: the bottom-left chamfer is cut away");
        assert!(mask.hit(main, node, node * 0.5), "main {node}: the centre is solid");
        // The hard drop shadow (right of the body, below the spoiler) is not the body.
        // Corners scale down with the node when it is smaller than the piece.
        let k = (node.x / 400.0).min(node.y / 300.0).min(1.0);
        assert!(!mask.hit(main, node, Vec2::new(node.x - 18.0 * k, node.y * 0.5)), "main {node}: the shadow does not take clicks");
        // The grille hood sticks up out of the top-left: solid.
        assert!(mask.hit(main, node, Vec2::new(70.0, 14.0) * k), "main {node}: the hood is solid");
        // Outside the node altogether.
        assert!(!mask.hit(main, node, Vec2::new(-1.0, 50.0)));
    }
    let b = m.piece("button/idle").unwrap();
    for node in [Vec2::new(180.0, 60.0), Vec2::new(230.0, 60.0), Vec2::new(400.0, 60.0)] {
        assert!(mask.hit(b, node, Vec2::new(node.x * 0.5, 27.0)), "button {node}: centre");
        assert!(!mask.hit(b, node, Vec2::new(node.x - 5.0, node.y - 5.0)), "button {node}: the clipped corner");
        assert!(!mask.hit(b, node, Vec2::new(2.0, 2.0)), "button {node}: the round corner");
    }
    let modal = m.piece("frame/modal").unwrap();
    let node = Vec2::new(430.0, 260.0);
    assert!(!mask.hit(modal, node, Vec2::new(20.0, 20.0)), "modal: the chamfered top-left");
    assert!(mask.hit(modal, node, Vec2::new(node.x - 50.0, 14.0)), "modal: the nub socket ear is solid");
}

#[test]
fn slice_mapping_round_trips() {
    let m = man();
    let p = m.piece("frame/main").unwrap();
    for node in [Vec2::new(790.0, 620.0), Vec2::new(300.0, 220.0), Vec2::new(250.0, 200.0)] {
        for q in [Vec2::new(5.0, 5.0), Vec2::new(200.0, 150.0), Vec2::new(390.0, 290.0), Vec2::new(160.0, 20.0)] {
            let n = piece_to_node(q, node, p);
            let back = node_to_piece(n, node, p);
            assert!((back - q).length() < 0.01, "{node}: {q} -> {n} -> {back}");
        }
    }
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn files(dir: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect()
}

#[test]
fn generator_is_deterministic_and_matches_the_checked_in_skin() {
    if std::env::var("RINGER_SKIP_GENERATOR").is_ok_and(|v| v == "1") {
        println!("SKIPPED: RINGER_SKIP_GENERATOR=1");
        return;
    }
    let script = repo().join("scripts/ui-skin/build.py");
    let tmp = std::env::temp_dir().join(format!("ringer-skin-test-{}", std::process::id()));
    let outs = [tmp.join("a"), tmp.join("b")];
    // Both runs at once (they are independent).
    let kids: Vec<_> = outs
        .iter()
        .map(|o| Command::new("python3").arg(&script).arg("--out").arg(o).spawn().expect("python3 (with numpy and Pillow) runs the skin generator"))
        .collect();
    for mut k in kids {
        assert!(k.wait().unwrap().success(), "generator failed");
    }
    let a = files(&outs[0]);
    let b = files(&outs[1]);
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for (name, bytes) in &a {
        assert!(bytes == &b[name], "{name} differs between two runs");
    }
    let checked_in = files(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/skin"));
    for (name, bytes) in &a {
        assert!(checked_in.get(name) == Some(bytes), "assets/skin/{name} is stale: rerun scripts/ui-skin/build.py");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
