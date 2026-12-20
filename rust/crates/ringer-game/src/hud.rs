//! The match HUD: both seats' scores, whose turn it is, a power meter while aiming, and the
//! win/lose screen with "Play again". Every image is drawn by script (art.rs); the type is the
//! store art's: Bricolage Grotesque for titles, scores and buttons, Manrope for labels (both
//! OFL, embedded so the web build fetches nothing).

use bevy::{
    prelude::*,
    sprite::{BorderRect, SliceScaleMode, TextureSlicer},
    text::{FontSize, FontSource, FontWeight},
    ui::{
        VisualBox,
        widget::{NodeImageMode, TextShadow},
    },
};
use ringer_core::{MatchEvent, Phase};

use crate::art::{self, INK};
use crate::input::Gesture;
use crate::marble::Look;
use crate::session::{BOT, HUMAN, Session, SessionSet};
use crate::skin::{Role, Skin, SkinImage, Surface};

#[derive(Resource, Clone)]
pub struct HudFonts {
    pub title: Handle<Font>,
    pub body: Handle<Font>,
}

/// The one place the game's fonts come from.
pub fn font(fonts: &mut Assets<Font>) -> HudFonts {
    HudFonts {
        title: fonts.add(Font::from_bytes(include_bytes!("../assets/fonts/BricolageGrotesque.ttf").to_vec())),
        body: fonts.add(Font::from_bytes(include_bytes!("../assets/fonts/Manrope.ttf").to_vec())),
    }
}

#[derive(Resource, Clone)]
pub struct HudArt {
    pub panel: Handle<Image>,
    pub panel_active: Handle<Image>,
    pub button: Handle<Image>,
    pub well: Handle<Image>,
    pub meter: Handle<Image>,
    pub person: Handle<Image>,
    pub bot: Handle<Image>,
    pub trophy: Handle<Image>,
    pub crack: Handle<Image>,
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Toast::default()).add_systems(Startup, setup_hud).add_systems(Update, update_hud.after(SessionSet));
    }
}

/// The HUD's root (the shell hides it off the match screen and rebuilds it per match).
#[derive(Component)]
pub struct HudRoot;
/// Present when the screen shell owns the result screen: the HUD's own result card stays hidden.
#[derive(Resource)]
pub struct ShellResult;

#[derive(Component)]
struct SeatPanel(usize);
#[derive(Component)]
struct SeatScore(usize);
#[derive(Component)]
struct Banner;
#[derive(Component)]
struct BannerText;
#[derive(Component)]
struct Meter;
#[derive(Component)]
struct MeterFill;
#[derive(Component)]
struct MeterText;
#[derive(Component)]
struct ResultOverlay;
#[derive(Component)]
struct ResultTitle;
#[derive(Component)]
struct ResultScore;
#[derive(Component)]
struct ResultIcon;
/// The result screen's button (input.rs hit-tests it).
#[derive(Component)]
pub struct PlayAgainButton;

#[derive(Resource, Default)]
struct Toast {
    text: String,
    until: f64,
}

fn sliced(image: Handle<Image>) -> ImageNode {
    ImageNode {
        image,
        image_mode: NodeImageMode::Sliced(TextureSlicer {
            border: BorderRect::all(art::SLICE),
            center_scale_mode: SliceScaleMode::Stretch,
            sides_scale_mode: SliceScaleMode::Stretch,
            max_corner_scale: 1.0,
        }),
        // Bevy 0.20 draws an ImageNode in the content box by default: a panel must cover its
        // padding too.
        visual_box: VisualBox::BorderBox,
        ..default()
    }
}

fn ink() -> Color {
    Color::srgb_u8((INK >> 16) as u8, (INK >> 8) as u8, INK as u8)
}

fn text(font: &Handle<Font>, size: f32, weight: u16, color: Color, s: &str) -> impl Bundle {
    (
        Text::new(s),
        TextFont { font: FontSource::Handle(font.clone()), font_size: FontSize::Px(size), weight: FontWeight(weight), ..default() },
        TextColor(color),
    )
}

fn shadow() -> TextShadow {
    TextShadow { offset: Vec2::new(2.0, 3.0), color: ink() }
}

pub fn setup_hud(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut fonts: ResMut<Assets<Font>>, s: Res<Session>, skin: Option<Res<Skin>>) {
    let f = font(&mut fonts);
    // With the skin, every HUD surface is its piece: LCD strips for seats and banner, the
    // slider groove for the meter, the chrome frame and a gel button for the result card.
    let skin = skin.map(|k| k.clone());
    let look = |house: Handle<Image>, sf: Surface| -> (ImageNode, SkinImage) {
        match &skin {
            Some(k) => k.surface(0, sf),
            None if sf == Surface::Fill => (ImageNode { image: house, image_mode: NodeImageMode::Stretch, ..default() }, SkinImage::new("")),
            None => (sliced(house), SkinImage::new("")),
        }
    };
    let pad = |house: UiRect, sf: Surface| if skin.is_some() { sf.padding() } else { house };
    // Text on a surface: ink, or the skin's light text.
    let on = match &skin {
        Some(k) => k.colour(0, Role::Text),
        None => ink(),
    };
    let human_look = Look::for_id(&s.setup.human_marble);
    let bot_look = Look::for_id(&s.setup.bot_marble);
    let a = HudArt {
        panel: images.add(art::panel(0xfff4df)),
        panel_active: images.add(art::panel(0xffd23f)),
        button: images.add(art::panel(0xff7a2a)),
        well: images.add(art::well()),
        meter: images.add(art::meter_fill()),
        person: images.add(art::icon_person()),
        bot: images.add(art::icon_bot()),
        trophy: images.add(art::icon_trophy()),
        crack: images.add(art::icon_crack()),
    };
    let marbles = [images.add(art::icon_marble(human_look.ui)), images.add(art::icon_marble(bot_look.ui))];
    let cream = Color::srgb_u8(0xff, 0xf4, 0xdf);

    let root = commands
        .spawn((Node { width: Val::Percent(100.0), height: Val::Percent(100.0), position_type: PositionType::Absolute, ..default() }, HudRoot))
        .id();

    // ---- the two seats ------------------------------------------------------------------
    for seat in [HUMAN, BOT] {
        let left = seat == HUMAN;
        let name = s.m.config.players[seat].name.clone();
        let mut node = Node {
            position_type: PositionType::Absolute,
            top: Val::Px(18.0),
            padding: pad(UiRect::new(Val::Px(18.0), Val::Px(26.0), Val::Px(12.0), Val::Px(16.0)), Surface::Strip),
            column_gap: Val::Px(12.0),
            align_items: AlignItems::Center,
            min_width: Val::Px(250.0),
            ..default()
        };
        if left {
            node.left = Val::Px(18.0);
        } else {
            node.right = Val::Px(18.0);
            node.flex_direction = FlexDirection::RowReverse;
        }
        let panel = commands.spawn((node, look(a.panel.clone(), Surface::Strip), SeatPanel(seat))).id();
        let who = commands
            .spawn((Node { width: Val::Px(56.0), height: Val::Px(56.0), ..default() }, ImageNode::new(if left || s.setup.hotseat { a.person.clone() } else { a.bot.clone() })))
            .id();
        let col = commands
            .spawn(Node { flex_direction: FlexDirection::Column, align_items: if left { AlignItems::FlexStart } else { AlignItems::FlexEnd }, ..default() })
            .id();
        let label = commands.spawn(text(&f.body, 17.0, 700, on, &name.to_uppercase())).id();
        let row = commands.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), flex_direction: if left { FlexDirection::Row } else { FlexDirection::RowReverse }, ..default() }).id();
        let score = commands.spawn((text(&f.title, 46.0, 800, on, "0"), SeatScore(seat))).id();
        let marble = commands.spawn((Node { width: Val::Px(30.0), height: Val::Px(30.0), ..default() }, ImageNode::new(marbles[seat].clone()))).id();
        commands.entity(row).add_children(&[score, marble]);
        commands.entity(col).add_children(&[label, row]);
        commands.entity(panel).add_children(&[who, col]);
        commands.entity(root).add_child(panel);
    }

    // ---- banner (whose turn, what just happened) ---------------------------------------
    let banner_wrap = commands
        .spawn(Node { position_type: PositionType::Absolute, top: Val::Px(22.0), width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..default() })
        .id();
    let banner = commands
        .spawn((Node { padding: pad(UiRect::axes(Val::Px(30.0), Val::Px(14.0)), Surface::Strip), max_width: Val::Percent(46.0), ..default() }, look(a.panel.clone(), Surface::Strip), Banner))
        .id();
    let bt = commands.spawn((text(&f.title, 25.0, 700, on, ""), TextLayout::justify(Justify::Center), BannerText)).id();
    commands.entity(banner).add_child(bt);
    commands.entity(banner_wrap).add_child(banner);
    commands.entity(root).add_child(banner_wrap);

    // ---- power meter --------------------------------------------------------------------
    let meter_wrap = commands
        .spawn((
            // Above the controls' prompt bar (bottom 14, ~70 px tall in its skin frame), with a gap.
            Node { position_type: PositionType::Absolute, bottom: Val::Px(98.0), width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..default() },
            Visibility::Hidden,
            Meter,
        ))
        .id();
    let meter_col = commands.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(6.0), ..default() }).id();
    let mt = commands.spawn((text(&f.title, 26.0, 800, cream, "POWER 0%"), shadow(), MeterText)).id();
    let well = commands.spawn((Node { width: Val::Px(420.0), height: Val::Px(44.0), padding: pad(UiRect::all(Val::Px(11.0)), Surface::Well), ..default() }, look(a.well.clone(), Surface::Well))).id();
    let fill = commands
        .spawn((Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, look(a.meter.clone(), Surface::Fill), MeterFill))
        .id();
    commands.entity(well).add_child(fill);
    commands.entity(meter_col).add_children(&[mt, well]);
    commands.entity(meter_wrap).add_child(meter_col);
    commands.entity(root).add_child(meter_wrap);

    // ---- result screen ------------------------------------------------------------------
    let overlay = commands
        .spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(ink().with_alpha(0.45)),
            Visibility::Hidden,
            ResultOverlay,
        ))
        .id();
    let card = commands
        .spawn((
            Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(10.0), padding: pad(UiRect::new(Val::Px(64.0), Val::Px(64.0), Val::Px(34.0), Val::Px(40.0)), Surface::Panel), ..default() },
            look(a.panel.clone(), Surface::Panel),
        ))
        .id();
    let icon = commands.spawn((Node { width: Val::Px(112.0), height: Val::Px(112.0), ..default() }, ImageNode::new(a.trophy.clone()), ResultIcon)).id();
    let title = commands.spawn((text(&f.title, 64.0, 800, on, "You win!"), ResultTitle)).id();
    let score = commands.spawn((text(&f.body, 24.0, 700, on, ""), ResultScore)).id();
    let button = commands
        .spawn((Node { margin: UiRect::top(Val::Px(14.0)), padding: pad(UiRect::axes(Val::Px(44.0), Val::Px(16.0)), Surface::Button), ..default() }, look(a.button.clone(), Surface::Button), PlayAgainButton))
        .id();
    let bl = commands.spawn((text(&f.title, 32.0, 800, cream, "Play again"), shadow())).id();
    commands.entity(button).add_child(bl);
    commands.entity(card).add_children(&[icon, title, score, button]);
    commands.entity(overlay).add_child(card);
    commands.entity(root).add_child(overlay);

    commands.insert_resource(f);
    commands.insert_resource(a);
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_hud(
    s: Res<Session>,
    gesture: Res<Gesture>,
    art: Res<HudArt>,
    time: Res<Time>,
    mut toast: ResMut<Toast>,
    mut panels: Query<(&SeatPanel, &mut ImageNode, &SkinImage), Without<ResultIcon>>,
    mut texts: ParamSet<(
        Query<(&SeatScore, &mut Text)>,
        Query<&mut Text, With<BannerText>>,
        Query<&mut Text, With<MeterText>>,
        Query<&mut Text, With<ResultTitle>>,
        Query<&mut Text, With<ResultScore>>,
    )>,
    mut vis: ParamSet<(
        Query<&mut Visibility, With<Meter>>,
        Query<&mut Visibility, With<ResultOverlay>>,
        Query<&mut Visibility, With<Banner>>,
    )>,
    mut fill: Query<&mut Node, With<MeterFill>>,
    mut icon: Query<&mut ImageNode, (With<ResultIcon>, Without<SeatPanel>)>,
    shell: Option<Res<ShellResult>>,
) {
    let now = time.elapsed_secs_f64();
    let m = &s.m;
    let names: Vec<String> = m.config.players.iter().map(|p| p.name.clone()).collect();
    // Pass and play talks to each player by name; against a bot, to "you".
    let hot = s.setup.hotseat;
    for e in &s.events {
        let t = match e {
            MatchEvent::Capture { player, .. } if hot => Some(format!("{} got one!", names[*player])),
            MatchEvent::ShooterOut { player } if hot => Some(format!("{}'s shooter left the ring", names[*player])),
            MatchEvent::ShootAgain { player } if hot => Some(format!("{}: shoot again from where you stopped!", names[*player])),
            MatchEvent::Capture { player, .. } if *player == HUMAN => Some("Got one! It's yours.".to_string()),
            MatchEvent::Capture { player, .. } => Some(format!("{} took one", names[*player])),
            MatchEvent::ShooterOut { player } if *player == HUMAN => Some("Your shooter left the ring".to_string()),
            MatchEvent::ShootAgain { player } if *player == HUMAN => Some("Shoot again from where you stopped!".to_string()),
            _ => None,
        };
        if let Some(t) = t {
            toast.text = t;
            toast.until = now + 1.8;
        }
    }

    for (sc, mut t) in &mut texts.p0() {
        let v = m.scores[sc.0].to_string();
        if t.0 != v {
            t.0 = v;
        }
    }
    let active = if m.phase == Phase::GameOver { usize::MAX } else { m.current };
    for (p, mut img, si) in &mut panels {
        if !si.piece.is_empty() {
            // The skin's LCD strip: the seat to shoot glows sun yellow.
            let want = if p.0 == active { Color::srgb(1.0, 0.86, 0.35) } else { Color::WHITE };
            if img.color != want {
                img.color = want;
            }
            continue;
        }
        let want = if p.0 == active { &art.panel_active } else { &art.panel };
        if img.image != *want {
            img.image = want.clone();
        }
    }

    let banner = if m.phase == Phase::GameOver {
        String::new()
    } else if now < toast.until {
        toast.text.clone()
    } else if m.phase == Phase::Rolling {
        if m.current == HUMAN || hot { "Rolling...".into() } else { format!("{} shoots", names[BOT]) }
    } else if hot && m.first_shot_of_turn && gesture.preview.is_none() {
        format!("{}'s turn: drag your shooter along the line, then pull back to shoot", names[m.current])
    } else if m.current == HUMAN || hot {
        if gesture.preview.is_some() {
            "Release to shoot".into()
        } else if m.first_shot_of_turn {
            "Your turn: drag your shooter along the line, then pull back to shoot".into()
        } else {
            "Shoot again: pull back and release".into()
        }
    } else {
        format!("{} is thinking...", names[BOT])
    };
    for mut t in &mut texts.p1() {
        if t.0 != banner {
            t.0 = banner.clone();
        }
    }
    for mut v in &mut vis.p2() {
        let want = if banner.is_empty() { Visibility::Hidden } else { Visibility::Inherited };
        if *v != want {
            *v = want;
        }
    }

    let power = gesture.preview.map(|(_, p)| p);
    for mut v in &mut vis.p0() {
        let want = if power.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
    if let Some(p) = power {
        for mut n in &mut fill {
            n.width = Val::Percent((p * 100.0) as f32);
        }
        for mut t in &mut texts.p2() {
            t.0 = format!("POWER {}%", (p * 100.0).round() as u32);
        }
    }

    let over = m.phase == Phase::GameOver && shell.is_none();
    for mut v in &mut vis.p1() {
        let want = if over { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
    if over {
        let won = m.winners == vec![HUMAN];
        let title = if m.winners.len() > 1 {
            "A draw".to_string()
        } else if hot {
            format!("{} wins!", names[m.winners.first().copied().unwrap_or(HUMAN)])
        } else if won {
            "You win!".into()
        } else {
            "You lose".into()
        };
        for mut t in &mut texts.p3() {
            if t.0 != title {
                t.0 = title.clone();
            }
        }
        let line = format!("{}  {} : {}  {}", names[HUMAN], m.scores[HUMAN], m.scores[BOT], names[BOT]);
        for mut t in &mut texts.p4() {
            if t.0 != line {
                t.0 = line.clone();
            }
        }
        for mut i in &mut icon {
            let want = if won { &art.trophy } else { &art.crack };
            if i.image != *want {
                i.image = want.clone();
            }
        }
    }
}
