//! Small shared Win32 helpers: wide strings, registry DWORDs, icon size, window enumeration,
//! popup creation and per-monitor scale.

use windows::core::PCWSTR;

/// Dev: every message waiting on this thread handled (the dev tools' windows live without the
/// tray's loop).
#[cfg(feature = "dev")]
pub(crate) fn pump_messages() {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
    let mut msg = MSG::default();
    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Dev: this thread's messages handled for `length`, looked for every 10 ms.
#[cfg(feature = "dev")]
pub(crate) fn pump_for(length: std::time::Duration) {
    let until = std::time::Instant::now() + length;
    while std::time::Instant::now() < until {
        pump_messages();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The names of the subkeys of `root\path` (none when it cannot be opened).
pub(crate) fn subkeys(root: windows::Win32::System::Registry::HKEY, path: &str) -> Vec<String> {
    use windows::core::PWSTR;
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, KEY_READ};
    let path = wide(path);
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(root, PCWSTR(path.as_ptr()), None, KEY_READ, &mut key) }.is_err() {
        return Vec::new();
    }
    let mut names = Vec::new();
    for index in 0u32.. {
        // The registry caps a key's name at 255 characters.
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        if unsafe { RegEnumKeyExW(key, index, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) }.is_err() {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    let _ = unsafe { RegCloseKey(key) };
    names
}

/// Open Windows' Quick Settings, as Win+A does (there is no other documented way in).
pub(crate) fn open_quick_settings() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_A, VK_LWIN};
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
    };
    unsafe { SendInput(&[key(VK_LWIN, false), key(VK_A, false), key(VK_A, true), key(VK_LWIN, true)], std::mem::size_of::<INPUT>() as i32) };
}

/// A fixed, NUL-padded UTF-16 field as text, up to its first NUL.
pub(crate) fn from_wide(field: &[u16]) -> String {
    let len = field.iter().position(|&c| c == 0).unwrap_or(field.len());
    String::from_utf16_lossy(&field[..len])
}

/// A Rust string as a NUL-terminated UTF-16 buffer. Bind it to a local before taking a
/// `PCWSTR`: a pointer into a temporary dangles.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The device node of PnP instance id `instance_id` (UTF-16, no terminator), when it is there.
pub(crate) fn devnode(instance_id: &[u16]) -> Option<u32> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{CM_Locate_DevNodeW, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS};
    let id: Vec<u16> = instance_id.iter().copied().chain(std::iter::once(0)).collect();
    let mut node = 0u32;
    (unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } == CR_SUCCESS).then_some(node)
}

/// A device node's property: its type and raw bytes, `None` when it has none (or `devinst` is no
/// node).
pub(crate) fn devnode_prop(
    devinst: u32,
    key: &windows::Win32::Foundation::DEVPROPKEY,
) -> Option<(windows::Win32::Devices::Properties::DEVPROPTYPE, Vec<u8>)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::{CM_Get_DevNode_PropertyW, CR_SUCCESS};
    use windows::Win32::Devices::Properties::DEVPROPTYPE;
    let mut ptype = DEVPROPTYPE(0);
    let mut size = 0u32;
    // Sized first: CR_BUFFER_SMALL, with the size.
    let _ = unsafe { CM_Get_DevNode_PropertyW(devinst, key, &mut ptype, None, &mut size, 0) };
    if size == 0 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let ret = unsafe { CM_Get_DevNode_PropertyW(devinst, key, &mut ptype, Some(buf.as_mut_ptr()), &mut size, 0) };
    (ret == CR_SUCCESS).then(|| {
        buf.truncate(size as usize);
        (ptype, buf)
    })
}

/// A byte property ([`devnode_prop`]).
pub(crate) fn devnode_byte(devinst: u32, key: &windows::Win32::Foundation::DEVPROPKEY) -> Option<u8> {
    match devnode_prop(devinst, key)? {
        (windows::Win32::Devices::Properties::DEVPROP_TYPE_BYTE, bytes) => bytes.first().copied(),
        _ => None,
    }
}

/// A boolean property ([`devnode_prop`]).
pub(crate) fn devnode_bool(devinst: u32, key: &windows::Win32::Foundation::DEVPROPKEY) -> Option<bool> {
    match devnode_prop(devinst, key)? {
        // DEVPROP_BOOLEAN: 0 is false, 0xFF true.
        (windows::Win32::Devices::Properties::DEVPROP_TYPE_BOOLEAN, bytes) => bytes.first().map(|&b| b != 0),
        _ => None,
    }
}

/// A GUID property ([`devnode_prop`]).
pub(crate) fn devnode_guid(devinst: u32, key: &windows::Win32::Foundation::DEVPROPKEY) -> Option<windows::core::GUID> {
    match devnode_prop(devinst, key)? {
        (windows::Win32::Devices::Properties::DEVPROP_TYPE_GUID, bytes) if bytes.len() >= 16 => {
            Some(windows::core::GUID::from_u128(u128::from_be_bytes(guid_bytes(&bytes))))
        }
        _ => None,
    }
}

/// A GUID's in-memory layout (little-endian fields) as the big-endian `u128` `GUID::from_u128` takes.
pub(crate) fn guid_bytes(raw: &[u8]) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0..4].copy_from_slice(&[raw[3], raw[2], raw[1], raw[0]]);
    b[4..6].copy_from_slice(&[raw[5], raw[4]]);
    b[6..8].copy_from_slice(&[raw[7], raw[6]]);
    b[8..16].copy_from_slice(&raw[8..16]);
    b
}

/// A string property, or a string list's first entry (a container's category is a list), trimmed;
/// `None` when empty ([`devnode_prop`]).
pub(crate) fn devnode_string(devinst: u32, key: &windows::Win32::Foundation::DEVPROPKEY) -> Option<String> {
    use windows::Win32::Devices::Properties::{DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST};
    let (ptype, bytes) = devnode_prop(devinst, key)?;
    if ptype != DEVPROP_TYPE_STRING && ptype != DEVPROP_TYPE_STRING_LIST {
        return None;
    }
    let wide: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let first = wide.split(|&c| c == 0).next()?;
    let s = String::from_utf16_lossy(first).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// A `REG_DWORD` under `HKEY_CURRENT_USER`, or `None` if it is absent or another type.
pub(crate) fn hkcu_dword(subkey: PCWSTR, name: PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };
    (status.0 == 0).then_some(value)
}

/// The DPI-scaled small-icon size for tray-sized glyphs (24 px at 144 DPI).
pub(crate) fn small_icon_size() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

    let px = unsafe { GetSystemMetrics(SM_CXSMICON) };
    if px <= 0 {
        16
    } else {
        px as u32
    }
}

/// Calls `visit` for every top-level window, in any process, until it returns `false`.
///
/// `EnumWindows` rather than `FindWindow`, which does not find our hidden windows across processes.
pub(crate) fn enum_windows(mut visit: impl FnMut(windows::Win32::Foundation::HWND) -> bool) {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
    use windows_core::BOOL;

    type Visit<'a> = &'a mut dyn FnMut(HWND) -> bool;
    unsafe extern "system" fn thunk(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let visit = unsafe { &mut *(lparam.0 as *mut Visit) };
        // A panic must not unwind into user32; treat it as "stop".
        BOOL::from(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| visit(hwnd))).unwrap_or(false))
    }
    let mut visit: Visit = &mut visit;
    let _ = unsafe { EnumWindows(Some(thunk), LPARAM(&mut visit as *mut Visit as isize)) };
}

/// A window's class name, empty for a dead handle.
pub(crate) fn class_name(hwnd: windows::Win32::Foundation::HWND) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

/// Every top-level window with exactly this class, in any process.
pub(crate) fn windows_by_class(class: &str) -> Vec<windows::Win32::Foundation::HWND> {
    let mut found = Vec::new();
    enum_windows(|hwnd| {
        if class_name(hwnd) == class {
            found.push(hwnd);
        }
        true
    });
    found
}

/// How a flyout comes and goes, as Windows' own tray flyouts do: up from the taskbar and fading in
/// over 200 ms (decelerating), back down and out over 120 ms (accelerating).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Flyout {
    Open,
    Close,
}

/// How far a flyout travels, in DIPs.
pub(crate) const FLYOUT_SLIDE: f32 = 24.0;

impl Flyout {
    fn duration(self) -> std::time::Duration {
        std::time::Duration::from_millis(match self {
            Flyout::Open => 200,
            Flyout::Close => 120,
        })
    }

    /// At `t` (0..=1 of the way): how far from its resting place it is (1 = the whole slide
    /// below it), and its opacity.
    pub(crate) fn at(self, t: f32) -> (f32, f32) {
        let t = t.clamp(0.0, 1.0);
        match self {
            // Ease-out cubic; the fade done in the first two thirds, as the shell's.
            Flyout::Open => {
                let e = 1.0 - (1.0 - t).powi(3);
                (1.0 - e, (t * 1.5).min(1.0))
            }
            // Ease-in quad.
            Flyout::Close => {
                let e = t * t;
                (e, 1.0 - e)
            }
        }
    }

    /// Run the motion, calling `frame(offset in px, alpha 0..=255)` once per compositor frame.
    pub(crate) fn run(self, slide_px: f32, mut frame: impl FnMut(i32, u8)) {
        use windows::Win32::Graphics::Dwm::DwmFlush;
        if !animations_on() {
            // Windows' "Animation effects" off: straight to where it ends.
            let (offset, alpha) = self.at(1.0);
            frame((offset * slide_px).round() as i32, (alpha * 255.0).round() as u8);
            return;
        }
        let start = std::time::Instant::now();
        let total = self.duration().as_secs_f32();
        loop {
            let t = start.elapsed().as_secs_f32() / total;
            let (offset, alpha) = self.at(t);
            frame((offset * slide_px).round() as i32, (alpha * 255.0).round() as u8);
            if t >= 1.0 {
                break;
            }
            // Paced on the compositor; a fixed step where it will not say.
            if unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        }
    }
}

/// Whether Windows animates (Settings, Accessibility, Visual effects, Animation effects).
pub(crate) fn animations_on() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut on = windows::core::BOOL(1);
    let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    asked.is_err() || on.as_bool()
}

/// Register `class` (re-registering is a no-op) and create a `WS_POPUP` window of it. The class
/// carries the arrow cursor because a captured window gets no `WM_SETCURSOR`.
pub(crate) fn create_popup(
    class: PCWSTR,
    title: PCWSTR,
    proc: windows::Win32::UI::WindowsAndMessaging::WNDPROC,
    ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
    (x, y, width, height): (i32, i32, i32, i32),
) -> windows::core::Result<windows::Win32::Foundation::HWND> {
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, LoadCursorW, RegisterClassW, IDC_ARROW, WNDCLASSW, WS_POPUP,
    };

    let instance = unsafe { GetModuleHandleW(None) }?;
    let wc = WNDCLASSW {
        lpfnWndProc: proc,
        hInstance: instance.into(),
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default(),
        lpszClassName: class,
        ..Default::default()
    };
    unsafe { RegisterClassW(&wc) };
    unsafe { CreateWindowExW(ex_style, class, title, WS_POPUP, x, y, width, height, None, None, Some(instance.into()), None) }
}

/// The display scale (DPI / 96, at least 1) and work area of the monitor nearest `point`.
pub(crate) fn monitor_at(point: windows::Win32::Foundation::POINT) -> (f32, windows::Win32::Foundation::RECT) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};

    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    let (mut dpi_x, mut dpi_y) = (0u32, 0u32);
    let dpi = match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } {
        Ok(()) if dpi_x > 0 => dpi_x,
        _ => unsafe { GetDpiForSystem() },
    };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let work = if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() { info.rcWork } else { Default::default() };
    ((dpi as f32 / 96.0).max(1.0), work)
}

/// One display, as the desktop arranges it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Monitor {
    /// Its device name (`\\.\DISPLAY1`), which is what the config names it by. Windows numbers
    /// them afresh as screens come and go: the same screen can be another one tomorrow.
    pub name: String,
    /// The screen's own id, its model and the port it is plugged in (`DEL41A8#5&1a2b&0&UID4357`),
    /// the same each time it comes back; the device name when Windows tells none.
    pub id: String,
    /// Its rectangle and work area, in desktop pixels.
    pub rect: windows::Win32::Foundation::RECT,
    pub work: windows::Win32::Foundation::RECT,
    pub primary: bool,
}

/// Every display, left to right then top to bottom: the order Windows numbers them in its own
/// display settings is not exposed, so this is the order the user sees them laid out in.
pub(crate) fn monitors() -> Vec<Monitor> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW};
    use windows_core::BOOL;

    unsafe extern "system" fn visit(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        let found = unsafe { &mut *(found.0 as *mut Vec<Monitor>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
            let len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
            let name = String::from_utf16_lossy(&info.szDevice[..len]);
            found.push(Monitor {
                id: screen_id(&info.szDevice).unwrap_or_else(|| name.clone()),
                name,
                rect: info.monitorInfo.rcMonitor,
                work: info.monitorInfo.rcWork,
                // MONITORINFOF_PRIMARY
                primary: info.monitorInfo.dwFlags & 1 != 0,
            });
        }
        true.into()
    }

    let mut found: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(visit), LPARAM(&mut found as *mut _ as isize));
    }
    found.sort_by_key(|m| (m.rect.left, m.rect.top));
    found
}

/// The id of the screen on the display named `device` (NUL-terminated): from its interface path
/// (`\\?\DISPLAY#DEL41A8#5&1a2b&0&UID4357#{e6f07b5f-…}`), the part between `DISPLAY#` and the
/// class GUID.
fn screen_id(device: &[u16]) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
    // EDD_GET_DEVICE_INTERFACE_NAME: the interface path rather than the plain PnP id.
    const INTERFACE_NAME: u32 = 1;
    let mut screen = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    if !unsafe { EnumDisplayDevicesW(PCWSTR(device.as_ptr()), 0, &mut screen, INTERFACE_NAME) }.as_bool() {
        return None;
    }
    let len = screen.DeviceID.iter().position(|&c| c == 0).unwrap_or(screen.DeviceID.len());
    screen_id_of(&String::from_utf16_lossy(&screen.DeviceID[..len]))
}

fn screen_id_of(path: &str) -> Option<String> {
    let mut parts = path.split('#');
    parts.next()?;
    let (model, instance) = (parts.next()?, parts.next()?);
    (!model.is_empty() && !instance.is_empty()).then(|| format!("{model}#{instance}"))
}

/// Every display as `(stable id, device name)`, for the pill's remembered places.
pub(crate) fn displays() -> Vec<(String, String)> {
    monitors().into_iter().map(|m| (m.id, m.name)).collect()
}

#[cfg(test)]
mod screen_tests {
    #[test]
    fn a_screens_id_is_its_model_and_port() {
        let path = r"\\?\DISPLAY#DEL41A8#5&1a2b3c&0&UID4357#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        assert_eq!(super::screen_id_of(path).as_deref(), Some("DEL41A8#5&1a2b3c&0&UID4357"));
        assert_eq!(super::screen_id_of(""), None);
    }
}

/// A window's title, empty when it has none.
pub(crate) fn window_title(hwnd: windows::Win32::Foundation::HWND) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

/// Open `file` (a path, a URL, an exe on the App Paths list) with optional `args`, as Explorer
/// would. `false` when the shell refused it.
pub(crate) fn shell_open(file: &str, args: Option<&str>) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let (verb, file) = (wide("open"), wide(file));
    let args = args.map(wide);
    let args = args.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr()));
    let result = unsafe { ShellExecuteW(None, PCWSTR(verb.as_ptr()), PCWSTR(file.as_ptr()), args, PCWSTR::null(), SW_SHOWNORMAL) };
    // An `HINSTANCE` of 32 or less is an error code.
    result.0 as usize > 32
}

/// The clipboard's text, if it holds any.
/// `Err` when another program holds the clipboard open (clipboard managers do, briefly).
pub(crate) fn clipboard_text() -> Result<Option<String>, ()> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    unsafe {
        OpenClipboard(crate::taskbar::receiver()).map_err(|_| ())?;
        let text = GetClipboardData(CF_UNICODETEXT.0 as u32).ok().and_then(|handle| {
            let global = HGLOBAL(handle.0);
            let ptr = GlobalLock(global) as *const u16;
            if ptr.is_null() {
                return None;
            }
            // Up to the terminator, never past the block (a producer may have left none).
            let units = GlobalSize(global) / 2;
            let len = (0..units).take_while(|&i| *ptr.add(i) != 0).count();
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            let _ = GlobalUnlock(global);
            Some(text)
        });
        let _ = CloseClipboard();
        Ok(text)
    }
}

/// Put `text` on the clipboard.
pub(crate) fn set_clipboard_text(text: &str) -> bool {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    let text = wide(text);
    unsafe {
        let Ok(global) = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2) else { return false };
        let ptr = GlobalLock(global) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(Some(global));
            return false;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), ptr, text.len());
        let _ = GlobalUnlock(global);
        // An owner window: opened with none, the clipboard has no owner and setting data fails.
        if OpenClipboard(crate::taskbar::receiver()).is_err() {
            let _ = GlobalFree(Some(global));
            return false;
        }
        let _ = EmptyClipboard();
        // The clipboard owns the memory once this succeeds.
        let placed = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(global.0))).is_ok();
        if !placed {
            let _ = GlobalFree(Some(global));
        }
        let _ = CloseClipboard();
        placed
    }
}

/// Whether a wheel `delta` came from a touchpad. Windows hands a precision touchpad's scroll on as
/// wheel input from a hardware mouse (the input source cannot tell them apart), but in small
/// steps, where a wheel turns in whole notches of 120. A gesture is judged as a whole: a step of
/// a whole notch within half a second of a fine one is the touchpad's too, so a fast swipe never
/// flips direction half-way. (A free-spinning high-resolution wheel also steps finely, and counts
/// as a touchpad: the price of a guess no API answers for the taskbar's scrolls.)
pub(crate) fn touchpad_delta(delta: i32) -> bool {
    static SOURCE: std::sync::Mutex<ScrollSource> = std::sync::Mutex::new(ScrollSource { last_fine: None });
    SOURCE.lock().unwrap_or_else(|p| p.into_inner()).touchpad(delta, millis())
}

/// Milliseconds on a monotonic clock, from the first call.
fn millis() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/// [`touchpad_delta`]'s memory: when the last fine step came.
struct ScrollSource {
    last_fine: Option<u64>,
}

impl ScrollSource {
    /// A gesture's whole-notch steps this close to a fine one are the touchpad's too.
    const GESTURE_MS: u64 = 500;

    fn touchpad(&mut self, delta: i32, now: u64) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::WHEEL_DELTA;
        if delta % WHEEL_DELTA as i32 != 0 {
            self.last_fine = Some(now);
            return true;
        }
        self.last_fine.is_some_and(|last| now.saturating_sub(last) < Self::GESTURE_MS)
    }
}

/// A scroll `delta` as a volume change: up is louder. A touchpad set to scroll the "natural" way
/// (content follows the fingers, Windows' default) reports pushing two fingers up as scrolling
/// down; a volume is a slider, not content, so the fingers going up still raise it.
pub(crate) fn volume_delta(delta: i32, touchpad: bool) -> i32 {
    if touchpad && natural_scrolling() {
        -delta
    } else {
        delta
    }
}

/// Whether the touchpad scrolls the "natural" way. Read from the registry at most every few
/// seconds (a touchpad sends a hundred steps a second), so a change in Settings soon applies.
fn natural_scrolling() -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    use windows::core::w;

    const FRESH_MS: u64 = 5000;
    // The reading in the low bit, when it was taken (+1, so 0 means never) above it.
    static CACHED: AtomicU64 = AtomicU64::new(0);
    let now = millis() + 1;
    let cached = CACHED.load(Ordering::Relaxed);
    if cached != 0 && now - (cached >> 1) < FRESH_MS {
        return cached & 1 == 1;
    }
    // 0 is "down motion scrolls up"; the other choice is stored as 0xFFFFFFFF.
    let natural = hkcu_dword(w!(r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad"), w!("ScrollDirection")).unwrap_or(0) == 0;
    CACHED.store((now << 1) | u64::from(natural), Ordering::Relaxed);
    natural
}

/// The full path of process `pid`'s program, if it can be queried (not for protected processes).
pub(crate) fn process_exe(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};

    if pid == 0 {
        return None;
    }
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// The full path of the program owning a window.
pub(crate) fn window_exe(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    process_exe(pid)
}

/// The lowercase file name of the program owning a window (`msedge.exe`, …).
pub(crate) fn window_process(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    let path = window_exe(hwnd)?;
    Some(path.rsplit('\\').next().unwrap_or(&path).to_ascii_lowercase())
}

#[cfg(test)]
mod scroll_tests {
    use super::ScrollSource;

    #[test]
    fn fine_steps_are_a_touchpad_and_keep_its_gesture_together() {
        let mut source = ScrollSource { last_fine: None };
        assert!(!source.touchpad(120, 0), "a whole notch alone is a wheel");
        assert!(source.touchpad(-27, 1_000), "a fine step is a touchpad");
        assert!(source.touchpad(-120, 1_200), "a whole notch mid-gesture stays the touchpad's");
        assert!(!source.touchpad(120, 2_000), "a notch well after is a wheel again");
    }
}

#[cfg(test)]
mod flyout_tests {
    use super::Flyout;

    #[test]
    fn a_flyout_opens_from_below_into_place_and_closes_back_down() {
        assert_eq!(Flyout::Open.at(0.0), (1.0, 0.0));
        assert_eq!(Flyout::Open.at(1.0), (0.0, 1.0));
        assert_eq!(Flyout::Close.at(0.0), (0.0, 1.0));
        assert_eq!(Flyout::Close.at(1.0), (1.0, 0.0));
        // Decelerating in: most of the way there by half time, and opaque before the end.
        let (offset, alpha) = Flyout::Open.at(0.5);
        assert!(offset < 0.2 && alpha == 0.75);
    }
}
