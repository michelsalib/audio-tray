//! The paired Bluetooth devices, and connecting the audio ones.
//!
//! Windows lists a device as an *association endpoint*, one per protocol (Classic and LE): the same
//! container makes them one device. Keyboards and mice connect by themselves when used; only audio
//! devices take a connect or a disconnect, through their audio driver (`KSPROPSETID_BtAudio`), as
//! Windows' own sound settings do.

use anyhow::{bail, Context, Result};
use windows::core::{Interface, GUID, HSTRING, PWSTR};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind, DeviceWatcher};
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    eAll, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, IPart, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED,
};
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_ONESHOT_DISCONNECT, KSPROPERTY_ONESHOT_RECONNECT, KSPROPSETID_BtAudio};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};

use crate::hub::BatteryKind;

/// Every paired device, Classic and LE. The last clause is what keeps Windows from searching the air for
/// others (30 seconds, and hard on a headset playing); it lets through ones it merely remembers, so
/// [`devices`] checks each is paired.
const PAIRED: &str = r#"(System.Devices.Aep.ProtocolId:="{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}" OR System.Devices.Aep.ProtocolId:="{bb7bb05e-5972-42b5-94fc-76eaa7084d49}") AND (System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True OR System.Devices.Aep.Bluetooth.IssueInquiry:=System.StructuredQueryType.Boolean#False)"#;
const IS_PAIRED: &str = "System.Devices.Aep.IsPaired";
const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const CONTAINER: &str = "System.Devices.Aep.ContainerId";
const CATEGORY: &str = "System.Devices.Aep.Category";

/// A paired device.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    /// Its device container (`{GUID}`, upper case), as a battery's ([`crate::hub::Battery::id`]).
    pub container: String,
    pub name: String,
    pub kind: BatteryKind,
    pub connected: bool,
    /// It has a sound endpoint here: it can be connected and let go of.
    pub audio: bool,
}

fn properties() -> windows_collections::IIterable<HSTRING> {
    [CONNECTED, CONTAINER, CATEGORY, IS_PAIRED].iter().map(|p| HSTRING::from(*p)).collect::<Vec<_>>().into()
}

/// The paired devices, connected first, then by name. Best effort: empty on any failure.
pub(super) fn devices() -> Vec<Device> {
    let read = || -> windows::core::Result<Vec<Device>> {
        let audio = audio_endpoints().map(|e| e.into_iter().map(|(c, _)| c).collect::<Vec<_>>()).unwrap_or_default();
        let list = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&HSTRING::from(PAIRED), &properties(), DeviceInformationKind::AssociationEndpoint)?.get()?;
        let mut found = Vec::new();
        for info in list {
            let props = info.Properties()?;
            let value = |name: &str| props.Lookup(&HSTRING::from(name)).ok().and_then(|v| v.cast::<IPropertyValue>().ok());
            if value(IS_PAIRED).and_then(|v| v.GetBoolean().ok()) != Some(true) {
                continue;
            }
            let Some(container) = value(CONTAINER).and_then(|v| v.GetGuid().ok()) else { continue };
            let container = format!("{{{container:?}}}").to_uppercase();
            let categories = value(CATEGORY).and_then(|v| {
                let mut list = windows::core::Array::<HSTRING>::new();
                v.GetStringArray(&mut list).ok()?;
                Some(list.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" "))
            });
            found.push(Device {
                audio: audio.contains(&container),
                container,
                name: info.Name()?.to_string(),
                kind: BatteryKind::from_category(&categories.unwrap_or_default()),
                connected: value(CONNECTED).and_then(|v| v.GetBoolean().ok()).unwrap_or(false),
            });
        }
        Ok(found)
    };
    read().map(merge).unwrap_or_else(|e| {
        eprintln!("network: the Bluetooth devices could not be listed ({e})");
        Vec::new()
    })
}

/// One entry per device, whatever protocols it is paired over.
fn merge(found: Vec<Device>) -> Vec<Device> {
    let mut list: Vec<Device> = Vec::new();
    for d in found {
        match list.iter_mut().find(|k| k.container == d.container) {
            Some(known) => {
                known.connected |= d.connected;
                if known.kind == BatteryKind::Other {
                    known.kind = d.kind;
                }
                if known.name.is_empty() {
                    known.name = d.name;
                }
            }
            None => list.push(d),
        }
    }
    list.retain(|d| !d.name.is_empty());
    list.sort_by_key(|d| (!d.connected, d.name.to_lowercase()));
    list
}

/// Tells of devices connecting, leaving, paired and unpaired, until dropped.
pub(super) struct Watch(DeviceWatcher);

impl Watch {
    pub(super) fn start() -> windows::core::Result<Self> {
        let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(&HSTRING::from(PAIRED), &properties(), DeviceInformationKind::AssociationEndpoint)?;
        watcher.Added(&TypedEventHandler::new(|_, _| {
            super::changed();
            Ok(())
        }))?;
        watcher.Updated(&TypedEventHandler::new(|_, _| {
            super::changed();
            Ok(())
        }))?;
        watcher.Removed(&TypedEventHandler::new(|_, _| {
            super::changed();
            Ok(())
        }))?;
        watcher.Start()?;
        Ok(Watch(watcher))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}

fn enumerator() -> windows::core::Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

/// The sound endpoints there are (a Bluetooth one away is "unplugged"), each with its container.
fn audio_endpoints() -> windows::core::Result<Vec<(String, IMMDevice)>> {
    const CONTAINER_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(crate::audio::CONTAINER_ID_FMTID), pid: crate::audio::CONTAINER_ID_PID };
    let mut found = Vec::new();
    unsafe {
        let list = enumerator()?.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
        for i in 0..list.GetCount()? {
            let device = list.Item(i)?;
            let container = device.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(&CONTAINER_ID)).and_then(|v| PropVariantToStringAlloc(&v)).map(take);
            if let Ok(container) = container {
                found.push((container.to_uppercase(), device));
            }
        }
    }
    Ok(found)
}

/// A string COM allocated, freed.
fn take(text: PWSTR) -> String {
    unsafe {
        let owned = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const _));
        owned
    }
}

/// Have the audio device `container` connect, or let go. It has an endpoint per use (music, calls):
/// each is asked, and one that takes it is enough.
pub(super) fn connect_audio(container: &str, on: bool) -> Result<()> {
    let endpoints: Vec<IMMDevice> = audio_endpoints()?.into_iter().filter(|(c, _)| c == container).map(|(_, d)| d).collect();
    if endpoints.is_empty() {
        bail!("it has no sound endpoint");
    }
    let mut last = Ok(());
    let mut taken = false;
    for endpoint in &endpoints {
        match ask(endpoint, on) {
            Ok(()) => taken = true,
            Err(e) => last = Err(e),
        }
    }
    if taken { Ok(()) } else { last }
}

/// The Bluetooth audio driver behind `endpoint`, asked to connect or disconnect.
fn ask(endpoint: &IMMDevice, on: bool) -> Result<()> {
    /// `KSPROPERTY_TYPE_GET`: how the driver takes both.
    const GET: u32 = 1;
    unsafe {
        let topology: IDeviceTopology = endpoint.Activate(CLSCTX_ALL, None).context("its topology")?;
        let part: IPart = topology.GetConnector(0)?.GetConnectedTo().context("its connector")?.cast()?;
        let id = part.GetTopologyObject()?.GetDeviceId()?;
        let filter = enumerator()?.GetDevice(id);
        CoTaskMemFree(Some(id.0 as *const _));
        let control: IKsControl = filter?.Activate(CLSCTX_ALL, None).context("its driver")?;
        let what = if on { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
        let property = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: what.0 as u32, Flags: GET } } };
        let mut returned = 0u32;
        control.KsProperty(&property, std::mem::size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut returned).context("KsProperty")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_paired_twice_is_one_and_connected_ones_lead() {
        let d = |c: &str, name: &str, kind, connected| Device { container: c.into(), name: name.into(), kind, connected, audio: false };
        let list = merge(vec![
            d("{A}", "Away", BatteryKind::Phone, false),
            d("{B}", "Buds", BatteryKind::Other, false),
            d("{B}", "Buds", BatteryKind::Headset, true),
            d("{C}", "", BatteryKind::Other, true),
        ]);
        let names: Vec<&str> = list.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Buds", "Away"], "nameless ones are left out");
        assert!(list[0].connected && list[0].kind == BatteryKind::Headset);
    }
}
