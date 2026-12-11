#[cfg(target_os = "windows")]
use crate::platform::SelectionBounds;
use crate::platform::{AccessibilityStatus, ApplyOutcome, PlatformBridge, SelectionContext};

/// Windows `PlatformBridge` implementation using direct Win32 / COM FFI.
///
/// Design highlights:
/// - **Zero extra Cargo dependencies**: uses raw `extern "system"` FFI to `user32`, `kernel32`,
///   and `ole32`.
/// - **Non-activating overlay**: exposes [`configure_overlay_window`] and [`configure_overlay_hwnd`]
///   applying `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` so the HUD never steals focus
///   from the user's active editor.
/// - **Transient silent paste**: tags clipboard writes with
///   `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, and
///   `CanUploadClipboardContentToCloud = 0` so Windows Clipboard History (Win+V), Cloud Sync, and
///   third-party clipboard managers ignore Itzam's temporary paste, then restores the original
///   clipboard after ~150 ms.
/// - **Privacy invariant**: user text and clipboard contents are never logged or written to disk.
pub struct WindowsBridge;

impl WindowsBridge {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsBridge {
    fn default() -> Self {
        Self::new()
    }
}

/// Normalize a Windows process image path (e.g. `C:\Program Files\Google\Chrome\Application\chrome.exe`)
/// into `(app_id, app_name)` such as `("chrome.exe", "Chrome")`.
pub(crate) fn normalize_process_image(image_path: &str) -> Option<(String, String)> {
    let trimmed = image_path.trim().trim_end_matches('\0');
    if trimmed.is_empty() {
        return None;
    }
    let file_name = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if file_name.is_empty() {
        return None;
    }

    let app_id = file_name.to_ascii_lowercase();
    let stem = file_name
        .strip_suffix(".exe")
        .or_else(|| file_name.strip_suffix(".EXE"))
        .unwrap_or(file_name);

    let mut chars = stem.chars();
    let app_name = match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => file_name.to_string(),
    };

    Some((app_id, app_name))
}

/// Heuristic editable-field classification from a focused Win32 control class name,
/// caret presence, and Win32 Edit `ES_READONLY` style bit.
pub(crate) fn classify_editable_control(
    class_name: &str,
    has_caret: bool,
    is_read_only_style: bool,
) -> bool {
    if is_read_only_style {
        return false;
    }
    if has_caret {
        return true;
    }

    let lower = class_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }

    // Standard Win32, RichEdit, Scintilla, Chromium/Electron, Firefox, and XAML/WinUI hosts
    let editable_exact = [
        "edit",
        "scintilla",
        "chrome_renderwidgethosthwnd",
        "chrome_widgetwin_1",
        "mozillawindowclass",
        "windows.ui.core.corewindow",
        "windows.ui.input.inputsite.windowclass",
        "applicationframeinputsinkwindow",
        "_wwg", // Microsoft Word document canvas
        "netuihwnd",
        "rctrl_renwnd32",
    ];
    if editable_exact.contains(&lower.as_str()) {
        return true;
    }

    lower.starts_with("richedit")
        || lower.contains("textedit")
        || lower.contains("editcontrol")
        || lower.contains("textbox")
}

/// Encode a Rust UTF-8 string into a NUL-terminated UTF-16 buffer for Win32 APIs.
pub(crate) fn encode_utf16_nul(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Decode a NUL-terminated UTF-16 slice (bounded to buffer length) into a Rust `String`.
pub(crate) fn decode_utf16_nul(buf: &[u16]) -> String {
    let len = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

#[cfg(target_os = "windows")]
mod win32 {
    use super::{
        classify_editable_control, decode_utf16_nul, encode_utf16_nul, normalize_process_image,
    };
    use crate::platform::{ApplyOutcome, SelectionBounds, SelectionContext};
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::ptr::{copy_nonoverlapping, null_mut};
    use std::thread;
    use std::time::{Duration, Instant};

    pub type HWND = *mut c_void;
    pub type HANDLE = *mut c_void;
    pub type HGLOBAL = *mut c_void;
    pub type BOOL = i32;
    pub type HRESULT = i32;

    // Window styles & positioning constants
    pub const GWL_STYLE: i32 = -16;
    pub const GWL_EXSTYLE: i32 = -20;
    pub const WS_EX_TOPMOST: isize = 0x0000_0008;
    pub const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    pub const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    pub const ES_READONLY: isize = 0x0800;

    pub const HWND_TOPMOST: HWND = (-1isize) as HWND;
    pub const SWP_NOSIZE: u32 = 0x0001;
    pub const SWP_NOMOVE: u32 = 0x0002;
    pub const SWP_NOACTIVATE: u32 = 0x0010;
    pub const SWP_FRAMECHANGED: u32 = 0x0020;

    // Clipboard & GlobalAlloc constants
    pub const CF_UNICODETEXT: u32 = 13;
    pub const GMEM_MOVEABLE: u32 = 0x0002;

    // Process query constants
    pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    // SendInput constants
    pub const INPUT_KEYBOARD: u32 = 1;
    pub const KEYEVENTF_KEYUP: u32 = 0x0002;
    pub const VK_CONTROL: u16 = 0x11;
    pub const VK_SHIFT: u16 = 0x10;
    pub const VK_MENU: u16 = 0x12; // Alt
    pub const VK_C: u16 = 0x43;
    pub const VK_V: u16 = 0x56;

    // COM / UI Automation constants
    pub const COINIT_APARTMENTTHREADED: u32 = 0x2;
    pub const CLSCTX_INPROC_SERVER: u32 = 0x1;
    pub const RPC_E_CHANGED_MODE: HRESULT = 0x8001_0106u32 as i32;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct GUID {
        pub data1: u32,
        pub data2: u16,
        pub data3: u16,
        pub data4: [u8; 8],
    }

    /// CLSID_CUIAutomation: `{ff48dba4-60ef-4201-aa87-54103eef594e}`
    pub const CLSID_CUI_AUTOMATION: GUID = GUID {
        data1: 0xff48_dba4,
        data2: 0x60ef,
        data3: 0x4201,
        data4: [0xaa, 0x87, 0x54, 0x10, 0x3e, 0xef, 0x59, 0x4e],
    };

    /// IID_IUIAutomation: `{30cbe57d-d9d0-452a-ab13-7ac5ac4825ee}`
    pub const IID_IUI_AUTOMATION: GUID = GUID {
        data1: 0x30cb_e57d,
        data2: 0xd9d0,
        data3: 0x452a,
        data4: [0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee],
    };

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct POINT {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct RECT {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct GUITHREADINFO {
        pub cb_size: u32,
        pub flags: u32,
        pub hwnd_active: HWND,
        pub hwnd_focus: HWND,
        pub hwnd_capture: HWND,
        pub hwnd_menu_owner: HWND,
        pub hwnd_move_size: HWND,
        pub hwnd_caret: HWND,
        pub rc_caret: RECT,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct MOUSEINPUT {
        pub dx: i32,
        pub dy: i32,
        pub mouse_data: u32,
        pub dw_flags: u32,
        pub time: u32,
        pub dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct KEYBDINPUT {
        pub w_vk: u16,
        pub w_scan: u16,
        pub dw_flags: u32,
        pub time: u32,
        pub dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct HARDWAREINPUT {
        pub u_msg: u32,
        pub w_param_l: u16,
        pub w_param_h: u16,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub union InputUnion {
        pub mi: MOUSEINPUT,
        pub ki: KEYBDINPUT,
        pub hi: HARDWAREINPUT,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct INPUT {
        pub r#type: u32,
        pub u: InputUnion,
    }

    #[allow(dead_code)]
    #[repr(C)]
    struct IUnknownVtbl {
        query_interface:
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> HWND;
        fn GetWindowTextLengthW(hwnd: HWND) -> i32;
        fn GetWindowTextW(hwnd: HWND, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn GetWindowThreadProcessId(hwnd: HWND, lpdw_process_id: *mut u32) -> u32;
        fn GetClassNameW(hwnd: HWND, lp_class_name: *mut u16, n_max_count: i32) -> i32;
        fn GetGUIThreadInfo(id_thread: u32, pgui: *mut GUITHREADINFO) -> BOOL;
        fn ClientToScreen(hwnd: HWND, lp_point: *mut POINT) -> BOOL;
        fn GetWindowRect(hwnd: HWND, lp_rect: *mut RECT) -> BOOL;

        #[cfg(target_pointer_width = "64")]
        fn GetWindowLongPtrW(hwnd: HWND, n_index: i32) -> isize;
        #[cfg(target_pointer_width = "64")]
        fn SetWindowLongPtrW(hwnd: HWND, n_index: i32, dw_new_long: isize) -> isize;

        #[cfg(target_pointer_width = "32")]
        fn GetWindowLongW(hwnd: HWND, n_index: i32) -> isize;
        #[cfg(target_pointer_width = "32")]
        fn SetWindowLongW(hwnd: HWND, n_index: i32, dw_new_long: isize) -> isize;

        fn SetWindowPos(
            hwnd: HWND,
            hwnd_insert_after: HWND,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> BOOL;

        fn OpenClipboard(hwnd_new_owner: HWND) -> BOOL;
        fn CloseClipboard() -> BOOL;
        fn EmptyClipboard() -> BOOL;
        fn GetClipboardData(u_format: u32) -> HANDLE;
        fn SetClipboardData(u_format: u32, h_mem: HANDLE) -> HANDLE;
        fn IsClipboardFormatAvailable(format: u32) -> BOOL;
        fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        fn GetClipboardSequenceNumber() -> u32;

        fn SendInput(c_inputs: u32, p_inputs: *const INPUT, cb_size: i32) -> u32;
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> HGLOBAL;
        fn GlobalLock(h_mem: HGLOBAL) -> *mut c_void;
        fn GlobalUnlock(h_mem: HGLOBAL) -> BOOL;
        fn GlobalFree(h_mem: HGLOBAL) -> HGLOBAL;
        fn GlobalSize(h_mem: HGLOBAL) -> usize;

        fn OpenProcess(
            dw_desired_access: u32,
            b_inherit_handle: BOOL,
            dw_process_id: u32,
        ) -> HANDLE;
        fn QueryFullProcessImageNameW(
            h_process: HANDLE,
            dw_flags: u32,
            lp_exe_name: *mut u16,
            lpdw_size: *mut u32,
        ) -> BOOL;
        fn CloseHandle(h_object: HANDLE) -> BOOL;
        fn GetLastError() -> u32;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(pv_reserved: *mut c_void, dw_co_init: u32) -> HRESULT;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const GUID,
            p_unk_outer: *mut c_void,
            dw_cls_context: u32,
            riid: *const GUID,
            ppv: *mut *mut c_void,
        ) -> HRESULT;
    }

    #[inline]
    unsafe fn get_window_long_ptr(hwnd: HWND, index: i32) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            GetWindowLongPtrW(hwnd, index)
        }
        #[cfg(target_pointer_width = "32")]
        {
            GetWindowLongW(hwnd, index)
        }
    }

    #[inline]
    unsafe fn set_window_long_ptr(hwnd: HWND, index: i32, new_long: isize) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            SetWindowLongPtrW(hwnd, index, new_long)
        }
        #[cfg(target_pointer_width = "32")]
        {
            SetWindowLongW(hwnd, index, new_long)
        }
    }

    /// RAII guard for COM initialization on the current thread.
    struct ComGuard {
        should_uninit: bool,
    }

    impl ComGuard {
        fn init() -> Result<Self, HRESULT> {
            unsafe {
                let hr = CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED);
                if hr >= 0 {
                    Ok(Self {
                        should_uninit: true,
                    })
                } else if hr == RPC_E_CHANGED_MODE {
                    // Thread was already initialized in MTA mode; valid to use COM without uninitializing.
                    Ok(Self {
                        should_uninit: false,
                    })
                } else {
                    Err(hr)
                }
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe { CoUninitialize() };
            }
        }
    }

    /// Probe whether the Windows UI Automation COM service (`CUIAutomation`) is available.
    pub fn probe_ui_automation_available() -> bool {
        let Ok(_com) = ComGuard::init() else {
            return false;
        };
        unsafe {
            let mut uia: *mut c_void = null_mut();
            let hr = CoCreateInstance(
                &CLSID_CUI_AUTOMATION,
                null_mut(),
                CLSCTX_INPROC_SERVER,
                &IID_IUI_AUTOMATION,
                &mut uia,
            );
            if hr >= 0 && !uia.is_null() {
                let vtbl = *(uia as *const *const IUnknownVtbl);
                if !vtbl.is_null() {
                    ((*vtbl).release)(uia);
                }
                true
            } else {
                false
            }
        }
    }

    /// RAII guard for the Win32 clipboard lock (with retry for transient contention).
    struct ClipboardGuard;

    impl ClipboardGuard {
        fn open() -> Result<Self, String> {
            for _ in 0..10 {
                if unsafe { OpenClipboard(null_mut()) } != 0 {
                    return Ok(Self);
                }
                thread::sleep(Duration::from_millis(10));
            }
            let err = unsafe { GetLastError() };
            Err(format!("OpenClipboard failed (Win32 error {err})"))
        }
    }

    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    /// Allocate a movable global memory block containing `bytes`.
    unsafe fn alloc_global_bytes(bytes: &[u8]) -> Result<HGLOBAL, String> {
        let h_mem = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if h_mem.is_null() {
            return Err(format!("GlobalAlloc failed (Win32 error {})", GetLastError()));
        }
        let ptr = GlobalLock(h_mem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(h_mem);
            return Err(format!("GlobalLock failed (Win32 error {})", GetLastError()));
        }
        copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        GlobalUnlock(h_mem);
        Ok(h_mem)
    }

    /// Register a custom clipboard format by UTF-16 name and attach a 4-byte DWORD value.
    unsafe fn set_dword_clipboard_format(format_name: &str, value: u32) {
        let wide_name = encode_utf16_nul(format_name);
        let fmt = RegisterClipboardFormatW(wide_name.as_ptr());
        if fmt == 0 {
            return;
        }
        let bytes = value.to_ne_bytes();
        if let Ok(h_mem) = alloc_global_bytes(&bytes) {
            if SetClipboardData(fmt, h_mem).is_null() {
                GlobalFree(h_mem);
            }
        }
    }

    /// Read plain UTF-16 text from the Windows clipboard, if available.
    pub fn read_clipboard_text() -> Result<Option<String>, String> {
        let _guard = ClipboardGuard::open()?;
        unsafe {
            if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 {
                return Ok(None);
            }
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return Ok(None);
            }
            let byte_size = GlobalSize(handle);
            if byte_size < 2 {
                return Ok(None);
            }
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                return Err(format!("GlobalLock failed (Win32 error {})", GetLastError()));
            }
            let max_units = byte_size / size_of::<u16>();
            let slice = std::slice::from_raw_parts(ptr, max_units);
            let text = decode_utf16_nul(slice);
            GlobalUnlock(handle);
            Ok(Some(text))
        }
    }

    /// Write plain UTF-16 text to the Windows clipboard.
    /// When `transient` is true, attaches the Windows Clipboard History / Cloud Sync /
    /// monitor-exclusion formats so clipboard managers do not record the transient payload.
    pub fn write_clipboard_text(text: &str, transient: bool) -> Result<(), String> {
        let _guard = ClipboardGuard::open()?;
        unsafe {
            if EmptyClipboard() == 0 {
                return Err(format!(
                    "EmptyClipboard failed (Win32 error {})",
                    GetLastError()
                ));
            }
            let wide = encode_utf16_nul(text);
            let byte_len = wide.len() * size_of::<u16>();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, byte_len);
            let h_mem = alloc_global_bytes(bytes)?;
            if SetClipboardData(CF_UNICODETEXT, h_mem).is_null() {
                GlobalFree(h_mem);
                return Err(format!(
                    "SetClipboardData(CF_UNICODETEXT) failed (Win32 error {})",
                    GetLastError()
                ));
            }

            if transient {
                // Standard Windows 10/11 & third-party clipboard manager exclusion markers
                set_dword_clipboard_format("ExcludeClipboardContentFromMonitorProcessing", 0);
                set_dword_clipboard_format("CanIncludeInClipboardHistory", 0);
                set_dword_clipboard_format("CanUploadClipboardContentToCloud", 0);
            }
            Ok(())
        }
    }

    /// Clear the Windows clipboard without leaving transient data behind.
    fn clear_clipboard() -> Result<(), String> {
        let _guard = ClipboardGuard::open()?;
        unsafe {
            if EmptyClipboard() == 0 {
                return Err(format!(
                    "EmptyClipboard failed (Win32 error {})",
                    GetLastError()
                ));
            }
        }
        Ok(())
    }

    fn key_input(vk: u16, key_up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            u: InputUnion {
                ki: KEYBDINPUT {
                    w_vk: vk,
                    w_scan: 0,
                    dw_flags: if key_up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dw_extra_info: 0,
                },
            },
        }
    }

    /// Synthesize `Ctrl+<vk>` cleanly via `SendInput`, releasing any currently held Shift/Alt
    /// modifiers first if the user triggered via a global hotkey such as `Ctrl+Shift+G`.
    fn send_ctrl_chord(vk: u16) -> Result<(), String> {
        unsafe {
            let mut inputs: Vec<INPUT> = Vec::with_capacity(8);

            // Release Shift / Alt if still physically held from a global shortcut
            if (GetAsyncKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 {
                inputs.push(key_input(VK_SHIFT, true));
            }
            if (GetAsyncKeyState(VK_MENU as i32) as u16 & 0x8000) != 0 {
                inputs.push(key_input(VK_MENU, true));
            }

            inputs.push(key_input(VK_CONTROL, false));
            inputs.push(key_input(vk, false));
            inputs.push(key_input(vk, true));
            inputs.push(key_input(VK_CONTROL, true));

            let sent = SendInput(
                inputs.len() as u32,
                inputs.as_ptr(),
                size_of::<INPUT>() as i32,
            );
            if sent != inputs.len() as u32 {
                return Err(format!(
                    "SendInput sent {sent}/{} events (Win32 error {})",
                    inputs.len(),
                    GetLastError()
                ));
            }
        }
        Ok(())
    }

    fn get_window_title(hwnd: HWND) -> Option<String> {
        if hwnd.is_null() {
            return None;
        }
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return None;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if copied <= 0 {
                return None;
            }
            let title = decode_utf16_nul(&buf[..copied as usize]);
            if title.trim().is_empty() {
                None
            } else {
                Some(title)
            }
        }
    }

    fn get_window_class_name(hwnd: HWND) -> String {
        if hwnd.is_null() {
            return String::new();
        }
        unsafe {
            let mut buf = [0u16; 256];
            let copied = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if copied <= 0 {
                return String::new();
            }
            decode_utf16_nul(&buf[..copied as usize])
        }
    }

    fn get_process_identity(pid: u32) -> (Option<String>, Option<String>) {
        if pid == 0 {
            return (None, None);
        }
        unsafe {
            let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if proc_handle.is_null() {
                return (None, None);
            }
            let mut buf = vec![0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(proc_handle, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(proc_handle);
            if ok == 0 || size == 0 {
                return (None, None);
            }
            let path = decode_utf16_nul(&buf[..size as usize]);
            match normalize_process_image(&path) {
                Some((id, name)) => (Some(id), Some(name)),
                None => (None, None),
            }
        }
    }

    struct ForegroundInfo {
        app_id: Option<String>,
        app_name: Option<String>,
        window_title: Option<String>,
        is_editable: bool,
        bounds: Option<SelectionBounds>,
    }

    fn inspect_foreground_window() -> Option<ForegroundInfo> {
        unsafe {
            let fg_hwnd = GetForegroundWindow();
            if fg_hwnd.is_null() {
                return None;
            }

            let mut pid: u32 = 0;
            let thread_id = GetWindowThreadProcessId(fg_hwnd, &mut pid);
            let window_title = get_window_title(fg_hwnd);
            let (app_id, app_name) = get_process_identity(pid);

            let mut gui: GUITHREADINFO = zeroed();
            gui.cb_size = size_of::<GUITHREADINFO>() as u32;
            let has_gui = thread_id != 0 && GetGUIThreadInfo(thread_id, &mut gui) != 0;

            let focus_hwnd = if has_gui && !gui.hwnd_focus.is_null() {
                gui.hwnd_focus
            } else {
                fg_hwnd
            };

            let class_name = get_window_class_name(focus_hwnd);
            let has_caret = has_gui && !gui.hwnd_caret.is_null();

            // Check ES_READONLY on standard Edit / RichEdit controls
            let lower_class = class_name.to_ascii_lowercase();
            let is_edit_control = lower_class == "edit" || lower_class.starts_with("richedit");
            let is_read_only = is_edit_control
                && (get_window_long_ptr(focus_hwnd, GWL_STYLE) & ES_READONLY) != 0;

            let is_editable = classify_editable_control(&class_name, has_caret, is_read_only);

            // Resolve selection/caret screen coordinates
            let bounds = if has_caret {
                let mut top_left = POINT {
                    x: gui.rc_caret.left,
                    y: gui.rc_caret.top,
                };
                if ClientToScreen(gui.hwnd_caret, &mut top_left) != 0 {
                    let width = (gui.rc_caret.right - gui.rc_caret.left).max(1) as f64;
                    let height = (gui.rc_caret.bottom - gui.rc_caret.top).max(16) as f64;
                    Some(SelectionBounds {
                        x: top_left.x as f64,
                        y: top_left.y as f64,
                        width,
                        height,
                    })
                } else {
                    None
                }
            } else {
                let mut rect = RECT::default();
                if GetWindowRect(focus_hwnd, &mut rect) != 0
                    && rect.right > rect.left
                    && rect.bottom > rect.top
                {
                    Some(SelectionBounds {
                        x: rect.left as f64,
                        y: rect.top as f64,
                        width: (rect.right - rect.left) as f64,
                        height: (rect.bottom - rect.top) as f64,
                    })
                } else {
                    None
                }
            };

            Some(ForegroundInfo {
                app_id,
                app_name,
                window_title,
                is_editable,
                bounds,
            })
        }
    }

    /// Capture selected text and window metadata from the foreground Windows application.
    ///
    /// Uses foreground Win32 inspection (window title, executable name, caret/control bounds,
    /// editable heuristics) combined with a non-destructive clipboard probe (`Ctrl+C` +
    /// sequence-number wait + transient clipboard restore) so it works uniformly across
    /// Win32, Electron, Chromium, WebView2, and UWP apps.
    pub fn capture_selection() -> Result<Option<SelectionContext>, String> {
        let Some(fg) = inspect_foreground_window() else {
            return Ok(None);
        };

        // Snapshot current clipboard so we can restore it without polluting clipboard history
        let previous_clip = read_clipboard_text().ok().flatten();
        let seq_before = unsafe { GetClipboardSequenceNumber() };

        send_ctrl_chord(VK_C)?;

        // Poll clipboard sequence number up to 120 ms for target app to publish selection
        let deadline = Instant::now() + Duration::from_millis(120);
        let mut changed = false;
        while Instant::now() < deadline {
            if unsafe { GetClipboardSequenceNumber() } != seq_before {
                changed = true;
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }

        if !changed {
            return Ok(None);
        }

        let captured = read_clipboard_text().ok().flatten();

        // Restore original clipboard immediately with transient flags
        match previous_clip {
            Some(prev) => {
                if let Err(err) = write_clipboard_text(&prev, true) {
                    log::debug!("Windows clipboard restore after capture failed: {err}");
                }
            }
            None => {
                let _ = clear_clipboard();
            }
        }

        let Some(text) = captured.filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };

        Ok(Some(SelectionContext {
            text,
            is_editable: fg.is_editable,
            bounds: fg.bounds,
            app_id: fg.app_id,
            app_name: fg.app_name,
            window_title: fg.window_title,
        }))
    }

    /// Replace selected text via transient silent `Ctrl+V`, or copy cleanly in read-only views.
    pub fn apply_text(text: &str, is_editable: bool) -> Result<ApplyOutcome, String> {
        if !is_editable {
            write_clipboard_text(text, false)?;
            return Ok(ApplyOutcome::CopiedReadOnly);
        }

        let previous_clip = read_clipboard_text().ok().flatten();
        write_clipboard_text(text, true)?;
        let seq_after_write = unsafe { GetClipboardSequenceNumber() };

        if let Err(err) = send_ctrl_chord(VK_V) {
            log::warn!("Windows silent paste failed, leaving text in clipboard: {err}");
            // Leave the replacement text in clipboard so the user can manually Ctrl+V
            let _ = write_clipboard_text(text, false);
            return Ok(ApplyOutcome::CopiedReadOnly);
        }

        // Wait ~150 ms so target application finishes reading CF_UNICODETEXT before restoring
        thread::sleep(Duration::from_millis(150));

        // Only restore if no other application modified the clipboard in the interim
        if unsafe { GetClipboardSequenceNumber() } == seq_after_write {
            match previous_clip {
                Some(prev) => {
                    if let Err(err) = write_clipboard_text(&prev, true) {
                        log::debug!("Windows clipboard restore after paste failed: {err}");
                    }
                }
                None => {
                    let _ = clear_clipboard();
                }
            }
        }

        Ok(ApplyOutcome::ReplacedSilentPaste)
    }

    /// Apply `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` to a raw Win32 `HWND`
    /// so the overlay HUD floats above apps without stealing focus or appearing in Alt+Tab.
    pub fn configure_overlay_hwnd(hwnd: HWND) -> Result<(), String> {
        if hwnd.is_null() {
            return Err("Invalid null HWND for overlay window".into());
        }
        unsafe {
            let current_ex = get_window_long_ptr(hwnd, GWL_EXSTYLE);
            let desired_ex = current_ex | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            let _ = set_window_long_ptr(hwnd, GWL_EXSTYLE, desired_ex);

            let ok = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            if ok == 0 {
                return Err(format!(
                    "SetWindowPos(HWND_TOPMOST) failed (Win32 error {})",
                    GetLastError()
                ));
            }
        }
        Ok(())
    }
}

/// Configure a Tauri overlay window on Windows with `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`
/// so showing the pill or menu never steals focus from the active editor.
#[cfg(target_os = "windows")]
pub fn configure_overlay_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    let _ = window.set_always_on_top(true);
    let _ = window.set_skip_taskbar(true);
    let hwnd = window
        .hwnd()
        .map_err(|e| format!("Failed to obtain overlay HWND: {e}"))?;
    #[allow(clippy::unnecessary_cast)]
    win32::configure_overlay_hwnd(hwnd.0 as *mut std::ffi::c_void)
}

/// Apply non-activating overlay styles directly to a raw `HWND` pointer.
#[cfg(target_os = "windows")]
pub fn configure_overlay_hwnd(hwnd: *mut std::ffi::c_void) -> Result<(), String> {
    win32::configure_overlay_hwnd(hwnd)
}

/// Position the pre-warmed overlay window near the bottom-right corner of the active selection,
/// falling back to centering when selection bounds are unavailable.
#[cfg(target_os = "windows")]
pub fn position_overlay_near_selection(
    window: &tauri::WebviewWindow,
    bounds: Option<&SelectionBounds>,
) -> Result<(), String> {
    if let Some(b) = bounds {
        let target_x = (b.x + b.width + 8.0).round() as i32;
        let target_y = (b.y + b.height + 6.0).round() as i32;
        window
            .set_position(tauri::PhysicalPosition::new(target_x, target_y))
            .map_err(|e| format!("Failed to position Windows overlay: {e}"))?;
    } else {
        window
            .center()
            .map_err(|e| format!("Failed to center Windows overlay: {e}"))?;
    }
    Ok(())
}

impl PlatformBridge for WindowsBridge {
    fn check_accessibility(&self) -> AccessibilityStatus {
        #[cfg(target_os = "windows")]
        let uia_ready = win32::probe_ui_automation_available();
        #[cfg(not(target_os = "windows"))]
        let uia_ready = true;

        AccessibilityStatus {
            granted: uia_ready,
            platform: "windows".into(),
            instructions: if uia_ready {
                "Windows UI Automation is active. No extra accessibility permissions are required."
                    .into()
            } else {
                "Windows UI Automation COM initialization failed; global shortcut and clipboard paste remain available."
                    .into()
            },
        }
    }

    fn capture_selection(&self) -> Result<Option<SelectionContext>, String> {
        #[cfg(target_os = "windows")]
        {
            win32::capture_selection()
        }
        #[cfg(not(target_os = "windows"))]
        {
            Ok(None)
        }
    }

    fn apply_text(&self, text: &str, is_editable: bool) -> Result<ApplyOutcome, String> {
        #[cfg(target_os = "windows")]
        {
            win32::apply_text(text, is_editable)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = text;
            if !is_editable {
                return Ok(ApplyOutcome::CopiedReadOnly);
            }
            Ok(ApplyOutcome::ReplacedSilentPaste)
        }
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            win32::write_clipboard_text(text, false)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = text;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_windows_process_paths() {
        assert_eq!(
            normalize_process_image(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
            Some(("chrome.exe".into(), "Chrome".into()))
        );
        assert_eq!(
            normalize_process_image(r"C:\Users\dev\AppData\Local\slack\Slack.EXE"),
            Some(("slack.exe".into(), "Slack".into()))
        );
        assert_eq!(normalize_process_image("   "), None);
    }

    #[test]
    fn classifies_editable_win32_controls() {
        assert!(classify_editable_control("Edit", false, false));
        assert!(classify_editable_control("RichEditD2DPT", false, false));
        assert!(classify_editable_control("Chrome_WidgetWin_1", false, false));
        assert!(classify_editable_control("CustomWidget", true, false));
        assert!(!classify_editable_control("Edit", true, true));
        assert!(!classify_editable_control("Static", false, false));
    }

    #[test]
    fn utf16_roundtrip_handles_unicode_and_embedded_nul() {
        let sample = "Hola, pingüino ☕ — café!";
        let encoded = encode_utf16_nul(sample);
        assert_eq!(encoded.last(), Some(&0));
        assert_eq!(decode_utf16_nul(&encoded), sample);

        let with_trailing = [b'H' as u16, b'i' as u16, 0, b'X' as u16];
        assert_eq!(decode_utf16_nul(&with_trailing), "Hi");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn win32_input_struct_matches_abi_size() {
        #[cfg(target_pointer_width = "64")]
        assert_eq!(std::mem::size_of::<win32::INPUT>(), 40);
        #[cfg(target_pointer_width = "32")]
        assert_eq!(std::mem::size_of::<win32::INPUT>(), 28);
    }
}
