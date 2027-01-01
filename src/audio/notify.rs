//! `IMMNotificationClient` → wake the tray on endpoint changes (plan §8).
//!
//! Callbacks fire on a system-owned COM thread, so they don't touch the UI directly.
//! Instead each relevant change posts [`WM_AUDIO_REFRESH`] to the tray's message window
//! (coalesced: one switch fires a callback per role), which owns what the icon shows.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use anyhow::{Context, Result};
use windows::Win32::Devices::FunctionDiscovery::{PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName};
use windows::core::{implement, PCWSTR};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    MMDeviceEnumerator, DEVICE_STATE,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// Posted to the tray's message window when an endpoint change should trigger a refresh.
pub const WM_AUDIO_REFRESH: u32 = WM_APP + 1;

/// Whether changes are told at all, and how many there have been.
static WATCHED: AtomicBool = AtomicBool::new(false);
static CHANGES: AtomicU64 = AtomicU64::new(0);

/// What was read before no longer holds: a default set from here, which Windows tells only after.
pub fn changed() {
    CHANGES.fetch_add(1, Ordering::SeqCst);
}

/// Moves on when a device comes, goes or is renamed, or a default moves: what was read under the same number still
/// holds. `None`: nothing tells (a command-line run), so nothing read can be kept.
pub fn generation() -> Option<u64> {
    WATCHED.load(Ordering::SeqCst).then(|| CHANGES.load(Ordering::SeqCst))
}

#[implement(IMMNotificationClient)]
struct NotifyClient;

impl NotifyClient {
    fn wake(&self) {
        changed();
        crate::tray::AUDIO_CHANGED.post();
    }
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for NotifyClient_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> windows::core::Result<()> {
        self.wake();
        Ok(())
    }
    fn OnDeviceAdded(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        self.wake();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> windows::core::Result<()> {
        self.wake();
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        _flow: EDataFlow,
        _role: ERole,
        _id: &PCWSTR,
    ) -> windows::core::Result<()> {
        self.wake();
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _id: &PCWSTR, key: &PROPERTYKEY) -> windows::core::Result<()> {
        // A new name only: the rest is churn (volume, etc.), a refresh storm. What a rename writes is the
        // description; the friendly name is made from it.
        if *key == PKEY_Device_DeviceDesc || *key == PKEY_Device_FriendlyName {
            self.wake();
        }
        Ok(())
    }
}

/// Keeps the callback registered for its lifetime; unregisters on drop.
pub struct Notifications {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl Drop for Notifications {
    fn drop(&mut self) {
        WATCHED.store(false, Ordering::SeqCst);
        unsafe {
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.client);
        }
    }
}

/// Register endpoint-change notifications that wake the tray via [`WM_AUDIO_REFRESH`].
/// COM must already be initialized on the calling thread.
pub fn register() -> Result<Notifications> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .context("create IMMDeviceEnumerator for notifications")?;
        let client: IMMNotificationClient = NotifyClient.into();
        enumerator
            .RegisterEndpointNotificationCallback(&client)
            .context("RegisterEndpointNotificationCallback")?;
        // A change missed while nobody listened must not be taken for none.
        changed();
        WATCHED.store(true, Ordering::SeqCst);
        Ok(Notifications { enumerator, client })
    }
}
