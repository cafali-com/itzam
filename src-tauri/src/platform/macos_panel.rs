//! Non-activating macOS `NSPanel` configuration and multi-monitor overlay positioning.
//!
//! Configures Tauri's pre-warmed overlay `NSWindow` as a floating, non-activating `NSPanel`
//! that joins all Spaces and floats over fullscreen applications without ever stealing
//! keyboard focus from the active editor.

use super::macos_ffi::{
    class, class_addMethod, class_getInstanceSize, current_mouse_location,
    display_bounds_for_point, msg_send_bool1, msg_send_usize0, msg_send_void0, msg_send_void1_bool,
    msg_send_void1_isize, msg_send_void1_usize, objc_allocateClassPair, objc_registerClassPair,
    object_getClass, object_setClass, sel, AutoreleasePool, CGRect, ObjcClass, ObjcId,
};
use crate::platform::SelectionBounds;
use std::ffi::{c_char, c_void, CString};
use std::sync::OnceLock;
use tauri::LogicalPosition;

const NS_WINDOW_STYLE_MASK_NONACTIVATING_PANEL: usize = 1 << 7;
// NSPopUpMenuWindowLevel (101) keeps the overlay above in-app formatting toolbars (e.g. WhatsApp/Slack).
const NS_POPUP_MENU_WINDOW_LEVEL: isize = 101;

const NS_WINDOW_COLLECTION_BEHAVIOR_CAN_JOIN_ALL_SPACES: usize = 1 << 0;
const NS_WINDOW_COLLECTION_BEHAVIOR_STATIONARY: usize = 1 << 4;
const NS_WINDOW_COLLECTION_BEHAVIOR_IGNORES_CYCLE: usize = 1 << 6;
const NS_WINDOW_COLLECTION_BEHAVIOR_FULL_SCREEN_AUXILIARY: usize = 1 << 8;

const PANEL_COLLECTION_BEHAVIOR: usize = NS_WINDOW_COLLECTION_BEHAVIOR_CAN_JOIN_ALL_SPACES
    | NS_WINDOW_COLLECTION_BEHAVIOR_FULL_SCREEN_AUXILIARY
    | NS_WINDOW_COLLECTION_BEHAVIOR_STATIONARY
    | NS_WINDOW_COLLECTION_BEHAVIOR_IGNORES_CYCLE;

const SCREEN_EDGE_MARGIN: f64 = 10.0;
const SELECTION_GAP: f64 = 6.0;

static OVERLAY_PANEL_CLASS: OnceLock<usize> = OnceLock::new();

extern "C" fn panel_can_become_key(_this: ObjcId, _cmd: ObjcId) -> i8 {
    1
}

extern "C" fn panel_can_become_main(_this: ObjcId, _cmd: ObjcId) -> i8 {
    0
}

unsafe fn get_or_register_overlay_panel_class() -> ObjcClass {
    let addr = *OVERLAY_PANEL_CLASS.get_or_init(|| {
        let existing = class("ItzamOverlayPanel");
        if !existing.is_null() {
            return existing as usize;
        }
        let superclass = class("NSPanel");
        if superclass.is_null() {
            return 0;
        }
        let cls_name = CString::new("ItzamOverlayPanel").expect("static class name");
        let cls = objc_allocateClassPair(superclass, cls_name.as_ptr(), 0);
        if cls.is_null() {
            return superclass as usize;
        }
        let bool_encoding = CString::new("c@:").expect("static encoding");
        let _ = class_addMethod(
            cls,
            sel("canBecomeKeyWindow"),
            panel_can_become_key as *const c_void,
            bool_encoding.as_ptr() as *const c_char,
        );
        let _ = class_addMethod(
            cls,
            sel("canBecomeMainWindow"),
            panel_can_become_main as *const c_void,
            bool_encoding.as_ptr() as *const c_char,
        );
        objc_registerClassPair(cls);
        cls as usize
    });
    addr as ObjcClass
}

/// Configure a Tauri `WebviewWindow` as a non-activating floating `NSPanel`
/// (`NSWindowStyleMaskNonactivatingPanel`, `NSFloatingWindowLevel`,
/// `canJoinAllSpaces | fullScreenAuxiliary`).
///
/// Safe to call from any thread; AppKit mutations execute on the main thread.
pub fn configure_overlay_panel(window: &tauri::WebviewWindow) -> Result<(), String> {
    let ns_win_addr = window
        .ns_window()
        .map_err(|e| format!("failed to obtain NSWindow handle: {e}"))? as usize;

    if ns_win_addr == 0 {
        return Err("NSWindow pointer is null".into());
    }

    window
        .run_on_main_thread(move || {
            let _pool = AutoreleasePool::new();
            unsafe {
                let ns_win = ns_win_addr as ObjcId;
                if ns_win.is_null() {
                    return;
                }

                let nspanel_cls = class("NSPanel");
                let target_cls = get_or_register_overlay_panel_class();

                if !nspanel_cls.is_null() && !target_cls.is_null() {
                    let already_panel =
                        msg_send_bool1(ns_win, sel("isKindOfClass:"), nspanel_cls);
                    if !already_panel {
                        let current_cls = object_getClass(ns_win);
                        if !current_cls.is_null()
                            && class_getInstanceSize(current_cls)
                                == class_getInstanceSize(target_cls)
                        {
                            let _ = object_setClass(ns_win, target_cls);
                        } else {
                            log::debug!(
                                "NSWindow/NSPanel instance size mismatch; applying popup window level and acceptFirstMouse"
                            );
                        }
                    }

                    if msg_send_bool1(ns_win, sel("isKindOfClass:"), nspanel_cls) {
                        let current_mask = msg_send_usize0(ns_win, sel("styleMask"));
                        msg_send_void1_usize(
                            ns_win,
                            sel("setStyleMask:"),
                            current_mask | NS_WINDOW_STYLE_MASK_NONACTIVATING_PANEL,
                        );
                        msg_send_void1_bool(ns_win, sel("setFloatingPanel:"), true);
                        msg_send_void1_bool(ns_win, sel("setBecomesKeyOnlyIfNeeded:"), true);
                        msg_send_void1_bool(ns_win, sel("setWorksWhenModal:"), true);
                    }
                }

                msg_send_void1_isize(ns_win, sel("setLevel:"), NS_POPUP_MENU_WINDOW_LEVEL);
                msg_send_void1_usize(
                    ns_win,
                    sel("setCollectionBehavior:"),
                    PANEL_COLLECTION_BEHAVIOR,
                );
                msg_send_void1_bool(ns_win, sel("setAcceptsMouseMovedEvents:"), true);
                msg_send_void1_bool(ns_win, sel("setHasShadow:"), false);
                msg_send_void1_bool(ns_win, sel("setOpaque:"), false);
                msg_send_void1_bool(ns_win, sel("setHidesOnDeactivate:"), false);
                msg_send_void1_bool(ns_win, sel("setExcludedFromWindowsMenu:"), true);
                msg_send_void1_bool(ns_win, sel("setCanHide:"), false);
            }
            log::info!("Configured macOS non-activating floating NSPanel for overlay");
        })
        .map_err(|e| format!("failed to dispatch NSPanel setup to main thread: {e}"))
}

/// Order the overlay panel to the front across Spaces and fullscreen apps
/// without activating Itzam or stealing key focus from the frontmost editor.
pub fn show_overlay_nonactivating(window: &tauri::WebviewWindow) -> Result<(), String> {
    let ns_win_addr = window
        .ns_window()
        .map_err(|e| format!("failed to obtain NSWindow handle: {e}"))? as usize;

    if ns_win_addr == 0 {
        return Err("NSWindow pointer is null".into());
    }

    window
        .run_on_main_thread(move || {
            let _pool = AutoreleasePool::new();
            unsafe {
                let ns_win = ns_win_addr as ObjcId;
                if !ns_win.is_null() {
                    msg_send_void0(ns_win, sel("orderFrontRegardless"));
                }
            }
        })
        .map_err(|e| format!("failed to order overlay front: {e}"))
}

/// Return the visible work area (excluding Menu Bar and Dock) containing `(anchor_x, anchor_y)`
/// in global top-left logical coordinates, using Tauri's monitor `work_area()` insets applied
/// to `CGDisplayBounds` (safe across mixed-DPI multi-monitor setups).
fn visible_work_area_for_point(
    window: &tauri::WebviewWindow,
    anchor_x: f64,
    anchor_y: f64,
) -> CGRect {
    let full = display_bounds_for_point(anchor_x, anchor_y);

    if let Ok(monitors) = window.available_monitors() {
        for m in monitors {
            let scale = m.scale_factor().max(1.0);
            let pos = m.position();
            let size = m.size();
            let mx = pos.x as f64 / scale;
            let my = pos.y as f64 / scale;
            let mw = size.width as f64 / scale;
            let mh = size.height as f64 / scale;

            // Match the monitor corresponding to `full` (tolerance for rounding)
            let matches_origin = (mx - full.origin.x).abs() <= 4.0 && (my - full.origin.y).abs() <= 4.0;
            let matches_size = (mw - full.size.width).abs() <= 4.0 && (mh - full.size.height).abs() <= 4.0;
            if matches_origin && matches_size {
                let wa = m.work_area();
                let left_inset = ((wa.position.x - pos.x) as f64 / scale).max(0.0);
                let top_inset = ((wa.position.y - pos.y) as f64 / scale).max(0.0);
                let wa_w = (wa.size.width as f64 / scale).max(200.0);
                let wa_h = (wa.size.height as f64 / scale).max(200.0);
                return CGRect {
                    origin: super::macos_ffi::CGPoint {
                        x: full.origin.x + left_inset,
                        y: full.origin.y + top_inset,
                    },
                    size: super::macos_ffi::CGSize {
                        width: wa_w.min(full.size.width - left_inset),
                        height: wa_h.min(full.size.height - top_inset),
                    },
                };
            }
        }
    }

    // Fallback: apply conservative Menu Bar + Dock insets if monitor list is unavailable
    CGRect {
        origin: super::macos_ffi::CGPoint {
            x: full.origin.x,
            y: full.origin.y + 28.0,
        },
        size: super::macos_ffi::CGSize {
            width: full.size.width,
            height: (full.size.height - 28.0 - 64.0).max(200.0),
        },
    }
}

/// Position the overlay window near the bottom-right corner of the selected text
/// (flipping above or shifting left to remain fully visible inside the active display's
/// work area, excluding Menu Bar and Dock).
pub fn position_overlay_near_selection(
    window: &tauri::WebviewWindow,
    bounds: Option<&SelectionBounds>,
) -> Result<(), String> {
    let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
    let overlay_size = match window.outer_size() {
        Ok(sz) if sz.width > 0 && sz.height > 0 => (sz.width as f64 / scale, sz.height as f64 / scale),
        _ => (52.0, 52.0),
    };
    let cursor = current_mouse_location().map(|p| (p.x, p.y));
    position_overlay_with_size(window, bounds, cursor, overlay_size)
}

/// Position or re-position the overlay window using an explicit target logical `(width, height)`
/// and saved selection/cursor anchor so expanding from pill -> menu -> submenu -> diff
/// automatically flips above bottom-edge inputs (like WhatsApp/Slack) and never overflows.
pub fn position_overlay_with_size(
    window: &tauri::WebviewWindow,
    bounds: Option<&SelectionBounds>,
    cursor: Option<(f64, f64)>,
    overlay_size: (f64, f64),
) -> Result<(), String> {
    let valid_bounds = bounds.filter(|b| {
        b.x.is_finite()
            && b.y.is_finite()
            && b.width.is_finite()
            && b.height.is_finite()
            && (b.width > 0.0 || b.height > 0.0)
    });

    let effective_cursor = if valid_bounds.is_none() {
        cursor.or_else(|| current_mouse_location().map(|p| (p.x, p.y)))
    } else {
        None
    };

    if valid_bounds.is_none() && effective_cursor.is_none() {
        return clamp_overlay_window_in_place(window, overlay_size);
    }

    let (anchor_x, anchor_y) = if let Some(b) = valid_bounds {
        (b.x + b.width * 0.5, b.y + b.height * 0.5)
    } else {
        effective_cursor.unwrap()
    };

    let work_area = visible_work_area_for_point(window, anchor_x, anchor_y);
    let (x, y) = compute_overlay_position(valid_bounds, effective_cursor, work_area, overlay_size);

    window
        .set_position(LogicalPosition::new(x, y))
        .map_err(|e| format!("failed to position overlay window: {e}"))
}

/// Keep an already-placed overlay window (e.g. demo mode with no selection anchor)
/// strictly inside its current monitor's visible work area after resizing.
pub fn clamp_overlay_window_in_place(
    window: &tauri::WebviewWindow,
    overlay_size: (f64, f64),
) -> Result<(), String> {
    let scale = window.scale_factor().unwrap_or(1.0).max(1.0);
    let Ok(pos) = window.outer_position() else {
        return Ok(());
    };
    let cur_x = pos.x as f64 / scale;
    let cur_y = pos.y as f64 / scale;
    let work_area = visible_work_area_for_point(
        window,
        cur_x + overlay_size.0 * 0.5,
        cur_y + overlay_size.1 * 0.5,
    );

    let min_x = work_area.origin.x + SCREEN_EDGE_MARGIN;
    let max_x = (work_area.origin.x + work_area.size.width - overlay_size.0 - SCREEN_EDGE_MARGIN)
        .max(min_x);
    let min_y = work_area.origin.y + SCREEN_EDGE_MARGIN;
    let max_y = (work_area.origin.y + work_area.size.height - overlay_size.1 - SCREEN_EDGE_MARGIN)
        .max(min_y);

    let clamped_x = cur_x.clamp(min_x, max_x);
    let clamped_y = cur_y.clamp(min_y, max_y);
    if (clamped_x - cur_x).abs() > 0.5 || (clamped_y - cur_y).abs() > 0.5 {
        window
            .set_position(LogicalPosition::new(clamped_x, clamped_y))
            .map_err(|e| format!("failed to clamp overlay window: {e}"))?;
    }
    Ok(())
}

/// Pure, multi-monitor-aware positioning helper (top-left global logical coordinates).
/// `display` should be the monitor's visible work area (excluding Menu Bar / Dock).
pub(crate) fn compute_overlay_position(
    bounds: Option<&SelectionBounds>,
    cursor: Option<(f64, f64)>,
    display: CGRect,
    overlay_size: (f64, f64),
) -> (f64, f64) {
    let (overlay_w, overlay_h) = overlay_size;

    let min_x = display.origin.x + SCREEN_EDGE_MARGIN;
    let max_x = (display.origin.x + display.size.width - overlay_w - SCREEN_EDGE_MARGIN).max(min_x);
    let min_y = display.origin.y + SCREEN_EDGE_MARGIN;
    let max_y = (display.origin.y + display.size.height - overlay_h - SCREEN_EDGE_MARGIN).max(min_y);

    let (mut x, mut y) = if let Some(b) = bounds {
        let mut desired_x = b.x + b.width + SELECTION_GAP;
        let mut desired_y = b.y + b.height + SELECTION_GAP;

        // If right edge overflows, right-align with the selection end.
        if desired_x > max_x {
            desired_x = b.x + b.width - overlay_w;
        }
        // If bottom edge overflows, flip cleanly above the selection.
        if desired_y > max_y {
            desired_y = b.y - overlay_h - SELECTION_GAP;
        }
        (desired_x, desired_y)
    } else if let Some((cx, cy)) = cursor {
        let mut desired_x = cx + 10.0;
        let mut desired_y = cy + 10.0;
        if desired_x > max_x {
            desired_x = cx - overlay_w - 10.0;
        }
        if desired_y > max_y {
            desired_y = cy - overlay_h - 10.0;
        }
        (desired_x, desired_y)
    } else {
        (
            display.origin.x + (display.size.width - overlay_w) * 0.5,
            display.origin.y + (display.size.height - overlay_h) * 0.5,
        )
    };

    x = x.clamp(min_x, max_x);
    y = y.clamp(min_y, max_y);
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::macos_ffi::{CGPoint, CGSize};

    fn main_display() -> CGRect {
        CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: 1440.0,
                height: 900.0,
            },
        }
    }

    #[test]
    fn places_pill_at_bottom_right_of_selection() {
        let bounds = SelectionBounds {
            x: 200.0,
            y: 300.0,
            width: 180.0,
            height: 22.0,
        };
        let (x, y) = compute_overlay_position(Some(&bounds), None, main_display(), (52.0, 52.0));
        assert_eq!(x, 386.0);
        assert_eq!(y, 328.0);
    }

    #[test]
    fn flips_above_selection_near_bottom_edge() {
        let bounds = SelectionBounds {
            x: 200.0,
            y: 860.0,
            width: 150.0,
            height: 20.0,
        };
        let (x, y) = compute_overlay_position(Some(&bounds), None, main_display(), (52.0, 52.0));
        assert_eq!(x, 356.0);
        assert_eq!(y, 860.0 - 52.0 - SELECTION_GAP);
    }

    #[test]
    fn shifts_left_near_right_edge() {
        let bounds = SelectionBounds {
            x: 1320.0,
            y: 200.0,
            width: 100.0,
            height: 20.0,
        };
        let (x, y) = compute_overlay_position(Some(&bounds), None, main_display(), (52.0, 52.0));
        assert_eq!(x, 1420.0 - 52.0);
        assert_eq!(y, 226.0);
    }

    #[test]
    fn handles_left_secondary_monitor_negative_coordinates() {
        let left_display = CGRect {
            origin: CGPoint {
                x: -1920.0,
                y: 0.0,
            },
            size: CGSize {
                width: 1920.0,
                height: 1080.0,
            },
        };
        let bounds = SelectionBounds {
            x: -500.0,
            y: 400.0,
            width: 120.0,
            height: 18.0,
        };
        let (x, y) = compute_overlay_position(Some(&bounds), None, left_display, (52.0, 52.0));
        assert_eq!(x, -374.0);
        assert_eq!(y, 424.0);
    }

    #[test]
    fn expanding_pill_to_menu_near_bottom_edge_flips_above_input() {
        // Simulate 1440x900 screen with 28px menu bar & 70px dock (work_area height = 802, bottom = 830)
        let work_area = CGRect {
            origin: CGPoint { x: 0.0, y: 28.0 },
            size: CGSize {
                width: 1440.0,
                height: 802.0,
            },
        };
        // Selection inside a bottom-anchored WhatsApp/Slack input bar at y = 760..782
        let bounds = SelectionBounds {
            x: 320.0,
            y: 760.0,
            width: 140.0,
            height: 22.0,
        };
        // Step 1: 52x52 pill fits or flips cleanly inside work_area
        let (_, pill_y) = compute_overlay_position(Some(&bounds), None, work_area, (52.0, 52.0));
        assert!(pill_y + 52.0 <= 830.0 - SCREEN_EDGE_MARGIN);

        // Step 2: Expanding to 244x270 menu MUST flip above the input (never cut off at bottom!)
        let (menu_x, menu_y) =
            compute_overlay_position(Some(&bounds), None, work_area, (244.0, 270.0));
        assert_eq!(menu_x, 466.0);
        assert_eq!(menu_y, 760.0 - 270.0 - SELECTION_GAP);
        assert!(menu_y >= work_area.origin.y + SCREEN_EDGE_MARGIN);
        assert!(menu_y + 270.0 <= work_area.origin.y + work_area.size.height - SCREEN_EDGE_MARGIN);
    }

    #[test]
    fn falls_back_to_cursor_when_bounds_missing() {
        let (x, y) =
            compute_overlay_position(None, Some((500.0, 400.0)), main_display(), (52.0, 52.0));
        assert_eq!(x, 510.0);
        assert_eq!(y, 410.0);
    }

    #[test]
    fn registers_overlay_panel_class_matching_nswindow_size() {
        let _pool = AutoreleasePool::new();
        unsafe {
            let panel_cls = get_or_register_overlay_panel_class();
            let ns_window_cls = class("NSWindow");
            let ns_panel_cls = class("NSPanel");
            assert!(!panel_cls.is_null());
            assert!(!ns_window_cls.is_null());
            assert!(!ns_panel_cls.is_null());
            assert_eq!(
                class_getInstanceSize(panel_cls),
                class_getInstanceSize(ns_panel_cls)
            );
            assert_eq!(
                class_getInstanceSize(panel_cls),
                class_getInstanceSize(ns_window_cls)
            );
        }
    }
}
