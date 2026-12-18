//! The economy screens and online play in the screen shell (screens/): two home cards
//! ("Marbles" and "Play online") whose screens are `Screen::Ext("collection")` and
//! `Screen::Ext("online")`. Entering one opens it; its Back/Leave (or Esc) goes back. When an
//! online match starts the shell moves to the match screen; when the room closes, home.

use bevy::prelude::*;

use super::ui::{self, CollectionScreen, Tab};
use crate::online::lobby_ui::{self, OnlineScreen};
use crate::online::{OnlineCmd, OnlinePhase, OnlineState};
use crate::platform::PresenceState;
use crate::screens::{Go, HomeEntry, Screen, ScreenAppExt};

pub const COLLECTION: Screen = Screen::Ext("collection");
pub const ONLINE: Screen = Screen::Ext("online");

pub struct ShellBridgePlugin;

impl Plugin for ShellBridgePlugin {
    fn build(&self, app: &mut App) {
        app.add_screen("collection", |mut s: ResMut<CollectionScreen>, mut p: ResMut<PresenceState>| ui::open(&mut s, &mut p, Tab::Bag))
            .add_screen("online", |mut s: ResMut<OnlineScreen>, mut p: ResMut<PresenceState>| lobby_ui::open(&mut s, &mut p))
            .add_systems(OnExit(COLLECTION), |mut s: ResMut<CollectionScreen>| s.open = false)
            .add_systems(OnExit(ONLINE), |mut s: ResMut<OnlineScreen>| s.open = false)
            .add_home_entry(HomeEntry::new("online", "Play online", "One on one with a friend", "nova", 20))
            .add_home_entry(HomeEntry::new("collection", "Marbles", "Bags, the Book, the shop, daily rewards", "opal", 40))
            .add_systems(Update, follow);
    }
}

/// Closed from inside (Back / Leave) -> step back; an online match starting -> the match screen;
/// the room gone mid-match -> home.
fn follow(
    state: Res<State<Screen>>,
    coll: Res<CollectionScreen>,
    online: Res<OnlineScreen>,
    st: Res<OnlineState>,
    mut go: MessageWriter<Go>,
    mut cmds: MessageWriter<OnlineCmd>,
    mut last_phase: Local<OnlinePhase>,
    mut last_screen: Local<Option<Screen>>,
) {
    let here = *state.get();
    // Left the match screen (the result card's Menu, the pause menu's Quit) mid-room: leave it.
    if *last_screen == Some(Screen::Match) && here != Screen::Match && matches!(st.phase, OnlinePhase::Playing | OnlinePhase::Over) {
        cmds.write(OnlineCmd::Leave);
    }
    *last_screen = Some(here);
    if here == COLLECTION && !coll.open {
        go.write(Go::back());
    }
    if here == ONLINE && !online.open && st.phase != OnlinePhase::Playing {
        go.write(Go::back());
    }
    if st.phase != *last_phase {
        if st.phase == OnlinePhase::Playing && here != Screen::Match {
            go.write(Go::push(Screen::Match));
        }
        if matches!(st.phase, OnlinePhase::Off | OnlinePhase::Closed) && matches!(*last_phase, OnlinePhase::Playing | OnlinePhase::Over) && here == Screen::Match {
            go.write(Go::home());
        }
        *last_phase = st.phase;
    }
}
