use crate::ai::catalog::{
    curated_catalog, resolved_models_dir, validate_gguf_header, ModelAvailability,
};
use crate::ai::AiError;
use crate::settings::ModelSettings;
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::fs::OpenOptions;
use tokio::io::AsyncWriteExt;
use tokio::sync::{watch, Mutex};

pub const DOWNLOAD_PROGRESS_EVENT: &str = "itzam://download-progress";

const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(120);
const PROGRESS_EMIT_MIN_PERCENT_DELTA: f32 = 1.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadProgressEvent {
    pub id: String,
    pub kind: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub percent: f32,
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug)]
pub(crate) enum StreamDownloadError {
    Cancelled,
    Failed(String),
}

#[derive(Clone)]
pub struct DownloadManager {
    active: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
    http: reqwest::Client,
}

impl Default for DownloadManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DownloadManager {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent("itzam-desktop/0.1")
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .expect("reqwest download client");

        Self {
            active: Arc::new(Mutex::new(HashMap::new())),
            http,
        }
    }

    pub(crate) fn http_client(&self) -> &reqwest::Client {
        &self.http
    }

    /// Registers an active download id and returns its cancellation receiver.
    /// Returns `None` if a download with the same id is already running.
    pub(crate) async fn begin_download(&self, id: &str) -> Option<watch::Receiver<bool>> {
        let mut guard = self.active.lock().await;
        if guard.contains_key(id) {
            return None;
        }
        let (tx, rx) = watch::channel(false);
        guard.insert(id.to_string(), tx);
        Some(rx)
    }

    pub(crate) async fn finish_download(&self, id: &str) {
        let mut guard = self.active.lock().await;
        guard.remove(id);
    }

    pub async fn is_downloading(&self, id: &str) -> bool {
        self.active.lock().await.contains_key(id)
    }

    /// Start a resumable Hugging Face GGUF download in the background.
    /// Emits `itzam://download-progress` events and immediately returns `model_id`.
    pub async fn download_model(
        &self,
        app: AppHandle,
        settings: ModelSettings,
        model_id: String,
    ) -> Result<String, AiError> {
        let catalog = curated_catalog(&settings);
        let model = catalog
            .into_iter()
            .find(|m| m.id == model_id)
            .ok_or_else(|| AiError::ModelNotFound(model_id.clone()))?;

        let managed_dir = resolved_models_dir(&settings);
        tokio::fs::create_dir_all(&managed_dir)
            .await
            .map_err(|e| AiError::Io(format!("failed to create models directory: {e}")))?;

        let final_path = managed_dir.join(&model.filename);
        let part_path = managed_dir.join(format!("{}.part", model.filename));

        if final_path.exists() && validate_gguf_header(&final_path).is_ok() {
            let size = tokio::fs::metadata(&final_path)
                .await
                .map(|m| m.len())
                .unwrap_or(model.size_bytes);
            emit_progress(
                &app,
                DownloadProgressEvent {
                    id: model_id.clone(),
                    kind: "model".into(),
                    downloaded_bytes: size,
                    total_bytes: size,
                    percent: 100.0,
                    status: "completed".into(),
                    error: None,
                },
            );
            return Ok(model_id);
        }

        let Some(cancel_rx) = self.begin_download(&model_id).await else {
            log::info!("Download for model '{model_id}' is already in progress");
            return Ok(model_id);
        };

        let mgr = self.clone();
        let spawn_id = model_id.clone();
        let url = model.download_url.clone();
        let expected_size = model.size_bytes;

        tauri::async_runtime::spawn(async move {
            log::info!("Starting resumable model download for '{spawn_id}'");

            let result = stream_to_part_file(
                mgr.http_client(),
                &url,
                &part_path,
                expected_size,
                &spawn_id,
                "model",
                &app,
                cancel_rx,
            )
            .await;

            match result {
                Ok(written_bytes) => {
                    if let Err(reason) = validate_gguf_header(&part_path) {
                        log::warn!(
                            "Downloaded model '{spawn_id}' failed GGUF validation: {reason}"
                        );
                        let _ = tokio::fs::remove_file(&part_path).await;
                        emit_progress(
                            &app,
                            DownloadProgressEvent {
                                id: spawn_id.clone(),
                                kind: "model".into(),
                                downloaded_bytes: 0,
                                total_bytes: expected_size,
                                percent: 0.0,
                                status: "error".into(),
                                error: Some(format!("Invalid GGUF file: {reason}")),
                            },
                        );
                    } else {
                        if final_path.exists() {
                            let _ = tokio::fs::remove_file(&final_path).await;
                        }
                        match tokio::fs::rename(&part_path, &final_path).await {
                            Ok(()) => {
                                let final_size = tokio::fs::metadata(&final_path)
                                    .await
                                    .map(|m| m.len())
                                    .unwrap_or(written_bytes);
                                log::info!(
                                    "Completed model download '{spawn_id}' ({final_size} bytes)"
                                );
                                emit_progress(
                                    &app,
                                    DownloadProgressEvent {
                                        id: spawn_id.clone(),
                                        kind: "model".into(),
                                        downloaded_bytes: final_size,
                                        total_bytes: final_size,
                                        percent: 100.0,
                                        status: "completed".into(),
                                        error: None,
                                    },
                                );
                            }
                            Err(e) => {
                                let msg = format!("Failed to finalize model file: {e}");
                                log::error!("{msg}");
                                emit_progress(
                                    &app,
                                    DownloadProgressEvent {
                                        id: spawn_id.clone(),
                                        kind: "model".into(),
                                        downloaded_bytes: written_bytes,
                                        total_bytes: written_bytes.max(expected_size),
                                        percent: compute_percent(
                                            written_bytes,
                                            written_bytes.max(expected_size),
                                        ),
                                        status: "error".into(),
                                        error: Some(msg),
                                    },
                                );
                            }
                        }
                    }
                }
                Err(StreamDownloadError::Cancelled) => {
                    log::info!("Cancelled model download '{spawn_id}' (kept .part for resume)");
                }
                Err(StreamDownloadError::Failed(msg)) => {
                    log::warn!("Model download '{spawn_id}' failed: {msg}");
                }
            }

            mgr.finish_download(&spawn_id).await;
        });

        Ok(model_id)
    }

    /// Cancel an active download (model or runtime) by its id.
    /// Returns `true` if an active download was signaled.
    pub async fn cancel_download(&self, id: &str) -> bool {
        let guard = self.active.lock().await;
        if let Some(tx) = guard.get(id) {
            let _ = tx.send(true);
            true
        } else {
            false
        }
    }

    /// Deletes a managed local model file from Itzam's models directory.
    /// Strictly refuses to delete `LinkedExternal` files or any file outside the managed directory.
    pub async fn delete_managed_model(
        &self,
        settings: &ModelSettings,
        model_id: &str,
    ) -> Result<(), AiError> {
        let _ = self.cancel_download(model_id).await;
        delete_managed_model_sync(settings, model_id)
    }
}

/// Synchronous deletion helper enforcing the strict managed-directory boundary.
/// Never deletes `LinkedExternal` files or any path resolving outside `resolved_models_dir(settings)`.
pub fn delete_managed_model_sync(settings: &ModelSettings, model_id: &str) -> Result<(), AiError> {
    let catalog = curated_catalog(settings);
    let model = catalog
        .into_iter()
        .find(|m| m.id == model_id)
        .ok_or_else(|| AiError::ModelNotFound(model_id.to_string()))?;

    let managed_dir = resolved_models_dir(settings);
    let part_path = managed_dir.join(format!("{}.part", model.filename));

    match model.availability {
        ModelAvailability::LinkedExternal => Err(AiError::DeleteRefused(format!(
            "Refusing to delete externally linked model '{}' ({}). Itzam never modifies or deletes files outside its managed models folder.",
            model.name,
            model.source_label.as_deref().unwrap_or("external folder")
        ))),
        ModelAvailability::NotDownloaded => {
            if part_path.exists() {
                ensure_path_within_dir(&part_path, &managed_dir)?;
                fs::remove_file(&part_path)
                    .map_err(|e| AiError::Io(format!("failed to remove partial download: {e}")))?;
                return Ok(());
            }
            Err(AiError::ModelNotFound(model_id.to_string()))
        }
        ModelAvailability::ManagedLocal => {
            let local_path_str = model
                .local_path
                .ok_or_else(|| AiError::ModelNotFound(model_id.to_string()))?;
            let local_path = PathBuf::from(&local_path_str);

            let canonical_target = ensure_path_within_dir(&local_path, &managed_dir)?;
            fs::remove_file(&canonical_target)
                .map_err(|e| AiError::Io(format!("failed to delete managed model: {e}")))?;

            if part_path.exists() {
                if let Ok(canon_part) = ensure_path_within_dir(&part_path, &managed_dir) {
                    let _ = fs::remove_file(canon_part);
                }
            }

            log::info!("Deleted managed model '{model_id}' from Itzam models directory");
            Ok(())
        }
    }
}

fn ensure_path_within_dir(target: &Path, allowed_dir: &Path) -> Result<PathBuf, AiError> {
    let canon_dir = fs::canonicalize(allowed_dir).map_err(|e| {
        AiError::DeleteRefused(format!(
            "managed models directory does not exist or cannot be resolved: {e}"
        ))
    })?;
    let canon_target = fs::canonicalize(target).map_err(|e| {
        AiError::DeleteRefused(format!("target model file cannot be resolved: {e}"))
    })?;

    if !canon_target.starts_with(&canon_dir) || canon_target == canon_dir || !canon_target.is_file()
    {
        return Err(AiError::DeleteRefused(
            "Refusing to delete file outside Itzam's managed models directory.".into(),
        ));
    }

    Ok(canon_target)
}

pub(crate) fn emit_progress(app: &AppHandle, event: DownloadProgressEvent) {
    let _ = app.emit(DOWNLOAD_PROGRESS_EVENT, event);
}

pub fn compute_percent(downloaded: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    ((downloaded as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32
}

pub fn parse_content_range_total(header_value: &str) -> Option<u64> {
    let (_, total_str) = header_value.rsplit_once('/')?;
    let trimmed = total_str.trim();
    if trimmed == "*" {
        return None;
    }
    trimmed.parse::<u64>().ok()
}

/// Resumable HTTP downloader writing to `part_path` with Range support, watch-channel cancellation,
/// and throttled `itzam://download-progress` emissions.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn stream_to_part_file(
    http: &reqwest::Client,
    url: &str,
    part_path: &Path,
    fallback_total_bytes: u64,
    id: &str,
    kind: &str,
    app: &AppHandle,
    mut cancel_rx: watch::Receiver<bool>,
) -> Result<u64, StreamDownloadError> {
    if let Some(parent) = part_path.parent() {
        if let Err(e) = tokio::fs::create_dir_all(parent).await {
            let msg = format!("failed to create download directory: {e}");
            emit_error(app, id, kind, 0, fallback_total_bytes, &msg);
            return Err(StreamDownloadError::Failed(msg));
        }
    }

    let mut existing_bytes = tokio::fs::metadata(part_path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);

    let mut attempt = 0u8;
    let resp = loop {
        attempt += 1;
        let mut req = http.get(url);
        if existing_bytes > 0 {
            req = req.header(RANGE, format!("bytes={existing_bytes}-"));
        }

        if *cancel_rx.borrow() {
            emit_cancelled(app, id, kind, existing_bytes, fallback_total_bytes);
            return Err(StreamDownloadError::Cancelled);
        }

        let send_res = tokio::select! {
            changed = cancel_rx.changed() => {
                if changed.is_ok() && *cancel_rx.borrow() {
                    emit_cancelled(app, id, kind, existing_bytes, fallback_total_bytes);
                    return Err(StreamDownloadError::Cancelled);
                }
                continue;
            }
            res = req.send() => res,
        };

        let response = match send_res {
            Ok(r) => r,
            Err(e) => {
                let msg = format!("network request failed: {e}");
                emit_error(app, id, kind, existing_bytes, fallback_total_bytes, &msg);
                return Err(StreamDownloadError::Failed(msg));
            }
        };

        if response.status() == StatusCode::RANGE_NOT_SATISFIABLE && attempt == 1 {
            // Existing .part may be stale or already complete; reset and retry from byte 0.
            let _ = tokio::fs::remove_file(part_path).await;
            existing_bytes = 0;
            continue;
        }

        if response.status() != StatusCode::OK && response.status() != StatusCode::PARTIAL_CONTENT {
            let status = response.status();
            let msg = format!("server returned HTTP {status}");
            emit_error(app, id, kind, existing_bytes, fallback_total_bytes, &msg);
            return Err(StreamDownloadError::Failed(msg));
        }

        break response;
    };

    let is_partial = resp.status() == StatusCode::PARTIAL_CONTENT;
    let total_bytes = if is_partial {
        resp.headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total)
            .or_else(|| resp.content_length().map(|len| existing_bytes + len))
            .unwrap_or(fallback_total_bytes)
    } else {
        existing_bytes = 0;
        resp.content_length().unwrap_or(fallback_total_bytes)
    };

    let mut file = if is_partial && existing_bytes > 0 {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(part_path)
            .await
    } else {
        OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(part_path)
            .await
    }
    .map_err(|e| {
        let msg = format!("failed to open temp download file: {e}");
        emit_error(app, id, kind, existing_bytes, total_bytes, &msg);
        StreamDownloadError::Failed(msg)
    })?;

    let mut downloaded_bytes = existing_bytes;
    let mut last_emit_time = Instant::now();
    let mut last_emit_percent = compute_percent(downloaded_bytes, total_bytes);

    emit_progress(
        app,
        DownloadProgressEvent {
            id: id.to_string(),
            kind: kind.to_string(),
            downloaded_bytes,
            total_bytes,
            percent: last_emit_percent,
            status: "downloading".into(),
            error: None,
        },
    );

    let mut resp = resp;
    loop {
        if *cancel_rx.borrow() {
            let _ = file.flush().await;
            emit_cancelled(app, id, kind, downloaded_bytes, total_bytes);
            return Err(StreamDownloadError::Cancelled);
        }

        let next_chunk = tokio::select! {
            changed = cancel_rx.changed() => {
                if changed.is_ok() && *cancel_rx.borrow() {
                    let _ = file.flush().await;
                    emit_cancelled(app, id, kind, downloaded_bytes, total_bytes);
                    return Err(StreamDownloadError::Cancelled);
                }
                continue;
            }
            chunk = resp.chunk() => chunk,
        };

        match next_chunk {
            Ok(Some(bytes)) => {
                if let Err(e) = file.write_all(&bytes).await {
                    let msg = format!("failed writing download chunk: {e}");
                    emit_error(app, id, kind, downloaded_bytes, total_bytes, &msg);
                    return Err(StreamDownloadError::Failed(msg));
                }
                downloaded_bytes += bytes.len() as u64;
                let effective_total = total_bytes.max(downloaded_bytes);
                let pct = compute_percent(downloaded_bytes, effective_total);

                if last_emit_time.elapsed() >= PROGRESS_EMIT_INTERVAL
                    || (pct - last_emit_percent) >= PROGRESS_EMIT_MIN_PERCENT_DELTA
                {
                    last_emit_time = Instant::now();
                    last_emit_percent = pct;
                    emit_progress(
                        app,
                        DownloadProgressEvent {
                            id: id.to_string(),
                            kind: kind.to_string(),
                            downloaded_bytes,
                            total_bytes: effective_total,
                            percent: pct,
                            status: "downloading".into(),
                            error: None,
                        },
                    );
                }
            }
            Ok(None) => break,
            Err(e) => {
                let _ = file.flush().await;
                let msg = format!("download stream interrupted: {e}");
                emit_error(app, id, kind, downloaded_bytes, total_bytes, &msg);
                return Err(StreamDownloadError::Failed(msg));
            }
        }
    }

    if let Err(e) = file.flush().await {
        let msg = format!("failed to flush downloaded file: {e}");
        emit_error(app, id, kind, downloaded_bytes, total_bytes, &msg);
        return Err(StreamDownloadError::Failed(msg));
    }
    drop(file);

    Ok(downloaded_bytes)
}

fn emit_cancelled(app: &AppHandle, id: &str, kind: &str, downloaded: u64, total: u64) {
    emit_progress(
        app,
        DownloadProgressEvent {
            id: id.to_string(),
            kind: kind.to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total.max(downloaded),
            percent: compute_percent(downloaded, total.max(downloaded)),
            status: "cancelled".into(),
            error: None,
        },
    );
}

fn emit_error(app: &AppHandle, id: &str, kind: &str, downloaded: u64, total: u64, msg: &str) {
    emit_progress(
        app,
        DownloadProgressEvent {
            id: id.to_string(),
            kind: kind.to_string(),
            downloaded_bytes: downloaded,
            total_bytes: total.max(downloaded),
            percent: compute_percent(downloaded, total.max(downloaded)),
            status: "error".into(),
            error: Some(msg.to_string()),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use std::io::Write;
    use uuid::Uuid;

    fn write_fake_gguf(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let mut f = fs::File::create(path).unwrap();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"GGUF");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        bytes.extend_from_slice(&1u64.to_le_bytes());
        bytes.extend_from_slice(&1u64.to_le_bytes());
        f.write_all(&bytes).unwrap();
    }

    #[test]
    fn parses_content_range_headers() {
        assert_eq!(parse_content_range_total("bytes 0-1023/4096"), Some(4096));
        assert_eq!(
            parse_content_range_total("bytes 500-999/1000000"),
            Some(1_000_000)
        );
        assert_eq!(parse_content_range_total("bytes 0-99/*"), None);
        assert_eq!(parse_content_range_total("invalid"), None);
    }

    #[test]
    fn computes_percent_safely() {
        assert_eq!(compute_percent(0, 0), 0.0);
        assert_eq!(compute_percent(50, 100), 50.0);
        assert_eq!(compute_percent(150, 100), 100.0);
    }

    #[test]
    fn deletes_managed_local_model_inside_managed_dir() {
        let root = std::env::temp_dir().join(format!("itzam-del-managed-{}", Uuid::new_v4()));
        let managed = root.join("managed");
        fs::create_dir_all(&managed).unwrap();

        let model_file = managed.join("Qwen3.5-0.8B-Q4_K_M.gguf");
        let part_file = managed.join("Qwen3.5-0.8B-Q4_K_M.gguf.part");
        write_fake_gguf(&model_file);
        fs::write(&part_file, b"partial").unwrap();

        let mut settings = Settings::default().models;
        settings.models_dir = Some(managed.to_string_lossy().into_owned());
        settings.scan_shared_folders = false;

        delete_managed_model_sync(&settings, "qwen3.5-0.8b-q4_k_m")
            .expect("should delete managed model");
        assert!(!model_file.exists());
        assert!(!part_file.exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn refuses_to_delete_linked_external_model() {
        let root = std::env::temp_dir().join(format!("itzam-del-ext-{}", Uuid::new_v4()));
        let managed = root.join("managed");
        let external = root.join("lmstudio");
        fs::create_dir_all(&managed).unwrap();
        fs::create_dir_all(&external).unwrap();

        let ext_file = external.join("Qwen3.5-0.8B-Q4_K_M.gguf");
        write_fake_gguf(&ext_file);

        let mut settings = Settings::default().models;
        settings.models_dir = Some(managed.to_string_lossy().into_owned());
        settings.scan_shared_folders = true;
        settings.extra_scan_folders = vec![external.to_string_lossy().into_owned()];

        let err = delete_managed_model_sync(&settings, "qwen3.5-0.8b-q4_k_m")
            .expect_err("must strictly refuse to delete LinkedExternal file");
        assert!(
            matches!(err, AiError::DeleteRefused(_)),
            "expected DeleteRefused, got: {err:?}"
        );
        assert!(ext_file.exists(), "external file must remain untouched");

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_to_delete_symlink_escaping_managed_dir() {
        let root = std::env::temp_dir().join(format!("itzam-del-sym-{}", Uuid::new_v4()));
        let managed = root.join("managed");
        let external = root.join("outside");
        fs::create_dir_all(&managed).unwrap();
        fs::create_dir_all(&external).unwrap();

        let outside_file = external.join("secret.gguf");
        write_fake_gguf(&outside_file);

        let symlink_in_managed = managed.join("Qwen3.5-0.8B-Q4_K_M.gguf");
        std::os::unix::fs::symlink(&outside_file, &symlink_in_managed).unwrap();

        let mut settings = Settings::default().models;
        settings.models_dir = Some(managed.to_string_lossy().into_owned());
        settings.scan_shared_folders = false;

        let err = delete_managed_model_sync(&settings, "qwen3.5-0.8b-q4_k_m")
            .expect_err("must refuse symlink pointing outside managed dir");
        assert!(matches!(err, AiError::DeleteRefused(_)));
        assert!(outside_file.exists(), "outside target must not be deleted");

        let _ = fs::remove_dir_all(&root);
    }
}
