# Audio Tray

[![CI](https://github.com/michelsalib/audio-tray/actions/workflows/ci.yml/badge.svg)](https://github.com/michelsalib/audio-tray/actions/workflows/ci.yml)
[![Release](https://github.com/michelsalib/audio-tray/actions/workflows/release.yml/badge.svg)](https://github.com/michelsalib/audio-tray/releases/latest)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

A tiny Windows app for **audio awareness without opening anything** — a pill on the edge of your screen shows what is playing, who is talking and whether your mic is live — and for **controlling your audio without digging through Settings**: switch the default output/input device, set volume per device and per app, and mute, all from one native-feeling flyout.

<p align="center">
  <img src="assets/app.ico" width="96" alt="Audio Tray icon">
</p>

## Features

- **The edge pill** — a discreet shape on the left edge of the primary screen that only gets
  louder when something needs you:
  - a grey sliver when nothing happens; whatever is playing in a progress ring (from any
    app: YouTube Music, Spotify, a YouTube video, a Twitch stream with a LIVE badge…), with title,
    site and transport controls when you point at the edge;
  - in a call, the faces in it with the speaker lit green, and your mic with its live dot; click
    it to mute;
  - amber when you talk while muted in a call.

  It is about audio activity alone. What Audio Tray tells you is a glance over the bell, a small
  pill gone in a few seconds and never listed: an app that starts listening outside a known call
  (red, click to mute, right-click to dismiss, whatever the bell), where the sound went when a
  device disconnected (accent), a battery running low (amber, red when very low), a focus session
  done (green), a keyboard layout and, if you like, each new song. While glances keep quiet (Do
  not disturb, a full-screen app, the open panel), the sound, battery and focus ones are sent as
  notifications instead, so none is lost. A meeting is always a notification, counting down with
  its Join button: Audio Tray's own under the bell when it shows them, Windows' otherwise.

  It never takes focus, lets clicks through while quiet, hides behind fullscreen apps, and costs
  nothing while still: it is drawn with DirectComposition and the progress ring
  is animated by the compositor, not the app.
- **Integrations** (optional, each can be off): Discord through its own local RPC with your own
  Discord application, no client mod (who is in the call with their avatars, who is talking, your
  mute, click to mute, hang up from the pill's card; or through a [Vencord plugin](integrations/vencord/README.md)), Teams
  (meeting and mute: through its local API, or, where an admin turned that off, by reading the
  meeting window's mic button through UI Automation), and a
  [browser extension](integrations/browser/README.md) that shows every tab playing media (two
  Twitch streams, a YouTube video…), not just the one Windows' media controls know about.
- **Taskbar controls** (opt-in, `[strip] enabled = true`) — a pair of buttons drawn into the
  notification area, one for output and one for input, each showing that device's own icon.
  Windows' own volume and "microphone in use" icons are hidden, since the buttons say the same
  thing. Without them, Audio Tray is a plain tray icon. See [taskbar controls](#taskbar-controls).
- **Two icon styles** for the taskbar (Settings > Taskbar > Icon style, `[strip] style`), for the audio
  buttons and for Windows' network, battery, bell and clock where Audio Tray has taken their click:
  *Classic* (white, as Windows' own) and *Live* (the volume fills its button, a ring shows the lowest
  battery, the bell its count; the date is on a small calendar page beside the time, with the
  year under it, or the countdown to the next meeting).
- **Left-click** either button to switch that endpoint to the next device (or, as chosen in
  Settings > Taskbar, to mute it or to open the flyout);
  **right-click** for a compact acrylic flyout that replaces the native sound flyout:
  what is playing (with transport controls), your call, output **and** input volume,
  mute/unmute, the default output and input device (the other devices fold away until you
  click the section), a per-app volume mixer, a per-device icon, and the battery level of
  Bluetooth devices that report one.
- **Scroll** over a button — mouse wheel or touchpad — to change *that* endpoint's
  volume: the output button for playback, the input button for the microphone. A level
  bar appears above the buttons while you scroll and fades away three seconds after
  the last change.
- **A red dot on the mic** whenever an app is recording — on the input button, on the
  flyout's microphone glyph, and on the level bar. It follows the same record Windows'
  own "microphone in use" indicator does (which it replaces, see below), so it covers
  every app and every microphone, and it stays lit while an app holds the stream open
  even if you are muted.
- **YouTube Music in its own taskbar button** — the PWA's icon becomes a 150-epx strip
  showing the track, the artist and the song's position, with previous/play-pause/next a
  hover away on the preview's toolbar. It is the app's *own* button, so launching adds no
  second icon, minimising still goes there, and it still drags to reorder. See
  [the YouTube Music tile](#the-youtube-music-tile).
- **A keyboard layout for each keyboard** (opt-in, Settings > Keyboards) — type on the laptop's
  AZERTY and it is AZERTY, pick up a QWERTY keyboard and the next keys are QWERTY, even when both
  layouts belong to the same language. Add a keyboard by pressing a key on it; one that also
  connects by cable, receiver or Bluetooth gets each way added to its card, as Windows sees
  each as a different keyboard. A small banner shows
  each change, Win+Space included, and Windows' own layout icon can be hidden from the taskbar.
  - *Privacy:* only which keyboard a key comes from is read (Raw Input's device handle), never
    the key itself; nothing is hooked, injected or logged.
  - *Limits:* the first key after changing keyboards still types in the old layout (press Shift
    first); a window running as administrator may not follow (Windows does not let a normal app
    switch it); the lock screen is not covered.
- **Battery levels** of your keyboard, mouse, headset and other wireless devices (Settings >
  Batteries) — every connected Bluetooth device that reports one, the devices paired to a
  Logitech receiver (LIGHTSPEED, Unifying, Bolt) and a Razer BlackShark V2 Pro on its receiver.
  They live at the taskbar's battery icon. On a laptop that is Windows' own: its click opens a
  Batteries card (this PC's charge and state, then every device's level; the rest of Quick
  Settings stays Windows'), its tooltip lists them all, and it wears a red dot while one runs low.
  On a desktop, which Windows gives no battery icon, Audio Tray shows one of its own (an empty
  battery while no device reports a level), in the style picked from pictures in Settings > Batteries: a bar, a ring or a
  bubble per device (the lowest three), or the lowest one alone as a battery or its figures with a
  dot per device, green, amber or red by level, with the same tooltip and card; its right click offers the
  batteries, their settings and Windows' Bluetooth page. The laptop's takeover needs the taskbar
  integration on for something else (the audio buttons, the music tile or the calendar). One
  running low (20% by default) says so once until it is charged again, in an amber glance over the
  bell (a notification while glances keep quiet). With
  the battery icon turned off, they show in the audio panel and under the audio icon's tooltip
  instead. Windows
  says when a Bluetooth level changes or a device connects; a receiver's devices are asked every
  two minutes while it is plugged in.
  - *Limits:* devices on a vendor's own USB receiver (Logitech Bolt/Unifying, most gaming
    headsets) keep their level to their vendor's app; a paired device out of range is not listed.
- **Screen brightness** in the same Batteries card: a slider for the built-in screen and one for each
  external monitor that takes DDC/CI, dragged, scrolled or moved with the arrow keys, and a button for
  Windows' night light. The screens can also be dimmed at night (off by default), to a level between
  two hours and back in the morning: switched in the card, set in Settings > Batteries, where the
  sliders can be turned off.
- **Wi-Fi and Bluetooth** from Windows' network icon (Settings > Taskbar > Network, off by default): its
  click opens a Network card in place of Quick Settings, with a switch for each radio, the networks
  in range (join a saved, an open or a password-protected one, or disconnect) and the paired
  Bluetooth devices with their battery, headsets and speakers connected or let go of from there.
  Quick Settings is a button at the card's foot, and still Win+A. Needs the taskbar integration on
  for something else, as the battery icon does.
  - *Privacy:* a password typed goes to Windows' own profile for that network and nowhere else;
    the profile is removed if joining fails.
  - *Limits:* a company's sign-in (802.1X), WEP and pairing a new device are handed to Windows.
    Listing networks needs Windows' location access, and Windows shows its location arrow in the
    taskbar when an app does it: they are listed only once you press *Show networks*.
- **Falls back to a plain tray icon** if the taskbar controls cannot be drawn — an
  icon reflecting the current output device (speakers, headphones, headset, HDMI…),
  rendered from Segoe Fluent Icons and themed to your taskbar. Either button opens
  the flyout.
- **Starts at sign-in** (optional, chosen at install time).
- **Auto-updates** itself from GitHub Releases.

## Install

**With winget** (once the package is published):

```powershell
winget install MichelSalib.AudioTray
```

**Or manually:** download the latest `AudioTray-<version>-Setup.exe` from the
[Releases page](https://github.com/michelsalib/audio-tray/releases/latest) and run it.
It installs per-user (no administrator rights required).

> The installer is currently unsigned, so Windows SmartScreen may show an
> "unknown publisher" prompt — choose **More info → Run anyway**.

**Requirements:** Windows 11, 64-bit.

## Usage

Once running, Audio Tray sits in the notification area as two buttons — output and
input:

| Action | Result |
|--------|--------|
| Left-click a button | Open the Audio Tray control flyout (volume, mute, switch output/input, pick icon, Windows' sound settings, Audio Tray's settings) |
| Right-click a button | A menu: Windows' sound settings, Audio Tray's settings, Quit |
| Middle-click a button | Mute/unmute that endpoint, switch it to the next device, or switch and stop once on the last device muted before wrapping (Settings > Taskbar, `[strip] middle_click = "mute"`, `"switch"` or `"switch_mute"`, the default) |
| Win+Ctrl+V | Open the flyout (Windows' shortcut for its sound output; `[strip] shortcut`) |
| Click the clock / the bell | Audio Tray's calendar / notifications, each on its own (Settings > Taskbar for the clock, `[calendar] enabled`; Settings > Notifications for the bell, `[calendar] bell`); Win+Alt+D and Win+N open them too |
| Middle-click the bell | Do not disturb on/off, or clear every notification, or nothing (`[calendar] bell_middle_click = "do_not_disturb"`, `"clear_all"` or `"nothing"`) |
| Scroll a button (wheel or touchpad) | Adjust that endpoint's volume, 2% per notch, with a level bar beside the buttons |
| Scroll elsewhere on the taskbar | Adjust the output volume |

On the fallback single tray icon, either button opens the flyout.

The flyout's gear opens **Audio Tray Settings**, a normal window that stays open while you work
elsewhere: the taskbar, the edge pill (with a map of your displays to place it on), each device's
icon, the connectors, and About. Launching Audio Tray again (from the Start menu) while it runs
opens the same window.

### Command-line

```
audio-tray            run the tray (default; a second launch opens the running one's settings)
audio-tray --settings run the tray and open its settings window
audio-tray --update   check GitHub Releases and self-update now
audio-tray --tap-version
                      which taskbar TAP is on disk — the exe and the DLL ship
                      together, and only the exe is self-updated
audio-tray --taskbar-revert
                      put the taskbar back, without stopping the running tray
audio-tray --taskbar-restart
                      restart Explorer (also places a TAP update waiting for the file)
```

Developer and diagnostic modes are built only with `cargo build --features dev` (see
`src/dev.rs` for the full list), among them:

```
audio-tray --list     print the current defaults + all active devices
audio-tray --set <q>  switch default output to a device by name substring or id
audio-tray --batteries [secs]
                      the connected devices' battery levels, then each change for secs
audio-tray --brightness [id level]
                      the displays and their brightness, then one set (id "night": dim them all as at night)
audio-tray --network  the radios, networks and Bluetooth devices the Network card shows
audio-tray --music-probe
                      list every media session with its app id, and which one matched
audio-tray --music-timeline
                      sample the matched session's position over a few seconds
audio-tray --music-progress <percent|off>
                      set the progress bar on the player's window by hand
audio-tray --music-windows
                      survey the player's windows (pid, visibility, cloaking, rect)
audio-tray --music-thumbbar [playing|paused]
                      put the transport buttons on the player's hover preview by hand
```

Configuration is stored at `%APPDATA%\AudioTray\config\config.toml`: per-device icon
overrides, the music tile, and what the taskbar buttons change in Windows' own tray —

```toml
[music]
enabled = true            # false turns the whole music half off, progress bar included
tile = "YouTube Music"    # the taskbar button to draw into; "" = feed only, no strip
tile_style = "off"        # what it shows: "off", "cover" (cover + progress) or "full" (+ title)
# app_id = "..."          # pin the SMTC app id: a miss, or YouTube Music as a plain tab

[pill]
enabled = true              # the edge pill
listening_alerts = true     # a red banner when an app records outside a known call (never on the pill)
size = "big"                # at rest: "hidden" (the sliver), "small" or "big"; hover shows all
edge = "left"               # the screen edge it hugs: "left", "right" or "top"
align = "center"            # where along it: "start" (top, or left), "center" or "end"
# monitor = '\\.\DISPLAY2'  # which display; unset = the one at that edge of the desktop

[batteries]
enabled = true              # follow the battery levels of wireless devices
flyout = true               # a Batteries section in the flyout
tooltip = true              # the levels under the tray icon's tooltip
toast = true                # a notification when one runs low
low_at = 20                 # low is at or under this (%)
taskbar_icon = true         # they live at the battery icon (Windows' on a laptop, ours on a desktop)
icon_style = "bars"         # our own icon (a desktop): "bars", "rings", "bubbles", "battery" or "number"
brightness = true           # the displays' brightness in the Batteries card
night_dim = false           # dim the displays at night
night_level = 40            # to this level (%)
night_from = 21             # from this hour (0-23)
night_to = 7                # until this hour

[network]
taskbar_icon = false        # a click on Windows' network icon opens the Network card

[discord]
enabled = true              # Discord: RPC when client_id/client_secret are set, and the Vencord pipe
# client_id = "..."         # your app at discord.com/developers (OAuth2 > Redirects: http://localhost)
# The client secret is pasted in Settings > Connectors and kept in the Windows Credential
# Manager, with Discord's token; Discord asks once to authorise the app.

[browser]
enabled = true              # register the browser extension's native messaging host
every_site = true           # follow every tab that plays; false = only the `sites` below
sites = ["youtube", "twitch"]  # the sites followed when not every_site (YouTube includes YouTube Music)

[mpc]
enabled = true              # follow MPC-HC (its Options > Player > Control via Windows UI must be on)

[teams]
enabled = false             # Teams: its local API (Teams > Settings > Privacy > Third-party app API),
                            # else the meeting window; its token goes to the Credential Manager

[strip]
enabled = false             # the audio buttons in the tray, drawn by injecting into Explorer (opt-in;
                            # kept on for a config from before this switch)
next_to_wifi = true         # move the tray icons between the language indicator and wifi
hide_windows_volume = true  # hide Windows' volume icon (the output button replaces it)
hide_windows_mic = true     # hide Windows' "microphone in use" icon (the red dot replaces it)
style = "classic"           # the taskbar icons: "classic" or "live"
```

All of these are in the **Settings** window (the gear in the flyout's footer), where they apply
at once.

Each `[strip]` switch also rules one shell edit out when the taskbar misbehaves. Changed in the
file by hand, they and the integrations are read when Audio Tray starts.

## Taskbar controls

Audio Tray's notification-area presence is two buttons — output and input — drawn
directly into the taskbar. Left-click either one to cycle that endpoint to the next
device (or to mute it, or open the flyout: Settings > Taskbar); right-click opens the flyout. Two icons of Windows' own are hidden because the
buttons say the same thing: the volume icon, which the output button duplicates, and the
"microphone in use" icon, which the input button's red recording dot replaces. Both come
back when the buttons do not — nothing of Windows' is taken away until the strip is
actually on screen, and everything is put back on the way out.

It works by loading `audio_tray_tap.dll` into `explorer.exe` through the XAML
Diagnostics interface — the same mechanism TranslucentTB and Windhawk use. Some
things worth knowing:

- **The plain tray icon is never at risk.** It is registered unconditionally, the
  buttons are drawn on top of it, and every failure here leaves it as the whole of
  the UI — the app then behaves exactly as it did before the buttons existed.
- **Touchpad scrolling comes through the buttons.** Two-finger scroll never reaches a
  global mouse hook — Windows delivers it straight to the window under the pointer — so
  it is the injected buttons that pick it up. Without them, scroll-to-volume is
  wheel-only.
- **Everything is undone on the way out.** Quitting, being killed, or running
  `audio-tray --taskbar-revert` all restore the taskbar exactly as it was; so does
  Explorer restarting, which simply discards the DLL. Verified by pixel comparison
  against a pre-injection capture.
- **One consumer at a time.** If TranslucentTB, Windhawk or a similar taskbar tool
  is running, the injection may fail — they share the one diagnostics endpoint. You
  keep the plain tray icon.
- **It can repair itself by restarting Explorer — after asking.** Two situations need a
  fresh shell: an injection that fails (after a couple of retries, which is usually all a
  shell that is merely slow to be ready needs), and a TAP loaded in Explorer that this
  audio-tray cannot adopt — one from another install location, or speaking an older
  protocol. Injecting alongside that one is what leaves you with a taskbar that looks
  untouched. audio-tray asks first, since a restart closes File Explorer windows; *No*
  keeps the plain tray icon until you next sign in. A loaded TAP that speaks the same
  protocol is simply handed over to the new process, so quitting and starting again, a
  second launch (which exits — only one tray runs at a time), and a routine update never
  restart Explorer; an updated TAP takes over with the next Explorer start. At most one
  restart per run, so a machine where the injection can never succeed is not asked round
  and round. `audio-tray --taskbar-restart` restarts it by hand.
- **Trouble shows in the panel.** If the buttons cannot be placed, moving the icons is
  given up, or a Windows update changed the taskbar under it, a one-line note appears above
  the panel's footer. The details are in `%TEMP%\xaml-tap.log` (timestamped; rotated to
  `xaml-tap.log.1` at 4 MB).
- **Your icon must be on the taskbar, not in the overflow.** Nothing is drawn if it
  is hidden behind the chevron.

The engineering notes, including the failure modes found along the way, are in
[crates/taskbar-tap/FINDINGS.md](crates/taskbar-tap/FINDINGS.md).

## The YouTube Music tile

The same injection that draws the audio buttons also replaces the YouTube Music PWA's
taskbar icon with a now-playing strip: the track title (scrolling when it does not fit)
and the artist under it, in 150 epx of taskbar. The transport controls are one hover
away, on the preview's own toolbar.

| Where | What |
|-------|------|
| The strip's body | The shell's own click — activates the player, or minimises it; drag still reorders the icon |
| Hovering it | Windows' normal window preview, with previous / play-pause / next added underneath |
| Across the strip | The song's position, on the progress line Windows draws for any app — accent while playing, yellow when paused |
| The running pill | Left where it means something: under the icon, not centred in a widened button |

It follows the media session, not YouTube Music's process, so it needs no extension, no
API key and no login. Things worth knowing:

- **It is invisible until it applies.** No YouTube Music session on the machine means no
  state published, no progress bar and no strip — a user who never opens the player sees
  no difference at all. That is why it is on by default.
- **It only ever follows a session that names YouTube Music.** An installed PWA carries the
  origin in its media-session id, so the match is exact. A plain browser tab does not — it
  reports a bare `MSEdge`/`Chrome` shared with every other tab, and nothing in the session
  tells a music tab from a video (Windows is told "music" for a YouTube video too). So a
  bare browser id is never followed on its own, or closing the player would leave whatever
  video is playing in the strip. If YouTube Music *is* a plain tab for you, pin that id as
  `app_id` — `--music-probe` prints the line to paste.
- **The same rule decides which *window* gets decorated**, and it has to: the progress bar
  and the transport buttons land on a window, and a browser window wears its active tab's
  title, so "the window called YouTube Music" is a browser window whenever that tab is at
  the front. An installed PWA and a plain tab are windows of the *same* `msedge.exe`; what
  separates them is the identity the shell groups their taskbar buttons by
  (`music.youtube.com-…!App` against `MSEdge.UserData.Profile1`), and only the first is
  taken as the player. Pinning `app_id` does not extend to this: a thumbnail toolbar cannot
  be removed once added, so buttons put on a browser window outlive the tab that caused
  them. `--music-windows` prints the identity and the verdict for every candidate window.
- **The icon must be on the taskbar**, pinned or running, and not in the overflow.
- **The transport buttons are the shell's own.** They are added to the preview with
  `ITaskbarList3::ThumbBarAddButtons` — the same thumbnail toolbar iTunes and MPC-HC use —
  so the shell draws, themes and scales them. Windows sends the click to the *player's*
  window rather than to us, so the TAP takes it from the button element instead; the two
  halves meet at the button's tooltip text and the 10/11/12 wire codes.
- **The strip carries no tooltip, deliberately.** Declaring one makes XAML's tooltip
  service own hover for the tile, and Windows' window preview then never opens — which
  would take the transport buttons with it.
- **A play click with nothing playing raises the player** instead of synthesising a media
  key. A Chromium media session does not exist until media has played, and a media key
  goes to whichever app Windows thinks owns them — which on this machine paused MPC-HC.
- **The position is interpolated, not polled.** The player publishes a checkpoint with a
  timestamp rather than a running clock, so the bar advances locally between checkpoints;
  see FINDINGS.
- **The button is handed back on the way out.** Quitting, `--taskbar-revert`, or Explorer
  restarting all restore its width, icon and indicators, and a clean quit also clears the
  progress bar off the player's window. One thing does not survive that promise, by the
  shell's design rather than by choice: a thumbnail toolbar cannot be removed from a window
  at all once added — on shutdown its buttons are greyed out instead, which is the honest
  version of taking them away.

Turn it off, or point it at a different app, with the `[music]` section of the config
above.

## Auto-update

Release builds check GitHub Releases on launch and, if a newer version exists,
download and replace the executable in place (per-user install → no admin
needed). The update is applied the **next** time the app starts, so the running
tray is never interrupted. Run `audio-tray --update` to check on demand.

Once one is downloaded, the flyout's footer offers a *Restart to update* button
(circular arrow) that relaunches into the new version straight away.

The update also carries a new taskbar component, which Explorer holds open and so
cannot simply be overwritten. Taking the update handles that too: the relaunched app
finds the old component still loaded, restarts Explorer, and installs the new one in
the moment nothing is holding it. Ignore the button and it all happens at your next
reboot instead — nothing is left half-applied either way.

## Build from source

Requires the Rust MSVC toolchain and the Windows SDK (for the resource compiler).

```powershell
rustup default stable-x86_64-pc-windows-msvc
cargo build --release
# → target\release\audio-tray.exe
```

## Releasing / maintaining

Publishing, the installer, winget submission, and the release workflow are
documented in [RELEASING.md](RELEASING.md).

## License

[MIT](LICENSE) © 2026 Michel Salib
