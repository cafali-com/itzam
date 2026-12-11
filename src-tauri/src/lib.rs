pub mod ai;
pub mod apps;
pub mod commands;
pub mod history;
pub mod language;
pub mod logging;
pub mod platform;
pub mod profiles;
pub mod settings;
pub mod snooze;

use crate::ai::llama_server::LlamaServerManager;
use crate::ai::{DownloadManager, InferenceProvider};
use crate::apps::InstalledApp;
use crate::commands::OverlaySessionPayload;
use crate::language::detect_language;
use crate::logging::parse_log_level;
use crate::platform::{create_platform_bridge, PlatformBridge, SelectionBounds, SelectionContext};
use crate::profiles::match_profile;
use crate::settings::{load_settings, Settings};
use crate::snooze::SnoozeState;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tokio::sync::Mutex;

#[derive(Debug, Clone)]
pub struct OverlayAnchor {
    pub bounds: Option<SelectionBounds>,
    pub cursor: Option<(f64, f64)>,
}

pub struct AppState {
    pub config_dir: PathBuf,
    pub settings: Arc<Mutex<Settings>>,
    pub snooze: Arc<Mutex<SnoozeState>>,
    pub ai: LlamaServerManager,
    pub downloads: DownloadManager,
    pub idle_unload_secs: Arc<Mutex<Option<u64>>>,
    pub platform: Arc<dyn PlatformBridge>,
    pub last_overlay_anchor: Arc<std::sync::Mutex<Option<OverlayAnchor>>>,
    /// `true` while the overlay is showing only the passive Trigger Pill (non-activating).
    /// Becomes `false` as soon as the user opens the Action Menu or Diff Card so typing/Enter
    /// inside the active menu is never dismissed by the global keyboard watcher.
    pub overlay_in_pill_only: Arc<std::sync::atomic::AtomicBool>,
    pub installed_apps_cache: Arc<Mutex<Option<Vec<InstalledApp>>>>,
}

/// Show the pre-warmed overlay window without stealing focus from the user's active editor.
pub fn show_overlay_window(win: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        if let Err(err) = crate::platform::macos::MacOsBridge::show_overlay_nonactivating(win) {
            log::debug!("Non-activating overlay show failed ({err}); falling back to show()");
            let _ = win.show();
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = win.show();
    }
}

/// Position or re-position the overlay window for an explicit logical `(width, height)`
/// using the active selection/cursor anchor, clamping strictly inside the monitor work area
/// (excluding Dock / Menu Bar / Taskbar) so expanding from pill -> menu -> submenu -> diff
/// flips cleanly above bottom-edge inputs and never overflows off screen.
pub fn reposition_overlay_for_size(
    win: &WebviewWindow,
    anchor: Option<&OverlayAnchor>,
    target_size: (f64, f64),
) {
    #[cfg(target_os = "macos")]
    {
        let res = if let Some(a) = anchor {
            crate::platform::macos::MacOsBridge::position_overlay_with_size(
                win,
                a.bounds.as_ref(),
                a.cursor,
                target_size,
            )
        } else {
            crate::platform::macos::MacOsBridge::clamp_overlay_window_in_place(win, target_size)
        };
        if let Err(err) = res {
            log::debug!("macOS overlay reposition fallback: {err}");
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(target_os = "linux")]
        {
            if crate::platform::linux::is_hyprland_session() {
                let _ = crate::platform::linux::position_overlay_with_size(
                    win,
                    anchor.and_then(|a| a.bounds.as_ref()),
                    target_size,
                );
                return;
            }
        }
        if let Some(a) = anchor {
            position_overlay_for_selection(win, a.bounds.as_ref());
        }
        // Cross-platform safety clamp against the current monitor's work area
        if let (Ok(Some(monitor)), Ok(pos)) = (win.current_monitor(), win.outer_position()) {
            let scale = monitor.scale_factor().max(1.0);
            let wa = monitor.work_area();
            let min_x = wa.position.x as f64 / scale + 10.0;
            let min_y = wa.position.y as f64 / scale + 10.0;
            let max_x = ((wa.position.x as f64 + wa.size.width as f64) / scale
                - target_size.0
                - 10.0)
                .max(min_x);
            let max_y = ((wa.position.y as f64 + wa.size.height as f64) / scale
                - target_size.1
                - 10.0)
                .max(min_y);
            let cx = (pos.x as f64 / scale).clamp(min_x, max_x);
            let cy = (pos.y as f64 / scale).clamp(min_y, max_y);
            let _ = win.set_position(tauri::LogicalPosition::new(cx, cy));
        }
    }
}

/// Position the overlay window near the active selection bounds on the current OS.
pub fn position_overlay_for_selection(win: &WebviewWindow, bounds: Option<&SelectionBounds>) {
    #[cfg(target_os = "macos")]
    {
        if let Err(err) =
            crate::platform::macos::MacOsBridge::position_overlay_near_selection(win, bounds)
        {
            log::debug!("macOS overlay positioning fallback: {err}");
            let _ = win.center();
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Err(err) = crate::platform::windows::position_overlay_near_selection(win, bounds) {
            log::debug!("Windows overlay positioning fallback: {err}");
            let _ = win.center();
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Err(err) = crate::platform::linux::position_overlay_near_selection(win, bounds) {
            log::debug!("Linux overlay positioning fallback: {err}");
            let _ = win.center();
        }
    }
}

/// Validate and register the global hotkey, restoring the previous shortcut if registration fails.
pub fn apply_global_shortcut(
    app: &AppHandle,
    old_shortcut: Option<&str>,
    new_shortcut: &str,
) -> Result<(), String> {
    let trimmed = new_shortcut.trim();
    if trimmed.is_empty() {
        return Err("Global shortcut cannot be empty".into());
    }

    let parsed: Shortcut = trimmed
        .parse()
        .map_err(|e| format!("Invalid global shortcut '{trimmed}': {e}"))?;

    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    if let Err(err) = gs.register(parsed) {
        if let Some(prev) = old_shortcut.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(prev_parsed) = prev.parse::<Shortcut>() {
                let _ = gs.register(prev_parsed);
            }
        }
        return Err(format!("Failed to register global shortcut '{trimmed}': {err}"));
    }

    Ok(())
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn rect_contains_point(rx: f64, ry: f64, rw: f64, rh: f64, px: f64, py: f64) -> bool {
    px >= rx && px <= rx + rw && py >= ry && py <= ry + rh
}

#[cfg(target_os = "macos")]
fn overlay_contains_logical_point(win: &WebviewWindow, x: f64, y: f64) -> bool {
    let scale = win.scale_factor().unwrap_or(1.0).max(1.0);
    let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) else {
        return false;
    };
    let rx = pos.x as f64 / scale;
    let ry = pos.y as f64 / scale;
    let rw = size.width as f64 / scale;
    let rh = size.height as f64 / scale;
    rect_contains_point(rx, ry, rw, rh, x, y)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn is_app_ignored(ignored_apps: &[String], app_id: Option<&str>) -> bool {
    let Some(id) = app_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let id_lower = id.to_ascii_lowercase();
    ignored_apps.iter().any(|ignored| {
        let pat = ignored.trim();
        !pat.is_empty() && id_lower.contains(&pat.to_ascii_lowercase())
    })
}

fn present_overlay_session(
    app: &AppHandle,
    selection: SelectionContext,
    settings: &Settings,
    start_in_menu: bool,
) {
    let matched_profile = match_profile(
        &settings.profiles,
        selection.app_id.as_deref(),
        selection.window_title.as_deref(),
    )
    .clone();
    let detected_language = detect_language(
        &selection.text,
        &settings.languages,
        matched_profile.default_translate_to.as_deref(),
    );

    let bounds = selection.bounds.clone();
    #[cfg(target_os = "macos")]
    let cursor = crate::platform::macos::MacOsBridge::current_cursor_position();
    #[cfg(not(target_os = "macos"))]
    let cursor: Option<(f64, f64)> = None;

    let anchor = OverlayAnchor {
        bounds: bounds.clone(),
        cursor,
    };
    if let Ok(mut guard) = app.state::<AppState>().last_overlay_anchor.lock() {
        *guard = Some(anchor.clone());
    }
    app.state::<AppState>()
        .overlay_in_pill_only
        .store(!start_in_menu, std::sync::atomic::Ordering::Relaxed);

    let payload = OverlaySessionPayload {
        selection,
        detected_language,
        matched_profile,
        start_in_menu,
    };

    if let Some(win) = app.get_webview_window("overlay") {
        let (init_w, init_h) = if start_in_menu {
            (258.0, 284.0)
        } else {
            (62.0, 62.0)
        };
        let _ = win.set_size(Size::Logical(LogicalSize::new(init_w, init_h)));
        reposition_overlay_for_size(&win, Some(&anchor), (init_w, init_h));
        if start_in_menu {
            let _ = win.show();
            let _ = win.set_focus();
        } else {
            show_overlay_window(&win);
        }
        let _ = app.emit("itzam://session", payload);
    }
}

fn trigger_overlay_from_hotkey(app: &AppHandle) {
    let app_handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app_handle.state::<AppState>();
        let platform = state.platform.clone();

        let captured = tokio::task::spawn_blocking(move || {
            #[cfg(target_os = "macos")]
            {
                let _ = &platform;
                crate::platform::macos::MacOsBridge::capture_selection_with_clipboard_fallback()
            }
            #[cfg(not(target_os = "macos"))]
            {
                platform.capture_selection()
            }
        })
        .await;
        match captured {
            Ok(Ok(Some(selection))) if !selection.text.trim().is_empty() => {
                let settings = state.settings.lock().await.clone();
                present_overlay_session(&app_handle, selection, &settings, true);
            }
            Ok(Ok(_)) => {
                log::debug!("Global shortcut pressed with no selected text");
            }
            Ok(Err(err)) => {
                log::warn!("Selection capture on global shortcut failed: {err}");
            }
            Err(err) => {
                log::warn!("Selection capture task join error: {err}");
            }
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let config_dir = dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("itzam");
    let initial_settings = load_settings(&config_dir);
    let log_level = parse_log_level(&initial_settings.general.log_level);

    let ai = LlamaServerManager::new();
    let downloads = DownloadManager::new();
    let idle_unload_secs = Arc::new(Mutex::new(initial_settings.models.idle_unload_secs));
    let platform: Arc<dyn PlatformBridge> = Arc::from(create_platform_bridge());

    let state = AppState {
        config_dir,
        settings: Arc::new(Mutex::new(initial_settings.clone())),
        snooze: Arc::new(Mutex::new(SnoozeState::default())),
        ai: ai.clone(),
        downloads,
        idle_unload_secs: idle_unload_secs.clone(),
        platform,
        last_overlay_anchor: Arc::new(std::sync::Mutex::new(None)),
        overlay_in_pill_only: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        installed_apps_cache: Arc::new(Mutex::new(None)),
    };

    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log_level)
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        trigger_overlay_from_hotkey(app);
                    }
                })
                .build(),
        )
        .manage(state)
        .setup(move |app| {
            log::info!("Itzam v0.1.0 starting up (pre-warmed overlay architecture)");

            // Attach AppHandle for live `itzam://runtime-status` events and cache initial settings
            ai.set_app_handle(app.handle().clone());
            {
                let ai_sync = ai.clone();
                let init_models = initial_settings.models.clone();
                tauri::async_runtime::spawn(async move {
                    ai_sync.sync_settings(&init_models).await;
                });
            }

            // Start Superwhisper-style idle model unload reaper
            ai.spawn_idle_reaper(idle_unload_secs.clone());

            // Configure the pre-warmed overlay window as non-activating / floating
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if let Some(overlay_win) = app.get_webview_window("overlay") {
                #[cfg(target_os = "macos")]
                if let Err(err) =
                    crate::platform::macos::MacOsBridge::configure_overlay_panel(&overlay_win)
                {
                    log::warn!("Failed to configure macOS non-activating overlay panel: {err}");
                }

                #[cfg(target_os = "windows")]
                if let Err(err) =
                    crate::platform::windows::configure_overlay_window(&overlay_win)
                {
                    log::warn!("Failed to configure Windows non-activating overlay window: {err}");
                }
            }

            // Register initial global shortcut
            if let Err(err) = apply_global_shortcut(
                app.handle(),
                None,
                &initial_settings.trigger.global_shortcut,
            ) {
                log::warn!("Initial global shortcut registration skipped: {err}");
            }

            // Start Linux / Omarchy Unix socket listener (`itzam --trigger`) for Hyprland bindings
            #[cfg(target_os = "linux")]
            {
                let sock_app = app.handle().clone();
                if let Err(err) = crate::platform::linux::start_trigger_socket_listener(Box::new(
                    move || {
                        trigger_overlay_from_hotkey(&sock_app);
                    },
                )) {
                    log::warn!("Failed to start Linux trigger socket listener: {err}");
                }
            }

            // Start macOS native background selection watcher (CGEventTap + debounce + outside-click dismiss)
            #[cfg(target_os = "macos")]
            {
                let watcher_app = app.handle().clone();
                if let Err(err) = crate::platform::macos::MacOsBridge::start_selection_watcher(
                    Box::new(move |signal| {
                        use crate::platform::macos::WatcherSignal;
                        let app_handle = watcher_app.clone();
                        match signal {
                            WatcherSignal::PointerDown { x, y } => {
                                if let Some(win) = app_handle.get_webview_window("overlay") {
                                    if win.is_visible().unwrap_or(false) {
                                        let inside = overlay_contains_logical_point(&win, x, y);
                                        if !inside {
                                            // User clicked outside the floating overlay -> dismiss immediately
                                            // without stealing focus from whatever they clicked.
                                            let _ = win.hide();
                                        }
                                    }
                                }
                            }
                            WatcherSignal::TypingKeyDown => {
                                let state = app_handle.state::<AppState>();
                                let pill_only = state
                                    .overlay_in_pill_only
                                    .load(std::sync::atomic::Ordering::Relaxed);
                                if !pill_only {
                                    // Never dismiss an open Action Menu or Diff Card on keystrokes.
                                    return;
                                }
                                if let Some(win) = app_handle.get_webview_window("overlay") {
                                    if win.is_visible().unwrap_or(false)
                                        && !crate::platform::macos::MacOsBridge::is_itzam_focused_app()
                                    {
                                        // User resumed typing in their external editor -> dismiss passive pill.
                                        let _ = win.hide();
                                    }
                                }
                            }
                            WatcherSignal::Selection(selection) => {
                                tauri::async_runtime::spawn(async move {
                                    if selection.text.trim().is_empty() {
                                        return;
                                    }
                                    let state = app_handle.state::<AppState>();
                                    let settings = state.settings.lock().await.clone();
                                    if !settings.trigger.enabled {
                                        log::debug!("Watcher ignored selection: trigger disabled");
                                        return;
                                    }
                                    if is_app_ignored(
                                        &settings.trigger.ignored_apps,
                                        selection.app_id.as_deref(),
                                    ) {
                                        log::debug!(
                                            "Watcher ignored selection: app {:?} in ignored_apps",
                                            selection.app_id
                                        );
                                        return;
                                    }
                                    let suppressed = state
                                        .snooze
                                        .lock()
                                        .await
                                        .is_suppressed(selection.app_id.as_deref());
                                    if suppressed {
                                        log::debug!(
                                            "Watcher ignored selection: snoozed for {:?}",
                                            selection.app_id
                                        );
                                        return;
                                    }
                                    let should_show = if selection.is_editable {
                                        settings.trigger.auto_show_editable
                                            || settings.trigger.auto_show_all_apps
                                    } else {
                                        settings.trigger.auto_show_all_apps
                                    };
                                    if !should_show {
                                        log::debug!(
                                            "Watcher ignored selection: editable={} auto_show_editable={} auto_show_all={}",
                                            selection.is_editable,
                                            settings.trigger.auto_show_editable,
                                            settings.trigger.auto_show_all_apps
                                        );
                                        return;
                                    }

                                    present_overlay_session(&app_handle, selection, &settings, false);
                                });
                            }
                        }
                    }),
                ) {
                    log::warn!("Failed to start macOS selection watcher: {err}");
                }
            }

            // Build system tray / menu bar menu
            let open_settings =
                MenuItem::with_id(app, "open_settings", "Open Settings…", true, None::<&str>)?;
            let preview_overlay =
                MenuItem::with_id(app, "preview_overlay", "Preview Overlay HUD", true, None::<&str>)?;
            let unload_model =
                MenuItem::with_id(app, "unload_model", "Unload Local Model", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Itzam", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&open_settings, &preview_overlay, &unload_model, &sep, &quit],
            )?;

            let mut tray_builder = TrayIconBuilder::with_id("itzam-tray")
                .menu(&menu)
                .tooltip("Itzam — Local Writing Assistant")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open_settings" => {
                        if let Some(win) = app.get_webview_window("settings") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "preview_overlay" => {
                        if let Some(win) = app.get_webview_window("overlay") {
                            let _ = win.center();
                            show_overlay_window(&win);
                            let _ = app.emit("itzam://trigger-demo", ());
                        }
                    }
                    "unload_model" => {
                        let state = app.state::<AppState>();
                        let ai = state.ai.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = ai.unload().await;
                        });
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                });

            let tray_icon = tauri::include_image!("./icons/tray-template.png");
            #[cfg(target_os = "macos")]
            {
                tray_builder = tray_builder.icon_templated(tray_icon);
            }
            #[cfg(not(target_os = "macos"))]
            {
                tray_builder = tray_builder.icon(tray_icon);
            }
            tray_builder.build(app)?;

            // Show Settings window on first launch so user sees onboarding / Model Library
            if !initial_settings.general.onboarding_completed {
                if let Some(win) = app.get_webview_window("settings") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::update_settings,
            commands::get_history,
            commands::record_history_entry,
            commands::delete_history_entry,
            commands::clear_history,
            commands::copy_text,
            commands::list_installed_apps,
            commands::get_catalog,
            commands::get_hardware_recommendation,
            commands::get_runtime_info,
            commands::prewarm_model,
            commands::unload_model,
            commands::download_model,
            commands::cancel_download,
            commands::delete_model,
            commands::install_llama_server,
            commands::detect_local_servers,
            commands::get_accessibility_status,
            commands::open_accessibility_settings,
            commands::request_accessibility_prompt,
            commands::install_hyprland_config,
            commands::set_launch_at_login,
            commands::update_global_shortcut,
            commands::get_log_dir,
            commands::open_log_dir,
            commands::resize_overlay,
            commands::get_snooze_status,
            commands::snooze_global,
            commands::snooze_app,
            commands::turn_off_everywhere,
            commands::detect_text_context,
            commands::run_rewrite,
            commands::run_refine,
            commands::apply_suggestion,
            commands::hide_overlay,
            commands::show_settings,
            commands::open_demo_overlay,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Itzam");
}

#[cfg(test)]
mod tests {
    use super::is_app_ignored;

    #[test]
    fn ignored_apps_matches_case_insensitively_and_skips_blanks() {
        let ignored = vec![
            "com.apple.Terminal".to_string(),
            "1password".to_string(),
            "   ".to_string(),
        ];

        assert!(is_app_ignored(&ignored, Some("com.apple.terminal")));
        assert!(is_app_ignored(&ignored, Some("com.1Password.1password")));
        assert!(!is_app_ignored(&ignored, Some("com.tinyspeck.slackmacgap")));
        assert!(!is_app_ignored(&ignored, None));
        assert!(!is_app_ignored(&ignored, Some("")));
    }
}
