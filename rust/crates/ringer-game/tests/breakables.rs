//! Breakables: cosmetic only, seeded, capped, self-cleaning.
//!
//! The isolation test plays the same scripted match headless (tests/headless_match.rs's way)
//! with the breakables plugin and without it, with props standing in the marbles' path, and
//! checks every shot, the scores and the final table hash are identical.

use std::time::Duration;

use bevy::{prelude::*, time::TimeUpdateStrategy};
use ringer_core::Phase;
use ringer_game::breakables::{
    BreakLevel, BreakSettings, Breakables, BreakablesPlugin,
    fracture::{Part, Shape, Style, fracture},
    props::{PropKind, PropSet, spawn_set},
    world::{Caps, DebrisWorld, Recipe, Role},
};
use ringer_game::session::{HUMAN, MatchSetup, Session, SessionPlugin, SessionSet, ShotIntent, autopilot_shot};

fn scripted_person(s: Res<Session>, mut out: MessageWriter<ShotIntent>) {
    if s.human_to_aim() {
        out.write(ShotIntent { seat: HUMAN, shot: autopilot_shot(&s.m) });
    }
}

struct Played {
    hash: String,
    shots: Vec<(usize, ringer_core::Shot)>,
    scores: String,
    frames: u64,
    touched: u32,
}

fn play(setup: &MatchSetup, breakables: bool) -> Played {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0)))
        .add_plugins(SessionPlugin { setup: setup.clone() })
        .add_systems(Update, scripted_person.before(SessionSet));
    if breakables {
        app.add_plugins(BreakablesPlugin);
        app.insert_resource(BreakSettings { choice: None, forced: Some(BreakLevel::High) });
    }
    app.world_mut().resource_mut::<Session>().bot_budget_ms = 0.0;
    let mut frames = 0u64;
    let mut extra = false;
    while app.world().resource::<Session>().m.phase != Phase::GameOver {
        app.update();
        frames += 1;
        if breakables && !extra && frames == 2 {
            // Stand toys inside the ring too, right among the marbles, so they really get hit.
            extra = true;
            let mut b = app.world_mut().resource_mut::<Breakables>();
            assert!(!b.placed.is_empty(), "the field's props were not stood");
            for (i, (kind, at)) in [(PropKind::DominoRun, Vec3::new(0.0, 0.0, 1.2)), (PropKind::BlockTower, Vec3::new(1.4, 0.0, 0.0)), (PropKind::CanPyramid, Vec3::new(-1.4, 0.0, 0.0)), (PropKind::Mannequin, Vec3::new(0.0, 0.0, -1.3))].into_iter().enumerate() {
                let s = PropSet { kind, colors: [0xd8453a, 0x2f6fb8, 0xf0c23a, 0x3d9a4f], scale: 1.0 };
                spawn_set(&mut b.world, &s, at, 99 + i as u32, 50 + i as u32, 9);
            }
        }
        assert!(frames < 2_000_000, "match never ended");
    }
    let touched = if breakables {
        let b = app.world().resource::<Breakables>();
        println!("breakables: {:?}, {} bodies at the end", b.world.stats, b.world.body_count());
        b.world.stats.breaks + b.world.stats.joints_snapped + b.world.stats.contacts
    } else {
        0
    };
    let s = app.world().resource::<Session>();
    Played { hash: s.m.hash(), shots: s.shots.clone(), scores: format!("{:?}", s.m.scores), frames, touched }
}

#[test]
fn breakables_never_change_the_match() {
    let setup = MatchSetup::default();
    let off = play(&setup, false);
    let on = play(&setup, true);
    println!("off: {} shots, {} frames, scores {:?}, hash {}", off.shots.len(), off.frames, off.scores, off.hash);
    println!("on:  {} shots, {} frames, scores {:?}, hash {}, prop hits {}", on.shots.len(), on.frames, on.scores, on.hash, on.touched);
    assert!(on.touched > 0, "the props were never touched: the comparison proves nothing");
    assert_eq!(on.shots.len(), off.shots.len());
    for (i, (a, b)) in on.shots.iter().zip(&off.shots).enumerate() {
        assert_eq!(a, b, "shot {i} differs");
    }
    assert_eq!(on.scores, off.scores);
    assert_eq!(on.hash, off.hash);
    assert_eq!(on.frames, off.frames);
}

#[test]
fn fracture_is_seeded_and_repeatable() {
    let parts = [
        Part { shape: Shape::Box(Vec3::new(0.3, 0.2, 0.25)), offset: Vec3::ZERO, color: 0xd8453a },
        Part { shape: Shape::Prism { sides: 10, r: 0.15, hh: 0.2 }, offset: Vec3::new(0.0, 0.4, 0.0), color: 0x2f6fb8 },
    ];
    for style in [Style::Chunks, Style::Slabs] {
        let a = fracture(&parts, 9, 3, style, 1234);
        let b = fracture(&parts, 9, 3, style, 1234);
        assert_eq!(a, b, "{style:?}: the same seed gave different pieces");
        let c = fracture(&parts, 9, 3, style, 1235);
        assert_ne!(a.pieces, c.pieces, "{style:?}: another seed gave the same pieces");
        let total: f32 = a.pieces.iter().map(|p| p.volume).sum();
        assert!((total - a.volume).abs() / a.volume < 0.03, "{style:?}: pieces {total} vs solid {}", a.volume);
        // Cut faces are drawn lighter than the outside.
        let lum = |c: &[f32; 4]| c[0] + c[1] + c[2];
        let outer = a.intact.col.iter().map(lum).fold(0.0, f32::max);
        let brightest_piece = a.pieces.iter().flat_map(|p| p.mesh.col.iter().map(lum)).fold(0.0, f32::max);
        assert!(brightest_piece > outer, "no lighter inner faces");
    }
}

fn crate_recipe(seed: u32) -> Recipe {
    Recipe { parts: vec![Part { shape: Shape::Box(Vec3::splat(0.2)), offset: Vec3::ZERO, color: 0xb07a45 }], fine: 10, coarse: 3, style: Style::Chunks, seed }
}

/// Stand solids everywhere, smash them all, throw splinters, every frame: the caps hold.
#[test]
fn body_caps_hold_under_a_stress_spawn() {
    for caps in [Caps::high(true), Caps::high(false), Caps::low(true)] {
        let mut w = DebrisWorld::new(caps);
        let mut worst = 0;
        for frame in 0..600u32 {
            w.begin_frame();
            // Keep trying to stand more and to break everything standing.
            for k in 0..8 {
                let kit = w.kit(&crate_recipe(frame % 5));
                let a = (frame * 8 + k) as f32 * 0.37;
                let _ = w.place(kit, Vec3::new(a.cos() * (2.0 + (k as f32)), 0.25 + (frame % 3) as f32 * 0.5, a.sin() * 3.0), Quat::IDENTITY, 0.6, Some(1.0), 1);
            }
            if frame % 3 == 0 {
                w.impact(Vec3::new(0.0, 0.2, 0.0), Vec3::new(6.0, 4.0, 0.0), 20.0);
            }
            w.burst(Vec3::new(1.0, 1.0, 1.0), Vec3::Y, 0xffffff, 12, 6.0);
            w.step();
            worst = worst.max(w.body_count());
            assert!(w.body_count() <= caps.max_bodies, "{} bodies > cap {}", w.body_count(), caps.max_bodies);
        }
        println!("{caps:?}: peak {} bodies, peak spawn/frame {}, {:?}", worst, w.stats.peak_spawn_frame, w.stats);
        assert!(w.stats.peak_spawn_frame <= caps.spawn_per_frame, "spawned {} in a frame > {}", w.stats.peak_spawn_frame, caps.spawn_per_frame);
        assert!(w.stats.breaks > 10, "the stress never broke anything");
        assert!(worst >= caps.max_bodies * 3 / 4, "never got near the cap ({worst})");
    }
}

#[test]
fn debris_sleeps_fades_and_goes() {
    let mut w = DebrisWorld::new(Caps::high(false));
    let kit = w.kit(&crate_recipe(9));
    let id = w.place(kit, Vec3::new(10.0, 0.2, 0.0), Quat::IDENTITY, 0.6, Some(1.0), 1).unwrap();
    w.step();
    w.shatter(id, Vec3::new(9.5, 0.2, 0.0), 2.0);
    let made = w.count(Role::Debris);
    assert!(made >= 5, "only {made} pieces");
    let mut faded = false;
    for _ in 0..(60 * 15) {
        w.begin_frame();
        w.step();
        faded |= w.objs().any(|(_, o)| o.fade.is_some());
        if w.count(Role::Debris) == 0 {
            break;
        }
    }
    assert!(faded, "nothing faded before going");
    assert_eq!(w.count(Role::Debris), 0, "debris still there after 15 s");
    assert!(w.removed.len() >= made + 1);
}

/// The mannequin stands and sways back after a nudge, and loses limbs to a hard hit.
#[test]
fn the_mannequin_wobbles_and_comes_apart() {
    let mut w = DebrisWorld::new(Caps::high(false));
    let s = PropSet { kind: PropKind::Mannequin, colors: [0xd9b38c, 0xc49a6c, 0x8a5634, 0x5a3a22], scale: 1.0 };
    let ids = spawn_set(&mut w, &s, Vec3::new(10.0, 0.0, 0.0), 5, 1, 9);
    // stand, chest, head, arms
    assert_eq!(ids.len(), 5);
    let head = ids[2];
    let h0 = w.pose(head).unwrap().0.y;
    let joints = w.joints_alive();
    assert_eq!(joints, 4);
    // A nudge on the chest: it sways and stays up, nothing breaks.
    w.impact(Vec3::new(9.7, 0.85, 0.0), Vec3::new(0.8, 0.0, 0.0), 0.35);
    let mut lowest = h0;
    for _ in 0..240 {
        w.begin_frame();
        w.step();
        lowest = lowest.min(w.pose(head).map(|p| p.0.y).unwrap_or(0.0));
    }
    let h1 = w.pose(head).unwrap().0.y;
    println!("mannequin head {h0:.3} -> lowest {lowest:.3} -> {h1:.3} after a nudge; {:?}", w.stats);
    assert_eq!(w.stats.breaks + w.stats.joints_snapped, 0, "a nudge broke it");
    assert!(h1 > h0 * 0.85, "it fell over from a nudge ({h0} -> {h1})");
    // A marble at speed through the chest.
    for f in 0..90 {
        w.begin_frame();
        let x = 7.0 + f as f32 * 0.25;
        w.set_marbles(&[(1, Vec3::new(x, 0.85, 0.0), 0.21)]);
        w.step();
    }
    println!("after the hit: {:?}, joints {} of {joints}", w.stats, w.joints_alive());
    assert!(w.stats.joints_snapped + w.stats.breaks > 0, "a hard hit took nothing off");
    assert!(w.joints_alive() < joints);
}
