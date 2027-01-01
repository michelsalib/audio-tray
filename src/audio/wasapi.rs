//! The WASAPI backend: enumerate active endpoints, read and set the default of either
//! direction, and read per-device properties (friendly name, form factor, volume, mute,
//! peak level). Switching itself lives in [`super::switch`] (plan §6).

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result};
use windows::core::{implement, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
    IAudioMeterInformation,
};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eRender, EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDIO_VOLUME_NOTIFICATION_DATA, PKEY_AudioEndpoint_FormFactor, DEVICE_STATE_ACTIVE,
};
#[cfg(feature = "dev")]
use windows::Win32::Media::Audio::{IAudioCaptureClient, IAudioClient, AUDCLNT_SHAREMODE_SHARED};
use windows::Win32::System::Com::StructuredStorage::{PropVariantToStringAlloc, PropVariantToUInt32};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use super::{Device, DeviceId, Flow, FormFactor};

/// Posts `msg` to `hwnd` on each volume/mute change; runs on a WASAPI thread, so it only posts.
/// `pending` keeps at most one message queued: posted messages outrank input, and an unthrottled
/// storm (mic auto-gain) starves the flyout of clicks. The UI clears the flag when handling it.
#[implement(IAudioEndpointVolumeCallback)]
struct VolCallback {
    hwnd: isize,
    msg: u32,
    pending: Arc<AtomicBool>,
}

#[allow(non_snake_case)]
impl IAudioEndpointVolumeCallback_Impl for VolCallback_Impl {
    fn OnNotify(&self, _data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if !self.pending.swap(true, Ordering::SeqCst) {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut core::ffi::c_void)),
                    self.msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
        Ok(())
    }
}

/// A live volume/mute-change subscription for one endpoint; unregisters on drop. Holds the
/// endpoint interface so the UI can re-read from it without re-activating COM.
pub struct VolumeWatch {
    endpoint: IAudioEndpointVolume,
    callback: IAudioEndpointVolumeCallback,
}

impl VolumeWatch {
    /// Current (volume 0.0..=1.0, muted) of the watched endpoint.
    pub fn read(&self) -> Option<(f32, bool)> {
        unsafe {
            let v = self.endpoint.GetMasterVolumeLevelScalar().ok()?;
            let m = self.endpoint.GetMute().ok()?.as_bool();
            Some((v, m))
        }
    }
}

impl Drop for VolumeWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = self.endpoint.UnregisterControlChangeNotify(&self.callback);
        }
    }
}

/// A live peak-level meter for one endpoint, polled to drive the slider's activity glow.
pub enum Meter {
    /// A render endpoint's own meter, always live (aggregates every stream).
    Render(IAudioMeterInformation),
    #[cfg(feature = "dev")]
    Capture(CaptureMeter),
}

impl Meter {
    /// Current peak sample value, 0.0..=1.0 (0 when silent).
    pub fn peak(&self) -> f32 {
        match self {
            Meter::Render(meter) => unsafe { meter.GetPeakValue() }.unwrap_or(0.0).clamp(0.0, 1.0),
            #[cfg(feature = "dev")]
            Meter::Capture(capture) => capture.peak(),
        }
    }
}

/// Peak meter for a capture endpoint, whose meter is dormant without a running stream: holds
/// a shared-mode capture stream open (lighting "microphone in use") until drop. Dev only (`--meter`).
#[cfg(feature = "dev")]
pub struct CaptureMeter {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    meter: IAudioMeterInformation,
}

#[cfg(feature = "dev")]
impl CaptureMeter {
    fn new(device: &IMMDevice) -> Result<Self> {
        unsafe {
            let client: IAudioClient =
                device.Activate(CLSCTX_ALL, None).context("activate IAudioClient")?;
            let fmt = client.GetMixFormat().context("GetMixFormat")?;
            // 200 ms shared-mode buffer; we drain it ~30x/s so it never overflows.
            let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, fmt, None);
            CoTaskMemFree(Some(fmt as *const _));
            init.context("IAudioClient::Initialize (capture)")?;
            let capture: IAudioCaptureClient =
                client.GetService().context("GetService IAudioCaptureClient")?;
            let meter: IAudioMeterInformation =
                device.Activate(CLSCTX_ALL, None).context("activate IAudioMeterInformation")?;
            client.Start().context("IAudioClient::Start")?;
            Ok(CaptureMeter { client, capture, meter })
        }
    }

    fn peak(&self) -> f32 {
        unsafe {
            // Drain queued packets so the buffer keeps flowing and the meter stays current.
            while let Ok(frames) = self.capture.GetNextPacketSize() {
                if frames == 0 {
                    break;
                }
                let mut data = std::ptr::null_mut();
                let mut n = 0u32;
                let mut flags = 0u32;
                if self.capture.GetBuffer(&mut data, &mut n, &mut flags, None, None).is_err() {
                    break;
                }
                let _ = self.capture.ReleaseBuffer(n);
            }
            self.meter.GetPeakValue().unwrap_or(0.0).clamp(0.0, 1.0)
        }
    }
}

#[cfg(feature = "dev")]
impl Drop for CaptureMeter {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

impl Flow {
    fn data_flow(self) -> EDataFlow {
        match self {
            Flow::Output => eRender,
            Flow::Input => eCapture,
        }
    }
}

/// A device whose name could not be read.
const UNNAMED: &str = "(unknown)";

/// What was read for each direction, and the [`super::notify::generation`] it was read at.
type Kept<T> = RefCell<[Option<(u64, T)>; 2]>;

/// The WASAPI endpoint state, both directions. COM must be initialized on the calling thread.
pub struct WasapiBackend {
    enumerator: IMMDeviceEnumerator,
    /// The devices as last listed. Asking Windows takes 2 to 8 ms each, which the audio card's opening waits for.
    listed: Kept<Vec<Device>>,
    /// The defaults (3 to 15 ms to ask).
    defaults: Kept<Option<DeviceId>>,
    /// The volume controls opened under a generation, kept as the lists are: opening one takes
    /// 2 to 5 ms, and a card asks each for its level, then to be told when it moves.
    volumes: RefCell<(u64, Vec<(DeviceId, IAudioEndpointVolume)>)>,
}

impl WasapiBackend {
    pub fn new() -> Result<Self> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
                .context("create IMMDeviceEnumerator")?;
        Ok(Self { enumerator, listed: RefCell::default(), defaults: RefCell::default(), volumes: RefCell::default() })
    }

    /// Move the default endpoint of one direction by `by` (a signed fraction of full scale) and
    /// return the level it took and whether it is muted. Proportional, not `VolumeStepUp`, so
    /// sub-notch touchpad deltas track the finger. Mute is reported, never changed.
    pub fn nudge_volume(&self, flow: Flow, by: f32) -> Result<(f32, bool)> {
        unsafe {
            let device = self
                .enumerator
                .GetDefaultAudioEndpoint(flow.data_flow(), eConsole)
                .context("default endpoint for volume")?;
            let volume: IAudioEndpointVolume = device
                .Activate(CLSCTX_ALL, None)
                .context("activate IAudioEndpointVolume")?;
            let level = (volume.GetMasterVolumeLevelScalar().context("get volume")? + by)
                .clamp(0.0, 1.0);
            volume
                .SetMasterVolumeLevelScalar(level, std::ptr::null())
                .context("set volume")?;
            let muted = volume.GetMute().is_ok_and(|muted| muted.as_bool());
            Ok((level, muted))
        }
    }

    /// Active endpoints for a direction (output = render, input = capture).
    pub fn enumerate_flow(&self, flow: Flow) -> Result<Vec<Device>> {
        // Before reading: a change meanwhile leaves the list out of date, not taken for the new one.
        let generation = super::notify::generation();
        if let Some((read_at, devices)) = &self.listed.borrow()[flow as usize] {
            if generation == Some(*read_at) {
                return Ok(devices.clone());
            }
        }
        let devices = self.read_flow(flow)?;
        // A name that could not be read is asked for again.
        self.listed.borrow_mut()[flow as usize] = generation.filter(|_| devices.iter().all(|d| d.friendly_name != UNNAMED)).map(|g| (g, devices.clone()));
        Ok(devices)
    }

    fn read_flow(&self, flow: Flow) -> Result<Vec<Device>> {
        unsafe {
            let collection = self
                .enumerator
                .EnumAudioEndpoints(flow.data_flow(), DEVICE_STATE_ACTIVE)
                .context("EnumAudioEndpoints")?;
            let count = collection.GetCount().context("GetCount")?;
            let mut devices = Vec::with_capacity(count as usize);
            for i in 0..count {
                let device = collection.Item(i).with_context(|| format!("Item({i})"))?;
                devices.push(self.describe(&device)?);
            }
            Ok(devices)
        }
    }

    /// Current default endpoint (eConsole role) for a direction, if one is set.
    pub fn default_of(&self, flow: Flow) -> Result<Option<DeviceId>> {
        let generation = super::notify::generation();
        if let Some((read_at, id)) = &self.defaults.borrow()[flow as usize] {
            if generation == Some(*read_at) {
                return Ok(id.clone());
            }
        }
        let id = unsafe {
            match self.enumerator.GetDefaultAudioEndpoint(flow.data_flow(), eConsole) {
                Ok(device) => Some(DeviceId(take_pwstr(device.GetId().context("GetId")?)?)),
                Err(_) => None,
            }
        };
        // None can be a service not answering yet: asked for again.
        self.defaults.borrow_mut()[flow as usize] = generation.filter(|_| id.is_some()).map(|g| (g, id.clone()));
        Ok(id)
    }

    /// Make an endpoint (either direction; the id encodes it) the default for all three roles.
    pub fn set_default_of(&self, id: &DeviceId) -> Result<()> {
        let set = super::switch::set_default(id);
        // Failed half-way or not, the default may have moved.
        super::notify::changed();
        set
    }

    /// Resolve an endpoint by its id string.
    fn device_by_id(&self, id: &DeviceId) -> Result<IMMDevice> {
        let wide = crate::win::wide(&id.0);
        unsafe { self.enumerator.GetDevice(PCWSTR(wide.as_ptr())) }
            .with_context(|| format!("GetDevice({})", id.0))
    }

    /// The volume/mute control of a specific endpoint: the one kept while it still answers (the audio
    /// service can restart without a word), else opened.
    fn endpoint_volume(&self, id: &DeviceId) -> Result<IAudioEndpointVolume> {
        let generation = super::notify::generation();
        let kept = {
            let volumes = self.volumes.borrow();
            volumes.1.iter().find(|(of, _)| generation == Some(volumes.0) && of == id).map(|(_, v)| v.clone())
        };
        if let Some(kept) = kept.filter(|v| unsafe { v.GetMute() }.is_ok()) {
            return Ok(kept);
        }
        let device = self.device_by_id(id)?;
        let opened: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }.context("activate IAudioEndpointVolume")?;
        if let Some(generation) = generation {
            let mut volumes = self.volumes.borrow_mut();
            if volumes.0 != generation {
                *volumes = (generation, Vec::new());
            }
            volumes.1.retain(|(of, _)| of != id);
            volumes.1.push((id.clone(), opened.clone()));
        }
        Ok(opened)
    }

    /// Master volume of a specific endpoint, 0.0..=1.0.
    pub fn volume_of(&self, id: &DeviceId) -> Result<f32> {
        unsafe { self.endpoint_volume(id)?.GetMasterVolumeLevelScalar() }.context("get volume")
    }

    /// An endpoint's volume and whether it is muted, in one opening of its control.
    pub fn level_of(&self, id: &DeviceId) -> Result<(f32, bool)> {
        let endpoint = self.endpoint_volume(id)?;
        unsafe { Ok((endpoint.GetMasterVolumeLevelScalar().context("get volume")?, endpoint.GetMute().context("get mute")?.as_bool())) }
    }

    /// Set the master volume of a specific endpoint (clamped to 0.0..=1.0).
    pub fn set_volume_of(&self, id: &DeviceId, level: f32) -> Result<()> {
        let level = level.clamp(0.0, 1.0);
        unsafe { self.endpoint_volume(id)?.SetMasterVolumeLevelScalar(level, std::ptr::null()) }
            .context("set volume")
    }

    /// Whether a specific endpoint is muted.
    pub fn is_muted(&self, id: &DeviceId) -> Result<bool> {
        Ok(unsafe { self.endpoint_volume(id)?.GetMute() }.context("get mute")?.as_bool())
    }

    /// Mute or unmute a specific endpoint.
    pub fn set_muted(&self, id: &DeviceId, muted: bool) -> Result<()> {
        unsafe { self.endpoint_volume(id)?.SetMute(muted, std::ptr::null()) }.context("set mute")
    }

    /// Open a live peak-level meter for an endpoint; input needs the `dev` feature ([`Meter`]).
    pub fn meter_for(&self, id: &DeviceId, flow: Flow) -> Result<Meter> {
        let device = self.device_by_id(id)?;
        match flow {
            Flow::Output => Ok(Meter::Render(
                unsafe { device.Activate(CLSCTX_ALL, None) }
                    .context("activate IAudioMeterInformation")?,
            )),
            #[cfg(feature = "dev")]
            Flow::Input => Ok(Meter::Capture(CaptureMeter::new(&device)?)),
            #[cfg(not(feature = "dev"))]
            Flow::Input => anyhow::bail!("input metering is only built with the dev feature"),
        }
    }

    /// Post `msg` to `hwnd` on any volume/mute change of `id`, until the [`VolumeWatch`] drops.
    pub fn watch_volume(
        &self,
        id: &DeviceId,
        hwnd: isize,
        msg: u32,
        pending: Arc<AtomicBool>,
    ) -> Result<VolumeWatch> {
        let endpoint = self.endpoint_volume(id)?;
        let callback: IAudioEndpointVolumeCallback = VolCallback { hwnd, msg, pending }.into();
        unsafe { endpoint.RegisterControlChangeNotify(&callback) }
            .context("RegisterControlChangeNotify")?;
        Ok(VolumeWatch { endpoint, callback })
    }

    /// Read the friendly name + form factor of an already-resolved endpoint.
    fn describe(&self, device: &IMMDevice) -> Result<Device> {
        // Stored as a CLSID property, so it reads back as a `{GUID}` string — which is the
        // form [`super::battery`] compares against. See [`super::CONTAINER_ID_FMTID`].
        const CONTAINER_ID: windows::Win32::Foundation::PROPERTYKEY =
            windows::Win32::Foundation::PROPERTYKEY {
                fmtid: windows::core::GUID::from_u128(super::CONTAINER_ID_FMTID),
                pid: super::CONTAINER_ID_PID,
            };

        unsafe {
            let id = DeviceId(take_pwstr(device.GetId().context("GetId")?)?);
            let store = device
                .OpenPropertyStore(STGM_READ)
                .context("OpenPropertyStore")?;
            Ok(Device {
                id,
                friendly_name: prop_string(&store, &PKEY_Device_FriendlyName)
                    .unwrap_or_else(|| UNNAMED.to_string()),
                form_factor: read_form_factor(&store),
                container_id: prop_string(&store, &CONTAINER_ID),
            })
        }
    }
}

/// Read a string property, freeing the COM allocation; `None` for absent, unreadable or empty.
unsafe fn prop_string(
    store: &windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore,
    key: &windows::Win32::Foundation::PROPERTYKEY,
) -> Option<String> {
    let value = store.GetValue(key).ok()?;
    let allocated = PropVariantToStringAlloc(&value).ok()?;
    let text = allocated.to_string().ok();
    CoTaskMemFree(Some(allocated.0 as *const _));
    text.filter(|text| !text.is_empty())
}

/// Read `PKEY_AudioEndpoint_FormFactor` as a [`FormFactor`]; anything unexpected is `Unknown`.
fn read_form_factor(store: &windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore) -> FormFactor {
    unsafe {
        let Ok(pv) = store.GetValue(&PKEY_AudioEndpoint_FormFactor) else {
            return FormFactor::Unknown;
        };
        match PropVariantToUInt32(&pv) {
            // Values from the Win32 `EndpointFormFactor` enum (stable ABI).
            Ok(1) => FormFactor::Speakers,
            Ok(3) => FormFactor::Headphones,
            Ok(4) => FormFactor::Microphone,
            Ok(5) => FormFactor::Headset,
            Ok(8) => FormFactor::Spdif,
            Ok(9) => FormFactor::DigitalDisplay,
            _ => FormFactor::Unknown,
        }
    }
}

/// Take ownership of a COM-allocated wide string: decode to `String`, then free with
/// `CoTaskMemFree` (required for `IMMDevice::GetId` and `PropVariantToStringAlloc`).
unsafe fn take_pwstr(p: PWSTR) -> Result<String> {
    if p.is_null() {
        return Ok(String::new());
    }
    let s = p.to_string().context("utf16 decode")?;
    CoTaskMemFree(Some(p.0 as *const _));
    Ok(s)
}
