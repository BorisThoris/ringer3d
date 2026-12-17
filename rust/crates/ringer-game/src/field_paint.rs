//! Paints field ground tiles ahead of time, a few rows a frame within a time budget, so a
//! field shows without the 0.2-1.5 s stall of painting its 1024² tile on the spot (Frozen
//! Lake was the worst). The field picked in the session's setup goes first, then the rest.
//! Works the same on the web (one thread): it only spends a slice of each frame.

use bevy::{platform::collections::HashMap, prelude::*};
use ringer_core::maps::ArenaId;

use crate::arena_look::{FieldBuild, FieldQuality, finish_ground, ground_size, paint_rows};

/// Milliseconds of painting per frame.
const BUDGET_MS: f64 = 3.0;

#[derive(Resource, Default)]
pub struct GroundPainter {
    /// The tile being painted: arena, size, painted level 0, next row.
    job: Option<(ArenaId, u32, Vec<u8>, u32)>,
    ready: HashMap<(ArenaId, u32), Image>,
    /// Arenas painted at a size (or taken by the field), not to be painted again.
    done: Vec<(ArenaId, u32)>,
}

impl GroundPainter {
    /// A finished tile for the field to use (None: not painted yet).
    pub fn take(&mut self, id: ArenaId, size: u32) -> Option<Image> {
        if !self.done.contains(&(id, size)) {
            self.done.push((id, size));
        }
        if self.job.as_ref().is_some_and(|j| j.0 == id && j.1 == size) {
            self.job = None;
        }
        self.ready.remove(&(id, size))
    }
    pub fn is_ready(&self, id: ArenaId, size: u32) -> bool {
        self.ready.contains_key(&(id, size))
    }
}

pub struct FieldPaintPlugin;

impl Plugin for FieldPaintPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GroundPainter>().add_systems(Update, paint_ahead.after(crate::arena_look::FieldSet));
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
    let Some((id, sz, mut level, mut row)) = p.job.take() else { return };
    while row < sz && crate::now_ms() - t0 < BUDGET_MS {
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
