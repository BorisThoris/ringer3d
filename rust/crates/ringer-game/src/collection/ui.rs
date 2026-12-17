//! The economy screens, drawn with the house kit: a coins/aura bar and six tabs.
//! - Bag: the Marble Bag, its odds, "Open" (coins), then the tiered reveal (reveal.rs-style:
//!   shake on rising beats, a flash of the tier's colour, rays, glow, twinkles, confetti for
//!   Epic and up, then rarity, wear and float).
//! - My marbles: the collection grid (script-drawn thumbnails), a marble's card with Melt and
//!   Equip, and Trade up when five of one rarity are picked.
//! - Marble Book: the six sets, what is still missing, Claim.
//! - Shop: the Premium Collection (coins only), the marbles earned in play, the free picks, and
//!   auras (buy, wear).
//! - Daily: the daily reward streak, the welcome-back gift, the weekend event, the daily wheel.
//! - Quests: today's three, Claim, and the all-three bonus.
//!
//! Open it with [`open`] (or set [`CollectionScreen`]); it rebuilds whenever what it shows
//! changes. Taps are hit-tested with the kit (works with synthetic input and without a window).

use std::f32::consts::TAU;

use bevy::{
    prelude::*,
    ui::{ComputedNode, UiGlobalTransform, UiTransform, Val2},
};
use ringer_core::economy::{self, BAG_PRICE, DAILY};
use ringer_core::flex::{self, LEVEL_AURAS, Prize, SHOP_AURAS, WHEEL};
use ringer_core::forge::{TRADE_UP_COUNT, Tier, book_progress, collectible_from_id, effect_info, next_tier};
use ringer_core::premium::{self, NamedMarble};
use ringer_core::progression as prog;

use super::kit::{self, Kit, UiPointer, body, button, color, ink, title};
use super::thumb::{self, Thumbs};
use super::{EcoAction, Economy, LastOutcome, Outcome, QUEST_PARTS, reveal_color, tier_color};
use crate::platform::{PresenceState, WallClock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum Tab {
    #[default]
    Bag,
    Marbles,
    Book,
    Shop,
    Daily,
    Quests,
}

pub const TABS: [(Tab, &str); 6] = [(Tab::Bag, "Bag"), (Tab::Marbles, "My marbles"), (Tab::Book, "Marble Book"), (Tab::Shop, "Shop"), (Tab::Daily, "Daily"), (Tab::Quests, "Quests")];

#[derive(Resource, Default, Debug)]
pub struct CollectionScreen {
    pub open: bool,
    pub tab: Tab,
    /// Picked marbles (ids) on My marbles.
    pub selected: Vec<String>,
    /// A short line under the bar: (text, until).
    pub toast: Option<(String, f64)>,
    /// The wheel's spin: (start time, slot it lands on).
    pub spin: Option<(f64, usize)>,
    built: Option<(Tab, u64, Vec<String>, bool, Option<String>)>,
}

/// Open the economy screens on a tab.
pub fn open(screen: &mut CollectionScreen, presence: &mut PresenceState, tab: Tab) {
    screen.open = true;
    screen.tab = tab;
    presence.set(ringer_steam::presence::Presence::Collection);
}

/// Close them (back to whatever was underneath).
pub fn close(screen: &mut CollectionScreen, presence: &mut PresenceState) {
    screen.open = false;
    presence.set(ringer_steam::presence::Presence::Menu);
}

/// What a tap does.
#[derive(Component, Clone, Debug, PartialEq)]
pub enum UiAct {
    Tab(Tab),
    Eco(EcoAction),
    Pick(String),
    ClearPicks,
    Close,
}

#[derive(Component)]
struct Root;
#[derive(Component)]
struct WheelNode;

/// The bag reveal overlay (one at a time).
#[derive(Resource, Default, Debug)]
pub struct Reveal {
    pub id: Option<String>,
    pub start: f64,
    /// Skip straight to the marble.
    pub skipped: bool,
    pub shown_at: f64,
}

#[derive(Component)]
struct RevealRoot;
#[derive(Component)]
struct RevealPart(Part);
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Bag,
    Flash,
    Rays,
    Glow,
    Marble,
    Text,
    Twinkle(f32, f32),
    Confetti(f32, f32, f32),
}

#[derive(Resource)]
struct RevealArt {
    bag: Handle<Image>,
    rays: Handle<Image>,
    glow: Handle<Image>,
    twinkle: Handle<Image>,
    wheel: Handle<Image>,
    pointer: Handle<Image>,
}

/// Hook for effects (the breakables / "smash" layer): a bag is being opened. Sent when the
/// outcome arrives; the bag bursts `burst_in` seconds later (after the shake, and after the
/// wheel when the wheel paid a bag). The reveal itself is drawn here; react to this to add to it.
#[derive(Message, Clone, Debug)]
pub struct BagOpened {
    pub id: String,
    pub tier: Tier,
    pub burst_in: f64,
    /// A trade-up's new marble rather than a bag.
    pub traded_up: bool,
}

/// Hook for effects: the daily wheel came to rest on `slot` (`flex::WHEEL[slot]`).
#[derive(Message, Clone, Copy, Debug)]
pub struct WheelStopped {
    pub slot: usize,
    pub prize: Prize,
}

pub struct CollectionUiPlugin;

impl Plugin for CollectionUiPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<kit::KitPlugin>() {
            app.add_plugins(kit::KitPlugin);
        }
        app.init_resource::<CollectionScreen>()
            .init_resource::<Reveal>()
            .add_message::<BagOpened>()
            .add_message::<WheelStopped>()
            .init_resource::<Thumbs>()
            .add_systems(Startup, make_art)
            .add_systems(Update, (pad_nav, taps, on_outcome, rebuild, animate_wheel, reveal_build, reveal_animate).chain().after(super::CollectionSet).after(super::nav::NavSet))
            .add_systems(Update, super::nav::mark_controls::<UiAct>);
    }
}

fn make_art(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    commands.insert_resource(RevealArt {
        bag: images.add(thumb::bag_image()),
        rays: images.add(thumb::rays_image()),
        glow: images.add(thumb::glow_image()),
        twinkle: images.add(thumb::twinkle_image()),
        wheel: images.add(thumb::wheel_image()),
        pointer: images.add(thumb::wheel_pointer()),
    });
}

/// Seconds a spin of the wheel takes.
pub const SPIN_SECS: f64 = 3.2;
/// The reveal's beats (TS: 9 shakes, 150 ms less 6 ms a beat, a 260 ms burst).
const SHAKES: usize = 9;
pub fn shake_end() -> f64 {
    (0..SHAKES).map(|i| (150 - i as i32 * 6) as f64 / 1000.0).sum()
}
const BURST: f64 = 0.26;

#[allow(clippy::too_many_arguments)]
fn taps(
    p: Option<Res<UiPointer>>,
    mut screen: ResMut<CollectionScreen>,
    mut presence: ResMut<PresenceState>,
    reveal: Res<Reveal>,
    q: Query<(&UiAct, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    mut acts: MessageWriter<EcoAction>,
) {
    let Some(p) = p else { return };
    if p.tap.is_none() || !screen.open || reveal.id.is_some() || screen.spin.is_some() {
        return;
    }
    let Some(act) = q.iter().find(|(_, n, t, v)| kit::tapped(&p, n, t, v)).map(|(a, ..)| a.clone()) else { return };
    match act {
        UiAct::Tab(t) => {
            screen.tab = t;
            screen.selected.clear();
        }
        UiAct::Eco(a) => {
            if matches!(a, EcoAction::Melt(_) | EcoAction::TradeUp(_)) {
                screen.selected.clear();
            }
            acts.write(a);
        }
        UiAct::Pick(id) => {
            if let Some(i) = screen.selected.iter().position(|x| *x == id) {
                screen.selected.remove(i);
            } else {
                screen.selected.push(id);
            }
        }
        UiAct::ClearPicks => screen.selected.clear(),
        UiAct::Close => close(&mut screen, &mut presence),
    }
}

/// Pad and keyboard on these screens (the controls layer): the tab buttons (shoulders, Q/E)
/// change tab, Back closes the reveal, then the screens; Confirm also closes the reveal. The
/// d-pad / stick and Confirm move and press the focus (nav.rs).
fn pad_nav(
    tabs: Option<MessageReader<crate::controls::TabStep>>,
    backs: Option<MessageReader<crate::controls::FocusBack>>,
    actions: Option<Res<crate::controls::ActionState>>,
    mut screen: ResMut<CollectionScreen>,
    mut presence: ResMut<PresenceState>,
    mut reveal: ResMut<Reveal>,
) {
    let steps: Vec<i32> = tabs.map(|mut t| t.read().map(|s| s.0).collect()).unwrap_or_default();
    let back = backs.is_some_and(|mut b| b.read().count() > 0);
    if !screen.open || screen.spin.is_some() {
        return;
    }
    if reveal.id.is_some() {
        if back || actions.is_some_and(|a| a.just_pressed(crate::controls::Action::Confirm)) {
            reveal.id = None;
        }
        return;
    }
    for step in steps {
        let at = TABS.iter().position(|(t, _)| *t == screen.tab).unwrap_or(0) as i32;
        let n = TABS.len() as i32;
        screen.tab = TABS[((at + step) % n + n) as usize % TABS.len()].0;
        screen.selected.clear();
    }
    if back {
        close(&mut screen, &mut presence);
    }
}

/// Start the reveal / the wheel / a toast for the newest outcome.
fn on_outcome(
    last: Res<LastOutcome>,
    mut seen: Local<f64>,
    mut screen: ResMut<CollectionScreen>,
    mut reveal: ResMut<Reveal>,
    time: Res<Time>,
    mut opened: MessageWriter<BagOpened>,
) {
    if last.at == *seen {
        return;
    }
    *seen = last.at;
    let Some(o) = &last.outcome else { return };
    let now = time.elapsed_secs_f64();
    let text = match o {
        Outcome::Melted(c) => Some(format!("Melted for {c} coins")),
        Outcome::SetClaimed(c) => Some(format!("Set complete: +{c} coins")),
        Outcome::Daily { coins, streak, welcome_back } if *welcome_back > 0 => Some(format!("Day {streak}: +{coins} coins, and +{welcome_back} to welcome you back!")),
        Outcome::Daily { coins, streak, .. } => Some(format!("Day {streak}: +{coins} coins")),
        Outcome::Quest { coins, all_bonus } if *all_bonus > 0 => Some(format!("+{coins} coins, and +{all_bonus} for finishing all three!")),
        Outcome::Quest { coins, .. } => Some(format!("+{coins} coins")),
        Outcome::Bought(n) => Some(format!("{} is yours", premium::named_extra(n).map(|m| m.look.name).unwrap_or_else(|| n.clone()))),
        Outcome::Picked(n) => Some(if n == "none" { "No aura".into() } else { format!("Wearing {n}") }),
        Outcome::Equipped(id) => Some(format!("Playing with {}", premium::look_for(Some(id)).name)),
        Outcome::Refused(e) => Some(e.clone()),
        _ => None,
    };
    if let Some(t) = text {
        screen.toast = Some((t, now + 3.0));
    }
    if let Outcome::Spun { slot, .. } = o {
        screen.spin = Some((now, *slot));
    }
    if let Some(c) = o.reveal() {
        let delay0 = if matches!(o, Outcome::Spun { .. }) { SPIN_SECS + 0.4 } else { 0.0 };
        opened.write(BagOpened { id: c.id.clone(), tier: c.tier, burst_in: delay0 + shake_end(), traded_up: matches!(o, Outcome::TradedUp(_)) });
        // A wheel's bag waits for the wheel to stop.
        let delay = if matches!(o, Outcome::Spun { .. }) { SPIN_SECS + 0.4 } else { 0.0 };
        *reveal = Reveal { id: Some(c.id.clone()), start: now + delay, skipped: false, shown_at: 0.0 };
    }
}

fn spawn(c: &mut Commands, parent: Entity, b: impl Bundle) -> Entity {
    let e = c.spawn(b).id();
    c.entity(parent).add_child(e);
    e
}

fn row(gap: f32) -> Node {
    Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(gap), ..default() }
}

#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    kit: Option<Res<Kit>>,
    mut screen: ResMut<CollectionScreen>,
    eco: Res<Economy>,
    clock: Res<WallClock>,
    time: Res<Time>,
    roots: Query<Entity, With<Root>>,
    mut thumbs: ResMut<Thumbs>,
    mut images: ResMut<Assets<Image>>,
    art: Option<Res<RevealArt>>,
) {
    let (Some(kit), Some(art)) = (kit, art) else { return };
    let now = time.elapsed_secs_f64();
    if screen.toast.as_ref().is_some_and(|(_, until)| *until < now) {
        screen.toast = None;
    }
    let key = (screen.tab, eco.version, screen.selected.clone(), screen.open, screen.toast.as_ref().map(|t| t.0.clone()));
    if screen.built.as_ref() == Some(&key) {
        return;
    }
    screen.built = Some(key);
    for r in &roots {
        commands.entity(r).despawn();
    }
    if !screen.open {
        return;
    }
    let c = &mut commands;
    let root = c
        .spawn((
            Root,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, padding: UiRect::all(Val::Px(18.0)), row_gap: Val::Px(12.0), ..default() },
            ImageNode { image: kit.backdrop.clone(), image_mode: bevy::ui::widget::NodeImageMode::Stretch, ..default() },
            GlobalZIndex(20),
        ))
        .id();
    top_bar(c, &kit, root, &screen, &eco, now);
    let body_e = spawn(c, root, Node { flex_grow: 1.0, flex_direction: FlexDirection::Row, column_gap: Val::Px(16.0), ..default() });
    let day = clock.day();
    match screen.tab {
        Tab::Bag => tab_bag(c, &kit, &art, body_e, &eco),
        Tab::Marbles => tab_marbles(c, &kit, body_e, &eco, &screen, &mut thumbs, &mut images),
        Tab::Book => tab_book(c, &kit, body_e, &eco),
        Tab::Shop => tab_shop(c, &kit, body_e, &eco, &mut thumbs, &mut images),
        Tab::Daily => tab_daily(c, &kit, &art, body_e, &eco, &screen, day, clock.now_s()),
        Tab::Quests => tab_quests(c, &kit, body_e, &eco, day),
    }
}

fn top_bar(c: &mut Commands, kit: &Kit, root: Entity, screen: &CollectionScreen, eco: &Economy, _now: f64) {
    let bar = spawn(c, root, Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() });
    let back = button(c, kit, &kit.grey, "Back", 22.0, UiAct::Close);
    c.entity(bar).add_child(back);
    for (t, name) in TABS {
        let img = if t == screen.tab { &kit.panel_hi } else { &kit.panel };
        let b = button(c, kit, img, name, 20.0, UiAct::Tab(t));
        c.entity(bar).add_child(b);
    }
    spawn(c, bar, Node { flex_grow: 1.0, ..default() });
    let chip = spawn(c, bar, (Node { padding: UiRect::new(Val::Px(14.0), Val::Px(20.0), Val::Px(8.0), Val::Px(10.0)), column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() }, kit::sliced(kit.panel.clone())));
    spawn(c, chip, (Node { width: Val::Px(34.0), height: Val::Px(34.0), ..default() }, ImageNode::new(kit.coin.clone())));
    spawn(c, chip, title(kit, 28.0, ink(), &eco.wallet.coins.to_string()));
    let aura = eco.wallet.aura.unwrap_or(0);
    let chip2 = spawn(c, bar, (Node { padding: UiRect::new(Val::Px(14.0), Val::Px(20.0), Val::Px(10.0), Val::Px(12.0)), flex_direction: FlexDirection::Column, ..default() }, kit::sliced(kit.dark.clone())));
    spawn(c, chip2, body(kit, 13.0, color(0xc9b8ff), "AURA"));
    spawn(c, chip2, title(kit, 18.0, color(kit::CREAM), &format!("{} · {aura}", flex::rank(aura))));
    if let Some((t, _)) = &screen.toast {
        let wrap = spawn(c, root, Node { position_type: PositionType::Absolute, bottom: Val::Px(24.0), width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..default() });
        let pill = spawn(c, wrap, (Node { padding: UiRect::axes(Val::Px(26.0), Val::Px(12.0)), ..default() }, kit::sliced(kit.panel_hi.clone())));
        spawn(c, pill, title(kit, 22.0, ink(), t));
    }
}

fn panel(c: &mut Commands, kit: &Kit, parent: Entity, grow: f32, gap: f32) -> Entity {
    spawn(c, parent, (Node { flex_grow: grow, flex_basis: Val::Px(0.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(gap), padding: UiRect::all(Val::Px(22.0)), ..default() }, kit::sliced(kit.panel.clone())))
}

fn tab_bag(c: &mut Commands, kit: &Kit, art: &RevealArt, parent: Entity, eco: &Economy) {
    let left = spawn(c, parent, Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() });
    spawn(c, left, (Node { width: Val::Px(300.0), height: Val::Px(338.0), ..default() }, ImageNode::new(art.bag.clone())));
    let p = panel(c, kit, parent, 1.0, 10.0);
    spawn(c, p, title(kit, 44.0, ink(), "Marble Bag"));
    spawn(c, p, body(kit, 18.0, ink(), "A brand-new marble, made just for you. Bags cost coins you earn by playing: every match pays coins too."));
    spawn(c, p, title(kit, 20.0, ink(), "What's inside"));
    for (t, odds) in economy::bag_odds() {
        let r = spawn(c, p, row(10.0));
        spawn(c, r, (Node { width: Val::Px(18.0), height: Val::Px(18.0), border_radius: BorderRadius::all(Val::Px(9.0)), ..default() }, BackgroundColor(color(tier_color(t)))));
        spawn(c, r, (Node { width: Val::Px(140.0), ..default() }, title(kit, 20.0, ink(), t.as_str())));
        spawn(c, r, body(kit, 18.0, ink(), &format!("{odds}%")));
    }
    let r = spawn(c, p, Node { margin: UiRect::top(Val::Px(10.0)), column_gap: Val::Px(14.0), align_items: AlignItems::Center, ..default() });
    if eco.wallet.coins >= BAG_PRICE {
        let b = button(c, kit, &kit.orange, &format!("Open for {BAG_PRICE} coins"), 26.0, UiAct::Eco(EcoAction::OpenBag));
        c.entity(r).add_child(b);
    } else {
        // Its own action (the economy refuses it), so its focus id differs from the Bag tab.
        let b = button(c, kit, &kit.grey, &format!("{} more coins", BAG_PRICE - eco.wallet.coins), 24.0, UiAct::Eco(EcoAction::OpenBag));
        c.entity(r).add_child(b);
    }
    spawn(c, r, body(kit, 16.0, ink(), &format!("{} opened so far", eco.wallet.bags_opened)));
}

#[allow(clippy::too_many_arguments)]
fn tab_marbles(c: &mut Commands, kit: &Kit, parent: Entity, eco: &Economy, screen: &CollectionScreen, thumbs: &mut Thumbs, images: &mut Assets<Image>) {
    let grid_panel = spawn(c, parent, (Node { flex_grow: 2.2, flex_basis: Val::Px(0.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(8.0), padding: UiRect::all(Val::Px(18.0)), overflow: Overflow::clip(), ..default() }, kit::sliced(kit.panel.clone())));
    let n = eco.wallet.owned.len();
    spawn(c, grid_panel, title(kit, 24.0, ink(), &format!("{n} marble{}", if n == 1 { "" } else { "s" })));
    let grid = spawn(c, grid_panel, Node { flex_direction: FlexDirection::Row, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(10.0), row_gap: Val::Px(10.0), ..default() });
    // Newest first.
    let shown = 21;
    for o in eco.wallet.owned.iter().rev().take(shown) {
        let picked = screen.selected.contains(&o.id);
        let card = spawn(c, grid, (Node { width: Val::Px(112.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, padding: UiRect::new(Val::Px(8.0), Val::Px(8.0), Val::Px(8.0), Val::Px(12.0)), ..default() }, kit::sliced(if picked { kit.panel_hi.clone() } else { kit.panel.clone() }), UiAct::Pick(o.id.clone())));
        let th = thumbs.get(&o.id, 96, images);
        spawn(c, card, (Node { width: Val::Px(76.0), height: Val::Px(76.0), ..default() }, ImageNode::new(th)));
        spawn(c, card, body(kit, 13.0, color(tier_color(o.tier)).darker(0.15), o.tier.as_str()));
        if eco.equipped == o.id {
            spawn(c, card, body(kit, 12.0, ink(), "Equipped"));
        }
    }
    if n > shown {
        spawn(c, grid_panel, body(kit, 15.0, ink(), &format!("and {} more", n - shown)));
    }
    if n == 0 {
        spawn(c, grid_panel, body(kit, 18.0, ink(), "No marbles yet: open a Marble Bag."));
    }
    let side = panel(c, kit, parent, 1.0, 8.0);
    match screen.selected.as_slice() {
        [] => {
            spawn(c, side, title(kit, 26.0, ink(), "Your marbles"));
            spawn(c, side, body(kit, 17.0, ink(), "Tap a marble to see it, melt it into coins, or play with it."));
            spawn(c, side, body(kit, 17.0, ink(), &format!("Pick {TRADE_UP_COUNT} of one rarity to trade them up for a brand-new marble of the next rarity.")));
        }
        [id] => {
            let Some(cm) = collectible_from_id(id) else { return };
            let look = premium::look_for(Some(id));
            let th = thumbs.get(id, 192, images);
            let r = spawn(c, side, Node { justify_content: JustifyContent::Center, ..default() });
            spawn(c, r, (Node { width: Val::Px(150.0), height: Val::Px(150.0), ..default() }, ImageNode::new(th)));
            spawn(c, side, body(kit, 15.0, color(tier_color(cm.tier)).darker(0.2), &format!("{}{}", if cm.shiny { "Shiny " } else { "" }, cm.tier.as_str())));
            spawn(c, side, title(kit, 26.0, ink(), &look.name));
            let fx = effect_info(cm.effect).map(|i| format!(" · {} inside", i.title)).unwrap_or_default();
            spawn(c, side, body(kit, 15.0, ink(), &format!("{} · float {:.4} · pattern {}{fx}", cm.wear.as_str(), cm.float, cm.pattern)));
            if !cm.traits.is_empty() {
                spawn(c, side, body(kit, 14.0, ink(), &cm.traits.join(" · ")));
            }
            if let Some(t) = eco.wallet.owned.iter().find(|o| o.id == *id).and_then(|o| o.tally) {
                spawn(c, side, body(kit, 14.0, ink(), &format!("{t} captures")));
            }
            let value = economy::melt_value(cm.tier, cm.wear, cm.shiny, cm.effect);
            let r = spawn(c, side, Node { column_gap: Val::Px(10.0), margin: UiRect::top(Val::Px(8.0)), ..default() });
            let b = button(c, kit, &kit.orange, &format!("Melt for {value}"), 20.0, UiAct::Eco(EcoAction::Melt(id.clone())));
            c.entity(r).add_child(b);
            if eco.equipped != *id {
                let b = button(c, kit, &kit.blue, "Play with it", 20.0, UiAct::Eco(EcoAction::Equip(id.clone())));
                c.entity(r).add_child(b);
            }
        }
        picks => {
            spawn(c, side, title(kit, 26.0, ink(), &format!("{} picked", picks.len())));
            let tiers: Vec<Tier> = picks.iter().filter_map(|id| eco.wallet.owned.iter().find(|o| o.id == *id).map(|o| o.tier)).collect();
            let same = tiers.windows(2).all(|w| w[0] == w[1]);
            match (picks.len() == TRADE_UP_COUNT, same, tiers.first().and_then(|t| next_tier(*t))) {
                (true, true, Some(up)) => {
                    spawn(c, side, body(kit, 17.0, ink(), &format!("Five {} marbles become one brand-new {} marble.", tiers[0].as_str(), up.as_str())));
                    let b = button(c, kit, &kit.green, &format!("Trade up to {}", up.as_str()), 22.0, UiAct::Eco(EcoAction::TradeUp(picks.to_vec())));
                    c.entity(side).add_child(b);
                }
                (_, false, _) => {
                    spawn(c, side, body(kit, 17.0, ink(), "They all need to be the same rarity."));
                }
                (_, true, None) => {
                    spawn(c, side, body(kit, 17.0, ink(), "Mythic is the top: nothing to trade up to."));
                }
                _ => {
                    spawn(c, side, body(kit, 17.0, ink(), &format!("Pick {} more of the same rarity to trade up.", TRADE_UP_COUNT.saturating_sub(picks.len()))));
                }
            }
            let b = button(c, kit, &kit.grey, "Clear", 18.0, UiAct::ClearPicks);
            c.entity(side).add_child(b);
        }
    }
}

fn tab_book(c: &mut Commands, kit: &Kit, parent: Entity, eco: &Economy) {
    let p = panel(c, kit, parent, 1.0, 10.0);
    let head = spawn(c, p, row(14.0));
    spawn(c, head, title(kit, 34.0, ink(), "Marble Book"));
    spawn(c, head, body(kit, 17.0, ink(), "Own one of each to complete a set. Each set pays once."));
    let owned = eco.owned_collectibles();
    let claimed = eco.wallet.sets.clone().unwrap_or_default();
    for bp in book_progress(&owned) {
        let r = spawn(c, p, (Node { align_items: AlignItems::Center, column_gap: Val::Px(14.0), padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)), ..default() }, kit::sliced(kit.panel.clone())));
        let left = spawn(c, r, Node { width: Val::Px(230.0), flex_direction: FlexDirection::Column, ..default() });
        spawn(c, left, title(kit, 21.0, ink(), &bp.set.name));
        spawn(c, left, body(kit, 15.0, ink(), &format!("{} of {} · +{} coins", bp.got.len(), bp.set.needs.len(), bp.set.reward)));
        let chips = spawn(c, r, Node { flex_grow: 1.0, flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(6.0), row_gap: Val::Px(6.0), ..default() });
        for need in &bp.set.needs {
            let got = bp.got.contains(need);
            let chip = spawn(c, chips, (Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(5.0)), border_radius: BorderRadius::all(Val::Px(12.0)), ..default() }, BackgroundColor(if got { color(0x3ddc84) } else { color(0xe4dccb) })));
            spawn(c, chip, body(kit, 13.0, if got { ink() } else { color(0x8a8070) }, need));
        }
        if claimed.contains(&bp.set.id) {
            spawn(c, r, title(kit, 18.0, color(0x2a9d5c), "Claimed"));
        } else if bp.done {
            let b = button(c, kit, &kit.green, &format!("Claim {}", bp.set.reward), 18.0, UiAct::Eco(EcoAction::ClaimSet(bp.set.id.clone())));
            c.entity(r).add_child(b);
        }
    }
}

fn named_card(c: &mut Commands, kit: &Kit, parent: Entity, m: &NamedMarble, eco: &Economy, thumbs: &mut Thumbs, images: &mut Assets<Image>) {
    let has = premium::holds(&eco.wallet, &m.look.id);
    let card = spawn(c, parent, (Node { width: Val::Px(150.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(2.0), padding: UiRect::new(Val::Px(8.0), Val::Px(8.0), Val::Px(8.0), Val::Px(12.0)), ..default() }, kit::sliced(kit.panel.clone())));
    let th = thumbs.get(&m.look.id, 96, images);
    spawn(c, card, (Node { width: Val::Px(70.0), height: Val::Px(70.0), ..default() }, ImageNode { image: th, color: if has || m.price.is_some() { Color::WHITE } else { Color::srgba(1.0, 1.0, 1.0, 0.45) }, ..default() }));
    spawn(c, card, (title(kit, 16.0, ink(), &m.look.name), TextLayout::justify(Justify::Center)));
    spawn(c, card, body(kit, 12.0, color(tier_color(m.rarity)).darker(0.2), m.rarity.as_str()));
    if has {
        let eq = eco.equipped == m.look.id;
        let b = button(c, kit, if eq { &kit.panel_hi } else { &kit.blue }, if eq { "Playing" } else { "Play with it" }, 14.0, UiAct::Eco(EcoAction::Equip(m.look.id.clone())));
        c.entity(card).add_child(b);
    } else if let Some(price) = m.price {
        let img = if eco.wallet.coins >= price { &kit.orange } else { &kit.grey };
        let b = button(c, kit, img, &format!("{price}"), 15.0, UiAct::Eco(EcoAction::BuyNamed(m.look.id.clone())));
        c.entity(card).add_child(b);
    } else if let Some(how) = m.earn {
        spawn(c, card, (body(kit, 12.0, ink(), how), TextLayout::justify(Justify::Center)));
    }
}

fn tab_shop(c: &mut Commands, kit: &Kit, parent: Entity, eco: &Economy, thumbs: &mut Thumbs, images: &mut Assets<Image>) {
    let left = panel(c, kit, parent, 1.6, 8.0);
    let head = spawn(c, left, row(12.0));
    spawn(c, head, title(kit, 28.0, ink(), "Premium Collection"));
    spawn(c, head, body(kit, 15.0, ink(), "Coins only, never money. Each one is yours for good."));
    let grid = spawn(c, left, Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(8.0), row_gap: Val::Px(8.0), ..default() });
    for m in premium::premium_collection() {
        named_card(c, kit, grid, &m, eco, thumbs, images);
    }
    let right = panel(c, kit, parent, 1.0, 8.0);
    spawn(c, right, title(kit, 22.0, ink(), "Earned in play"));
    let g2 = spawn(c, right, Node { flex_wrap: FlexWrap::Wrap, column_gap: Val::Px(6.0), row_gap: Val::Px(6.0), ..default() });
    for m in premium::earned_marbles().iter().take(2).chain(premium::free_named().iter().take(1)) {
        named_card(c, kit, g2, m, eco, thumbs, images);
    }
    spawn(c, right, title(kit, 22.0, ink(), "Auras"));
    let level = eco.level();
    let wearing = flex::wearing(&eco.wallet, level);
    for (name, price) in SHOP_AURAS.iter().take(3) {
        let r = spawn(c, right, row(10.0));
        spawn(c, r, (Node { width: Val::Px(110.0), ..default() }, title(kit, 18.0, ink(), name)));
        let owned = eco.wallet.auras.as_ref().is_some_and(|a| a.iter().any(|x| x == name));
        let b = if wearing.as_deref() == Some(*name) {
            button(c, kit, &kit.panel_hi, "Wearing", 14.0, UiAct::Eco(EcoAction::PickAura("none".into())))
        } else if owned {
            button(c, kit, &kit.blue, "Wear", 14.0, UiAct::Eco(EcoAction::PickAura(name.to_string())))
        } else {
            button(c, kit, if eco.wallet.coins >= *price { &kit.orange } else { &kit.grey }, &format!("{price}"), 14.0, UiAct::Eco(EcoAction::BuyAura(name.to_string())))
        };
        c.entity(r).add_child(b);
    }
    let lv: Vec<String> = LEVEL_AURAS.iter().map(|(at, n)| if level >= *at { n.to_string() } else { format!("{n} (lv {at})") }).collect();
    spawn(c, right, body(kit, 13.0, ink(), &format!("Free with levels: {}", lv.join(", "))));
}

#[allow(clippy::too_many_arguments)]
fn tab_daily(c: &mut Commands, kit: &Kit, art: &RevealArt, parent: Entity, eco: &Economy, screen: &CollectionScreen, day: i64, now_s: i64) {
    let left = panel(c, kit, parent, 1.0, 10.0);
    spawn(c, left, title(kit, 32.0, ink(), "Daily reward"));
    let (streak, coins, ready) = economy::next_daily(&eco.wallet, day);
    spawn(c, left, body(kit, 17.0, ink(), if ready { "Come back every day: the streak pays more." } else { "Come back tomorrow to keep your streak" }));
    let strip = spawn(c, left, Node { column_gap: Val::Px(6.0), flex_wrap: FlexWrap::Wrap, row_gap: Val::Px(6.0), ..default() });
    let done = if ready { streak.saturating_sub(1) } else { streak };
    for (i, amount) in DAILY.iter().enumerate() {
        let d = i as u32 + 1;
        let today = ready && d == streak.min(DAILY.len() as u32);
        let img = if today { &kit.panel_hi } else if d <= done { &kit.green } else { &kit.panel };
        let cell = spawn(c, strip, (Node { width: Val::Px(74.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, padding: UiRect::axes(Val::Px(4.0), Val::Px(10.0)), ..default() }, kit::sliced(img.clone())));
        spawn(c, cell, body(kit, 13.0, ink(), &format!("Day {d}")));
        spawn(c, cell, title(kit, 20.0, ink(), &amount.to_string()));
    }
    let back = flex::comeback_bonus(eco.wallet.last_daily, day);
    if ready && back > 0 {
        spawn(c, left, title(kit, 20.0, color(0xc0392b), &format!("Welcome back! +{back} coins with today's reward")));
    }
    if ready {
        let b = button(c, kit, &kit.green, &format!("Claim {coins} coins"), 24.0, UiAct::Eco(EcoAction::ClaimDaily));
        c.entity(left).add_child(b);
    } else {
        spawn(c, left, title(kit, 22.0, ink(), "Claimed today"));
    }
    if let Some((name, x)) = flex::event(now_s) {
        spawn(c, left, title(kit, 20.0, color(0xd35400), &format!("{name}: every match pays x{x}")));
    }
    if eco.wallet.boost_until.unwrap_or(0) > now_s {
        spawn(c, left, title(kit, 18.0, color(0x2a6fd6), &format!("Double coins for {} more minutes", (eco.wallet.boost_until.unwrap_or(0) - now_s + 59) / 60)));
    }

    let right = panel(c, kit, parent, 1.0, 8.0);
    let head = spawn(c, right, row(12.0));
    spawn(c, head, title(kit, 32.0, ink(), "Daily wheel"));
    spawn(c, head, body(kit, 15.0, ink(), "One free spin a day"));
    let stage = spawn(c, right, Node { width: Val::Px(340.0), height: Val::Px(360.0), align_self: AlignSelf::Center, ..default() });
    let wheel = spawn(c, stage, (Node { position_type: PositionType::Absolute, left: Val::Px(10.0), top: Val::Px(26.0), width: Val::Px(320.0), height: Val::Px(320.0), ..default() }, ImageNode::new(art.wheel.clone()), UiTransform::IDENTITY, WheelNode));
    for (i, (_, prize)) in WHEEL.iter().enumerate() {
        let a = (i as f32 + 0.5) / WHEEL.len() as f32 * TAU;
        let rr = 104.0;
        let ctr = Vec2::new(157.0, 157.0) + Vec2::new(a.sin(), -a.cos()) * rr;
        let lab = spawn(c, wheel, (Node { position_type: PositionType::Absolute, left: Val::Px(ctr.x - 40.0), top: Val::Px(ctr.y - 14.0), width: Val::Px(80.0), justify_content: JustifyContent::Center, ..default() }, UiTransform::from_rotation(Rot2::radians(a))));
        let txt = thumb::prize_label(*prize);
        spawn(c, lab, (title(kit, if matches!(prize, Prize::Coins(_)) { 22.0 } else { 17.0 }, color(kit::CREAM), &txt), kit::shadow()));
    }
    spawn(c, stage, (Node { position_type: PositionType::Absolute, left: Val::Px(146.0), top: Val::Px(0.0), width: Val::Px(48.0), height: Val::Px(54.0), ..default() }, ImageNode::new(art.pointer.clone())));
    if flex::can_spin(&eco.wallet, day) {
        let b = button(c, kit, &kit.orange, "Spin", 26.0, UiAct::Eco(EcoAction::Spin));
        let w = spawn(c, right, Node { justify_content: JustifyContent::Center, ..default() });
        c.entity(w).add_child(b);
    } else {
        let line = match screen.spin {
            Some(_) => "Spinning...".to_string(),
            None => "Come back tomorrow for another spin".to_string(),
        };
        spawn(c, right, (title(kit, 20.0, ink(), &line), TextLayout::justify(Justify::Center)));
    }
}

/// Turn the wheel: a few full turns, easing out onto the slot it landed on (clockwise).
fn animate_wheel(
    mut screen: ResMut<CollectionScreen>,
    eco: Res<Economy>,
    clock: Res<WallClock>,
    time: Res<Time>,
    mut q: Query<&mut UiTransform, With<WheelNode>>,
    mut stopped: MessageWriter<WheelStopped>,
) {
    let now = time.elapsed_secs_f64();
    // Turning the wheel clockwise by this brings the slot's middle under the pointer.
    let target = |slot: usize| TAU * 5.0 - (slot as f32 + 0.5) / WHEEL.len() as f32 * TAU;
    let angle = match screen.spin {
        Some((start, slot)) => {
            let t = ((now - start) / SPIN_SECS).clamp(0.0, 1.0) as f32;
            if t >= 1.0 {
                screen.spin = None;
                stopped.write(WheelStopped { slot, prize: WHEEL[slot].1 });
                screen.built = None;
            }
            target(slot) * (1.0 - (1.0 - t).powi(3))
        }
        // After today's spin, rest on today's slot (the spin is a pure function of the day).
        None if !flex::can_spin(&eco.wallet, clock.day()) => {
            let w = ringer_core::economy::Wallet { last_spin: None, ..eco.wallet.clone() };
            flex::spin(&w, clock.day(), clock.now_s()).map(|(_, s)| target(s)).unwrap_or(0.0)
        }
        None => 0.0,
    };
    let want = Rot2::radians(angle.rem_euclid(TAU));
    for mut t in &mut q {
        if t.rotation != want {
            t.rotation = want;
        }
    }
}

fn tab_quests(c: &mut Commands, kit: &Kit, parent: Entity, eco: &Economy, day: i64) {
    let p = panel(c, kit, parent, 1.0, 12.0);
    let head = spawn(c, p, row(14.0));
    spawn(c, head, title(kit, 34.0, ink(), "Daily quests"));
    spawn(c, head, body(kit, 17.0, ink(), "New quests every day"));
    let q = prog::quests_for(eco.wallet.quests.as_ref(), day, eco.wallet.quest_seed.unwrap_or(0), &QUEST_PARTS);
    for e in &q.list {
        let Some(d) = prog::quest_def(&e.id) else { continue };
        let r = spawn(c, p, (Node { align_items: AlignItems::Center, column_gap: Val::Px(16.0), padding: UiRect::axes(Val::Px(18.0), Val::Px(12.0)), ..default() }, kit::sliced(if e.claimed { kit.green.clone() } else { kit.panel.clone() })));
        let left = spawn(c, r, Node { width: Val::Px(360.0), flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), ..default() });
        spawn(c, left, title(kit, 22.0, ink(), d.text));
        let well = spawn(c, left, (Node { width: Val::Px(340.0), height: Val::Px(30.0), padding: UiRect::all(Val::Px(8.0)), ..default() }, kit::sliced(kit.well.clone())));
        spawn(c, well, (Node { width: Val::Percent(100.0 * e.progress as f32 / d.goal as f32), height: Val::Percent(100.0), ..default() }, ImageNode { image: kit.meter.clone(), image_mode: bevy::ui::widget::NodeImageMode::Stretch, ..default() }));
        spawn(c, r, (Node { width: Val::Px(90.0), ..default() }, title(kit, 22.0, ink(), &format!("{}/{}", e.progress, d.goal))));
        let rew = spawn(c, r, row(6.0));
        spawn(c, rew, (Node { width: Val::Px(26.0), height: Val::Px(26.0), ..default() }, ImageNode::new(kit.coin.clone())));
        spawn(c, rew, title(kit, 22.0, ink(), &format!("+{}", d.reward)));
        spawn(c, r, Node { flex_grow: 1.0, ..default() });
        if e.claimed {
            spawn(c, r, title(kit, 20.0, ink(), "Claimed"));
        } else if e.progress >= d.goal {
            let b = button(c, kit, &kit.green, "Claim", 22.0, UiAct::Eco(EcoAction::ClaimQuest(e.id.clone())));
            c.entity(r).add_child(b);
        }
    }
    let all = prog::all_claimed(&q);
    let bonus = spawn(c, p, (Node { align_items: AlignItems::Center, column_gap: Val::Px(12.0), padding: UiRect::axes(Val::Px(18.0), Val::Px(12.0)), ..default() }, kit::sliced(if all { kit.green.clone() } else { kit.panel_hi.clone() })));
    spawn(c, bonus, title(kit, 22.0, ink(), &format!("Finish all three: +{} bonus coins", prog::ALL_QUESTS_BONUS)));
    spawn(c, bonus, body(kit, 17.0, ink(), if all { "Done for today!" } else { "" }));
    let ready = prog::quests_ready(&q);
    if ready > 0 {
        spawn(c, p, body(kit, 16.0, ink(), &format!("{ready} ready to claim")));
    }
}

// ---- The bag reveal --------------------------------------------------------------------

fn reveal_build(
    mut commands: Commands,
    kit: Option<Res<Kit>>,
    art: Option<Res<RevealArt>>,
    mut reveal: ResMut<Reveal>,
    roots: Query<Entity, With<RevealRoot>>,
    mut thumbs: ResMut<Thumbs>,
    mut images: ResMut<Assets<Image>>,
    p: Option<Res<UiPointer>>,
    time: Res<Time>,
    mut built: Local<Option<String>>,
) {
    let (Some(kit), Some(art)) = (kit, art) else { return };
    let now = time.elapsed_secs_f64();
    // Taps: during the shake/burst skip to the marble; on the marble, close.
    if reveal.id.is_some() && now >= reveal.start && p.as_ref().is_some_and(|p| p.tap.is_some()) {
        let shown = reveal.skipped || now - reveal.start >= shake_end() + BURST;
        if shown && now - reveal.shown_at > 0.3 {
            reveal.id = None;
        } else if !shown {
            reveal.skipped = true;
            reveal.shown_at = now;
        }
    }
    if *built == reveal.id {
        return;
    }
    *built = reveal.id.clone();
    for r in &roots {
        commands.entity(r).despawn();
    }
    let Some(id) = reveal.id.clone() else { return };
    let Some(cm) = collectible_from_id(&id) else { return };
    let look = premium::look_for(Some(&id));
    let rc = color(reveal_color(cm.tier));
    let big = matches!(cm.tier, Tier::Legendary | Tier::Mythic);
    let c = &mut commands;
    let root = c
        .spawn((
            RevealRoot,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(color(0x120d1c).with_alpha(0.88)),
            GlobalZIndex(40),
        ))
        .id();
    let centred = |w: f32, h: f32| Node { position_type: PositionType::Absolute, left: Val::Percent(50.0), top: Val::Percent(44.0), width: Val::Px(w), height: Val::Px(h), margin: UiRect::new(Val::Px(-w / 2.0), Val::ZERO, Val::Px(-h / 2.0), Val::ZERO), ..default() };
    spawn(c, root, (centred(760.0, 760.0), ImageNode { image: art.rays.clone(), color: rc.with_alpha(0.0), ..default() }, UiTransform::IDENTITY, RevealPart(Part::Rays)));
    spawn(c, root, (centred(420.0, 420.0), ImageNode { image: art.glow.clone(), color: rc.with_alpha(0.0), ..default() }, UiTransform::IDENTITY, RevealPart(Part::Glow)));
    let n = if big { 14 } else { 8 };
    for i in 0..n {
        let a = i as f32 / n as f32 * TAU + i as f32 * 0.12;
        spawn(c, root, (centred(34.0, 34.0), ImageNode { image: art.twinkle.clone(), color: Color::WHITE.with_alpha(0.0), ..default() }, UiTransform::IDENTITY, RevealPart(Part::Twinkle(a, (i % 5) as f32 * 0.18))));
    }
    let th = thumbs.get(&id, 256, &mut images);
    spawn(c, root, (centred(250.0, 250.0), ImageNode { image: th, color: Color::WHITE.with_alpha(0.0), ..default() }, UiTransform::IDENTITY, RevealPart(Part::Marble)));
    spawn(c, root, (centred(240.0, 270.0), ImageNode::new(art.bag.clone()), UiTransform::IDENTITY, RevealPart(Part::Bag)));
    if matches!(cm.tier, Tier::Epic) || big {
        let pieces = if big { 60 } else { 30 };
        let cols = [0xff7a2a, 0xffd23f, 0x3d9bff, 0x3ddc84, 0xb05cff, 0xff5aa0];
        for i in 0..pieces {
            let h = |k: f32| ((i as f32 * 12.9898 + k * 78.233).sin() * 43_758.547).fract().abs();
            spawn(c, root, (centred(10.0, 16.0), BackgroundColor(color(cols[i % cols.len()]).with_alpha(0.0)), UiTransform::IDENTITY, RevealPart(Part::Confetti(h(1.0), h(2.0), h(3.0)))));
        }
    }
    spawn(c, root, (Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(rc.with_alpha(0.0)), RevealPart(Part::Flash)));
    let text = spawn(c, root, (Node { position_type: PositionType::Absolute, bottom: Val::Px(40.0), width: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(4.0), ..default() }, Visibility::Hidden, RevealPart(Part::Text)));
    spawn(c, text, (title(&kit, 26.0, rc, &format!("{}{}", if cm.shiny { "Shiny " } else { "" }, cm.tier.as_str())), kit::shadow()));
    spawn(c, text, (title(&kit, 52.0, color(kit::CREAM), &look.name), kit::shadow()));
    let fx = if cm.effect != ringer_core::forge::Effect::None { format!(" · {} inside", cm.effect_name()) } else { String::new() };
    spawn(c, text, body(&kit, 20.0, color(0xe8e0f5), &format!("{} · float {:.4}{fx}", cm.wear.as_str(), cm.float)));
    spawn(c, text, body(&kit, 16.0, color(0xa89cc0), "Tap to continue"));
}

trait EffectName {
    fn effect_name(&self) -> String;
}
impl EffectName for ringer_core::forge::Collectible {
    fn effect_name(&self) -> String {
        effect_info(self.effect).map(|i| i.title.to_string()).unwrap_or_default()
    }
}

#[allow(clippy::type_complexity)]
fn reveal_animate(reveal: Res<Reveal>, time: Res<Time>, mut q: Query<(&RevealPart, Option<&mut UiTransform>, Option<&mut ImageNode>, Option<&mut BackgroundColor>, Option<&mut Visibility>)>) {
    let Some(_) = &reveal.id else { return };
    let now = time.elapsed_secs_f64();
    let t = (now - reveal.start).max(0.0);
    let shake = shake_end();
    // Seconds since the marble showed.
    let show = if reveal.skipped { now - reveal.shown_at } else { t - shake - BURST };
    let burst = if reveal.skipped { -1.0 } else { t - shake };
    // Which shake beat, for the swing.
    let mut beat = 0usize;
    let mut acc = 0.0;
    while beat < SHAKES && acc + (150 - beat as i32 * 6) as f64 / 1000.0 <= t {
        acc += (150 - beat as i32 * 6) as f64 / 1000.0;
        beat += 1;
    }
    for (part, tr, img, bg, vis) in &mut q {
        let set_alpha = |img: Option<Mut<ImageNode>>, a: f32| {
            if let Some(mut i) = img {
                let c = i.color.with_alpha(a.clamp(0.0, 1.0));
                if i.color != c {
                    i.color = c;
                }
            }
        };
        match part.0 {
            Part::Bag => {
                let on = show < 0.0 && burst < 0.0;
                if let Some(mut tr) = tr {
                    let deg = 4.0 + beat as f32 * 1.6;
                    let swing = if beat % 2 == 0 { 1.0 } else { -1.0 } * deg.to_radians();
                    tr.rotation = Rot2::radians(if on { swing } else { 0.0 });
                    tr.scale = Vec2::splat(if on { 1.0 + beat as f32 * 0.015 } else { 0.0 });
                }
                set_alpha(img, if on { 1.0 } else { 0.0 });
            }
            Part::Flash => {
                let a = if (0.0..BURST + 0.3).contains(&burst) { (1.0 - burst / (BURST + 0.3)) as f32 } else if reveal.skipped && show < 0.25 { (1.0 - show / 0.25) as f32 * 0.8 } else { 0.0 };
                if let Some(mut b) = bg {
                    b.0 = b.0.with_alpha(a * 0.85);
                }
            }
            Part::Rays => {
                if let Some(mut tr) = tr {
                    tr.rotation = Rot2::radians((now * 0.35) as f32);
                    tr.scale = Vec2::splat((0.6 + show.clamp(0.0, 0.5) as f32 * 0.8).min(1.0));
                }
                set_alpha(img, if show >= 0.0 { (show as f32 * 3.0).min(0.9) } else { 0.0 });
            }
            Part::Glow => {
                if let Some(mut tr) = tr {
                    tr.scale = Vec2::splat(1.0 + 0.06 * (now as f32 * 3.0).sin());
                }
                set_alpha(img, if show >= 0.0 { (show as f32 * 3.0).min(0.85) } else { 0.0 });
            }
            Part::Marble => {
                if let Some(mut tr) = tr {
                    // Pop in with an overshoot.
                    let k = (show as f32 / 0.35).clamp(0.0, 1.0);
                    let s = if show < 0.0 { 0.0 } else { 1.0 + 0.18 * (k * std::f32::consts::PI).sin() * (1.0 - k) + (k - 1.0) * (1.0 - k) };
                    tr.scale = Vec2::splat(s.max(0.0));
                    tr.rotation = Rot2::radians(0.05 * (now as f32 * 1.5).sin());
                }
                set_alpha(img, if show >= 0.0 { 1.0 } else { 0.0 });
            }
            Part::Text => {
                if let Some(mut v) = vis {
                    let want = if show >= 0.25 { Visibility::Inherited } else { Visibility::Hidden };
                    if *v != want {
                        *v = want;
                    }
                }
            }
            Part::Twinkle(a, delay) => {
                let k = ((show as f32 - delay) * 1.4).rem_euclid(1.0);
                let on = show as f32 > delay;
                if let Some(mut tr) = tr {
                    let r = 150.0 + 60.0 * k;
                    tr.translation = Val2::px(a.cos() * r, a.sin() * r * 0.9);
                    tr.scale = Vec2::splat(0.4 + (k * std::f32::consts::PI).sin());
                }
                set_alpha(img, if on { (k * std::f32::consts::PI).sin() } else { 0.0 });
            }
            Part::Confetti(x, v, spin) => {
                let k = show as f32;
                if let Some(mut tr) = tr {
                    let dx = (x - 0.5) * 900.0 + (x - 0.5) * 300.0 * k;
                    let dy = -260.0 - v * 200.0 + (k * 1.3).powi(2) * 380.0 + (v * 90.0 * k);
                    tr.translation = Val2::px(dx * (k * 2.5).min(1.0), dy * (k * 2.5).min(1.0) + 40.0);
                    tr.rotation = Rot2::radians(k * (4.0 + spin * 8.0));
                }
                if let Some(mut b) = bg {
                    b.0 = b.0.with_alpha(if k > 0.0 && k < 3.0 { 1.0 } else { 0.0 });
                }
            }
        }
    }
}

/// For tests and the tour: the tap target of an action on screen, in logical px.
pub fn find_act(world: &mut World, want: &UiAct) -> Option<Vec2> {
    let mut q = world.query::<(&UiAct, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>();
    q.iter(world).find(|(a, _, _, v)| *a == want && v.get()).map(|(_, n, t, _)| kit::centre(n, t))
}
