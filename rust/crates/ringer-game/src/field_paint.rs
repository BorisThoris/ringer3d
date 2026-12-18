//! Paints field ground tiles ahead of time, a few rows a frame within a time budget, so a
//! field shows without the 0.2-1.5 s stall of painting its 1024² tile on the spot (Frozen
//! Lake was the worst). The field picked in the session's setup goes first, then the rest.
//! Works the same on the web (one thread): it only spends a slice of each frame.

use bevy::{platform::collections::HashMap, prelude::*};
use ringer_core::maps::ArenaId;

use crate::arena_look::{FieldBuild, FieldQuality, finish_ground, ground_size, paint_rows};

/// Milliseconds of painting per frame.
const BUDGET_MS: f64 = 3.0;
/// Milliseconds a frame while the field on screen waits for its tile (it shows a placeholder).
const RUSH_BUDGET_MS: f64 = 8.0;

#[derive(Resource, Default)]
pub struct GroundPainter {
    /// The tile being painted: arena, size, painted level 0, next row.
    job: Option<(ArenaId, u32, Vec<u8>, u32)>,
    ready: HashMap<(ArenaId, u32), Image>,
    /// Arenas painted at a size (or taken by the field), not to be painted again.
    done: Vec<(ArenaId, u32)>,
}

impl GroundPainter {
    /// A finished tile for the field to use (None: not painted yet, and the painting goes on).
    pub fn take(&mut self, id: ArenaId, size: u32) -> Option<Image> {
        let img = self.ready.remove(&(id, size))?;
        if !self.done.contains(&(id, size)) {
            self.done.push((id, size));
        }
        Some(img)
    }
    pub fn is_ready(&self, id: ArenaId, size: u32) -> bool {
        self.ready.contains_key(&(id, size))
    }
}

pub struct FieldPaintPlugin;

impl Plugin for FieldPaintPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GroundPainter>().add_systems(Update, (paint_ahead, crate::arena_look::swap_in_ground).chain().after(crate::arena_look::FieldSet));
    }
}

fn paint_ahead(mut p: ResMut<GroundPainter>, s: Option<Res<crate::session::Session>>, q: Res<FieldQuality>, fb: Res<FieldBuild>) {
    let size = ground_size(q.0);
    let first = s.map(|s| s.setup.arena);
    let todo = |p: &GroundPainter, id: ArenaId| !p.done.contains(&(id, size)) && !p.ready.contains_key(&(id, size)) && !fb.has_ground(id, size);
    // The field the player picked jumps the queue.
    if let Some(f) = first {
        if todo(&p, f) && p.job.as_ref().is_none_or(|j| j.0 != f || j.1 != size) {
            p.job = Some((f, size, vec![0u8; (size * size * 4) as usize], 0));
        }
    }
    if p.job.is_none() {
        let Some(next) = ArenaId::ALL.into_iter().find(|id| todo(&p, *id)) else { return };
        p.job = Some((next, size, vec![0u8; (size * size * 4) as usize], 0));
    }
    let t0 = crate::now_ms();
    // A field on screen shows a placeholder until its tile is done: paint that one faster.
    let budget = if fb.awaiting().is_some() { RUSH_BUDGET_MS } else { BUDGET_MS };
    let Some((id, sz, mut level, mut row)) = p.job.take() else { return };
    while row < sz && crate::now_ms() - t0 < budget {
        let end = (row + 16).min(sz);
        paint_rows(id, sz, row..end, &mut level);
        row = end;
    }
    if row < sz {
        p.job = Some((id, sz, level, row));
        return;
    }
    p.ready.insert((id, sz), finish_ground(level, sz));
    info!("ringer: ground for {} painted ahead", id.id());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arena_look::ground_texture;

    /// Asking for a tile before it is painted (the field shows a placeholder then) doesn't stop
    /// the painting: the tile still arrives, whole and the same as painted at once.
    #[test]
    fn an_early_take_does_not_cancel_the_painting() {
        use bevy::ecs::system::RunSystemOnce;
        use ringer_core::save::Quality;
        let mut w = World::new();
        w.init_resource::<GroundPainter>();
        w.insert_resource(FieldQuality(Quality::Low));
        w.init_resource::<FieldBuild>();
        let size = ground_size(Quality::Low);
        w.run_system_once(paint_ahead).unwrap();
        assert!(w.resource_mut::<GroundPainter>().take(ArenaId::Desk, size).is_none(), "one slice can't finish a tile");
        let mut n = 0;
        while !w.resource::<GroundPainter>().is_ready(ArenaId::Desk, size) {
            w.run_system_once(paint_ahead).unwrap();
            n += 1;
            assert!(n < 100_000, "the Desk tile never finished");
        }
        let img = w.resource_mut::<GroundPainter>().take(ArenaId::Desk, size).unwrap();
        assert_eq!(img.data, ground_texture(ArenaId::Desk, size).data);
    }

    #[test]
    fn painting_in_slices_gives_the_same_tile() {
        let size = 64;
        let whole = ground_texture(ArenaId::Ice, size);
        let mut level = vec![0u8; (size * size * 4) as usize];
        for (a, b) in [(0, 7), (7, 40), (40, 64)] {
            paint_rows(ArenaId::Ice, size, a..b, &mut level);
        }
        let sliced = finish_ground(level, size);
        assert_eq!(sliced.data, whole.data);
        assert_eq!(sliced.texture_descriptor.mip_level_count, whole.texture_descriptor.mip_level_count);
    }
}
