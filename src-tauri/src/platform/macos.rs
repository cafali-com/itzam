//! Native macOS PlatformBridge implementation.
//!
//! Uses direct macOS framework FFI (`ApplicationServices`, `CoreFoundation`,
//! `CoreGraphics`, `AppKit`, `libobjc`) with zero extra Cargo dependencies:
//! - Real `AXIsProcessTrusted` / `AXIsProcessTrustedWithOptions` + System Settings opener
//! - `AXUIElement` selection text, editable detection, exact `SelectionBounds`, and `NSWorkspace` metadata
//! - Non-activating floating `NSPanel` (`NSWindowStyleMaskNonactivatingPanel`) + multi-monitor positioning
//! - Dedicated-thread `CGEventTap` selection watcher with ~80 ms debounce
//! - Direct `AXUIElementSetAttributeValue` text replacement with `org.nspasteboard.TransientType`
//!   non-destructive `Cmd+V` fallback and original clipboard restoration
//!
//! Privacy rule: zero user text, selection content, or window titles are ever logged.

#[path = "macos_clipboard.rs"]
mod macos_clipboard;
#[path = "macos_ffi.rs"]
mod macos_ffi;
#[path = "macos_panel.rs"]
mod macos_panel;
#[path = "macos_watcher.rs"]
mod macos_watcher;

use crate::platform::{
    AccessibilityStatus, ApplyOutcome, PlatformBridge, SelectionBounds, SelectionContext,
};
use macos_ffi::{
    ax_copy_attribute, ax_copy_parameterized_attribute, ax_is_attribute_settable,
    ax_value_to_cfrange, ax_value_to_cgrect, cf_string_from_str, cf_type_to_bool,
    cf_type_to_string, frontmost_application, kAXErrorSuccess, kAXTrustedCheckOptionPrompt,
    kCFAllocatorDefault, kCFBooleanTrue, kCFTypeDictionaryKeyCallBacks,
    kCFTypeDictionaryValueCallBacks, running_application_info, AXIsProcessTrusted,
    AXIsProcessTrustedWithOptions, AXUIElementCreateApplication, AXUIElementCreateSystemWide,
    AXUIElementGetPid, AXUIElementRef, AXUIElementSetAttributeValue, CFDictionaryCreate, CfRef,
};
use std::ffi::c_void;
use std::process::Command;
use std::sync::atomic::{AtomicI32, Ordering};

pub use macos_panel::{
    clamp_overlay_window_in_place, configure_overlay_panel, position_overlay_near_selection,
    position_overlay_with_size, show_overlay_nonactivating,
};
pub use macos_watcher::{start_selection_watcher, SelectionWatcherHandle, WatcherSignal};

const ACCESSIBILITY_INSTRUCTIONS: &str =
    "Grant Itzam access in System Settings -> Privacy & Security -> Accessibility to enable automatic selection popups and direct text replacement.";
const ACCESSIBILITY_PREFS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// Tracks the last external application PID that provided a selection so `apply_text`
/// can still target the right editor if the user briefly interacted with an input field
/// inside Itzam's overlay (e.g. "Rewrite" or "Describe changes").
static LAST_TARGET_PID: AtomicI32 = AtomicI32::new(0);

/// Returns `true` if macOS Accessibility permission is currently granted (no prompt shown).
pub fn is_accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Checks macOS Accessibility trust and triggers the native macOS system permission prompt
/// (`AXIsProcessTrustedWithOptions({ kAXTrustedCheckOptionPrompt: true })`) when not yet granted.
pub fn request_accessibility_prompt() -> AccessibilityStatus {
    let granted = unsafe {
        let keys: [*const c_void; 1] = [kAXTrustedCheckOptionPrompt];
        let values: [*const c_void; 1] = [kCFBooleanTrue];
        let dict_raw = CFDictionaryCreate(
            kCFAllocatorDefault,
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );
        match CfRef::from_owned(dict_raw) {
            Some(dict) => AXIsProcessTrustedWithOptions(dict.as_ptr()) != 0,
            None => AXIsProcessTrusted() != 0,
        }
    };
    AccessibilityStatus {
        granted,
        platform: "macos".into(),
        instructions: ACCESSIBILITY_INSTRUCTIONS.into(),
    }
}

/// Opens macOS System Settings directly to Privacy & Security -> Accessibility.
pub fn open_accessibility_settings() -> Result<(), String> {
    let status = Command::new("/usr/bin/open")
        .arg(ACCESSIBILITY_PREFS_URL)
        .status()
        .map_err(|e| format!("failed to launch System Settings: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "open System Settings exited with status {:?}",
            status.code()
        ))
    }
}

/// macOS `PlatformBridge` implementation plus native macOS convenience helpers for
/// Accessibility prompting, non-activating `NSPanel` overlay setup, and background
/// `CGEventTap` selection watching.
pub struct MacOsBridge;

impl MacOsBridge {
    pub fn new() -> Self {
        Self
    }

    /// Passive Accessibility trust check (never opens a system dialog).
    pub fn is_accessibility_trusted() -> bool {
        is_accessibility_trusted()
    }

    /// Trigger the native macOS Accessibility permission prompt if not yet trusted.
    pub fn request_accessibility_prompt() -> AccessibilityStatus {
        request_accessibility_prompt()
    }

    /// Open System Settings -> Privacy & Security -> Accessibility.
    pub fn open_accessibility_settings() -> Result<(), String> {
        open_accessibility_settings()
    }

    /// Configure the Tauri overlay window as a floating non-activating `NSPanel`.
    pub fn configure_overlay_panel(window: &tauri::WebviewWindow) -> Result<(), String> {
        configure_overlay_panel(window)
    }

    /// Return the current global mouse location in top-left logical coordinates.
    pub fn current_cursor_position() -> Option<(f64, f64)> {
        macos_ffi::current_mouse_location().map(|p| (p.x, p.y))
    }

    /// Position or re-position the overlay using an explicit logical `(width, height)`
    /// and saved anchor so resizing near screen edges / Dock flips above automatically.
    pub fn position_overlay_with_size(
        window: &tauri::WebviewWindow,
        bounds: Option<&SelectionBounds>,
        cursor: Option<(f64, f64)>,
        overlay_size: (f64, f64),
    ) -> Result<(), String> {
        position_overlay_with_size(window, bounds, cursor, overlay_size)
    }

    /// Clamp an already-placed overlay window inside its monitor's visible work area.
    pub fn clamp_overlay_window_in_place(
        window: &tauri::WebviewWindow,
        overlay_size: (f64, f64),
    ) -> Result<(), String> {
        clamp_overlay_window_in_place(window, overlay_size)
    }

    /// Return focus to the last external application that provided a selection
    /// so dismissing the overlay never leaves Itzam invisibly active.
    pub fn restore_previous_app_focus() {
        let our_pid = std::process::id() as i32;
        let pid = LAST_TARGET_PID.load(Ordering::Relaxed);
        if pid > 0 && pid != our_pid {
            let _ = macos_ffi::activate_application_pid(pid);
        }
    }

    /// Order the overlay panel front across Spaces/fullscreen apps without activating Itzam.
    pub fn show_overlay_nonactivating(window: &tauri::WebviewWindow) -> Result<(), String> {
        show_overlay_nonactivating(window)
    }

    /// Position the overlay window near the bottom-right corner of the selected text
    /// (falling back to cursor position when `bounds` is `None`).
    pub fn position_overlay_near_selection(
        window: &tauri::WebviewWindow,
        bounds: Option<&SelectionBounds>,
    ) -> Result<(), String> {
        position_overlay_near_selection(window, bounds)
    }

    /// Start the dedicated-thread `CGEventTap` selection watcher with debounce + outside-click dismiss.
    pub fn start_selection_watcher(
        on_signal: Box<dyn Fn(WatcherSignal) + Send + Sync + 'static>,
    ) -> Result<SelectionWatcherHandle, String> {
        start_selection_watcher(on_signal)
    }

    /// Hotkey-only capture: tries fast native AXUIElement first (normal apps untouched),
    /// and ONLY when AX returns empty falls back to non-destructive silent `Cmd+C`
    /// clipboard capture (enabling GPU terminals like Ghostty/Herdr, PDFs, Figma, etc.).
    pub fn capture_selection_with_clipboard_fallback() -> Result<Option<SelectionContext>, String> {
        if let Some(ctx) = capture_selection_native()? {
            return Ok(Some(ctx));
        }

        let our_pid = std::process::id() as i32;
        let target_pid = unsafe {
            CfRef::from_owned(AXUIElementCreateSystemWide())
                .and_then(|sw| ax_copy_attribute(sw.as_ptr(), "AXFocusedApplication").ok())
                .and_then(|app_el| {
                    let mut pid: i32 = 0;
                    let _ = AXUIElementGetPid(app_el.as_ptr(), &mut pid);
                    (pid > 0).then_some(pid)
                })
        }
        .or_else(|| frontmost_application().map(|a| a.pid));

        if target_pid == Some(our_pid) {
            return Ok(None);
        }

        let Some(text) = macos_clipboard::silent_clipboard_capture()? else {
            return Ok(None);
        };

        let pid = target_pid.unwrap_or(0);
        if pid > 0 && pid != our_pid {
            LAST_TARGET_PID.store(pid, Ordering::Relaxed);
        }

        let app_meta = if pid > 0 {
            running_application_info(pid).or_else(frontmost_application)
        } else {
            frontmost_application()
        };
        let window_title = if pid > 0 {
            unsafe { extract_focused_window_title(pid) }
        } else {
            None
        };

        let bundle_id = app_meta.as_ref().and_then(|a| a.bundle_id.clone());
        log::debug!(
            "Selection captured via silent Cmd+C hotkey fallback: pid={pid} app={:?} terminal={}",
            bundle_id.as_deref(),
            is_terminal_bundle_id(bundle_id.as_deref())
        );

        // Default to safe read-only (`Copy` primary + explicit `Paste` button in overlay)
        // so terminal prompts/shells are never accidentally overwritten.
        Ok(Some(SelectionContext {
            text,
            is_editable: false,
            bounds: None,
            app_id: bundle_id,
            app_name: app_meta.as_ref().and_then(|a| a.app_name.clone()),
            window_title,
        }))
    }

    /// Returns `true` when the live WindowServer AXFocusedApplication belongs to Itzam itself.
    pub fn is_itzam_focused_app() -> bool {
        let our_pid = std::process::id() as i32;
        unsafe {
            let Some(sys_wide) = CfRef::from_owned(AXUIElementCreateSystemWide()) else {
                return false;
            };
            ax_copy_attribute(sys_wide.as_ptr(), "AXFocusedApplication")
                .ok()
                .map(|app_el| {
                    let mut pid: i32 = 0;
                    let _ = AXUIElementGetPid(app_el.as_ptr(), &mut pid);
                    pid == our_pid
                })
                .unwrap_or(false)
        }
    }
}

impl Default for MacOsBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformBridge for MacOsBridge {
    fn check_accessibility(&self) -> AccessibilityStatus {
        AccessibilityStatus {
            granted: is_accessibility_trusted(),
            platform: "macos".into(),
            instructions: ACCESSIBILITY_INSTRUCTIONS.into(),
        }
    }

    fn capture_selection(&self) -> Result<Option<SelectionContext>, String> {
        capture_selection_native()
    }

    fn apply_text(&self, text: &str, is_editable: bool) -> Result<ApplyOutcome, String> {
        if !is_editable {
            self.copy_to_clipboard(text)?;
            return Ok(ApplyOutcome::CopiedReadOnly);
        }

        let fallback_pid = LAST_TARGET_PID.load(Ordering::Relaxed);

        if is_accessibility_trusted() {
            match try_direct_ax_replace(text, fallback_pid) {
                Ok(()) => return Ok(ApplyOutcome::ReplacedDirect),
                Err(code) => {
                    log::debug!(
                        "Direct AXSelectedText replacement unavailable (AXError={code}); falling back to transient silent paste"
                    );
                }
            }
        }

        macos_clipboard::silent_transient_paste(text, fallback_pid)?;
        Ok(ApplyOutcome::ReplacedSilentPaste)
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        if macos_clipboard::copy_plain_text(text).is_ok() {
            return Ok(());
        }
        // Fallback to pbcopy if AppKit pasteboard is unavailable (e.g., headless test env).
        use std::io::Write;
        let mut child = Command::new("/usr/bin/pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("pbcopy spawn failed: {e}"))?;
        if let Some(stdin) = child.stdin.as_mut() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|e| format!("pbcopy write failed: {e}"))?;
        }
        let _ = child.wait();
        Ok(())
    }
}

/// Core macOS Accessibility selection inspection shared by `MacOsBridge::capture_selection`
/// and the background `CGEventTap` selection watcher.
///
/// Queries the live WindowServer Accessibility tree (`AXUIElementCreateSystemWide`) first
/// instead of relying on `NSWorkspace.frontmostApplication`, because `NSWorkspace`'s cache
/// can be stale on background threads without a Cocoa RunLoop.
pub(crate) fn capture_selection_native() -> Result<Option<SelectionContext>, String> {
    if !is_accessibility_trusted() {
        log::debug!("Selection skipped: macOS Accessibility permission not granted");
        return Ok(None);
    }

    let our_pid = std::process::id() as i32;

    unsafe {
        let Some(sys_wide) = CfRef::from_owned(AXUIElementCreateSystemWide()) else {
            return Ok(None);
        };

        // Resolve live focused application PID via AX (Mach IPC, never stale on worker threads).
        let live_app_pid = ax_copy_attribute(sys_wide.as_ptr(), "AXFocusedApplication")
            .ok()
            .and_then(|app_el| {
                let mut pid: i32 = 0;
                let _ = AXUIElementGetPid(app_el.as_ptr(), &mut pid);
                (pid > 0).then_some(pid)
            });

        if live_app_pid == Some(our_pid) {
            log::debug!("Selection skipped: live AXFocusedApplication is Itzam");
            return Ok(None);
        }

        let fallback_pid = live_app_pid.or_else(|| {
            frontmost_application()
                .map(|a| a.pid)
                .filter(|&pid| pid > 0 && pid != our_pid)
        });

        let Some(focused) = find_focused_element_from_system(sys_wide.as_ptr(), fallback_pid) else {
            log::debug!("Selection skipped: no AXFocusedUIElement (live_app_pid={live_app_pid:?})");
            return Ok(None);
        };

        let mut elem_pid: i32 = 0;
        let _ = AXUIElementGetPid(focused.as_ptr(), &mut elem_pid);
        if elem_pid == our_pid {
            log::debug!("Selection skipped: AXFocusedUIElement belongs to Itzam");
            return Ok(None);
        }

        // Never read or capture from password / secure text fields.
        let subrole = ax_copy_attribute(focused.as_ptr(), "AXSubrole")
            .ok()
            .and_then(|v| cf_type_to_string(v.as_ptr()));
        if subrole.as_deref() == Some("AXSecureTextField") {
            log::debug!("Selection skipped: AXSecureTextField");
            return Ok(None);
        }

        let Some(selected_text) = extract_selected_text(focused.as_ptr()) else {
            log::debug!("Selection skipped: AXSelectedText empty (pid={elem_pid})");
            return Ok(None);
        };
        if selected_text.trim().is_empty() {
            log::debug!("Selection skipped: whitespace-only selection (pid={elem_pid})");
            return Ok(None);
        }

        let is_editable = is_element_editable(focused.as_ptr(), subrole.as_deref());
        let bounds = extract_selection_bounds(focused.as_ptr());

        let target_pid = if elem_pid > 0 {
            elem_pid
        } else {
            fallback_pid.unwrap_or(0)
        };

        if target_pid > 0 && target_pid != our_pid {
            LAST_TARGET_PID.store(target_pid, Ordering::Relaxed);
        }

        let app_meta = if target_pid > 0 {
            running_application_info(target_pid).or_else(frontmost_application)
        } else {
            frontmost_application()
        };

        let window_title = if target_pid > 0 {
            extract_focused_window_title(target_pid)
        } else {
            None
        };

        log::debug!(
            "Selection captured: pid={target_pid} app={:?} editable={is_editable} has_bounds={}",
            app_meta.as_ref().and_then(|a| a.bundle_id.as_deref()),
            bounds.is_some()
        );

        Ok(Some(SelectionContext {
            text: selected_text,
            is_editable,
            bounds,
            app_id: app_meta.as_ref().and_then(|a| a.bundle_id.clone()),
            app_name: app_meta.as_ref().and_then(|a| a.app_name.clone()),
            window_title,
        }))
    }
}

unsafe fn find_focused_element_from_system(
    sys_wide: AXUIElementRef,
    live_pid: Option<i32>,
) -> Option<CfRef> {
    if let Ok(elem) = ax_copy_attribute(sys_wide, "AXFocusedUIElement") {
        return Some(elem);
    }

    if let Some(pid) = live_pid {
        if pid > 0 {
            if let Some(app_elem) = CfRef::from_owned(AXUIElementCreateApplication(pid)) {
                if let Ok(elem) = ax_copy_attribute(app_elem.as_ptr(), "AXFocusedUIElement") {
                    return Some(elem);
                }
                // Chromium / Electron apps (WhatsApp, Slack, Chrome, VS Code) lazily initialize
                // their full Accessibility tree when `AXEnhancedUserInterface` is enabled.
                if let Some(attr) = cf_string_from_str("AXEnhancedUserInterface") {
                    let _ = AXUIElementSetAttributeValue(
                        app_elem.as_ptr(),
                        attr.as_ptr(),
                        kCFBooleanTrue,
                    );
                    if let Ok(elem) = ax_copy_attribute(app_elem.as_ptr(), "AXFocusedUIElement") {
                        return Some(elem);
                    }
                }
            }
        }
    }
    None
}

unsafe fn extract_selected_text(element: AXUIElementRef) -> Option<String> {
    if let Ok(val) = ax_copy_attribute(element, "AXSelectedText") {
        if let Some(text) = cf_type_to_string(val.as_ptr()) {
            if !text.is_empty() {
                return Some(text);
            }
        }
    }

    // Fallback 1: AXSelectedTextRange -> AXStringForRange (AppKit / NSTextView).
    if let Ok(range_val) = ax_copy_attribute(element, "AXSelectedTextRange") {
        if let Some(range) = ax_value_to_cfrange(range_val.as_ptr()) {
            if range.length > 0 {
                if let Ok(str_val) =
                    ax_copy_parameterized_attribute(element, "AXStringForRange", range_val.as_ptr())
                {
                    if let Some(text) = cf_type_to_string(str_val.as_ptr()) {
                        if !text.is_empty() {
                            return Some(text);
                        }
                    }
                }
            }
        }
    }

    // Fallback 2: AXSelectedTextMarkerRange -> AXStringForTextMarkerRange (WebKit / Electron / Chromium).
    if let Ok(marker_range) = ax_copy_attribute(element, "AXSelectedTextMarkerRange") {
        if let Ok(str_val) = ax_copy_parameterized_attribute(
            element,
            "AXStringForTextMarkerRange",
            marker_range.as_ptr(),
        ) {
            if let Some(text) = cf_type_to_string(str_val.as_ptr()) {
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
    }

    None
}

unsafe fn is_element_editable(element: AXUIElementRef, subrole: Option<&str>) -> bool {
    if subrole == Some("AXSecureTextField") {
        return false;
    }

    let check_single = |el: AXUIElementRef, sr: Option<&str>| -> (bool, Option<String>) {
        let selected_text_settable = ax_is_attribute_settable(el, "AXSelectedText");
        let value_settable = ax_is_attribute_settable(el, "AXValue");
        let role = ax_copy_attribute(el, "AXRole")
            .ok()
            .and_then(|v| cf_type_to_string(v.as_ptr()));
        let ax_enabled = ax_copy_attribute(el, "AXEnabled")
            .ok()
            .and_then(|v| cf_type_to_bool(v.as_ptr()));
        let ax_editable = ax_copy_attribute(el, "AXEditable")
            .ok()
            .and_then(|v| cf_type_to_bool(v.as_ptr()));
        let editable = classify_editable(
            role.as_deref(),
            sr,
            selected_text_settable,
            value_settable,
            ax_enabled,
            ax_editable,
        );
        (editable, role)
    };

    let (direct, direct_role) = check_single(element, subrole);
    if direct {
        return true;
    }

    // In Electron/WebKit/Catalyst `contenteditable` composers (WhatsApp, Slack, Notion, Chrome),
    // the focused AX leaf is often an `AXStaticText` or `AXGroup` inside an editable container.
    // Walk up to 4 ancestors before concluding the selection is read-only.
    if matches!(
        direct_role.as_deref(),
        Some("AXWindow" | "AXApplication" | "AXScrollArea" | "AXWebArea")
    ) {
        return false;
    }

    let mut current: Option<CfRef> = ax_copy_attribute(element, "AXParent").ok();
    for _ in 0..4 {
        let Some(parent) = current.take() else {
            break;
        };
        let parent_subrole = ax_copy_attribute(parent.as_ptr(), "AXSubrole")
            .ok()
            .and_then(|v| cf_type_to_string(v.as_ptr()));
        if parent_subrole.as_deref() == Some("AXSecureTextField") {
            return false;
        }
        let (parent_editable, parent_role) =
            check_single(parent.as_ptr(), parent_subrole.as_deref());
        if parent_editable {
            return true;
        }
        if matches!(
            parent_role.as_deref(),
            Some("AXWindow" | "AXApplication" | "AXScrollArea" | "AXWebArea")
        ) {
            return false;
        }
        current = ax_copy_attribute(parent.as_ptr(), "AXParent").ok();
    }

    false
}

/// Pure editable-field classifier for macOS Accessibility attributes.
pub(crate) fn classify_editable(
    role: Option<&str>,
    subrole: Option<&str>,
    selected_text_settable: bool,
    value_settable: bool,
    ax_enabled: Option<bool>,
    ax_editable: Option<bool>,
) -> bool {
    if subrole == Some("AXSecureTextField") {
        return false;
    }
    if ax_enabled == Some(false) {
        return false;
    }
    // Root `AXWebArea` represents an entire webpage document; treat it as editable
    // ONLY when the browser explicitly marks `AXEditable = true` (e.g. a full-page editor),
    // never on normal read-only webpages where `AXEditable` is unset or `false`.
    if role == Some("AXWebArea") {
        return ax_editable == Some(true);
    }
    if selected_text_settable || value_settable {
        return true;
    }
    if ax_editable == Some(true) {
        return true;
    }
    matches!(
        role,
        Some("AXTextArea" | "AXTextField" | "AXComboBox" | "AXSearchField")
    )
}

unsafe fn extract_selection_bounds(element: AXUIElementRef) -> Option<SelectionBounds> {
    // 1. Standard AXSelectedTextRange -> AXBoundsForRange.
    if let Ok(range_val) = ax_copy_attribute(element, "AXSelectedTextRange") {
        if let Ok(bounds_val) =
            ax_copy_parameterized_attribute(element, "AXBoundsForRange", range_val.as_ptr())
        {
            if let Some(rect) = ax_value_to_cgrect(bounds_val.as_ptr()) {
                if rect.origin.x.is_finite()
                    && rect.origin.y.is_finite()
                    && rect.size.width.is_finite()
                    && rect.size.height.is_finite()
                    && (rect.size.width > 0.0 || rect.size.height > 0.0)
                {
                    return Some(SelectionBounds {
                        x: rect.origin.x,
                        y: rect.origin.y,
                        width: rect.size.width,
                        height: rect.size.height,
                    });
                }
            }
        }
    }

    // 2. WebKit / Safari / Chromium marker-range fallback.
    if let Ok(marker_range) = ax_copy_attribute(element, "AXSelectedTextMarkerRange") {
        if let Ok(bounds_val) = ax_copy_parameterized_attribute(
            element,
            "AXBoundsForTextMarkerRange",
            marker_range.as_ptr(),
        ) {
            if let Some(rect) = ax_value_to_cgrect(bounds_val.as_ptr()) {
                if rect.origin.x.is_finite()
                    && rect.origin.y.is_finite()
                    && rect.size.width.is_finite()
                    && rect.size.height.is_finite()
                    && (rect.size.width > 0.0 || rect.size.height > 0.0)
                {
                    return Some(SelectionBounds {
                        x: rect.origin.x,
                        y: rect.origin.y,
                        width: rect.size.width,
                        height: rect.size.height,
                    });
                }
            }
        }
    }

    None
}

unsafe fn extract_focused_window_title(pid: i32) -> Option<String> {
    let app_elem = CfRef::from_owned(AXUIElementCreateApplication(pid))?;
    let win_elem = ax_copy_attribute(app_elem.as_ptr(), "AXFocusedWindow")
        .or_else(|_| ax_copy_attribute(app_elem.as_ptr(), "AXMainWindow"))
        .ok()?;
    let title_val = ax_copy_attribute(win_elem.as_ptr(), "AXTitle").ok()?;
    let title = cf_type_to_string(title_val.as_ptr())?;
    if title.is_empty() {
        None
    } else {
        Some(title)
    }
}

fn try_direct_ax_replace(text: &str, fallback_target_pid: i32) -> Result<(), i32> {
    let our_pid = std::process::id() as i32;
    unsafe {
        let front_pid = frontmost_application().map(|a| a.pid);
        let mut focused = CfRef::from_owned(AXUIElementCreateSystemWide()).and_then(|sys_wide| {
            find_focused_element_from_system(sys_wide.as_ptr(), front_pid.filter(|&p| p != our_pid))
        });

        // If the focused element belongs to our own overlay (e.g. user clicked "Describe changes"),
        // look up the focused element directly inside the last external target application.
        if let Some(ref elem) = focused {
            let mut elem_pid: i32 = 0;
            let _ = AXUIElementGetPid(elem.as_ptr(), &mut elem_pid);
            if elem_pid == our_pid {
                focused = None;
            }
        }
        if focused.is_none() && fallback_target_pid > 0 && fallback_target_pid != our_pid {
            if let Some(app_elem) = CfRef::from_owned(AXUIElementCreateApplication(fallback_target_pid))
            {
                focused = ax_copy_attribute(app_elem.as_ptr(), "AXFocusedUIElement").ok();
            }
        }

        let Some(elem) = focused else {
            return Err(-25212);
        };

        // Browsers & Electron apps (Chrome, Safari, Arc, Firefox, WhatsApp, Slack, Notion,
        // Discord, VS Code) often report `AXSelectedText` as settable and return `kAXErrorSuccess`
        // while silently ignoring the mutation in Lexical/DraftJS/ProseMirror DOM editors
        // (and bypassing native Cmd+Z undo). Always route those to transient silent Cmd+V.
        let mut target_pid: i32 = 0;
        let _ = AXUIElementGetPid(elem.as_ptr(), &mut target_pid);
        let bundle_id = running_application_info(if target_pid > 0 {
            target_pid
        } else {
            fallback_target_pid
        })
        .and_then(|a| a.bundle_id);
        let role = ax_copy_attribute(elem.as_ptr(), "AXRole")
            .ok()
            .and_then(|v| cf_type_to_string(v.as_ptr()));
        if should_prefer_silent_paste(bundle_id.as_deref(), role.as_deref()) {
            return Err(-25206);
        }

        if !ax_is_attribute_settable(elem.as_ptr(), "AXSelectedText") {
            return Err(-25206);
        }

        let Some(attr_cf) = cf_string_from_str("AXSelectedText") else {
            return Err(-25200);
        };
        let Some(text_cf) = cf_string_from_str(text) else {
            return Err(-25200);
        };

        let err = AXUIElementSetAttributeValue(elem.as_ptr(), attr_cf.as_ptr(), text_cf.as_ptr());
        if err == kAXErrorSuccess {
            Ok(())
        } else {
            Err(err)
        }
    }
}

pub(crate) fn should_prefer_silent_paste(bundle_id: Option<&str>, role: Option<&str>) -> bool {
    // Web / rich-text DOM nodes almost always ignore AXSelectedText writes in JS editors.
    if matches!(role, Some("AXWebArea" | "AXGroup" | "AXStaticText")) {
        return true;
    }
    let Some(id) = bundle_id else {
        return false;
    };
    let lower = id.to_ascii_lowercase();
    [
        "chrome",
        "chromium",
        "brave",
        "arc",
        "safari",
        "firefox",
        "edge",
        "opera",
        "vivaldi",
        "zen",
        "whatsapp",
        "slack",
        "discord",
        "notion",
        "linear",
        "electron",
        "vscode",
        "cursor",
        "superhuman",
        "telegram",
    ]
    .iter()
    .any(|pat| lower.contains(pat))
}

pub(crate) fn is_terminal_bundle_id(bundle_id: Option<&str>) -> bool {
    let Some(id) = bundle_id else {
        return false;
    };
    let lower = id.to_ascii_lowercase();
    [
        "ghostty",
        "com.apple.terminal",
        "iterm2",
        "warp",
        "alacritty",
        "kitty",
        "wezterm",
        "co.zeit.hyper",
        "rio",
    ]
    .iter()
    .any(|pat| lower.contains(pat))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_silent_paste_for_browsers_and_electron_apps() {
        assert!(should_prefer_silent_paste(Some("com.google.Chrome"), Some("AXTextArea")));
        assert!(should_prefer_silent_paste(Some("net.whatsapp.WhatsApp"), Some("AXTextArea")));
        assert!(should_prefer_silent_paste(Some("com.tinyspeck.slackmacgap"), Some("AXTextArea")));
        assert!(should_prefer_silent_paste(Some("com.apple.Safari"), Some("AXWebArea")));
        assert!(should_prefer_silent_paste(None, Some("AXWebArea")));
        assert!(!should_prefer_silent_paste(Some("com.apple.Notes"), Some("AXTextArea")));
        assert!(!should_prefer_silent_paste(Some("com.apple.TextEdit"), Some("AXTextArea")));
    }

    #[test]
    fn recognizes_terminal_bundle_ids() {
        assert!(is_terminal_bundle_id(Some("com.mitchellh.ghostty")));
        assert!(is_terminal_bundle_id(Some("com.apple.Terminal")));
        assert!(is_terminal_bundle_id(Some("com.googlecode.iterm2")));
        assert!(!is_terminal_bundle_id(Some("net.whatsapp.WhatsApp")));
        assert!(!is_terminal_bundle_id(None));
    }

    #[test]
    fn editable_classifier_handles_native_and_web_roles() {
        assert!(classify_editable(Some("AXTextArea"), None, false, false, Some(true), None));
        assert!(classify_editable(Some("AXTextField"), None, false, false, None, None));
        assert!(classify_editable(Some("AXComboBox"), None, false, false, None, None));
        // Read-only webpages (`AXWebArea` with AXEditable unset/false) must NOT trigger auto-popup
        assert!(!classify_editable(Some("AXWebArea"), None, false, false, None, None));
        assert!(!classify_editable(Some("AXWebArea"), None, true, false, None, None));
        assert!(!classify_editable(Some("AXWebArea"), None, false, false, None, Some(false)));
        // Explicitly editable full-page web editors still count as editable
        assert!(classify_editable(Some("AXWebArea"), None, false, false, None, Some(true)));
        assert!(classify_editable(Some("AXGroup"), None, true, false, None, None));
        assert!(!classify_editable(Some("AXStaticText"), None, false, false, None, None));
        assert!(!classify_editable(
            Some("AXTextField"),
            Some("AXSecureTextField"),
            true,
            true,
            Some(true),
            Some(true)
        ));
        assert!(!classify_editable(
            Some("AXTextField"),
            None,
            true,
            true,
            Some(false),
            None
        ));
    }

    #[test]
    fn accessibility_status_returns_macos_platform() {
        let bridge = MacOsBridge::new();
        let status = bridge.check_accessibility();
        assert_eq!(status.platform, "macos");
        assert!(status.instructions.contains("Accessibility"));
    }

    #[test]
    fn frontmost_application_queries_cleanly() {
        // Should never panic or crash regardless of GUI session state.
        let _ = frontmost_application();
    }
}
