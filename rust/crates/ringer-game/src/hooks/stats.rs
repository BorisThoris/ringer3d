//! The stats overlay (Roblox `Stats.luau`): F3, or View + Y on a pad (Steam Deck: View + Y).
//! Frame rate and frame time, memory, entities in the world, the physics, and the replay check:
//! every shot is played again on the same deterministic physics and the resting table's
//! fingerprint compared with the match's (replay.rs). Not a widget: it never takes focus.

use bevy::{
    input::gamepad::{Gamepad, GamepadButton},
    prelude::*,
};

use super::replay::ReplayCheck;
use crate::ui::rgb;

#[derive(Resource, Default)]
pub struct StatsOverlay {
    pub visible: bool,
    /// The last text shown (tests read it).
    pub lines: Vec<String>,
    acc: f32,
    frames: u32,
    fps: f32,
    ms: f32,
}

#[derive(Component)]
struct StatsText;

pub struct StatsPlugin;

impl Plugin for StatsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StatsOverlay>().add_systems(Update, (toggle, measure, draw).chain());
    }
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, pads: Query<&Gamepad>, mut o: ResMut<StatsOverlay>) {
    let pad = pads.iter().any(|p| p.pressed(GamepadButton::Select) && p.just_pressed(GamepadButton::North));
    if keys.just_pressed(KeyCode::F3) || pad {
        o.visible = !o.visible;
        info!("ringer: stats overlay {}", if o.visible { "on" } else { "off" });
    }
}

fn measure(time: Res<Time<Real>>, mut o: ResMut<StatsOverlay>) {
    o.acc += time.delta_secs();
    o.frames += 1;
    if o.acc >= 0.5 {
        o.fps = o.frames as f32 / o.acc;
        o.ms = o.acc / o.frames as f32 * 1000.0;
        o.acc = 0.0;
        o.frames = 0;
    }
}

/// Resident memory of this process in MB, where there is a cheap way to ask.
pub fn memory_mb() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let s = std::fs::read_to_string("/proc/self/statm").ok()?;
        let pages: f64 = s.split_whitespace().nth(1)?.parse().ok()?;
        Some(pages * 4096.0 / 1_048_576.0)
    }
    #[cfg(target_os = "windows")]
    {
        win::working_set_mb()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

#[cfg(target_os = "windows")]
mod win {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quota_peak_paged: usize,
        quota_paged: usize,
        quota_peak_nonpaged: usize,
        quota_nonpaged: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, cb: u32) -> i32;
    }
    pub fn working_set_mb() -> Option<f64> {
        let mut c = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
        // SAFETY: a plain out-parameter of the documented size, for this process.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        (ok != 0).then(|| c.working_set as f64 / 1_048_576.0)
    }
}

/// The overlay's lines.
pub fn lines(fps: f32, ms: f32, mem: Option<f64>, entities: usize, rc: &ReplayCheck) -> Vec<String> {
    let mut l = vec![
        format!("FPS {}  ({ms:.1} ms)", fps.round() as i64),
        format!("Memory {}   Entities {entities}", mem.map(|m| format!("{} MB", m.round() as i64)).unwrap_or_else(|| "n/a".into())),
        "Physics: ringer-core (Rapier, deterministic f64), 120 Hz".into(),
    ];
    l.extend(rc.lines());
    l
}

fn draw(mut commands: Commands, theme: Option<Res<crate::ui::UiTheme>>, mut o: ResMut<StatsOverlay>, rc: Res<ReplayCheck>, all: Query<Entity>, mut q: Query<(Entity, &mut Text), With<StatsText>>, parents: Query<&ChildOf>) {
    if !o.visible {
        for (e, _) in &q {
            let root = parents.get(e).map(|p| p.parent()).unwrap_or(e);
            commands.entity(root).despawn();
        }
        return;
    }
    let Some(theme) = theme else { return };
    let text = lines(o.fps, o.ms, memory_mb(), all.iter().count(), &rc);
    let joined = text.join("\n");
    o.lines = text;
    match q.iter_mut().next() {
        Some((_, mut t)) => {
            if t.0 != joined {
                t.0 = joined;
            }
        }
        None => {
            let root = commands
                .spawn((
                    Node { padding: UiRect::axes(Val::Px(14.0), Val::Px(10.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..super::abs(Some(18.0), Some(130.0), None, None) },
                    BackgroundColor(rgb(0x14102a).with_alpha(0.78)),
                    GlobalZIndex(60),
                ))
                .id();
            let t = commands.spawn((super::text(&theme, joined, 18.0, false, rgb(0xc8ffd2)), StatsText)).id();
            commands.entity(root).add_child(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_lines() {
        let l = lines(59.6, 16.8, Some(312.4), 1500, &ReplayCheck::default());
        assert_eq!(l[0], "FPS 60  (16.8 ms)");
        assert_eq!(l[1], "Memory 312 MB   Entities 1500");
        assert!(l.iter().any(|x| x.contains("Replay check")));
        assert!(lines(0.0, 0.0, None, 0, &ReplayCheck::default())[1].contains("n/a"));
        #[cfg(target_os = "linux")]
        assert!(memory_mb().is_some_and(|m| m > 1.0));
    }
}
