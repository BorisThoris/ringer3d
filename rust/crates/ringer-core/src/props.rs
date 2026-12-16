//! How a standing obstacle behaves when a marble hits it, by skin (see the TS core/props.ts).
//!  density  set: it is loose and slides (and turns) when hit; unset: it is set in place
//!  break_at set: a hit harder than this contact force breaks it for the rest of the match

use serde::{Deserialize, Serialize};

use crate::types::Piece;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropTraits {
    pub density: Option<f64>,
    pub break_at: Option<f64>,
}

pub fn traits_for_skin(skin: &str) -> Option<PropTraits> {
    let t = |density: Option<f64>, break_at: Option<f64>| Some(PropTraits { density, break_at });
    match skin {
        // Desk
        "book" => t(Some(4.0), None),
        "eraser" => t(Some(5.0), None),
        "ruler" => t(Some(6.0), None),
        "mug" => t(Some(2.0), Some(360.0)),
        "pot" => t(Some(2.0), Some(260.0)),
        // Street
        "brick" => t(Some(8.0), None),
        "cone" => t(Some(1.5), None),
        // Lawn
        "log" => t(Some(5.0), None),
        "flowerpot" => t(Some(2.5), Some(270.0)),
        // Beach: sandcastles stand until something hits them, then they slump.
        "driftwood" => t(Some(4.0), None),
        "sandcastle" => t(None, Some(120.0)),
        // Ice
        "iceblock" => t(Some(7.0), Some(420.0)),
        _ => None,
    }
}

/// The traits of a map piece, if it is a prop that can move or break.
pub fn prop_traits(p: &Piece) -> Option<PropTraits> {
    match p {
        Piece::Wall { .. } | Piece::Post { .. } => p.skin().and_then(traits_for_skin),
        _ => None,
    }
}

/// A prop's place between shots, by its index in the map's pieces. `a` is its yaw.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropState {
    pub i: usize,
    pub x: f64,
    pub z: f64,
    pub a: f64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub broken: bool,
}

/// Every prop where the map put it.
pub fn initial_props(pieces: &[Piece]) -> Vec<PropState> {
    pieces
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            prop_traits(p)?;
            match p {
                Piece::Wall { x, z, a, .. } => Some(PropState { i, x: *x, z: *z, a: *a, broken: false }),
                Piece::Post { x, z, .. } => Some(PropState { i, x: *x, z: *z, a: 0.0, broken: false }),
                _ => None,
            }
        })
        .collect()
}
