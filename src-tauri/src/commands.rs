use crate::ai::catalog::{curated_catalog, CatalogModel};
use crate::ai::prompts::{build_refine_prompts, build_rewrite_prompts};
use crate::ai::{
    detect_hardware_recommendation, detect_local_servers as discover_local_servers,
    install_llama_server as run_install_llama_server, DetectedServer, HardwareRecommendation,
    InferenceProvider, ModelRuntimeInfo, RefineRequest, RewriteRequest, StreamChunkEvent,
};
use crate::apps::{discover_installed_apps, InstalledApp};
use crate::history::{
    append_entry, load_history, prune_entries, save_history, HistoryStoreData,
};
use crate::language::{detect_language, DetectedLanguage};
use crate::logging::default_log_dir;
use crate::platform::{AccessibilityStatus, ApplyOutcome, SelectionContext};
use crate::profiles::match_profile;
use crate::settings::{save_settings, ContextProfile, Settings};
use crate::snooze::SnoozeStatus;
use crate::updater::{UpdateCheckResult, UpdaterEnvironment};
use crate::website::{self, WebsitePage};
use crate::{apply_global_shortcut, show_overlay_window, AppState};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State};
use tauri_plugin_autostart::ManagerExt as AutostartExt;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlaySessionPayload {
    pub selection: SelectionContext,
    pub detected_language: DetectedLanguage,
    pub matched_profile: ContextProfile,
    pub start_in_menu: bool,
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    Ok(state.settings.lock().await.clone())
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    new_settings: Settings,
) -> Result<Settings, String> {
    save_settings(&state.config_dir, &new_settings)?;
    *state.idle_unload_secs.lock().await = new_settings.models.idle_unload_secs;
    *state.settings.lock().await = new_settings.clone();
    state.ai.sync_settings(&new_settings.models).await;

    // Immediately enforce any tightened retention policy (e.g. Off or 5 days)
    let history = load_history(&state.config_dir, new_settings.general.history_retention);
    let _ = app.emit("itzam://history-updated", &history);

    state
        .ai
        .emit_runtime_status(Some(&new_settings.models))
        .await;
    let _ = app.emit("itzam://settings-updated", &new_settings);
    log::info!("Settings updated (schema v{})", new_settings.version);
    Ok(new_settings)
}

#[tauri::command]
pub async fn get_history(state: State<'_, AppState>) -> Result<HistoryStoreData, String> {
    let retention = state.settings.lock().await.general.history_retention;
    Ok(load_history(&state.config_dir, retention))
}

#[tauri::command]
pub async fn record_history_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    app_id: Option<String>,
    app_name: Option<String>,
    action_label: String,
    profile_name: String,
    original_text: String,
    revised_text: String,
    is_translation: bool,
) -> Result<HistoryStoreData, String> {
    let retention = state.settings.lock().await.general.history_retention;
    let data = append_entry(
        &state.config_dir,
        retention,
        app_id,
        app_name,
        action_label,
        profile_name,
        original_text,
        revised_text,
        is_translation,
    )?;
    let _ = app.emit("itzam://history-updated", &data);
    Ok(data)
}

#[tauri::command]
pub async fn delete_history_entry(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<HistoryStoreData, String> {
    let retention = state.settings.lock().await.general.history_retention;
    let mut data = load_history(&state.config_dir, retention);
    data.entries.retain(|e| e.id != id);
    prune_entries(&mut data.entries, retention, chrono::Utc::now());
    save_history(&state.config_dir, &data)?;
    let _ = app.emit("itzam://history-updated", &data);
    Ok(data)
}

#[tauri::command]
pub async fn clear_history(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<HistoryStoreData, String> {
    let retention = state.settings.lock().await.general.history_retention;
    let mut data = load_history(&state.config_dir, retention);
    data.entries.clear();
    save_history(&state.config_dir, &data)?;
    let _ = app.emit("itzam://history-updated", &data);
    Ok(data)
}

#[tauri::command]
pub async fn copy_text(state: State<'_, AppState>, text: String) -> Result<(), String> {
    let platform = state.platform.clone();
    tokio::task::spawn_blocking(move || platform.copy_to_clipboard(&text))
        .await
        .map_err(|e| format!("copy_text join error: {e}"))?
}

#[tauri::command]
pub async fn list_installed_apps(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<Vec<InstalledApp>, String> {
    if !refresh.unwrap_or(false) {
        if let Some(cached) = state.installed_apps_cache.lock().await.clone() {
            return Ok(cached);
        }
    }
    let apps = tokio::task::spawn_blocking(discover_installed_apps)
        .await
        .map_err(|e| format!("discover_installed_apps failed: {e}"))?;
    *state.installed_apps_cache.lock().await = Some(apps.clone());
    Ok(apps)
}

#[tauri::command]
pub async fn get_catalog(state: State<'_, AppState>) -> Result<Vec<CatalogModel>, String> {
    let settings = state.settings.lock().await;
    Ok(curated_catalog(&settings.models))
}

#[tauri::command]
pub async fn get_hardware_recommendation() -> Result<HardwareRecommendation, String> {
    Ok(detect_hardware_recommendation())
}

#[tauri::command]
pub async fn get_runtime_info(state: State<'_, AppState>) -> Result<ModelRuntimeInfo, String> {
    let settings = state.settings.lock().await;
    Ok(state.ai.runtime_info(&settings.models).await)
}

#[tauri::command]
pub async fn prewarm_model(state: State<'_, AppState>) -> Result<(), String> {
    let model_settings = state.settings.lock().await.models.clone();
    let ai = state.ai.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = ai.prewarm(&model_settings).await {
            log::debug!("Background prewarm skipped/failed: {err}");
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn unload_model(state: State<'_, AppState>) -> Result<(), String> {
    state.ai.unload().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_model(
    app: AppHandle,
    state: State<'_, AppState>,
    model_id: String,
) -> Result<String, String> {
    let model_settings = state.settings.lock().await.models.clone();
    state
        .downloads
        .download_model(app, model_settings, model_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn cancel_download(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let _ = state.downloads.cancel_download(&id).await;
    Ok(())
}

#[tauri::command]
pub async fn delete_model(state: State<'_, AppState>, model_id: String) -> Result<(), String> {
    let model_settings = state.settings.lock().await.models.clone();
    state
        .downloads
        .delete_managed_model(&model_settings, &model_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn install_llama_server(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    run_install_llama_server(app, state.downloads.clone())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn detect_local_servers() -> Result<Vec<DetectedServer>, String> {
    Ok(discover_local_servers().await)
}

#[tauri::command]
pub async fn get_accessibility_status(
    state: State<'_, AppState>,
) -> Result<AccessibilityStatus, String> {
    Ok(state.platform.check_accessibility())
}

#[tauri::command]
pub async fn open_accessibility_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        crate::platform::macos::MacOsBridge::open_accessibility_settings()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(())
    }
}

#[tauri::command]
pub async fn request_accessibility_prompt(
    state: State<'_, AppState>,
) -> Result<AccessibilityStatus, String> {
    #[cfg(target_os = "macos")]
    {
        let _ = state;
        Ok(crate::platform::macos::MacOsBridge::request_accessibility_prompt())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(state.platform.check_accessibility())
    }
}

#[tauri::command]
pub async fn set_launch_at_login(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<Settings, String> {
    let autostart = app.autolaunch();
    if enabled {
        autostart
            .enable()
            .map_err(|e| format!("Failed to enable launch at login: {e}"))?;
    } else {
        autostart
            .disable()
            .map_err(|e| format!("Failed to disable launch at login: {e}"))?;
    }

    let updated = {
        let mut settings = state.settings.lock().await;
        settings.general.launch_at_login = enabled;
        save_settings(&state.config_dir, &settings)?;
        settings.clone()
    };

    let _ = app.emit("itzam://settings-updated", &updated);
    log::info!("Launch at login set to {enabled}");
    Ok(updated)
}

#[tauri::command]
pub async fn update_global_shortcut(
    app: AppHandle,
    state: State<'_, AppState>,
    shortcut: String,
) -> Result<Settings, String> {
    let trimmed = shortcut.trim().to_string();
    let previous = state.settings.lock().await.trigger.global_shortcut.clone();

    #[cfg(target_os = "linux")]
    if crate::platform::linux::is_hyprland_session() {
        if trimmed.is_empty() {
            return Err("Global shortcut cannot be empty".into());
        }
        crate::platform::linux::install_hyprland_config_for_shortcut(&trimmed)?;
    } else {
        apply_global_shortcut(&app, Some(&previous), &trimmed)?;
    }

    #[cfg(not(target_os = "linux"))]
    apply_global_shortcut(&app, Some(&previous), &trimmed)?;

    let updated = {
        let mut settings = state.settings.lock().await;
        settings.trigger.global_shortcut = trimmed.clone();
        save_settings(&state.config_dir, &settings)?;
        settings.clone()
    };

    let _ = app.emit("itzam://settings-updated", &updated);
    log::info!("Global shortcut updated to '{trimmed}'");
    Ok(updated)
}

fn resolved_log_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .app_log_dir()
        .unwrap_or_else(|_| default_log_dir())
}

#[tauri::command]
pub fn get_updater_info(state: State<'_, AppState>) -> UpdaterEnvironment {
    let mut env = crate::updater::detect_updater_environment();
    if let Ok(guard) = state.just_updated_from.lock() {
        env.just_updated_from = guard.clone();
    }
    env
}

#[tauri::command]
pub fn dismiss_update_banner(state: State<'_, AppState>) {
    if let Ok(mut guard) = state.just_updated_from.lock() {
        *guard = None;
    }
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateCheckResult, String> {
    crate::updater::check_for_updates(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    crate::updater::install_update(&app).await
}

#[tauri::command]
pub async fn install_hyprland_config(state: State<'_, AppState>) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        let shortcut = state.settings.lock().await.trigger.global_shortcut.clone();
        crate::platform::linux::install_hyprland_config_for_shortcut(&shortcut)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = state;
        Err("Hyprland integration is only available on Linux / Omarchy.".into())
    }
}

#[tauri::command]
pub async fn get_log_dir(app: AppHandle) -> Result<String, String> {
    let dir = resolved_log_dir(&app);
    let _ = std::fs::create_dir_all(&dir);
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn open_log_dir(app: AppHandle) -> Result<(), String> {
    let dir = resolved_log_dir(&app);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Failed to create log directory: {e}"))?;

    #[cfg(target_os = "macos")]
    Command::new("/usr/bin/open")
        .arg(&dir)
        .spawn()
        .map_err(|e| format!("Failed to open logs folder: {e}"))?;

    #[cfg(target_os = "windows")]
    Command::new("explorer")
        .arg(&dir)
        .spawn()
        .map_err(|e| format!("Failed to open logs folder: {e}"))?;

    #[cfg(target_os = "linux")]
    Command::new("xdg-open")
        .arg(&dir)
        .spawn()
        .map_err(|e| format!("Failed to open logs folder: {e}"))?;

    Ok(())
}

#[tauri::command]
pub async fn open_website_page(page: WebsitePage) -> Result<(), String> {
    website::open(page)
}

#[tauri::command]
pub async fn resize_overlay(
    app: AppHandle,
    state: State<'_, AppState>,
    width: f64,
    height: f64,
) -> Result<(), String> {
    let clamped_w = width.clamp(32.0, 1200.0);
    let clamped_h = height.clamp(32.0, 1000.0);
    let is_pill = clamped_w <= 68.0 && clamped_h <= 68.0;
    let was_pill = state
        .overlay_in_pill_only
        .swap(is_pill, std::sync::atomic::Ordering::Relaxed);

    if let Some(win) = app.get_webview_window("overlay") {
        #[cfg(target_os = "linux")]
        let _ = win.set_resizable(true);
        win.set_size(Size::Logical(LogicalSize::new(clamped_w, clamped_h)))
            .map_err(|e| format!("Failed to resize overlay window: {e}"))?;
        let anchor = state
            .last_overlay_anchor
            .lock()
            .ok()
            .and_then(|g| g.clone());
        crate::reposition_overlay_for_size(&win, anchor.as_ref(), (clamped_w, clamped_h));

        // When expanding from the passive pill into the Action Menu / Diff Card,
        // focus the overlay window so keyboard controls (1-4, arrows, Enter, Esc)
        // always register immediately and never leak Enter into the underlying app.
        if was_pill && !is_pill {
            let _ = win.set_focus();
            #[cfg(target_os = "linux")]
            crate::platform::linux::hyprland_focus_overlay();
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn get_snooze_status(state: State<'_, AppState>) -> Result<SnoozeStatus, String> {
    Ok(state.snooze.lock().await.status())
}

#[tauri::command]
pub async fn snooze_global(
    app: AppHandle,
    state: State<'_, AppState>,
    minutes: i64,
) -> Result<SnoozeStatus, String> {
    let status = {
        let mut snooze = state.snooze.lock().await;
        snooze.snooze_global(minutes);
        snooze.status()
    };
    hide_overlay_window(&app);
    Ok(status)
}

#[tauri::command]
pub async fn snooze_app(
    app: AppHandle,
    state: State<'_, AppState>,
    app_id: String,
    minutes: i64,
) -> Result<SnoozeStatus, String> {
    let status = {
        let mut snooze = state.snooze.lock().await;
        snooze.snooze_app(app_id, minutes);
        snooze.status()
    };
    hide_overlay_window(&app);
    Ok(status)
}

#[tauri::command]
pub async fn turn_off_everywhere(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Settings, String> {
    let updated = {
        let mut settings = state.settings.lock().await;
        settings.trigger.enabled = false;
        save_settings(&state.config_dir, &settings)?;
        settings.clone()
    };
    let _ = app.emit("itzam://settings-updated", &updated);
    hide_overlay_window(&app);
    Ok(updated)
}

#[tauri::command]
pub async fn detect_text_context(
    state: State<'_, AppState>,
    text: String,
    app_id: Option<String>,
    window_title: Option<String>,
    is_editable: bool,
) -> Result<OverlaySessionPayload, String> {
    let settings = state.settings.lock().await.clone();
    let matched_profile = match_profile(
        &settings.profiles,
        app_id.as_deref(),
        window_title.as_deref(),
    )
    .clone();
    let detected_language = detect_language(
        &text,
        &settings.languages,
        matched_profile.default_translate_to.as_deref(),
    );

    Ok(OverlaySessionPayload {
        selection: SelectionContext {
            text,
            is_editable,
            bounds: None,
            app_id,
            app_name: None,
            window_title,
        },
        detected_language,
        matched_profile,
        start_in_menu: true,
    })
}

#[tauri::command]
pub async fn run_rewrite(
    app: AppHandle,
    state: State<'_, AppState>,
    action_id: String,
    original_text: String,
    custom_instruction: Option<String>,
    target_language: Option<String>,
    profile_id: Option<String>,
) -> Result<String, String> {
    let settings = state.settings.lock().await.clone();
    let action = settings
        .actions
        .iter()
        .find(|a| a.id == action_id)
        .cloned()
        .unwrap_or_else(|| settings.actions[0].clone());

    let profile = profile_id
        .as_deref()
        .and_then(|id| settings.profiles.iter().find(|p| p.id == id))
        .cloned()
        .unwrap_or_else(|| settings.profiles[0].clone());

    let detected_language = detect_language(
        &original_text,
        &settings.languages,
        profile.default_translate_to.as_deref(),
    );

    let request_id = Uuid::new_v4().to_string();
    let req = RewriteRequest {
        request_id: request_id.clone(),
        original_text,
        action,
        custom_instruction,
        target_language,
        detected_language,
        profile,
    };

    let (system_prompt, user_prompt) = build_rewrite_prompts(&req);
    let ai = state.ai.clone();
    let model_settings = settings.models.clone();
    let emit_req_id = request_id.clone();

    tauri::async_runtime::spawn(async move {
        let acc = Arc::new(std::sync::Mutex::new(String::new()));
        let acc_cb = acc.clone();
        let app_cb = app.clone();
        let id_cb = emit_req_id.clone();

        let res = ai
            .stream_completion(
                &model_settings,
                system_prompt,
                user_prompt,
                Box::new(move |delta| {
                    let full = {
                        let mut guard = acc_cb.lock().expect("acc lock");
                        guard.push_str(&delta);
                        guard.clone()
                    };
                    let _ = app_cb.emit(
                        "itzam://stream-chunk",
                        StreamChunkEvent {
                            request_id: id_cb.clone(),
                            delta,
                            full_text: full,
                            done: false,
                            tokens_per_sec: None,
                            error: None,
                        },
                    );
                }),
            )
            .await;

        let final_text = acc.lock().expect("acc lock").clone();
        match res {
            Ok(tps) => {
                let _ = app.emit(
                    "itzam://stream-chunk",
                    StreamChunkEvent {
                        request_id: emit_req_id,
                        delta: String::new(),
                        full_text: final_text,
                        done: true,
                        tokens_per_sec: tps,
                        error: None,
                    },
                );
            }
            Err(err) => {
                log::warn!("Rewrite failed: {err}");
                let _ = app.emit(
                    "itzam://stream-chunk",
                    StreamChunkEvent {
                        request_id: emit_req_id,
                        delta: String::new(),
                        full_text: final_text,
                        done: true,
                        tokens_per_sec: None,
                        error: Some(err.to_string()),
                    },
                );
            }
        }
    });

    Ok(request_id)
}

#[tauri::command]
pub async fn run_refine(
    app: AppHandle,
    state: State<'_, AppState>,
    original_text: String,
    current_suggestion: String,
    change_instruction: String,
    profile_id: Option<String>,
) -> Result<String, String> {
    let settings = state.settings.lock().await.clone();
    let profile = profile_id
        .as_deref()
        .and_then(|id| settings.profiles.iter().find(|p| p.id == id))
        .cloned()
        .unwrap_or_else(|| settings.profiles[0].clone());

    let detected_language = detect_language(
        &original_text,
        &settings.languages,
        profile.default_translate_to.as_deref(),
    );

    let request_id = Uuid::new_v4().to_string();
    let req = RefineRequest {
        request_id: request_id.clone(),
        original_text,
        current_suggestion,
        change_instruction,
        detected_language,
        profile,
    };

    let (system_prompt, user_prompt) = build_refine_prompts(&req);
    let ai = state.ai.clone();
    let model_settings = settings.models.clone();
    let emit_req_id = request_id.clone();

    tauri::async_runtime::spawn(async move {
        let acc = Arc::new(std::sync::Mutex::new(String::new()));
        let acc_cb = acc.clone();
        let app_cb = app.clone();
        let id_cb = emit_req_id.clone();

        let res = ai
            .stream_completion(
                &model_settings,
                system_prompt,
                user_prompt,
                Box::new(move |delta| {
                    let full = {
                        let mut guard = acc_cb.lock().expect("acc lock");
                        guard.push_str(&delta);
                        guard.clone()
                    };
                    let _ = app_cb.emit(
                        "itzam://stream-chunk",
                        StreamChunkEvent {
                            request_id: id_cb.clone(),
                            delta,
                            full_text: full,
                            done: false,
                            tokens_per_sec: None,
                            error: None,
                        },
                    );
                }),
            )
            .await;

        let final_text = acc.lock().expect("acc lock").clone();
        match res {
            Ok(tps) => {
                let _ = app.emit(
                    "itzam://stream-chunk",
                    StreamChunkEvent {
                        request_id: emit_req_id,
                        delta: String::new(),
                        full_text: final_text,
                        done: true,
                        tokens_per_sec: tps,
                        error: None,
                    },
                );
            }
            Err(err) => {
                log::warn!("Refine failed: {err}");
                let _ = app.emit(
                    "itzam://stream-chunk",
                    StreamChunkEvent {
                        request_id: emit_req_id,
                        delta: String::new(),
                        full_text: final_text,
                        done: true,
                        tokens_per_sec: None,
                        error: Some(err.to_string()),
                    },
                );
            }
        }
    });

    Ok(request_id)
}

#[tauri::command]
pub async fn apply_suggestion(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    is_editable: bool,
) -> Result<ApplyOutcome, String> {
    // Hide the overlay before pasting into an editable field so focus returns to the
    // user's active editor prior to synthesizing Cmd+V / Ctrl+V.
    if is_editable {
        hide_overlay_window(&app);
    }

    let platform = state.platform.clone();
    let outcome = tokio::task::spawn_blocking(move || platform.apply_text(&text, is_editable))
        .await
        .map_err(|e| format!("apply_text task join error: {e}"))??;

    log::info!("apply_suggestion finished: is_editable={is_editable} outcome={outcome:?}");

    // For read-only views (`CopiedReadOnly`), keep the overlay open briefly so the UI
    // can show "Copied!" feedback and hide itself cleanly.
    if outcome != ApplyOutcome::CopiedReadOnly && !is_editable {
        hide_overlay_window(&app);
    }

    Ok(outcome)
}

#[tauri::command]
pub fn hide_overlay(app: AppHandle) {
    hide_overlay_window(&app);
}

#[tauri::command]
pub fn show_settings(app: AppHandle) {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[tauri::command]
pub fn open_demo_overlay(app: AppHandle, state: State<'_, AppState>) {
    let settings = state.settings.blocking_lock().clone();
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
    let payload = OverlaySessionPayload {
        selection: SelectionContext {
            text: sample.into(),
            is_editable: true,
            bounds: None,
            app_id: Some("com.tinyspeck.slackmacgap".into()),
            app_name: Some("Slack".into()),
            window_title: Some("Slack | #general".into()),
        },
        detected_language: detected,
        matched_profile: profile,
        start_in_menu: false,
    };

    #[cfg(target_os = "linux")]
    crate::platform::linux::reset_hyprland_overlay_origin();

    if let Ok(mut guard) = state.last_overlay_anchor.lock() {
        #[cfg(target_os = "linux")]
        let cursor = crate::platform::linux::current_cursor_position();
        #[cfg(not(target_os = "linux"))]
        let cursor = None;
        *guard = Some(crate::OverlayAnchor {
            bounds: None,
            cursor,
        });
    }
    if let Ok(mut guard) = state.last_overlay_shown_at.lock() {
        *guard = Some(std::time::Instant::now());
    }
    state
        .overlay_in_pill_only
        .store(true, std::sync::atomic::Ordering::Relaxed);

    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.set_size(Size::Logical(LogicalSize::new(64.0, 64.0)));
        #[cfg(not(target_os = "linux"))]
        let _ = win.center();
        show_overlay_window(&win);
        #[cfg(target_os = "linux")]
        {
            let anchor = state.last_overlay_anchor.lock().ok().and_then(|g| g.clone());
            let _ = win.set_resizable(true);
            let _ = win.set_size(Size::Logical(LogicalSize::new(64.0, 64.0)));
            crate::reposition_overlay_for_size(&win, anchor.as_ref(), (64.0, 64.0));
            let win_later = win.clone();
            let anchor_later = anchor.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(45)).await;
                let _ = win_later.set_resizable(true);
                let _ = win_later.set_size(Size::Logical(LogicalSize::new(64.0, 64.0)));
                crate::reposition_overlay_for_size(&win_later, anchor_later.as_ref(), (64.0, 64.0));
            });
        }
        let _ = app.emit("itzam://session", payload);
    }
}

pub fn hide_overlay_window(app: &AppHandle) {
    #[cfg(target_os = "linux")]
    crate::platform::linux::reset_hyprland_overlay_origin();
    if let Some(win) = app.get_webview_window("overlay") {
        let _ = win.hide();
        #[cfg(target_os = "macos")]
        {
            let settings_visible = app
                .get_webview_window("settings")
                .and_then(|w| w.is_visible().ok())
                .unwrap_or(false);
            if !settings_visible {
                let _ = win.run_on_main_thread(|| {
                    crate::platform::macos::MacOsBridge::restore_previous_app_focus();
                });
            }
        }
    }
}
