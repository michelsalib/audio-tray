//! The Batteries page: the devices reporting one, each with its level, then where they show and
//! when one counts as low.

use crate::lang::tr;

use super::super::column::{choice_tiles, Column, Gate, Switch};
use super::super::{plain, Choice, Kind, Model, Page, Picture, Toggle, Tone, CARD_H, CARD_PAD, R};
use super::{needs_tap, note};

/// A battery level's bar and number.
const LEVEL_W: f32 = 180.0;

/// The batteries: the devices reporting one first, each with its level, then where they show and
/// when one counts as low.
pub(in crate::settings::layout) fn batteries(col: &mut Column, model: &Model) {
    let b = &model.config.batteries;
    col.toggle(
        Some('\u{E83F}'),
        tr("Battery levels", "Niveaux de batterie"),
        plain(tr("Keyboards, mice, headsets and other wireless devices that report one", "Claviers, souris, casques et autres appareils sans fil qui la signalent")),
        Gate::Open,
        Toggle::Batteries,
    );
    let off = !b.enabled;
    col.section(tr("Connected now", "Connectés maintenant"));
    let batteries = &model.status.batteries;
    if batteries.is_empty() {
        let why = if off { tr("Turned off", "Désactivé") } else { tr("Bluetooth keyboards, mice and headsets report one once connected", "Les claviers, souris et casques Bluetooth la signalent une fois connectés") };
        col.card(None, tr("No device reports a battery", "Aucun appareil ne signale de batterie"), plain(why), true, None);
    }
    // Lowest first: the one to charge.
    let mut sorted: Vec<_> = batteries.iter().collect();
    sorted.sort_by_key(|x| x.level);
    for battery in sorted {
        let low = battery.level <= b.low_at;
        let warning = tr("Low: charge it soon", "Faible : rechargez-le bientôt");
        // Earbuds: each bud's level and the case's under the name (the level beside it is the lower bud's).
        let desc = match (battery.buds.as_ref().map(|buds| crate::calendar::words().buds(buds)), low) {
            (Some(parts), true) => Some((format!("{parts} · {warning}"), Tone::Warn)),
            (Some(parts), false) => Some((parts, Tone::Plain)),
            (None, true) => Some((warning.to_string(), Tone::Warn)),
            (None, false) => None,
        };
        // The icon picked for its sound device, when it has one, in place of its kind's glyph.
        let card = col.card(if battery.icon.is_some() { None } else { Some(battery.kind.glyph()) }, battery.name.clone(), desc, off, None);
        if let Some(icon) = battery.icon {
            col.laid.push(R::new(card.x + 16.0, card.y, 24.0, CARD_H), Kind::Icon(icon));
        }
        let r = R::new(card.right() - CARD_PAD - LEVEL_W, card.y, LEVEL_W, CARD_H);
        col.laid.push(r, Kind::Level { level: battery.level, low });
    }
    col.section(tr("Where they show", "Où ils s’affichent"));
    let c = &model.config;
    use crate::batteries::Presence;
    let laptop = crate::batteries::presence() == Presence::Battery;
    // Moved to the battery icon, a switch reads off and says so: it does not show the levels.
    let moved = !c.levels_in_audio();
    // On a laptop, Windows' icon is taken by the code drawn into the taskbar: with none, the
    // switch would do nothing.
    let icon_gate = if off { Gate::Off } else { Gate::needs(laptop && !c.injects(), needs_tap(), Some(Page::Taskbar)) };
    // The audio surfaces (the panel, the audio icon's tooltip): no levels followed, or their home
    // is a battery icon.
    let audio_gate = if off {
        Gate::Needs(tr("Needs battery levels", "Nécessite les niveaux de batterie"), None)
    } else {
        Gate::needs(moved, tr("On the battery icon instead", "Sur l’icône de batterie à la place"), None)
    };
    col.toggle_grid(&[
        Switch::new(c, tr("On the battery icon", "Sur l’icône de batterie"), tr("Its levels on a click and in its tooltip", "Ses niveaux au clic et dans l’info-bulle"), icon_gate, Toggle::BatteryTaskbarIcon),
        Switch { on: b.flyout && !moved, ..Switch::new(c, tr("In the audio panel", "Dans le panneau audio"), tr("Under the audio devices", "Sous les périphériques audio"), audio_gate, Toggle::BatteryFlyout) },
        Switch { on: b.tooltip && !moved, ..Switch::new(c, tr("In the audio icon's tooltip", "Dans l’info-bulle de l’icône audio"), tr("Lowest first", "Le plus faible en premier"), audio_gate, Toggle::BatteryTooltip) },
        Switch::new(c, tr("Notify when low", "Notification si faible"), tr("Once, until it is charged again", "Une fois, jusqu’à la prochaine charge"), off, Toggle::BatteryToast),
    ]);
    note(
        col,
        if laptop {
            tr("With the battery icon on, its levels leave the audio panel and the audio icon's tooltip", "Avec l’icône de batterie, les niveaux quittent le panneau audio et l’info-bulle de l’icône audio")
        } else {
            tr("Without a battery of its own, this PC gets Audio Tray's battery icon: your devices' levels, and the screens' brightness", "Sans batterie, ce PC reçoit l’icône de batterie d’Audio Tray : niveaux des appareils et luminosité des écrans")
        },
    );
    let percent = crate::calendar::words().percent;
    let labels: Vec<String> = crate::config::Batteries::LOW_LEVELS.iter().map(|level| percent(*level)).collect();
    let at = crate::config::Batteries::LOW_LEVELS.iter().position(|level| *level == b.low_at).unwrap_or(2);
    col.segments(tr("Low at", "Faible à"), plain(tr("At or under this level", "À ce niveau ou en dessous")), &labels, at, off, Choice::LowBattery);
    col.section(tr("Screen brightness", "Luminosité de l’écran"));
    let slider_gate = if off { Gate::Off } else { Gate::needs(!moved, tr("Needs the battery icon, above", "Nécessite l’icône de batterie, ci-dessus"), None) };
    col.toggle(
        Some('\u{E706}'),
        tr("Screen brightness in the panel", "Luminosité de l’écran dans le panneau"),
        plain(tr("The built-in screen's, and external monitors' that allow it", "Celle de l’écran intégré, et des moniteurs externes qui le permettent")),
        slider_gate,
        Toggle::Brightness,
    );
    // By itself: it needs neither the levels nor the panel.
    col.toggle(
        Some('\u{E708}'),
        tr("Dim at night", "Baisser la nuit"),
        plain(tr("Back to your level in the morning; one you change yourself stays", "Votre niveau revient le matin ; s’il est changé à la main, il reste")),
        Gate::Open,
        Toggle::NightDim,
    );
    let night_gate = || Gate::needs(!b.night_dim, tr("Needs the switch above", "Nécessite l’option ci-dessus"), None);
    let place = |all: &[u8], value: u8| all.iter().position(|v| *v == value).unwrap_or(usize::MAX);
    let hours = |all: &[u8]| all.iter().map(|h| crate::calendar::clock_hour(*h)).collect::<Vec<_>>();
    use crate::config::Batteries as B;
    col.segments(tr("Dim to", "Baisser à"), None, &B::NIGHT_LEVELS.map(percent), place(&B::NIGHT_LEVELS, b.night_level), night_gate(), Choice::NightLevel);
    col.segments(tr("From", "À partir de"), None, &hours(&B::NIGHT_FROM), place(&B::NIGHT_FROM, b.night_from), night_gate(), Choice::NightFrom);
    col.segments(tr("Until", "Jusqu’à"), None, &hours(&B::NIGHT_TO), place(&B::NIGHT_TO, b.night_to), night_gate(), Choice::NightTo);
    // Audio Tray's own battery icon: only where Windows gives none (a desktop); a laptop never
    // shows it, so it has nothing to choose.
    if laptop {
        return;
    }
    // Each style as the icon itself draws it, on a piece of taskbar: a mark per device on the first
    // row, the lowest one alone on the second.
    col.section(tr("How the battery icon looks", "Apparence de l’icône de batterie"));
    let moot = off || !b.taskbar_icon;
    if moot {
        note(col, tr("Needs the battery icon, above", "Nécessite l’icône de batterie, ci-dessus"));
    }
    use crate::config::BatteryIconStyle as S;
    let per_device = [
        (S::Bars, tr("Bars", "Barres"), tr("A bar per device", "Une barre par appareil")),
        (S::Columns, tr("Columns", "Colonnes"), tr("Bars standing up", "Barres verticales")),
        (S::Rings, tr("Rings", "Anneaux"), tr("A ring per device", "Un anneau par appareil")),
        (S::Bubbles, tr("Bubbles", "Bulles"), tr("A bubble per device", "Une bulle par appareil")),
    ];
    let lowest = [
        (S::Battery, tr("Battery", "Batterie"), tr("The lowest, a dot each", "La plus faible, un point chacun")),
        (S::Number, tr("Number", "Nombre"), tr("The lowest level in figures", "Le niveau le plus faible en chiffres")),
    ];
    for row in [&per_device[..], &lowest[..]] {
        let tiles = choice_tiles(row, &S::ALL, b.icon_style, Picture::BatteryIcon, Choice::BatteryIconStyle);
        col.tiles(None, &tiles, moot, STYLE_TILE_H);
    }
    col.toggle(
        Some('\u{E790}'),
        tr("Accent colour", "Couleur d’accentuation"),
        plain(tr("A good level in your Windows accent instead of green", "Un bon niveau dans la couleur d’accentuation de Windows plutôt qu’en vert")),
        moot,
        Toggle::BatteryAccent,
    );
}

/// A battery icon style's picture tile.
const STYLE_TILE_H: f32 = 150.0;
