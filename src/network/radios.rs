//! The Wi-Fi and Bluetooth radios' switches, as Quick Settings has them (`Windows.Devices.Radios`).

use anyhow::{bail, Context, Result};
use windows::Devices::Radios::{Radio as WinRadio, RadioAccessStatus, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;

use super::Radio;

/// A radio's switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    On,
    Off,
    /// Off by a hardware switch or the PC's policy: not ours to turn on.
    Blocked,
}

/// This PC's radios, telling of their changes until dropped.
pub(super) struct Radios {
    found: Vec<(Radio, WinRadio, Option<i64>)>,
}

impl Radios {
    pub(super) fn find() -> Self {
        let list = || -> windows::core::Result<Vec<(Radio, WinRadio, Option<i64>)>> {
            // A desktop app is allowed unless the user turned radio control off in Windows' privacy
            // settings; reading works either way.
            let _ = WinRadio::RequestAccessAsync()?.get();
            let mut found = Vec::new();
            for radio in WinRadio::GetRadiosAsync()?.get()? {
                let kind = match radio.Kind()? {
                    RadioKind::WiFi => Radio::Wifi,
                    RadioKind::Bluetooth => Radio::Bluetooth,
                    _ => continue,
                };
                let token = radio
                    .StateChanged(&TypedEventHandler::new(|_, _| {
                        super::changed();
                        Ok(())
                    }))
                    .ok();
                found.push((kind, radio, token));
            }
            Ok(found)
        };
        let found = list().unwrap_or_else(|e| {
            eprintln!("network: the radios could not be read ({e})");
            Vec::new()
        });
        Radios { found }
    }

    /// `radio`'s switch (on when any of its adapters is); `None` without one.
    pub(super) fn power(&self, radio: Radio) -> Option<Power> {
        let states: Vec<RadioState> = self.found.iter().filter(|(k, ..)| *k == radio).filter_map(|(_, r, _)| r.State().ok()).collect();
        if states.is_empty() {
            None
        } else if states.contains(&RadioState::On) {
            Some(Power::On)
        } else if states.contains(&RadioState::Off) {
            Some(Power::Off)
        } else {
            Some(Power::Blocked)
        }
    }

    pub(super) fn set(&self, radio: Radio, on: bool) -> Result<()> {
        for (_, r, _) in self.found.iter().filter(|(k, ..)| *k == radio) {
            let status = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off })?.get().context("SetStateAsync")?;
            if status != RadioAccessStatus::Allowed {
                bail!("Windows refused ({status:?})");
            }
        }
        Ok(())
    }
}

impl Drop for Radios {
    fn drop(&mut self) {
        for (_, radio, token) in &self.found {
            if let Some(token) = token {
                let _ = radio.RemoveStateChanged(*token);
            }
        }
    }
}
