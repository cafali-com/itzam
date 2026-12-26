pub mod ai;
pub mod apps;
pub mod commands;
pub mod history;
pub mod i18n;
pub mod language;
pub mod logging;
pub mod platform;
pub mod profiles;
pub mod settings;
pub mod snooze;
pub mod updater;
pub mod website;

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
    pub last_overlay_shown_at: Arc<std::sync::Mutex<Option<std::time::Instant>>>,
    pub installed_apps_cache: Arc<Mutex<Option<Vec<InstalledApp>>>>,
    pub just_updated_from: Arc<std::sync::Mutex<Option<String>>>,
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
                    anchor.and_then(|a| a.cursor),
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

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn tint_template_image(
    template: &tauri::image::Image<'_>,
    rgb: (u8, u8, u8),
) -> tauri::image::Image<'static> {
    let mut rgba = template.rgba().to_vec();
    for px in rgba.chunks_exact_mut(4) {
        if px[3] > 0 {
            px[0] = rgb.0;
            px[1] = rgb.1;
            px[2] = rgb.2;
        }
    }
    tauri::image::Image::new_owned(rgba, template.width(), template.height())
}

#[cfg_attr(not(any(target_os = "macos", target_os = "linux")), allow(dead_code))]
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
    #[cfg(target_os = "linux")]
    let cursor = crate::platform::linux::current_cursor_position();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let cursor: Option<(f64, f64)> = None;

    let anchor = OverlayAnchor {
        bounds: bounds.clone(),
        cursor,
    };
    #[cfg(target_os = "linux")]
    crate::platform::linux::reset_hyprland_overlay_origin();

    if let Ok(mut guard) = app.state::<AppState>().last_overlay_anchor.lock() {
        *guard = Some(anchor.clone());
    }
    if let Ok(mut guard) = app.state::<AppState>().last_overlay_shown_at.lock() {
        *guard = Some(std::time::Instant::now());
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
            (274.0, 290.0)
        } else {
            (64.0, 64.0)
        };
        #[cfg(target_os = "linux")]
        let _ = win.set_resizable(true);
        let _ = win.set_size(Size::Logical(LogicalSize::new(init_w, init_h)));
        #[cfg(not(target_os = "linux"))]
        reposition_overlay_for_size(&win, Some(&anchor), (init_w, init_h));
        if start_in_menu {
            let _ = win.show();
            let _ = win.set_focus();
            #[cfg(target_os = "linux")]
            crate::platform::linux::hyprland_focus_overlay();
        } else {
            show_overlay_window(&win);
        }
        #[cfg(target_os = "linux")]
        {
            let _ = win.set_resizable(true);
            let _ = win.set_size(Size::Logical(LogicalSize::new(init_w, init_h)));
            reposition_overlay_for_size(&win, Some(&anchor), (init_w, init_h));
            let win_later = win.clone();
            let anchor_later = anchor.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(45)).await;
                let _ = win_later.set_resizable(true);
                let _ = win_later.set_size(Size::Logical(LogicalSize::new(init_w, init_h)));
                reposition_overlay_for_size(&win_later, Some(&anchor_later), (init_w, init_h));
                if start_in_menu {
                    crate::platform::linux::hyprland_focus_overlay();
                }
            });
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
    let settings_existed = crate::settings::settings_file_path(&config_dir).exists();
    let mut initial_settings = load_settings(&config_dir);
    let just_updated_from =
        crate::settings::detect_and_record_upgrade(&config_dir, &mut initial_settings, settings_existed);
    let log_level = parse_log_level(&initial_settings.general.log_level);

    let ai = LlamaServerManager::new();
    let downloads = DownloadManager::new();
    let idle_unload_secs = Arc::new(Mutex::new(initial_settings.models.idle_unload_secs));
    let platform: Arc<dyn PlatformBridge> = Arc::from(create_platform_bridge());
    let platform_for_setup = platform.clone();
    let just_updated_flag = just_updated_from.is_some();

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
        last_overlay_shown_at: Arc::new(std::sync::Mutex::new(None)),
        installed_apps_cache: Arc::new(Mutex::new(None)),
        just_updated_from: Arc::new(std::sync::Mutex::new(just_updated_from)),
    };

    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log_level)
                .build(),
        )
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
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
            log::info!(
                "Itzam v{} starting up (pre-warmed overlay architecture)",
                env!("CARGO_PKG_VERSION")
            );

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

            // Quietly check for updates shortly after startup if enabled
            if initial_settings.general.auto_check_updates {
                let update_app = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(8)).await;
                    match crate::updater::check_for_updates(&update_app).await {
                        Ok(res) if res.available => {
                            log::info!(
                                "Itzam update available: v{} (current v{})",
                                res.version.as_deref().unwrap_or("unknown"),
                                res.current_version
                            );
                        }
                        Ok(_) => {
                            log::debug!("Itzam is up to date");
                        }
                        Err(err) => {
                            log::debug!("Background update check skipped: {err}");
                        }
                    }
                });
            }

            // Configure the pre-warmed overlay window as non-activating / floating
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

                // On Linux/Wayland, GTK3 locks xdg_toplevel min/max size when `resizable: false`,
                // which blocks shrinking/growing between pill (62x62), menu (274x290), and diff (462x330).
                #[cfg(target_os = "linux")]
                {
                    let _ = overlay_win.set_resizable(true);
                    let dismiss_app = app.handle().clone();
                    overlay_win.on_window_event(move |event| {
                        if let tauri::WindowEvent::Focused(false) = event {
                            let state = dismiss_app.state::<AppState>();
                            let recently_shown = state
                                .last_overlay_shown_at
                                .lock()
                                .ok()
                                .and_then(|g| *g)
                                .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(260));
                            if !recently_shown {
                                if let Some(win) = dismiss_app.get_webview_window("overlay") {
                                    if win.is_visible().unwrap_or(false) {
                                        let _ = win.hide();
                                    }
                                }
                            }
                        }
                    });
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

            // Start Linux / Omarchy Unix socket listener (`itzam --trigger` + Omarchy panel IPC)
            // + Wayland/X11 primary-selection & focus/workspace dismiss watchers
            // + XDG Desktop Portal GlobalShortcuts on non-Hyprland Wayland (GNOME 48+, KDE Plasma 6)
            #[cfg(target_os = "linux")]
            {
                if crate::platform::linux::detect_display_server()
                    == crate::platform::linux::DisplayServer::Wayland
                    && !crate::platform::linux::is_hyprland_session()
                {
                    let portal_app = app.handle().clone();
                    crate::platform::linux_portal::start_global_shortcuts_portal(
                        initial_settings.trigger.global_shortcut.clone(),
                        std::sync::Arc::new(move || {
                            trigger_overlay_from_hotkey(&portal_app);
                        }),
                    );
                }

                let sock_app = app.handle().clone();
                if let Err(err) = crate::platform::linux::start_trigger_socket_listener(Box::new(
                    move |cmd| match cmd {
                        "trigger" => {
                            trigger_overlay_from_hotkey(&sock_app);
                            Some("ok".into())
                        }
                        "settings" => {
                            if let Some(win) = sock_app.get_webview_window("settings") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                            Some("ok".into())
                        }
                        "preview" => {
                            let app_for_demo = sock_app.clone();
                            tauri::async_runtime::spawn(async move {
                                let state = app_for_demo.state::<AppState>();
                                let settings = state.settings.lock().await.clone();
                                let sample = "Let's say that I want to build something really similar to Superhuman Go.";
                                let profile = match_profile(
                                    &settings.profiles,
                                    Some("com.tinyspeck.slackmacgap"),
                                    None,
                                )
                                .clone();
                                let detected = detect_language(
                                    sample,
                                    &settings.languages,
                                    profile.default_translate_to.as_deref(),
                                );
                                let selection = SelectionContext {
                                    text: sample.into(),
                                    is_editable: true,
                                    bounds: None,
                                    app_id: Some("com.tinyspeck.slackmacgap".into()),
                                    app_name: Some("Slack".into()),
                                    window_title: Some("Slack | #general".into()),
                                };
                                let _ = detected;
                                present_overlay_session(&app_for_demo, selection, &settings, true);
                            });
                            Some("ok".into())
                        }
                        "unload" => {
                            let ai_ref = sock_app.state::<AppState>().ai.clone();
                            tauri::async_runtime::spawn(async move {
                                let _ = ai_ref.unload().await;
                            });
                            Some("ok".into())
                        }
                        "toggle-enabled" => {
                            let app_ref = sock_app.clone();
                            let enabled = tauri::async_runtime::block_on(async move {
                                let state = app_ref.state::<AppState>();
                                let updated = {
                                    let mut guard = state.settings.lock().await;
                                    guard.trigger.enabled = !guard.trigger.enabled;
                                    let _ = crate::settings::save_settings(&state.config_dir, &guard);
                                    guard.clone()
                                };
                                let _ = app_ref.emit("itzam://settings-updated", &updated);
                                updated.trigger.enabled
                            });
                            Some(format!("{{\"enabled\":{enabled}}}"))
                        }
                        "quit" => {
                            let app_ref = sock_app.clone();
                            tauri::async_runtime::spawn(async move {
                                tokio::time::sleep(std::time::Duration::from_millis(40)).await;
                                app_ref.exit(0);
                            });
                            Some("ok".into())
                        }
                        "status" => {
                            let app_ref = sock_app.clone();
                            let json = tauri::async_runtime::block_on(async move {
                                let state = app_ref.state::<AppState>();
                                let settings = state.settings.lock().await.clone();
                                let runtime = state.ai.runtime_info(&settings.models).await;
                                let snooze = state.snooze.lock().await.status();
                                let catalog = crate::ai::catalog::curated_catalog(&settings.models);
                                let model_name = match settings.models.provider {
                                    crate::settings::ProviderKind::LocalLlama => catalog
                                        .iter()
                                        .find(|m| m.id == settings.models.active_model_id)
                                        .map(|m| m.name.clone())
                                        .unwrap_or_else(|| settings.models.active_model_id.clone()),
                                    _ => settings
                                        .models
                                        .external_model_name
                                        .clone()
                                        .unwrap_or_else(|| runtime.provider.clone()),
                                };
                                serde_json::json!({
                                    "running": true,
                                    "enabled": settings.trigger.enabled,
                                    "provider": runtime.provider,
                                    "model_name": model_name,
                                    "runtime_status": runtime.status,
                                    "shortcut": crate::platform::linux::format_shortcut_display(&settings.trigger.global_shortcut),
                                    "snoozed": snooze.global_snoozed,
                                })
                                .to_string()
                            });
                            Some(json)
                        }
                        _ => None,
                    },
                )) {
                    log::warn!("Failed to start Linux trigger socket listener: {err}");
                }

                let watcher_app = app.handle().clone();
                if let Err(err) = crate::platform::linux::start_selection_watcher(Box::new(
                    move |signal| {
                        use crate::platform::linux::LinuxWatcherSignal;
                        let app_handle = watcher_app.clone();
                        match signal {
                            LinuxWatcherSignal::WorkspaceChanged => {
                                if let Some(win) = app_handle.get_webview_window("overlay") {
                                    if win.is_visible().unwrap_or(false) {
                                        let _ = win.hide();
                                    }
                                }
                            }
                            LinuxWatcherSignal::WindowChanged => {
                                let state = app_handle.state::<AppState>();
                                let pill_only = state
                                    .overlay_in_pill_only
                                    .load(std::sync::atomic::Ordering::Relaxed);
                                // Do not dismiss the passive Trigger Pill on Hyprland `follow_mouse`
                                // hover changes so users can travel across splits to click it after
                                // `Super + A`; only dismiss focused Menu / Diff cards.
                                if pill_only {
                                    return;
                                }
                                let recently_shown = state
                                    .last_overlay_shown_at
                                    .lock()
                                    .ok()
                                    .and_then(|g| *g)
                                    .is_some_and(|t| {
                                        t.elapsed() < std::time::Duration::from_millis(260)
                                    });
                                if !recently_shown {
                                    if let Some(win) = app_handle.get_webview_window("overlay") {
                                        if win.is_visible().unwrap_or(false) {
                                            let _ = win.hide();
                                        }
                                    }
                                }
                            }
                            LinuxWatcherSignal::ClearPill => {
                                let state = app_handle.state::<AppState>();
                                if state
                                    .overlay_in_pill_only
                                    .load(std::sync::atomic::Ordering::Relaxed)
                                {
                                    if let Some(win) = app_handle.get_webview_window("overlay") {
                                        if win.is_visible().unwrap_or(false) {
                                            let _ = win.hide();
                                        }
                                    }
                                }
                            }
                            LinuxWatcherSignal::Selection(selection) => {
                                tauri::async_runtime::spawn(async move {
                                    if selection.text.trim().is_empty() {
                                        return;
                                    }
                                    let state = app_handle.state::<AppState>();
                                    let settings = state.settings.lock().await.clone();
                                    if !settings.trigger.enabled {
                                        return;
                                    }
                                    if is_app_ignored(
                                        &settings.trigger.ignored_apps,
                                        selection.app_id.as_deref(),
                                    ) {
                                        return;
                                    }
                                    let suppressed = state
                                        .snooze
                                        .lock()
                                        .await
                                        .is_suppressed(selection.app_id.as_deref());
                                    if suppressed {
                                        return;
                                    }
                                    let should_show = if selection.is_editable {
                                        settings.trigger.auto_show_editable
                                            || settings.trigger.auto_show_all_apps
                                    } else {
                                        settings.trigger.auto_show_all_apps
                                    };
                                    if !should_show {
                                        return;
                                    }
                                    present_overlay_session(&app_handle, selection, &settings, false);
                                });
                            }
                        }
                    },
                )) {
                    log::warn!("Failed to start Linux Wayland selection watcher: {err}");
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

            // Build system tray / menu bar menu (localized to active UI language)
            let tray_locale = crate::i18n::resolve_ui_locale(&initial_settings.general.ui_language);
            let tl = crate::i18n::tray_labels(tray_locale);
            let open_settings =
                MenuItem::with_id(app, "open_settings", tl.open_settings, true, None::<&str>)?;
            let preview_overlay =
                MenuItem::with_id(app, "preview_overlay", tl.preview_overlay, true, None::<&str>)?;
            let unload_model =
                MenuItem::with_id(app, "unload_model", tl.unload_model, true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", tl.quit, true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[&open_settings, &preview_overlay, &unload_model, &sep, &quit],
            )?;

            let mut tray_builder = TrayIconBuilder::with_id("itzam-tray")
                .menu(&menu)
                .tooltip(tl.tooltip)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open_settings" => {
                        if let Some(win) = app.get_webview_window("settings") {
                            let _ = win.show();
                            let _ = win.set_focus();
                        }
                    }
                    "preview_overlay" => {
                        if let Some(win) = app.get_webview_window("overlay") {
                            let _ = win.set_size(Size::Logical(LogicalSize::new(62.0, 62.0)));
                            #[cfg(not(target_os = "linux"))]
                            let _ = win.center();
                            show_overlay_window(&win);
                            #[cfg(target_os = "linux")]
                            {
                                reposition_overlay_for_size(&win, None, (62.0, 62.0));
                                let win_later = win.clone();
                                tauri::async_runtime::spawn(async move {
                                    tokio::time::sleep(std::time::Duration::from_millis(35)).await;
                                    reposition_overlay_for_size(&win_later, None, (62.0, 62.0));
                                });
                            }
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
                tray_builder.build(app)?;
            }
            #[cfg(target_os = "linux")]
            if !crate::platform::linux::has_omarchy_panel_plugin() {
                let initial_rgb = crate::platform::linux::detect_tray_icon_rgb();
                tray_builder = tray_builder
                    .title(tl.tooltip)
                    .icon(tint_template_image(&tray_icon, initial_rgb));
                let tray = tray_builder.build(app)?;

                // Keep the tray glyph synced with Omarchy theme changes (dark <-> light)
                if crate::platform::linux::omarchy_colors_toml_path().is_some() {
                    let template_rgba = tray_icon.rgba().to_vec();
                    let template_w = tray_icon.width();
                    let template_h = tray_icon.height();
                    let _ = std::thread::Builder::new()
                        .name("itzam-omarchy-tray-theme".into())
                        .spawn(move || {
                            let template = tauri::image::Image::new_owned(
                                template_rgba,
                                template_w,
                                template_h,
                            );
                            let mut current_rgb = initial_rgb;
                            loop {
                                std::thread::sleep(std::time::Duration::from_secs(2));
                                let next_rgb = crate::platform::linux::detect_tray_icon_rgb();
                                if next_rgb != current_rgb {
                                    current_rgb = next_rgb;
                                    let _ = tray
                                        .set_icon(Some(tint_template_image(&template, next_rgb)));
                                }
                            }
                        });
                }
            }
            #[cfg(all(not(target_os = "macos"), not(target_os = "linux")))]
            {
                tray_builder = tray_builder.icon(tint_template_image(&tray_icon, (255, 255, 255)));
                tray_builder.build(app)?;
            }

            // Show Settings window on first launch, right after an auto-update,
            // or on macOS whenever Accessibility permission is missing so the user isn't left guessing.
            #[cfg(target_os = "macos")]
            let missing_macos_ax = !platform_for_setup.check_accessibility().granted;
            #[cfg(not(target_os = "macos"))]
            let missing_macos_ax = {
                let _ = &platform_for_setup;
                false
            };

            if !initial_settings.general.onboarding_completed
                || just_updated_flag
                || missing_macos_ax
            {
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
            commands::get_updater_info,
            commands::dismiss_update_banner,
            commands::check_for_updates,
            commands::install_update,
            commands::install_hyprland_config,
            commands::set_launch_at_login,
            commands::update_global_shortcut,
            commands::get_log_dir,
            commands::open_log_dir,
            commands::open_website_page,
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
    use super::{is_app_ignored, tint_template_image};

    #[test]
    fn tint_template_image_recolors_visible_pixels_and_preserves_alpha() {
        let raw = vec![
            0, 0, 0, 0, // transparent pixel
            0, 0, 0, 128, // semi-transparent edge pixel
            0, 0, 0, 255, // opaque glyph pixel
            10, 20, 30, 0, // transparent pixel with nonzero rgb
        ];
        let img = tauri::image::Image::new_owned(raw, 2, 2);
        let tinted = tint_template_image(&img, (0xdd, 0xf7, 0xff));
        assert_eq!(
            tinted.rgba(),
            &[
                0, 0, 0, 0,
                0xdd, 0xf7, 0xff, 128,
                0xdd, 0xf7, 0xff, 255,
                10, 20, 30, 0,
            ]
        );
    }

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
