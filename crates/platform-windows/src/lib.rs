//! Windows platform layer: GDI screen capture, keyboard and mouse injection,
//! window focus handling, display enumeration and global hotkey registration.
//!
//! On other operating systems every operation returns
//! `PlatformError::Unsupported`; the crate still compiles so the rest of the
//! workspace can be built and tested on Linux.

use thiserror::Error;
use villadion_core::Frame;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PlatformError {
    #[error("this operation is only available on Windows")]
    Unsupported,
    #[error("platform call failed: {0}")]
    Failed(String),
}

pub type PlatformResult<T> = std::result::Result<T, PlatformError>;

/// A physical monitor in virtual-screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorInfo {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use input_manager::{InputBackend, InputError, InputResult};
    use villadion_core::Frame;

    use crate::{MonitorInfo, PlatformError, PlatformResult};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
        EnumDisplayMonitors, GetDC, GetDIBits, ReleaseDC, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, SRCCOPY,
    };
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        keybd_event, mouse_event, RegisterHotKey, UnregisterHotKey, KEYEVENTF_KEYUP,
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW,
        IsWindowVisible, PeekMessageW, SetCursorPos, SetForegroundWindow, MSG, PM_REMOVE,
        SM_CXSCREEN, SM_CYSCREEN, WM_HOTKEY,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Size of the primary screen in physical pixels.
    pub fn primary_screen_size() -> PlatformResult<(u32, u32)> {
        let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let height = unsafe { GetSystemMetrics(SM_CYSCREEN) };
        if width <= 0 || height <= 0 {
            return Err(PlatformError::Failed(
                "primary screen size is not available".into(),
            ));
        }
        Ok((width as u32, height as u32))
    }

    /// Capture the primary screen with GDI BitBlt and convert BGRA to RGB.
    pub fn capture_primary(id: u64) -> PlatformResult<Frame> {
        let (width, height) = primary_screen_size()?;
        let w = width as i32;
        let h = height as i32;
        unsafe {
            let hwnd = ptr::null_mut();
            let screen_dc = GetDC(hwnd);
            if screen_dc.is_null() {
                return Err(PlatformError::Failed("GetDC returned null".into()));
            }
            let memory_dc = CreateCompatibleDC(screen_dc);
            if memory_dc.is_null() {
                ReleaseDC(hwnd, screen_dc);
                return Err(PlatformError::Failed(
                    "CreateCompatibleDC returned null".into(),
                ));
            }
            let bitmap = CreateCompatibleBitmap(screen_dc, w, h);
            if bitmap.is_null() {
                DeleteDC(memory_dc);
                ReleaseDC(hwnd, screen_dc);
                return Err(PlatformError::Failed(
                    "CreateCompatibleBitmap returned null".into(),
                ));
            }
            let previous = SelectObject(memory_dc, bitmap);
            let copied = BitBlt(memory_dc, 0, 0, w, h, screen_dc, 0, 0, SRCCOPY);
            let result = if copied == 0 {
                Err(PlatformError::Failed("BitBlt failed".into()))
            } else {
                let mut info: BITMAPINFO = std::mem::zeroed();
                info.bmiHeader = BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    // Negative height requests a top-down bitmap.
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                };
                let pixel_count = (width as usize) * (height as usize);
                let mut bgra = vec![0u8; pixel_count * 4];
                let lines = GetDIBits(
                    memory_dc,
                    bitmap,
                    0,
                    height,
                    bgra.as_mut_ptr() as *mut c_void,
                    &mut info,
                    DIB_RGB_COLORS,
                );
                if lines == 0 {
                    Err(PlatformError::Failed("GetDIBits failed".into()))
                } else {
                    let mut rgb = Vec::with_capacity(pixel_count * 3);
                    for pixel in bgra.chunks_exact(4) {
                        rgb.push(pixel[2]);
                        rgb.push(pixel[1]);
                        rgb.push(pixel[0]);
                    }
                    Frame::new(id, std::time::Instant::now(), width, height, rgb)
                        .map_err(|err| PlatformError::Failed(err.to_string()))
                }
            };
            SelectObject(memory_dc, previous);
            DeleteObject(bitmap);
            DeleteDC(memory_dc);
            ReleaseDC(hwnd, screen_dc);
            result
        }
    }

    unsafe extern "system" fn monitor_callback(
        _monitor: *mut c_void,
        _hdc: HDC,
        rect: *mut RECT,
        data: LPARAM,
    ) -> i32 {
        if rect.is_null() || data == 0 {
            return 1;
        }
        let list = &mut *(data as *mut Vec<(i32, i32, i32, i32)>);
        let r = *rect;
        list.push((r.left, r.top, r.right, r.bottom));
        1
    }

    /// Enumerate monitors through EnumDisplayMonitors.
    pub fn enumerate_monitors() -> PlatformResult<Vec<MonitorInfo>> {
        let mut rects: Vec<(i32, i32, i32, i32)> = Vec::new();
        let ok = unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(monitor_callback),
                &mut rects as *mut Vec<(i32, i32, i32, i32)> as LPARAM,
            )
        };
        if ok == 0 || rects.is_empty() {
            return Err(PlatformError::Failed("no display monitor was found".into()));
        }
        let (primary_w, primary_h) = primary_screen_size().unwrap_or((0, 0));
        let monitors = rects
            .into_iter()
            .map(|(left, top, right, bottom)| {
                let width = (right - left).max(0) as u32;
                let height = (bottom - top).max(0) as u32;
                MonitorInfo {
                    x: left,
                    y: top,
                    width,
                    height,
                    primary: left == 0 && top == 0 && width == primary_w && height == primary_h,
                }
            })
            .collect();
        Ok(monitors)
    }

    /// System DPI (96 = 100 % scaling).
    pub fn system_dpi() -> PlatformResult<u32> {
        let dpi = unsafe { GetDpiForSystem() };
        if dpi == 0 {
            Err(PlatformError::Failed("GetDpiForSystem failed".into()))
        } else {
            Ok(dpi)
        }
    }

    fn window_title(hwnd: HWND) -> String {
        unsafe {
            let length = GetWindowTextLengthW(hwnd);
            if length <= 0 {
                return String::new();
            }
            let mut buffer = vec![0u16; length as usize + 1];
            let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
            String::from_utf16_lossy(&buffer[..copied.max(0) as usize])
        }
    }

    /// Title of the foreground window.
    pub fn foreground_window_title() -> PlatformResult<String> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return Err(PlatformError::Failed("no foreground window".into()));
        }
        Ok(window_title(hwnd))
    }

    struct SearchState {
        needle: String,
        found: HWND,
    }

    unsafe extern "system" fn enum_window_callback(hwnd: HWND, data: LPARAM) -> i32 {
        if data == 0 {
            return 1;
        }
        let state = &mut *(data as *mut SearchState);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let title = window_title(hwnd);
        if title.to_lowercase().contains(&state.needle) {
            state.found = hwnd;
            return 0;
        }
        1
    }

    /// Bring a window whose title contains `title` to the foreground.
    pub fn focus_window(title: &str) -> PlatformResult<bool> {
        let needle = title.trim().to_lowercase();
        if needle.is_empty() {
            return Ok(false);
        }
        let mut state = SearchState {
            needle,
            found: ptr::null_mut(),
        };
        unsafe {
            EnumWindows(
                Some(enum_window_callback),
                &mut state as *mut SearchState as LPARAM,
            );
            if state.found.is_null() {
                return Ok(false);
            }
            Ok(SetForegroundWindow(state.found) != 0)
        }
    }

    /// Map a VILLADION key name to a Windows virtual-key code.
    pub fn virtual_key(key: &str) -> Option<u8> {
        let name = key.trim().to_ascii_lowercase();
        let simple = match name.as_str() {
            "backspace" => 0x08,
            "tab" => 0x09,
            "enter" | "return" => 0x0D,
            "shift" => 0x10,
            "ctrl" | "control" => 0x11,
            "alt" => 0x12,
            "pause" => 0x13,
            "capslock" => 0x14,
            "esc" | "escape" => 0x1B,
            "space" => 0x20,
            "pageup" => 0x21,
            "pagedown" => 0x22,
            "end" => 0x23,
            "home" => 0x24,
            "left" => 0x25,
            "up" => 0x26,
            "right" => 0x27,
            "down" => 0x28,
            "insert" => 0x2D,
            "delete" | "del" => 0x2E,
            "scroll_lock" | "scrolllock" => 0x91,
            "num_lock" | "numlock" => 0x90,
            ";" => 0xBA,
            "=" | "+" => 0xBB,
            "," => 0xBC,
            "-" => 0xBD,
            "." => 0xBE,
            "/" => 0xBF,
            "`" => 0xC0,
            "[" => 0xDB,
            "\\" => 0xDC,
            "]" => 0xDD,
            "'" => 0xDE,
            _ => 0,
        };
        if simple != 0 {
            return Some(simple);
        }
        if name.len() == 1 {
            let ch = name.as_bytes()[0];
            if ch.is_ascii_lowercase() {
                return Some(ch.to_ascii_uppercase());
            }
            if ch.is_ascii_digit() {
                return Some(ch);
            }
        }
        if let Some(number) = name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
            if (1..=12).contains(&number) {
                return Some(0x70 + number - 1);
            }
        }
        None
    }

    fn key_down_raw(vk: u8) {
        unsafe { keybd_event(vk, 0, 0, 0) };
    }

    fn key_up_raw(vk: u8) {
        unsafe { keybd_event(vk, 0, KEYEVENTF_KEYUP, 0) };
    }

    fn mouse_flag_pair(button: &str) -> InputResult<(u32, u32)> {
        match button.trim().to_ascii_lowercase().as_str() {
            "left" => Ok((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)),
            "right" => Ok((MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)),
            "middle" => Ok((MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP)),
            other => Err(InputError::Rejected(format!(
                "unknown mouse button '{other}'"
            ))),
        }
    }

    fn mouse_down_raw(flags: u32) {
        unsafe { mouse_event(flags, 0, 0, 0, 0) };
    }

    /// Real Windows keyboard and mouse backend built on `keybd_event`/`mouse_event`.
    #[derive(Debug, Default)]
    pub struct WindowsInputBackend;

    impl InputBackend for WindowsInputBackend {
        fn key_down(&self, key: &str) -> InputResult<()> {
            let vk = virtual_key(key)
                .ok_or_else(|| InputError::Rejected(format!("unknown key '{key}'")))?;
            key_down_raw(vk);
            Ok(())
        }
        fn key_up(&self, key: &str) -> InputResult<()> {
            let vk = virtual_key(key)
                .ok_or_else(|| InputError::Rejected(format!("unknown key '{key}'")))?;
            key_up_raw(vk);
            Ok(())
        }
        fn key_tap(&self, key: &str) -> InputResult<()> {
            let vk = virtual_key(key)
                .ok_or_else(|| InputError::Rejected(format!("unknown key '{key}'")))?;
            key_down_raw(vk);
            std::thread::sleep(std::time::Duration::from_millis(25));
            key_up_raw(vk);
            Ok(())
        }
        fn mouse_down(&self, button: &str) -> InputResult<()> {
            let (down, _) = mouse_flag_pair(button)?;
            mouse_down_raw(down);
            Ok(())
        }
        fn mouse_up(&self, button: &str) -> InputResult<()> {
            let (_, up) = mouse_flag_pair(button)?;
            mouse_down_raw(up);
            Ok(())
        }
        fn mouse_click(&self, button: &str, clicks: u32) -> InputResult<()> {
            let (down, up) = mouse_flag_pair(button)?;
            for _ in 0..clicks.max(1) {
                mouse_down_raw(down);
                std::thread::sleep(std::time::Duration::from_millis(20));
                mouse_down_raw(up);
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            Ok(())
        }
        fn mouse_move(&self, x: i32, y: i32) -> InputResult<()> {
            if unsafe { SetCursorPos(x, y) } == 0 {
                Err(InputError::Backend("SetCursorPos failed".into()))
            } else {
                Ok(())
            }
        }
        fn name(&self) -> &str {
            "windows"
        }
    }

    /// Virtual-key code for a global hotkey name, or 0 when unsupported.
    pub fn hotkey_vk(name: &str) -> u32 {
        match name {
            "pause" => 0x13,
            "scroll_lock" => 0x91,
            other => virtual_key(other).map(u32::from).unwrap_or(0),
        }
    }

    /// Register a global hotkey (no modifiers, no auto-repeat). Returns the id.
    pub fn register_hotkey(id: i32, vk: u32) -> PlatformResult<()> {
        // MOD_NOREPEAT = 0x4000: holding the key does not fire repeated events.
        let ok = unsafe { RegisterHotKey(ptr::null_mut(), id, 0x4000, vk) };
        if ok == 0 {
            Err(PlatformError::Failed(format!(
                "RegisterHotKey failed for id {id} (the key may be reserved by another application)"
            )))
        } else {
            Ok(())
        }
    }

    pub fn unregister_hotkey(id: i32) {
        unsafe {
            UnregisterHotKey(ptr::null_mut(), id);
        }
    }

    /// Poll the thread message queue for WM_HOTKEY. Returns the hotkey id.
    pub fn poll_hotkey() -> Option<i32> {
        unsafe {
            let mut message: MSG = std::mem::zeroed();
            let mut found = None;
            while PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_HOTKEY {
                    found = Some(message.wParam as i32);
                }
            }
            found
        }
    }

    // Keep imports used only in some code paths alive on all Windows builds.
    #[allow(dead_code)]
    fn _type_checks(_: Option<LRESULT>, _: Option<WPARAM>) {}

    #[allow(dead_code)]
    fn wide_name(name: &str) -> Vec<u16> {
        wide(name)
    }
}

#[cfg(windows)]
pub use windows_impl::{
    capture_primary, enumerate_monitors, focus_window, foreground_window_title, hotkey_vk,
    poll_hotkey, primary_screen_size, register_hotkey, system_dpi, unregister_hotkey, virtual_key,
    WindowsInputBackend,
};

#[cfg(not(windows))]
mod fallback {
    use input_manager::{InputBackend, InputError, InputResult};
    use villadion_core::Frame;

    use crate::{MonitorInfo, PlatformError, PlatformResult};

    pub fn primary_screen_size() -> PlatformResult<(u32, u32)> {
        Err(PlatformError::Unsupported)
    }
    pub fn capture_primary(_id: u64) -> PlatformResult<Frame> {
        Err(PlatformError::Unsupported)
    }
    pub fn enumerate_monitors() -> PlatformResult<Vec<MonitorInfo>> {
        Err(PlatformError::Unsupported)
    }
    pub fn system_dpi() -> PlatformResult<u32> {
        Err(PlatformError::Unsupported)
    }
    pub fn foreground_window_title() -> PlatformResult<String> {
        Err(PlatformError::Unsupported)
    }
    pub fn focus_window(_title: &str) -> PlatformResult<bool> {
        Err(PlatformError::Unsupported)
    }
    pub fn virtual_key(_key: &str) -> Option<u8> {
        None
    }
    pub fn hotkey_vk(_name: &str) -> u32 {
        0
    }
    pub fn register_hotkey(_id: i32, _vk: u32) -> PlatformResult<()> {
        Err(PlatformError::Unsupported)
    }
    pub fn unregister_hotkey(_id: i32) {}
    pub fn poll_hotkey() -> Option<i32> {
        None
    }

    /// Input backend placeholder on non-Windows systems: every call fails.
    #[derive(Debug, Default)]
    pub struct WindowsInputBackend;

    impl InputBackend for WindowsInputBackend {
        fn key_down(&self, _key: &str) -> InputResult<()> {
            Err(InputError::Unavailable(
                "keyboard injection requires Windows".into(),
            ))
        }
        fn key_up(&self, _key: &str) -> InputResult<()> {
            Err(InputError::Unavailable(
                "keyboard injection requires Windows".into(),
            ))
        }
        fn key_tap(&self, _key: &str) -> InputResult<()> {
            Err(InputError::Unavailable(
                "keyboard injection requires Windows".into(),
            ))
        }
        fn mouse_down(&self, _button: &str) -> InputResult<()> {
            Err(InputError::Unavailable(
                "mouse injection requires Windows".into(),
            ))
        }
        fn mouse_up(&self, _button: &str) -> InputResult<()> {
            Err(InputError::Unavailable(
                "mouse injection requires Windows".into(),
            ))
        }
        fn mouse_click(&self, _button: &str, _clicks: u32) -> InputResult<()> {
            Err(InputError::Unavailable(
                "mouse injection requires Windows".into(),
            ))
        }
        fn mouse_move(&self, _x: i32, _y: i32) -> InputResult<()> {
            Err(InputError::Unavailable(
                "mouse movement requires Windows".into(),
            ))
        }
        fn name(&self) -> &str {
            "windows-unavailable"
        }
    }
}

#[cfg(not(windows))]
pub use fallback::{
    capture_primary, enumerate_monitors, focus_window, foreground_window_title, hotkey_vk,
    poll_hotkey, primary_screen_size, register_hotkey, system_dpi, unregister_hotkey, virtual_key,
    WindowsInputBackend,
};

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use hotkey_manager::{HotkeyAction, HotkeyError, HotkeyListener, HotkeyRegistry};

/// Screen capture source for the primary monitor.
pub struct WindowsScreenSource {
    next_id: AtomicU64,
}

impl WindowsScreenSource {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
        }
    }
}

impl Default for WindowsScreenSource {
    fn default() -> Self {
        Self::new()
    }
}

impl villadion_core::frame::FrameSource for WindowsScreenSource {
    fn capture(&self) -> villadion_core::Result<Frame> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        capture_primary(id).map_err(|err| villadion_core::CoreError::FrameSource(err.to_string()))
    }

    fn name(&self) -> &str {
        "windows-screen"
    }

    fn resolution(&self) -> Option<(u32, u32)> {
        primary_screen_size().ok()
    }
}

/// Global hotkey listener on Windows using RegisterHotKey in a dedicated
/// message-loop thread. On other platforms `start` returns `Unsupported`.
pub struct WindowsHotkeyListener {
    stop: Arc<AtomicBool>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Default for WindowsHotkeyListener {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsHotkeyListener {
    pub fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            thread: std::sync::Mutex::new(None),
        }
    }
}

impl HotkeyListener for WindowsHotkeyListener {
    fn start(
        &self,
        registry: HotkeyRegistry,
        callback: Arc<dyn Fn(HotkeyAction) + Send + Sync>,
    ) -> Result<(), HotkeyError> {
        if self.thread.lock().map(|t| t.is_some()).unwrap_or(false) {
            return Err(HotkeyError::Listener(
                "hotkey listener is already running".into(),
            ));
        }
        // Register every binding before the thread starts so errors surface here.
        let mut registered: Vec<(i32, HotkeyAction)> = Vec::new();
        for (index, binding) in registry.bindings().iter().enumerate() {
            let vk = hotkey_vk(&binding.hotkey);
            if vk == 0 {
                for (id, _) in &registered {
                    unregister_hotkey(*id);
                }
                return Err(HotkeyError::InvalidKey(binding.hotkey.clone()));
            }
            let id = 100 + index as i32;
            if let Err(err) = register_hotkey(id, vk) {
                for (registered_id, _) in &registered {
                    unregister_hotkey(*registered_id);
                }
                return Err(HotkeyError::Listener(err.to_string()));
            }
            registered.push((id, binding.action));
        }
        if registered.is_empty() {
            return Err(HotkeyError::Listener(
                "no hotkey bindings are configured".into(),
            ));
        }
        self.stop.store(false, Ordering::Relaxed);
        let stop = self.stop.clone();
        let handle = std::thread::Builder::new()
            .name("villadion-hotkeys".into())
            .spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    if let Some(id) = poll_hotkey() {
                        if let Some((_, action)) = registered
                            .iter()
                            .find(|(registered_id, _)| *registered_id == id)
                        {
                            callback(*action);
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
                for (id, _) in &registered {
                    unregister_hotkey(*id);
                }
            })
            .map_err(|err| HotkeyError::Listener(err.to_string()))?;
        *self.thread.lock().unwrap_or_else(|p| p.into_inner()) = Some(handle);
        Ok(())
    }

    fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let handle = self.thread.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }

    fn backend_name(&self) -> &str {
        if cfg!(windows) {
            "windows-register-hotkey"
        } else {
            "windows-unavailable"
        }
    }
}

impl Drop for WindowsHotkeyListener {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Capture one frame from the primary screen.
pub fn capture_screen() -> PlatformResult<Frame> {
    let id = Instant::now().elapsed().as_nanos() as u64;
    capture_primary(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_mapping_is_stable_on_all_platforms() {
        #[cfg(windows)]
        {
            assert_eq!(virtual_key("1"), Some(0x31));
            assert_eq!(virtual_key("E"), Some(0x45));
            assert_eq!(virtual_key("space"), Some(0x20));
            assert_eq!(virtual_key("f8"), Some(0x77));
            assert_eq!(virtual_key("not_a_key"), None);
        }
        #[cfg(not(windows))]
        {
            assert_eq!(virtual_key("1"), None);
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_reports_unsupported() {
        assert_eq!(capture_primary(1).unwrap_err(), PlatformError::Unsupported);
        assert_eq!(
            enumerate_monitors().unwrap_err(),
            PlatformError::Unsupported
        );
        assert_eq!(
            focus_window("Roblox").unwrap_err(),
            PlatformError::Unsupported
        );
        let backend = WindowsInputBackend;
        assert!(input_manager::InputBackend::key_tap(&backend, "1").is_err());
        assert!(register_hotkey(1, 0x77).is_err());
    }
}
