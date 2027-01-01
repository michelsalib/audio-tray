//! The panel's words, in Windows' display language: French or English (dates and times come from
//! the locale already, [`super::locale`]; a panel saying "Coming up" over "Mercredi 18 novembre"
//! read as two languages).

/// Every word the panel says that is not a date or a time.
pub struct Words {
    pub join: &'static str,
    pub reply: &'static str,
    pub clear_all: &'static str,
    pub no_notifications: &'static str,
    /// Under how many wait: "unread, 2 apps".
    pub unread_from: fn(usize) -> String,
    /// The focus timer's tile, over its minutes.
    pub focus_short: &'static str,
    pub not_allowed: &'static str,
    pub do_not_disturb: &'static str,
    pub turn_off_dnd: &'static str,
    pub previous_month: &'static str,
    pub next_month: &'static str,
    pub previous_week: &'static str,
    pub next_week: &'static str,
    /// The calendar's Day/Month switch.
    pub day_view: &'static str,
    pub month_view: &'static str,
    pub tomorrow: &'static str,
    /// Free time between events on the day's timeline: "Free · 5 h".
    pub free: fn(i64) -> String,
    pub settings: &'static str,
    /// The footers' links to Windows' own settings.
    pub date_settings: &'static str,
    pub notification_settings: &'static str,
    pub back: &'static str,
    pub dismiss: &'static str,
    pub clear_app: &'static str,
    pub more_options: &'static str,
    pub send: &'static str,
    pub change_clocks: &'static str,
    pub go_to_today: &'static str,
    pub connect: &'static str,
    pub loading: &'static str,
    pub directions: &'static str,
    pub coming_up: &'static str,
    pub nothing_else: &'static str,
    pub nothing: &'static str,
    pub no_events: &'static str,
    pub today: &'static str,
    pub all_day: &'static str,
    pub today_all_day: &'static str,
    pub now: &'static str,
    pub open: &'static str,
    pub open_google: &'static str,
    pub open_outlook: &'static str,
    pub calendar: &'static str,
    pub dnd_refused_on: &'static str,
    pub dnd_refused_off: &'static str,
    pub timer_not_quiet: &'static str,
    pub app_did_not_take: &'static str,
    /// "Focus 25 min", the timer to start.
    pub focus: fn(u32) -> String,
    /// "Stop · 24 min left", the timer running.
    pub focus_stop: fn(i64) -> String,
    /// "Cleared 14 notifications".
    pub cleared: fn(usize) -> String,
    /// "Next · in 12 min", "Next · in 2 h 05".
    pub next_in: fn(i64) -> String,
    /// "Next · Monday".
    pub next_on: fn(&str) -> String,
    /// "Now · until 21:03".
    pub now_until: fn(&str) -> String,
    /// "you: accepted".
    pub you: fn(&str) -> String,
    /// "12 min" ago.
    pub minutes: fn(i64) -> String,
    /// A conversation's banner: how many more came.
    pub more: fn(usize) -> String,
    /// A reply or reaction sent.
    pub sent: &'static str,
    /// The digest after a quiet time: its title, its count, its button.
    pub away: &'static str,
    pub away_count: fn(usize) -> String,
    pub latest_from: fn(&str) -> String,
    pub show_them: &'static str,
    /// An app listening outside a call, and what a click on its alert does.
    pub listening: fn(&str) -> String,
    pub click_to_mute: &'static str,
    /// A meeting's countdown, and once it has begun.
    pub starts_in: fn(i64) -> String,
    pub started: fn(i64) -> String,
    /// The batteries' card: its title, this PC's line, the footer's link, and with no device.
    pub this_pc: &'static str,
    pub charging: &'static str,
    pub plugged_in: &'static str,
    pub on_battery: &'static str,
    pub energy_saver: &'static str,
    pub power_settings: &'static str,
    pub no_devices: &'static str,
    /// A level at or under the low one, said in words (not by its colour alone).
    pub low: &'static str,
    pub fully_charged: &'static str,
    /// Earbuds' parts, each before its level: the left bud, the right one, the case.
    pub bud_parts: [&'static str; 3],
    /// The footer's link on a PC without a battery: the devices' own page.
    pub bluetooth_settings: &'static str,
    /// Audio Tray's own battery icon's menu.
    pub show_batteries: &'static str,
    pub battery_settings: &'static str,
    /// The footer's restart into a staged update.
    pub restart_to_update: &'static str,
    /// "2 h 05 min left", from minutes.
    pub time_left: fn(u32) -> String,
    /// "43%" (French puts a space before it).
    pub percent: fn(u8) -> String,
    /// "Name: 43%" (French puts a space before the colon).
    pub labelled: fn(&str, &str) -> String,
    /// A reminder's "in 5 min".
    pub in_minutes: fn(i64) -> String,
    /// An event's length, from minutes: "45 min", "2 h", "1 h 30".
    pub duration: fn(i64) -> String,
    /// A source that failed, said over the list ("Outlook: sign in again"): a link without a name,
    /// and what is wrong.
    pub a_calendar_link: &'static str,
    pub sign_in_again: &'static str,
    pub offline: &'static str,
    pub could_not_refresh: &'static str,
    /// The displays' brightness, and the network's card.
    pub night_light: &'static str,
    /// The displays' dimming, and what it does: "To 40%, 21:00 to 07:00".
    pub night_dim: &'static str,
    pub night_line: fn(&str, &str, &str) -> String,
    pub built_in_screen: &'static str,
    pub network_settings: &'static str,
    pub sound_settings: &'static str,
    pub quick_settings: &'static str,
    pub wifi: &'static str,
    pub bluetooth: &'static str,
    pub net_in_range: &'static str,
    pub net_devices: &'static str,
    pub net_on: &'static str,
    pub net_off: &'static str,
    pub net_blocked: &'static str,
    pub net_connected: &'static str,
    /// A Bluetooth device away: one with a button, one that connects by itself, a phone.
    pub bt_away: &'static str,
    pub bt_by_itself: &'static str,
    pub bt_from_phone: &'static str,
    pub net_no_internet: &'static str,
    pub net_needs_sign_in: &'static str,
    pub net_connecting: &'static str,
    pub net_failed: &'static str,
    pub net_check_password: &'static str,
    pub net_saved: &'static str,
    pub net_open: &'static str,
    pub net_connect: &'static str,
    pub net_disconnect: &'static str,
    pub net_in_windows: &'static str,
    pub net_password: &'static str,
    pub net_reveal: &'static str,
    pub net_list: &'static str,
    pub net_searching: &'static str,
    pub net_no_radio: &'static str,
    pub net_allow_location: &'static str,
    pub net_sign_in: &'static str,
    pub net_radio_refused: &'static str,
    pub add_device: &'static str,
    /// "2 connected", and "Show all 14 networks".
    pub net_count: fn(usize) -> String,
    pub net_all: fn(usize) -> String,
}

static EN: Words = Words {
    join: "Join",
    reply: "Reply",
    clear_all: "Clear all",
    no_notifications: "No new notifications",
    unread_from: |apps| if apps == 1 { "unread, 1 app".into() } else { format!("unread, {apps} apps") },
    focus_short: "Focus",
    not_allowed: "Allow Audio Tray to read notifications",
    do_not_disturb: "Do not disturb",
    turn_off_dnd: "Turn off Do not disturb",
    previous_month: "Previous month",
    next_month: "Next month",
    previous_week: "Previous week",
    next_week: "Next week",
    day_view: "Day",
    month_view: "Month",
    tomorrow: "Tomorrow",
    free: |m| format!("Free · {}", duration_words(m)),
    settings: "Settings",
    date_settings: "Date & time settings",
    notification_settings: "Notification settings",
    back: "Back",
    dismiss: "Dismiss",
    clear_app: "Clear all from this app",
    more_options: "More options",
    send: "Send",
    change_clocks: "Change the clocks",
    go_to_today: "Go to today",
    connect: "Connect a calendar in Settings",
    loading: "Loading…",
    directions: "Directions",
    coming_up: "Coming up",
    nothing_else: "Nothing else in the next 7 days",
    nothing: "Nothing in the next 7 days",
    no_events: "No events",
    today: "Today",
    all_day: "All day",
    today_all_day: "Today · all day",
    now: "now",
    open: "Open",
    open_google: "Open in Google Calendar",
    open_outlook: "Open in Outlook",
    calendar: "Calendar",
    dnd_refused_on: "Windows would not turn on Do not disturb",
    dnd_refused_off: "Windows would not turn off Do not disturb",
    timer_not_quiet: "Timer on; Windows kept notifications on",
    app_did_not_take: "The app did not take it: open the app to finish",
    focus: |m| format!("Focus {m} min"),
    focus_stop: |m| format!("Stop · {m} min left"),
    cleared: |n| if n == 1 { "Cleared 1 notification".into() } else { format!("Cleared {n} notifications") },
    next_in: |m| if m < 60 { format!("Next · in {m} min") } else { format!("Next · in {} h {:02}", m / 60, m % 60) },
    next_on: |day| format!("Next · {day}"),
    now_until: |end| format!("Now · until {end}"),
    you: |answer| format!("you: {answer}"),
    minutes: |m| format!("{m} min"),
    more: |n| format!("+{n} more"),
    sent: "Sent",
    away: "While you were away",
    away_count: |n| if n == 1 { "1 notification".into() } else { format!("{n} notifications") },
    latest_from: |who| format!("Latest from {who}"),
    show_them: "Show them",
    listening: |app| format!("{app} is listening"),
    click_to_mute: "Click to mute",
    starts_in: |s| format!("Starts in {}:{:02}", s / 60, s % 60),
    started: |m| if m < 1 { "Starting now".into() } else { format!("Started {m} min ago") },
    this_pc: "This PC",
    charging: "Charging",
    plugged_in: "Plugged in",
    on_battery: "On battery",
    energy_saver: "Energy saver on",
    power_settings: "Power & battery",
    no_devices: "No connected device reports its battery",
    low: "low",
    fully_charged: "Fully charged",
    bud_parts: ["L", "R", "Case"],
    bluetooth_settings: "Bluetooth & devices",
    show_batteries: "Show batteries",
    battery_settings: "Battery settings",
    restart_to_update: "Restart to update",
    time_left: |m| if m < 60 { format!("{m} min left") } else { format!("{} h {:02} min left", m / 60, m % 60) },
    percent: |n| format!("{n}%"),
    labelled: |name, value| format!("{name}: {value}"),
    in_minutes: |m| format!("in {m} min"),
    duration: duration_words,
    a_calendar_link: "A calendar link",
    sign_in_again: "sign in again",
    offline: "offline",
    could_not_refresh: "could not refresh",
    night_light: "Night light settings",
    night_dim: "Dim at night",
    night_line: |level, from, to| format!("To {level}, {from} to {to}"),
    built_in_screen: "Built-in screen",
    network_settings: "Network & internet",
    sound_settings: "Sound settings",
    quick_settings: "Quick Settings",
    wifi: "Wi-Fi",
    bluetooth: "Bluetooth",
    net_in_range: "In range",
    net_devices: "Your devices",
    net_on: "On",
    net_off: "Off",
    net_blocked: "Turned off by this PC",
    net_connected: "Connected",
    bt_away: "Not connected",
    bt_by_itself: "Connects by itself when used",
    bt_from_phone: "Connects from the phone",
    net_no_internet: "Connected, no internet",
    net_needs_sign_in: "Connected, sign-in needed",
    net_connecting: "Connecting…",
    net_failed: "Could not connect",
    net_check_password: "Could not connect: check the password",
    net_saved: "Saved",
    net_open: "Open, not encrypted",
    net_connect: "Connect",
    net_disconnect: "Disconnect",
    net_in_windows: "Open in Windows",
    net_password: "Password",
    net_reveal: "Show or hide the password",
    net_list: "Show networks",
    net_searching: "Looking for networks…",
    net_no_radio: "No network connection",
    net_allow_location: "Allow location access to list networks",
    net_sign_in: "Sign in to this network",
    net_radio_refused: "Windows would not switch it",
    add_device: "Add a device",
    net_count: |n| format!("{n} connected"),
    net_all: |n| format!("Show all {n} networks"),
};

static FR: Words = Words {
    join: "Rejoindre",
    reply: "Répondre",
    clear_all: "Tout effacer",
    no_notifications: "Aucune nouvelle notification",
    unread_from: |apps| if apps == 1 { "à lire, 1 application".into() } else { format!("à lire, {apps} applications") },
    focus_short: "Focus",
    not_allowed: "Autoriser Audio Tray à lire les notifications",
    do_not_disturb: "Ne pas déranger",
    turn_off_dnd: "Désactiver Ne pas déranger",
    previous_month: "Mois précédent",
    next_month: "Mois suivant",
    previous_week: "Semaine précédente",
    next_week: "Semaine suivante",
    day_view: "Jour",
    month_view: "Mois",
    tomorrow: "Demain",
    free: |m| format!("Libre · {}", duration_words(m)),
    settings: "Paramètres",
    date_settings: "Paramètres de date et d'heure",
    notification_settings: "Paramètres de notification",
    back: "Retour",
    dismiss: "Ignorer",
    clear_app: "Tout effacer pour cette application",
    more_options: "Plus d'options",
    send: "Envoyer",
    change_clocks: "Changer les horloges",
    go_to_today: "Aller à aujourd'hui",
    connect: "Connecter un calendrier dans les paramètres",
    loading: "Chargement…",
    directions: "Itinéraire",
    coming_up: "À venir",
    nothing_else: "Rien d'autre dans les 7 prochains jours",
    nothing: "Rien dans les 7 prochains jours",
    no_events: "Aucun événement",
    today: "Aujourd'hui",
    all_day: "Toute la journée",
    today_all_day: "Aujourd'hui · toute la journée",
    now: "maintenant",
    open: "Ouvrir",
    open_google: "Ouvrir dans Google Agenda",
    open_outlook: "Ouvrir dans Outlook",
    calendar: "Calendrier",
    dnd_refused_on: "Windows n'a pas activé Ne pas déranger",
    dnd_refused_off: "Windows n'a pas désactivé Ne pas déranger",
    timer_not_quiet: "Minuteur lancé ; Windows garde les notifications",
    app_did_not_take: "L'application ne l'a pas pris : ouvrez-la pour finir",
    focus: |m| format!("Concentration {m} min"),
    focus_stop: |m| format!("Arrêter · {m} min"),
    cleared: |n| if n == 1 { "1 notification effacée".into() } else { format!("{n} notifications effacées") },
    next_in: |m| if m < 60 { format!("Prochain · dans {m} min") } else { format!("Prochain · dans {} h {:02}", m / 60, m % 60) },
    next_on: |day| format!("Prochain · {day}"),
    now_until: |end| format!("En cours · jusqu'à {end}"),
    you: |answer| format!("vous : {answer}"),
    minutes: |m| format!("{m} min"),
    more: |n| format!("+{n} autres"),
    sent: "Envoyé",
    away: "Pendant votre absence",
    away_count: |n| if n == 1 { "1 notification".into() } else { format!("{n} notifications") },
    latest_from: |who| format!("Dernière de {who}"),
    show_them: "Les afficher",
    listening: |app| format!("{app} écoute"),
    click_to_mute: "Cliquer pour couper le micro",
    starts_in: |s| format!("Commence dans {}:{:02}", s / 60, s % 60),
    started: |m| if m < 1 { "Commence maintenant".into() } else { format!("Commencée il y a {m} min") },
    this_pc: "Ce PC",
    charging: "En charge",
    plugged_in: "Branché",
    on_battery: "Sur batterie",
    energy_saver: "Économiseur d'énergie activé",
    power_settings: "Alimentation et batterie",
    no_devices: "Aucun appareil connecté n'indique sa batterie",
    low: "faible",
    fully_charged: "Entièrement chargée",
    bud_parts: ["G", "D", "Boîtier"],
    bluetooth_settings: "Bluetooth et appareils",
    show_batteries: "Afficher les batteries",
    battery_settings: "Paramètres des batteries",
    restart_to_update: "Redémarrer pour mettre à jour",
    time_left: |m| if m < 60 { format!("{m} min restantes") } else { format!("{} h {:02} min restantes", m / 60, m % 60) },
    percent: |n| format!("{n}\u{a0}%"),
    labelled: |name, value| format!("{name}\u{a0}: {value}"),
    in_minutes: |m| format!("dans {m} min"),
    duration: duration_words,
    a_calendar_link: "Un lien d'agenda",
    sign_in_again: "reconnectez-vous",
    offline: "hors ligne",
    could_not_refresh: "actualisation impossible",
    night_light: "Éclairage nocturne",
    night_dim: "Baisser la nuit",
    night_line: |level, from, to| format!("À {level}, de {from} à {to}"),
    built_in_screen: "Écran intégré",
    network_settings: "Réseau et Internet",
    sound_settings: "Paramètres du son",
    quick_settings: "Paramètres rapides",
    wifi: "Wi-Fi",
    bluetooth: "Bluetooth",
    net_in_range: "À portée",
    net_devices: "Vos appareils",
    net_on: "Activé",
    net_off: "Désactivé",
    net_blocked: "Désactivé par ce PC",
    net_connected: "Connecté",
    bt_away: "Non connecté",
    bt_by_itself: "Se connecte tout seul à l'utilisation",
    bt_from_phone: "Se connecte depuis le téléphone",
    net_no_internet: "Connecté, pas d'Internet",
    net_needs_sign_in: "Connecté, connexion requise",
    net_connecting: "Connexion…",
    net_failed: "Connexion impossible",
    net_check_password: "Connexion impossible : vérifiez le mot de passe",
    net_saved: "Enregistré",
    net_open: "Ouvert, non chiffré",
    net_connect: "Connecter",
    net_disconnect: "Déconnecter",
    net_in_windows: "Ouvrir dans Windows",
    net_password: "Mot de passe",
    net_reveal: "Afficher ou masquer le mot de passe",
    net_list: "Afficher les réseaux",
    net_searching: "Recherche de réseaux…",
    net_no_radio: "Aucune connexion réseau",
    net_allow_location: "Autoriser la localisation pour lister les réseaux",
    net_sign_in: "Se connecter à ce réseau",
    net_radio_refused: "Windows ne l'a pas basculé",
    add_device: "Ajouter un appareil",
    net_count: |n| format!("{n} connectés"),
    net_all: |n| format!("Afficher les {n} réseaux"),
};

/// "1 h 30", "45 min", "2 h": the same in both languages.
fn duration_words(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m:02}"),
    }
}

impl Words {
    /// A battery's level, "low" said in words where it is ("12% (low)"): not by its colour alone.
    pub fn level(&self, level: u8, low: bool) -> String {
        if low {
            format!("{} ({})", (self.percent)(level), self.low)
        } else {
            (self.percent)(level)
        }
    }

    /// Earbuds' levels, each part's: "L 24% · R 26% · Case 52% (charging)".
    pub fn buds(&self, buds: &crate::hub::Buds) -> String {
        let [l, r, c] = self.bud_parts;
        let part = |name: &str, p: crate::hub::Part| {
            let level = format!("{name} {}", (self.percent)(p.level));
            if p.charging { format!("{level} ({})", self.charging.to_lowercase()) } else { level }
        };
        let mut parts = vec![part(l, buds.left), part(r, buds.right)];
        parts.extend(buds.case.map(|p| part(c, p)));
        parts.join(" · ")
    }

    /// This PC's battery's state, each part that holds ("Charging · Energy saver on").
    pub fn pc_state(&self, pc: &crate::batteries::SystemBattery) -> String {
        let first = if pc.charging {
            self.charging.to_string()
        } else if pc.plugged && pc.level >= 100 {
            self.fully_charged.to_string()
        } else if pc.plugged {
            self.plugged_in.to_string()
        } else {
            pc.left.map_or_else(|| self.on_battery.to_string(), |secs| (self.time_left)(secs / 60))
        };
        if pc.saver {
            format!("{first} · {}", self.energy_saver)
        } else {
            first
        }
    }
}

/// The English words, for tests that check a wording.
#[cfg(test)]
pub fn english() -> &'static Words {
    &EN
}

/// The words in Windows' display language (French for any French, else English).
pub fn words() -> &'static Words {
    // The rule every panel and Settings follow ([`crate::lang`]).
    if crate::lang::french() {
        &FR
    } else {
        &EN
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_say_the_same_things() {
        for words in [&super::EN, &super::FR] {
            assert!(!words.join.is_empty() && !words.clear_all.is_empty());
            assert!((words.next_in)(125).contains("2 h 05"));
            assert!((words.cleared)(3).contains('3'));
            assert!((words.in_minutes)(5).contains("5 min"));
            assert_eq!((words.duration)(90), "1 h 30");
            assert!(!words.sign_in_again.is_empty() && !words.offline.is_empty() && !words.could_not_refresh.is_empty());
        }
    }
}
