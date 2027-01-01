// GUI subsystem: no console window flashes when the tray is launched. The CLI modes
// re-attach to the launching console at runtime (see `main`) so their output still prints.
#![windows_subsystem = "windows"]

//! Windows audio tray app: a notification icon decorated by a taskbar strip (output and input
//! buttons), an acrylic panel, a scroll readout, and a YouTube Music tile.
//!
//! Modes in the release binary — what users, the installer and the updater run:
//!   audio-tray                     run the tray (also with `--relaunched`, from `restart_app`); when
//!                                  one already runs, open its settings window instead
//!   audio-tray --settings          the same, opening the settings window once the tray is up
//!   audio-tray --update            check GitHub releases and self-update now (see update.rs)
//!   audio-tray --tap-version       which TAP is on disk next to the exe
//!   audio-tray --taskbar-restart   restart explorer.exe (frees the TAP, placing a staged one)
//!   audio-tray --taskbar-revert    ask an injected TAP to put the taskbar back
//!   audio-tray --give-back-banners give Windows its notification banners back (the uninstaller)
//!   audio-tray --autostart on|off  start at sign-in (a logon task), or not (the installer)
//!
//! Developer and diagnostic modes live in `dev.rs`, behind the `dev` cargo feature.

use anyhow::Result;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

mod audio;
mod autostart;
mod batteries;
mod brightness;
mod calendar;
mod canvas;
mod config;
#[cfg(feature = "dev")]
mod dev;
mod hub;
mod icons;
mod image;
mod instance;
mod integrations;
mod keyboards;
mod lang;
mod layered;
mod motion;
mod music;
mod network;
mod osd;
mod pill;
mod secrets;
mod settings;
mod taskbar;
mod text;
mod theme;
mod toast;
mod tray;
mod update;
mod wait;
mod win;

use audio::wasapi::WasapiBackend;

fn main() -> Result<()> {
    // Launched by a browser as the extension's native messaging host: stdout is its channel, so
    // nothing else may run (or print) first.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if integrations::browser::is_host_launch(&args) {
        return integrations::browser::run_host();
    }
    // STA: conventional for the GUI/tray thread that owns the message pump.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    // Per-monitor DPI aware, so nothing is bitmap-scaled by the OS.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let backend = WasapiBackend::new()?;

    if !args.is_empty() {
        // GUI-subsystem binaries don't inherit the parent console; re-attach so CLI output prints.
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    #[cfg(feature = "dev")]
    if dev::run(&args, &backend)? {
        return Ok(());
    }
    match args.first().map(String::as_str) {
        Some("--update") => update::run_manual()?,
        Some("--tap-version") => update::report_tap_version(),
        Some("--taskbar-restart") => {
            // Restarts the shell, as the flyout footer's button does. Leaves the running tray
            // alone — it puts the strip back on `TaskbarCreated`.
            println!("taskbar: restarting Explorer...");
            taskbar::restart_explorer()?;
            println!("taskbar: done.");
        }
        Some("--give-back-banners") => {
            // What Audio Tray turned off is turned back on, from its note alone (it may not run).
            calendar::takeover::give_back_now();
        }
        Some("--autostart") => match args.get(1).map(String::as_str) {
            Some("on") => autostart::set(true)?,
            Some("off") => autostart::set(false)?,
            _ => anyhow::bail!("--autostart takes on or off"),
        },
        Some("--taskbar-revert") => {
            // Escape hatch: put the taskbar back without touching the running tray.
            taskbar::revert(0);
            println!("taskbar: controls removed.");
        }
        _ => {
            // Only the tray's own options start it: a mistyped mode must not start (or forward to)
            // a tray. (The browser's native-host launch was told apart above, by its origin.)
            if let Some(unknown) = args.iter().find(|arg| arg.starts_with('-') && !TRAY_OPTIONS.contains(&arg.as_str())) {
                anyhow::bail!("unknown option {unknown:?}; the modes are listed at the top of main.rs (and dev.rs in a dev build)");
            }
            // Launched again (the Start menu): the running tray opens its settings. Not a relaunch,
            // which is waiting for this tray to go.
            if !args.iter().any(|arg| arg == instance::RELAUNCHED) && tray::forward_open_settings() {
                return Ok(());
            }
            // One tray per session. A second launch exits quietly once the wait runs out.
            let Some(_instance) = instance::acquire(instance::wait_budget(&args)) else {
                println!("audio-tray: already running — exiting");
                return Ok(());
            };
            // Background self-update, applied on next launch. No-op in debug builds.
            update::spawn_background_check();
            // An older install's Startup-folder shortcut becomes the logon task (off this thread:
            // `schtasks` takes a moment).
            std::thread::spawn(autostart::migrate);
            tray::run(backend, args.iter().any(|arg| arg == SETTINGS))?;
        }
    }
    Ok(())
}

/// Opens the settings window once the tray is up.
const SETTINGS: &str = "--settings";

/// The options the tray itself takes; any other is refused.
const TRAY_OPTIONS: [&str; 2] = [SETTINGS, instance::RELAUNCHED];
