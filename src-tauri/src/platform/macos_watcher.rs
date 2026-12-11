//! Background macOS selection watcher using a dedicated `CGEventTap` thread
//! plus an 80 ms debounce worker thread.
//!
//! The `CGEventTap` callback performs only constant-time state updates and a
//! non-blocking channel notification so it never stalls the macOS event loop.
//! Simple single clicks are ignored; only drag-selects, double/triple clicks,
//! and Shift+clicks trigger `AXUIElement` selection inspection.

use super::capture_selection_native;
use super::macos_ffi::{
    kCFAllocatorDefault, kCFRunLoopCommonModes, kCGEventFlagMaskCommand, kCGEventFlagMaskControl,
    kCGEventFlagMaskShift, kCGEventKeyDown, kCGEventKeyUp, kCGEventLeftMouseDown,
    kCGEventLeftMouseDragged, kCGEventLeftMouseUp, kCGEventRightMouseDown,
    kCGEventTapDisabledByTimeout, kCGEventTapDisabledByUserInput, kCGEventTapOptionListenOnly,
    kCGHeadInsertEventTap, kCGKeyboardEventKeycode, kCGMouseEventClickState, kCGSessionEventTap,
    kVK_ANSI_A, kVK_DownArrow, kVK_End, kVK_Home, kVK_LeftArrow, kVK_RightArrow, kVK_UpArrow,
    AXIsProcessTrusted, CFMachPortCreateRunLoopSource, CFMachPortInvalidate, CFMachPortRef,
    CFRelease, CFRetain, CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRef,
    CFRunLoopRemoveSource, CFRunLoopRun, CFRunLoopStop, CFTypeRef, CGEventFlags, CGEventGetFlags,
    CGEventGetIntegerValueField, CGEventGetLocation, CGEventMask, CGEventRef, CGEventTapCreate,
    CGEventTapEnable, CGEventTapProxy, CGEventType, CfRef,
};
use crate::platform::SelectionContext;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const DEBOUNCE_WINDOW: Duration = Duration::from_millis(65);
const ELECTRON_RETRY_WINDOW: Duration = Duration::from_millis(110);
const DRAG_THRESHOLD_PT: f64 = 3.0;
const PERMISSION_RETRY_STEPS: usize = 8;
const PERMISSION_RETRY_STEP: Duration = Duration::from_millis(250);

/// High-level events emitted by the macOS background watcher.
#[derive(Debug, Clone)]
pub enum WatcherSignal {
    /// A text selection was captured after a mouse selection gesture.
    Selection(SelectionContext),
    /// A mouse press occurred at global logical coordinates `(x, y)` — used to dismiss
    /// the floating overlay immediately when clicking outside it.
    PointerDown { x: f64, y: f64 },
    /// A non-shortcut key was pressed — used to hide a passive pill when the user
    /// resumes typing in their external editor.
    TypingKeyDown,
}

#[derive(Debug, Clone, Copy)]
enum RawTapEvent {
    PointerDown { x: f64, y: f64 },
    TypingKeyDown,
}

/// Handle for controlling a running macOS background selection watcher.
///
/// Dropping the handle does **not** stop the watcher, allowing fire-and-forget
/// startup during app initialization while still supporting explicit `.stop()`.
#[derive(Clone)]
pub struct SelectionWatcherHandle {
    stop_flag: Arc<AtomicBool>,
    run_loop: Arc<Mutex<Option<usize>>>,
}

impl SelectionWatcherHandle {
    /// Request the background `CGEventTap` and debounce threads to shut down cleanly.
    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Ok(guard) = self.run_loop.lock() {
            if let Some(rl_addr) = *guard {
                unsafe {
                    CFRunLoopStop(rl_addr as CFRunLoopRef);
                }
            }
        }
    }

    pub fn is_running(&self) -> bool {
        !self.stop_flag.load(Ordering::Relaxed)
    }
}

struct TapContext {
    tap_port: AtomicUsize,
    is_mouse_down: bool,
    dragged: bool,
    down_x: f64,
    down_y: f64,
    selection_tx: SyncSender<()>,
    dismiss_tx: SyncSender<RawTapEvent>,
}

/// Pure helper determining whether a keyboard event selects text (`Cmd+A`, `Shift+Arrow`,
/// `Option+Shift+Arrow`, `Cmd+Shift+Arrow`, `Shift+Home/End`).
#[inline]
#[allow(non_upper_case_globals)]
pub(crate) fn is_keyboard_selection_event(keycode: i64, flags: CGEventFlags) -> bool {
    let has_cmd = (flags & kCGEventFlagMaskCommand) != 0;
    let has_shift = (flags & kCGEventFlagMaskShift) != 0;
    let has_ctrl = (flags & kCGEventFlagMaskControl) != 0;

    if has_cmd && !has_ctrl && keycode == kVK_ANSI_A as i64 {
        return true;
    }
    if has_shift
        && matches!(
            keycode as u16,
            kVK_LeftArrow | kVK_RightArrow | kVK_UpArrow | kVK_DownArrow | kVK_Home | kVK_End
        )
    {
        return true;
    }
    false
}

/// Pure helper determining whether a `LeftMouseUp` event represents a selection gesture.
#[inline]
pub(crate) fn is_selection_gesture(
    click_state: i64,
    dragged: bool,
    down_pos: (f64, f64),
    up_pos: (f64, f64),
    flags: CGEventFlags,
) -> bool {
    if click_state >= 2 {
        return true;
    }
    if dragged {
        return true;
    }
    if (flags & kCGEventFlagMaskShift) != 0 {
        return true;
    }
    let dx = up_pos.0 - down_pos.0;
    let dy = up_pos.1 - down_pos.1;
    (dx * dx + dy * dy) >= (DRAG_THRESHOLD_PT * DRAG_THRESHOLD_PT)
}

#[allow(non_upper_case_globals)]
unsafe extern "C" fn event_tap_callback(
    _proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    if user_info.is_null() {
        return event;
    }
    let ctx = &mut *(user_info as *mut TapContext);

    if event_type == kCGEventTapDisabledByTimeout || event_type == kCGEventTapDisabledByUserInput {
        let port = ctx.tap_port.load(Ordering::Relaxed) as CFMachPortRef;
        if !port.is_null() {
            CGEventTapEnable(port, true);
        }
        return event;
    }

    if event.is_null() {
        return event;
    }

    match event_type {
        kCGEventLeftMouseDown => {
            let loc = CGEventGetLocation(event);
            ctx.is_mouse_down = true;
            ctx.dragged = false;
            ctx.down_x = loc.x;
            ctx.down_y = loc.y;
            let _ = ctx.dismiss_tx.try_send(RawTapEvent::PointerDown {
                x: loc.x,
                y: loc.y,
            });
        }
        kCGEventRightMouseDown => {
            let loc = CGEventGetLocation(event);
            let _ = ctx.dismiss_tx.try_send(RawTapEvent::PointerDown {
                x: loc.x,
                y: loc.y,
            });
        }
        kCGEventLeftMouseDragged => {
            if ctx.is_mouse_down && !ctx.dragged {
                let loc = CGEventGetLocation(event);
                let dx = loc.x - ctx.down_x;
                let dy = loc.y - ctx.down_y;
                if (dx * dx + dy * dy) >= (DRAG_THRESHOLD_PT * DRAG_THRESHOLD_PT) {
                    ctx.dragged = true;
                }
            }
        }
        kCGEventLeftMouseUp => {
            let up_loc = CGEventGetLocation(event);
            let click_state = CGEventGetIntegerValueField(event, kCGMouseEventClickState);
            let flags = CGEventGetFlags(event);

            let trigger = is_selection_gesture(
                click_state,
                ctx.dragged,
                (ctx.down_x, ctx.down_y),
                (up_loc.x, up_loc.y),
                flags,
            );

            ctx.is_mouse_down = false;
            ctx.dragged = false;

            if trigger {
                // Non-blocking notification to debounce worker thread.
                let _ = ctx.selection_tx.try_send(());
            }
        }
        kCGEventKeyDown => {
            let flags = CGEventGetFlags(event);
            let keycode = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
            if is_keyboard_selection_event(keycode, flags) {
                // Cmd+A selects immediately on KeyDown; Shift+Arrow coalesces via debounce.
                let _ = ctx.selection_tx.try_send(());
            } else if (flags & kCGEventFlagMaskCommand) == 0 {
                let _ = ctx.dismiss_tx.try_send(RawTapEvent::TypingKeyDown);
            }
        }
        kCGEventKeyUp => {
            let flags = CGEventGetFlags(event);
            let keycode = CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode);
            if is_keyboard_selection_event(keycode, flags) {
                let _ = ctx.selection_tx.try_send(());
            }
        }
        _ => {}
    }

    event
}

/// Spawn the background macOS selection watcher (`CGEventTap` thread + debounce thread
/// + instant outside-click / typing dismiss thread).
pub fn start_selection_watcher(
    on_signal: Box<dyn Fn(WatcherSignal) + Send + Sync + 'static>,
) -> Result<SelectionWatcherHandle, String> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let run_loop: Arc<Mutex<Option<usize>>> = Arc::new(Mutex::new(None));
    let (selection_tx, selection_rx) = mpsc::sync_channel::<()>(16);
    let (dismiss_tx, dismiss_rx) = mpsc::sync_channel::<RawTapEvent>(64);
    let callback: Arc<dyn Fn(WatcherSignal) + Send + Sync> = Arc::from(on_signal);

    // 1. Instant dismiss worker thread (never waits on debounce or AX IPC).
    let dismiss_stop = stop_flag.clone();
    let dismiss_cb = callback.clone();
    thread::Builder::new()
        .name("itzam-selection-dismiss".into())
        .spawn(move || {
            while !dismiss_stop.load(Ordering::Relaxed) {
                match dismiss_rx.recv() {
                    Ok(RawTapEvent::PointerDown { x, y }) => {
                        dismiss_cb(WatcherSignal::PointerDown { x, y });
                    }
                    Ok(RawTapEvent::TypingKeyDown) => {
                        dismiss_cb(WatcherSignal::TypingKeyDown);
                    }
                    Err(_) => break,
                }
            }
        })
        .map_err(|e| format!("failed to spawn dismiss thread: {e}"))?;

    // 2. Debounce worker thread: waits ~65 ms after the last selection mouse-up
    //    before inspecting AXUIElement so rapid double->triple clicks coalesce cleanly.
    let debounce_stop = stop_flag.clone();
    let selection_cb = callback.clone();
    thread::Builder::new()
        .name("itzam-selection-debounce".into())
        .spawn(move || {
            while !debounce_stop.load(Ordering::Relaxed) {
                if selection_rx.recv().is_err() {
                    break;
                }
                if debounce_stop.load(Ordering::Relaxed) {
                    break;
                }

                // Coalesce burst gestures until quiet for DEBOUNCE_WINDOW (~65 ms).
                loop {
                    match selection_rx.recv_timeout(DEBOUNCE_WINDOW) {
                        Ok(()) => {
                            if debounce_stop.load(Ordering::Relaxed) {
                                return;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }

                if debounce_stop.load(Ordering::Relaxed) {
                    break;
                }

                match capture_selection_native() {
                    Ok(Some(selection)) => {
                        selection_cb(WatcherSignal::Selection(selection));
                    }
                    Ok(None) => {
                        // Electron/Chromium/WebKit apps (WhatsApp, Slack, Chrome) sometimes
                        // lag 80-170ms updating AXSelectedText after mouse-up; retry once.
                        if let Err(RecvTimeoutError::Timeout) =
                            selection_rx.recv_timeout(ELECTRON_RETRY_WINDOW)
                        {
                            if !debounce_stop.load(Ordering::Relaxed) {
                                if let Ok(Some(selection)) = capture_selection_native() {
                                    selection_cb(WatcherSignal::Selection(selection));
                                }
                            }
                        }
                    }
                    Err(err) => {
                        log::debug!("Selection capture returned error: {err}");
                    }
                }
            }
        })
        .map_err(|e| format!("failed to spawn selection debounce thread: {e}"))?;

    // 3. Dedicated CFRunLoop + CGEventTap thread.
    let tap_stop = stop_flag.clone();
    let tap_rl_slot = run_loop.clone();
    thread::Builder::new()
        .name("itzam-selection-tap".into())
        .spawn(move || {
            run_event_tap_loop(selection_tx, dismiss_tx, tap_stop, tap_rl_slot);
        })
        .map_err(|e| format!("failed to spawn CGEventTap thread: {e}"))?;

    Ok(SelectionWatcherHandle {
        stop_flag,
        run_loop,
    })
}

fn run_event_tap_loop(
    selection_tx: SyncSender<()>,
    dismiss_tx: SyncSender<RawTapEvent>,
    stop_flag: Arc<AtomicBool>,
    run_loop_slot: Arc<Mutex<Option<usize>>>,
) {
    let event_mask: CGEventMask = (1u64 << kCGEventLeftMouseDown)
        | (1u64 << kCGEventLeftMouseUp)
        | (1u64 << kCGEventRightMouseDown)
        | (1u64 << kCGEventLeftMouseDragged)
        | (1u64 << kCGEventKeyDown)
        | (1u64 << kCGEventKeyUp);

    let mut logged_waiting = false;

    while !stop_flag.load(Ordering::Relaxed) {
        let trusted = unsafe { AXIsProcessTrusted() != 0 };
        if !trusted {
            if !logged_waiting {
                log::info!("Selection watcher waiting for macOS Accessibility permission");
                logged_waiting = true;
            }
            sleep_interruptible(&stop_flag);
            continue;
        }

        let mut tap_ctx = Box::new(TapContext {
            tap_port: AtomicUsize::new(0),
            is_mouse_down: false,
            dragged: false,
            down_x: 0.0,
            down_y: 0.0,
            selection_tx: selection_tx.clone(),
            dismiss_tx: dismiss_tx.clone(),
        });

        let tap_port_raw = unsafe {
            CGEventTapCreate(
                kCGSessionEventTap,
                kCGHeadInsertEventTap,
                kCGEventTapOptionListenOnly,
                event_mask,
                event_tap_callback,
                (&mut *tap_ctx as *mut TapContext) as *mut c_void,
            )
        };

        let Some(tap_port) = (unsafe { CfRef::from_owned(tap_port_raw as CFTypeRef) }) else {
            if !logged_waiting {
                log::warn!("CGEventTapCreate returned null; retrying until Accessibility is active");
                logged_waiting = true;
            }
            sleep_interruptible(&stop_flag);
            continue;
        };

        logged_waiting = false;
        tap_ctx
            .tap_port
            .store(tap_port.as_mut_ptr() as usize, Ordering::Relaxed);

        let source_raw = unsafe {
            CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap_port.as_mut_ptr(), 0)
        };
        let Some(run_loop_source) = (unsafe { CfRef::from_owned(source_raw as CFTypeRef) }) else {
            unsafe {
                CFMachPortInvalidate(tap_port.as_mut_ptr());
            }
            sleep_interruptible(&stop_flag);
            continue;
        };

        unsafe {
            let rl = CFRunLoopGetCurrent();
            CFRetain(rl as CFTypeRef);
            if let Ok(mut guard) = run_loop_slot.lock() {
                *guard = Some(rl as usize);
            }

            CFRunLoopAddSource(rl, run_loop_source.as_mut_ptr(), kCFRunLoopCommonModes);
            CGEventTapEnable(tap_port.as_mut_ptr(), true);
            log::info!("macOS CGEventTap selection watcher active");

            if !stop_flag.load(Ordering::Relaxed) {
                CFRunLoopRun();
            }

            CGEventTapEnable(tap_port.as_mut_ptr(), false);
            CFRunLoopRemoveSource(rl, run_loop_source.as_mut_ptr(), kCFRunLoopCommonModes);
            CFMachPortInvalidate(tap_port.as_mut_ptr());

            if let Ok(mut guard) = run_loop_slot.lock() {
                *guard = None;
            }
            CFRelease(rl as CFTypeRef);
        }

        // `tap_port`, `run_loop_source`, and `tap_ctx` drop cleanly here in safe order.
        if stop_flag.load(Ordering::Relaxed) {
            break;
        }
        sleep_interruptible(&stop_flag);
    }

    log::info!("macOS CGEventTap selection watcher stopped");
}

fn sleep_interruptible(stop_flag: &AtomicBool) {
    for _ in 0..PERMISSION_RETRY_STEPS {
        if stop_flag.load(Ordering::Relaxed) {
            return;
        }
        thread::sleep(PERMISSION_RETRY_STEP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_cmd_a_and_shift_arrows_trigger_selection() {
        assert!(is_keyboard_selection_event(kVK_ANSI_A as i64, kCGEventFlagMaskCommand));
        assert!(is_keyboard_selection_event(kVK_LeftArrow as i64, kCGEventFlagMaskShift));
        assert!(is_keyboard_selection_event(
            kVK_RightArrow as i64,
            kCGEventFlagMaskShift | kCGEventFlagMaskCommand
        ));
        assert!(!is_keyboard_selection_event(kVK_ANSI_A as i64, 0));
        assert!(!is_keyboard_selection_event(kVK_LeftArrow as i64, 0));
    }

    #[test]
    fn simple_single_click_does_not_trigger() {
        assert!(!is_selection_gesture(
            1,
            false,
            (100.0, 200.0),
            (101.0, 201.0),
            0
        ));
    }

    #[test]
    fn double_and_triple_click_trigger() {
        assert!(is_selection_gesture(
            2,
            false,
            (100.0, 200.0),
            (100.0, 200.0),
            0
        ));
        assert!(is_selection_gesture(
            3,
            false,
            (100.0, 200.0),
            (100.0, 200.0),
            0
        ));
    }

    #[test]
    fn drag_select_triggers() {
        assert!(is_selection_gesture(
            1,
            true,
            (100.0, 200.0),
            (100.0, 200.0),
            0
        ));
        assert!(is_selection_gesture(
            1,
            false,
            (100.0, 200.0),
            (140.0, 200.0),
            0
        ));
    }

    #[test]
    fn shift_click_triggers() {
        assert!(is_selection_gesture(
            1,
            false,
            (100.0, 200.0),
            (100.0, 200.0),
            kCGEventFlagMaskShift
        ));
    }
}
