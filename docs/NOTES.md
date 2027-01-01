# audio-tray: app-side engineering notes

The narrative behind decisions in `src/` — measurements, dead ends, and why the code looks the way
it does. The TAP's equivalent is [`crates/taskbar-tap/FINDINGS.md`](../crates/taskbar-tap/FINDINGS.md).
Code comments state contracts; this file keeps the history.

## Tray icon

### The registration tooltip is frozen (`tray::INITIAL_TOOLTIP`)

Windows keys a notification icon's identity in `HKCU\Control Panel\NotifyIconSettings` on the
executable path plus the tooltip it was *registered* with, and stores "always show on the taskbar"
against that identity. Briefly registering with the `Audio Tray` marker instead created a second,
unpromoted entry and dropped every user's icon into the overflow flyout — which also disables the
taskbar strip, since the TAP only decorates an icon that is on the taskbar. The live tooltip (which
carries the marker) is set a moment later by `refresh`; only the registration-time value is frozen.

## Message handling (`src/tray`)

### One message window instead of thread messages

Producers (endpoint notifications, the microphone watcher, the wheel hook) used to
`PostThreadMessageW` to the tray thread, and the TAP's messages were picked out of the tray's
`GetMessage` loop by `msg.message ==` checks. While the flyout's modal pump ran, thread messages
were retrieved by *its* `GetMessage`, had no window to dispatch to, and were dropped: device
changes, microphone changes, taskbar scrolls and Explorer restarts were all lost while the panel
was open, and the tray had to re-sync on close. Everything now posts to the receiver window, whose
procedure queues and drains, so any pump that dispatches delivers them.

## Moved out of the code

### src/music/session.rs — shape of a PWA's SMTC app id

Measured on Windows 11 26200 with a Chromium app-mode window standing in for an installed PWA, the
SMTC User Model ID reads `MSEdge.localhost_/.edgeprofile.Default`: browser, then origin, then profile.
An installed PWA therefore carries its origin (`music.youtube.com`) verbatim, which is what makes a
certain match possible; a plain tab reports only the bare browser name. The exact shape varies across
Chromium versions and channels, which is why the match is a case-insensitive substring.

### src/music/progress.rs — an Explorer restart silently drops the progress bar

A taskbar progress bar is state the shell holds against a window, so a new Explorer starts with none.
If the app keeps its "last posted value" cache across the restart, it suppresses every later post as
unchanged and the bar never comes back, with nothing logged. `Progress::taskbar_restarted` clears the
cache for this reason (the thumbnail toolbar had the same defect).

### src/music/player.rs — launching and raising the player

- Activating a PWA by AUMID is **not idempotent**: each `ActivateApplication` starts a fresh YouTube
  Music window instead of activating the running one (four activations left four cascaded windows).
  So `activate_player` raises an existing window first and launches only when there is none.
- `IApplicationActivationManager::ActivateApplication` returns an HRESULT and the pid it started
  (measured: `Started(14812)`, window 3 s later), whereas `ShellExecuteW` on `shell:AppsFolder\<aumid>`
  only says the shell accepted the request. A long hunt for a launch that "silently did nothing" was a
  working launch with a broken measurement; only the pid could tell the two apart.
- Opening `https://music.youtube.com` as a fallback goes to the default browser and opens a tab in
  Edge's last-used profile rather than the installed PWA. That is why the player's packaged AUMID is
  remembered on disk (`%LOCALAPPDATA%\audio-tray\player-aumid.txt`): the SMTC session, and so the id,
  exists only while something plays.
- `Command::new("explorer.exe")` with a URL reports success when the process starts even if Explorer
  ignores the argument; `ShellExecuteW` returns <= 32 on failure, so it is used for the URL fallback.
- A visible-but-cloaked window (another virtual desktop, or Edge holding a PWA window it is not
  showing) passes the "first visible title match" test and `raise` reports success while nothing
  appears; `--music-windows` prints the cloak state to tell that apart from "no window".
- A window with no AppUserModelID answers `GetValue(PKEY_AppUserModel_ID)` with an empty VT_EMPTY
  variant, not an error, so emptiness is the "no identity" signal.
- Every foreground call returns success while doing nothing; the strip once logged `Activate -> Raised`
  six times against a player that never came forward. `GetForegroundWindow` afterwards is the only
  honest test (see also FINDINGS.md, 'Three behaviours that only using it could find').

### src/music/smtc.rs — what SMTC publishes from Chromium

Measured on Windows 11 26200:
- Cover art is only published for artwork the browser actually fetched. A `data:` URL in
  `MediaMetadata.artwork` gives a session with no thumbnail at all; an `http(s)` URL gives one. This is
  decided in Chromium, so a missing cover is a normal state. YouTube Music serves real URLs.
- The thumbnail is re-encoded and downscaled by Chromium: a 256x256 PNG came back as 544 bytes. It is
  art to draw small.
- SMTC's `Closed`, `Opened` and `Changing` statuses all mean "a session exists but says nothing useful
  yet"; folding them into one `Unknown` keeps the UI from flickering through them on a track change.
- `TryPlayAsync` against an already-playing session returns true and does nothing: the bool means "the
  app accepted the command", not "the state changed".
- `GetPlaybackInfo` is local and cheap; `TryGetMediaPropertiesAsync` is an async round-trip to the
  owning app (a wedged player shows up as a slow read), and the thumbnail needs a stream open plus decode.

### src/calendar/view/scene/mod.rs (`footer`): why the footer has no "Restart Explorer" button

A Restart Explorer button was added to the flyout footer (v0.7.0, commit 7013677) and later removed.
The strip needing a fresh Explorer is a condition the app can detect and repair itself
(`taskbar::apply_at_startup`), and an unlabelled glyph only helps a user who already knows that
restarting the shell is the answer to a taskbar that looks wrong. `audio-tray --taskbar-restart`
remains as the manual escape hatch. `footer_buttons`' doc comment points here.

## Following the defaults' mute, and the icon after Explorer restarts (2026-10-17)

- **Mute changed outside the app** (a keyboard media key, another mixer) used to leave the icon
  and the strip stale until the next device event: only the open flyout watched volume. The tray
  now holds an `IAudioEndpointVolumeCallback` on the default output and input, re-armed when a
  default changes. A notification reads only the mute flag; volume-only changes (slider drags,
  mic auto-gain: tens per second) cost that one read. A flip posts the usual coalesced refresh.
- **The icon could vanish after two quick Explorer restarts.** tray-icon re-adds the icon on
  `TaskbarCreated` but ignores `Shell_NotifyIcon(NIM_ADD)`'s result; a shell that is not taking
  icons yet refuses it, and nothing retried. After every restart the tray now checks
  `Shell_NotifyIconGetRect` (`None` only for an unregistered icon; an overflowed one reports the
  chevron) at 1, 2, 4… s and rebuilds the `TrayIcon` when it is missing. Same tooltip and exe
  path, so the "always show" choice carries over. Verified by deleting the icon by hand.
- **Receiver-window message ids collided**: `tap_proto::WM_TASKBAR_STATUS` was given
  `WM_APP + 30`, the tray's `WM_APPLY_SCROLL`, and the status check ran first — scroll-to-volume
  would have stopped working. Moved to `+ 40`; `tap-proto` documents the id ranges and a tray test
  asserts every id the receiver handles is distinct.
- Cycling an output onto a device unmutes it **by design** (see `Tray::taskbar_action`); that is
  not a mute-tracking bug.

## Explorer is relaunched with a fresh environment (2026-10-17)

When the shell does not come back by itself, `taskbar::restart_explorer` starts `explorer.exe`, and
every program the user then launches from the taskbar or Start inherits that shell's environment.
It used to be audio-tray's own. Found the hard way: an audio-tray started from a VS Code terminal
carries `ELECTRON_RUN_AS_NODE=1`, the relaunched shell passed it on, and every Electron app pinned
to the taskbar (Orca, here) ran as bare Node and quit before reaching Task Manager — until Explorer
was restarted by hand. Even from a clean sign-in start, audio-tray's environment is a snapshot that
an installer changing PATH makes stale. The shell now gets `CreateEnvironmentBlock(token, FALSE)`:
the user's environment as Windows builds it at sign-in, nothing of ours.

## Never loop over a lock in the TAP (2026-12-31)

`for x in lock(&LIST).clone()` (or `mem::take(&mut *lock(&LIST))`) holds the guard until the loop ends:
a temporary in a `for` head lives as long as the loop. If the body takes the same lock, the thread waits
for itself, and in the TAP that thread is the taskbar's: Explorer froze on the way out of an icon style
that widens an icon (`skin::restore` calling `widen`). Bind the list with a `let` first, then loop.
Quitting the tray is the path that shows it, so try each style *and* leaving it.

## The taskbar moves under what is remembered of it (2027-01-01)

- **The clock's width is read once its text has settled** (`clock/text.rs`, `SETTLES`). Read right after a
  change, it is still the width of the text before (Windows' own longer date), and holding that left a gap.
- **Every icon's remembered place is dropped when any part of the tray resizes** (`reorder::watch_moves`).
  The clock changing width shifts all that is left of it, and a click on the battery's edge fell in the
  clock's old place: the wrong panel opened.

## Listing Wi-Fi networks is a use of location (2027-01-01)

`WlanGetAvailableNetworkList` and `WlanScan` make Windows show "Location used by: Audio Tray" in the
taskbar for some ten seconds, and push every icon along. So the network card lists on request only
(`network::list`); the joined network's name comes from its `ConnectionProfile`. The arrow itself is left
alone: it must stay true for the other apps.
