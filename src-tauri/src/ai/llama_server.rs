use crate::ai::catalog::curated_catalog;
use crate::ai::runtime_installer::{default_runtime_dir, llama_server_binary_name};
use crate::ai::{
    AiError, InferenceProvider, ModelRuntimeInfo, RuntimeStatus, RUNTIME_STATUS_EVENT,
};
use crate::settings::{ModelSettings, ProviderKind, Settings};
use async_trait::async_trait;
use serde_json::json;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

const LOCAL_LLAMA_PORT: u16 = 18421;

struct RunningServer {
    child: Child,
    model_id: String,
    last_used: Instant,
}

#[derive(Clone)]
pub struct LlamaServerManager {
    inner: Arc<Mutex<Option<RunningServer>>>,
    startup_lock: Arc<Mutex<()>>,
    status: Arc<Mutex<RuntimeStatus>>,
    last_error: Arc<Mutex<Option<String>>>,
    last_settings: Arc<Mutex<Option<ModelSettings>>>,
    app_handle: Arc<std::sync::Mutex<Option<AppHandle>>>,
    http: reqwest::Client,
}

impl Default for LlamaServerManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LlamaServerManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            startup_lock: Arc::new(Mutex::new(())),
            status: Arc::new(Mutex::new(RuntimeStatus::Sleeping)),
            last_error: Arc::new(Mutex::new(None)),
            last_settings: Arc::new(Mutex::new(None)),
            app_handle: Arc::new(std::sync::Mutex::new(None)),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(60))
                .build()
                .expect("reqwest client"),
        }
    }

    /// Attach the Tauri `AppHandle` so runtime state transitions emit `itzam://runtime-status`.
    pub fn set_app_handle(&self, handle: AppHandle) {
        if let Ok(mut guard) = self.app_handle.lock() {
            *guard = Some(handle);
        }
    }

    /// Cache the latest `ModelSettings` so background events (such as idle unload) emit
    /// accurate `ModelRuntimeInfo` payloads.
    pub async fn sync_settings(&self, settings: &ModelSettings) {
        *self.last_settings.lock().await = Some(settings.clone());
    }

    /// Locate `llama-server` binary: user override -> Itzam runtime dir -> Homebrew/standard -> PATH.
    pub fn resolve_binary_path(settings: &ModelSettings) -> Option<PathBuf> {
        if let Some(custom) = settings
            .llama_server_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            let p = PathBuf::from(custom);
            if p.exists() {
                return Some(p);
            }
        }

        let bin_name = llama_server_binary_name();

        let bundled = default_runtime_dir().join(bin_name);
        if bundled.exists() {
            return Some(bundled);
        }

        let candidates = [
            "/opt/homebrew/bin/llama-server",
            "/usr/local/bin/llama-server",
            "/usr/bin/llama-server",
        ];
        for c in candidates {
            let p = PathBuf::from(c);
            if p.exists() {
                return Some(p);
            }
        }

        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                let candidate = dir.join(bin_name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }

        None
    }

    pub async fn runtime_info(&self, settings: &ModelSettings) -> ModelRuntimeInfo {
        self.sync_settings(settings).await;
        self.build_runtime_info(settings).await
    }

    async fn build_runtime_info(&self, settings: &ModelSettings) -> ModelRuntimeInfo {
        let bin = Self::resolve_binary_path(settings);
        let status = self.status.lock().await.clone();
        let last_error = self.last_error.lock().await.clone();

        ModelRuntimeInfo {
            status,
            active_model_id: settings.active_model_id.clone(),
            provider: format!("{:?}", settings.provider),
            llama_server_found: bin.is_some(),
            llama_server_path: bin.map(|p| p.to_string_lossy().into_owned()),
            idle_unload_secs: settings.idle_unload_secs,
            last_error,
        }
    }

    /// Emit the current `ModelRuntimeInfo` on the `"itzam://runtime-status"` Tauri event channel.
    pub async fn emit_runtime_status(&self, settings: Option<&ModelSettings>) {
        let handle = self
            .app_handle
            .lock()
            .ok()
            .and_then(|guard| guard.clone());
        let Some(app) = handle else {
            return;
        };

        let effective_settings = match settings {
            Some(s) => s.clone(),
            None => self
                .last_settings
                .lock()
                .await
                .clone()
                .unwrap_or_else(|| Settings::default().models),
        };

        let info = self.build_runtime_info(&effective_settings).await;
        let _ = app.emit(RUNTIME_STATUS_EVENT, info);
    }

    async fn transition_status(
        &self,
        new_status: RuntimeStatus,
        last_error: Option<String>,
        settings: Option<&ModelSettings>,
    ) {
        if let Some(s) = settings {
            self.sync_settings(s).await;
        }
        *self.status.lock().await = new_status;
        *self.last_error.lock().await = last_error;
        self.emit_runtime_status(settings).await;
    }

    async fn stop_child(&self) {
        let mut guard = self.inner.lock().await;
        if let Some(mut srv) = guard.take() {
            let _ = srv.child.kill().await;
            let _ = srv.child.wait().await;
        }
    }

    async fn unload_locked(&self) {
        self.stop_child().await;
        self.transition_status(RuntimeStatus::Sleeping, None, None)
            .await;
    }

    /// Background reaper enforcing the Superwhisper-style idle unload timeout.
    /// Emits `itzam://runtime-status` (`sleeping`) whenever it unloads the server.
    pub fn spawn_idle_reaper(&self, idle_secs_provider: Arc<Mutex<Option<u64>>>) {
        let mgr = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(10));
            loop {
                interval.tick().await;
                let timeout = *idle_secs_provider.lock().await;
                let Some(secs) = timeout else {
                    continue; // Always loaded
                };
                let should_unload = {
                    let guard = mgr.inner.lock().await;
                    guard
                        .as_ref()
                        .is_some_and(|srv| srv.last_used.elapsed() >= Duration::from_secs(secs))
                };
                if should_unload {
                    if let Some(cached) = mgr.last_settings.lock().await.as_mut() {
                        cached.idle_unload_secs = timeout;
                    }
                    log::info!(
                        "Idle timeout ({secs}s) reached; unloading llama-server to reclaim RAM"
                    );
                    let _ = mgr.unload().await;
                }
            }
        });
    }

    async fn ensure_local_server(&self, settings: &ModelSettings) -> Result<String, AiError> {
        let _startup_guard = self.startup_lock.lock().await;
        self.sync_settings(settings).await;

        // Fast path: already running and alive with the active model
        {
            let mut guard = self.inner.lock().await;
            if let Some(srv) = guard.as_mut() {
                let alive = matches!(srv.child.try_wait(), Ok(None));
                if alive && srv.model_id == settings.active_model_id {
                    srv.last_used = Instant::now();
                    return Ok(format!(
                        "http://127.0.0.1:{LOCAL_LLAMA_PORT}/v1/chat/completions"
                    ));
                }
            }
        }

        // Different model requested or stale child -> unload previous cleanly
        self.unload_locked().await;

        let bin = match Self::resolve_binary_path(settings) {
            Some(b) => b,
            None => {
                let err = AiError::RuntimeNotFound;
                self.transition_status(RuntimeStatus::Error, Some(err.to_string()), Some(settings))
                    .await;
                return Err(err);
            }
        };

        let catalog = curated_catalog(settings);
        let model = match catalog
            .into_iter()
            .find(|m| m.id == settings.active_model_id)
            .and_then(|m| m.local_path)
        {
            Some(p) => p,
            None => {
                let err = AiError::ModelNotFound(settings.active_model_id.clone());
                self.transition_status(RuntimeStatus::Error, Some(err.to_string()), Some(settings))
                    .await;
                return Err(err);
            }
        };

        self.transition_status(RuntimeStatus::Starting, None, Some(settings))
            .await;

        log::info!(
            "Starting llama-server on port {LOCAL_LLAMA_PORT} for model '{}'",
            settings.active_model_id
        );

        let mut cmd = Command::new(&bin);
        cmd.args([
            "-m",
            &model,
            "--host",
            "127.0.0.1",
            "--port",
            &LOCAL_LLAMA_PORT.to_string(),
            "--ctx-size",
            "4096",
            "--flash-attn",
            "on",
            "--reasoning-budget",
            "0",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);

        // Ensure bundled sibling shared libraries (libllama.so, libggml*.so, .dylib) next to
        // llama-server resolve even when RPATH/$ORIGIN isn't embedded in the archive binary.
        if let Some(bin_dir) = bin.parent() {
            #[cfg(target_os = "linux")]
            {
                let mut ld_path = bin_dir.as_os_str().to_os_string();
                if let Some(existing) = std::env::var_os("LD_LIBRARY_PATH") {
                    if !existing.is_empty() {
                        ld_path.push(":");
                        ld_path.push(existing);
                    }
                }
                cmd.env("LD_LIBRARY_PATH", ld_path);
            }
            #[cfg(target_os = "macos")]
            {
                let mut dyld_path = bin_dir.as_os_str().to_os_string();
                if let Some(existing) = std::env::var_os("DYLD_LIBRARY_PATH") {
                    if !existing.is_empty() {
                        dyld_path.push(":");
                        dyld_path.push(existing);
                    }
                }
                cmd.env("DYLD_LIBRARY_PATH", dyld_path);
            }
        }

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("spawn llama-server failed: {e}");
                self.transition_status(RuntimeStatus::Error, Some(msg.clone()), Some(settings))
                    .await;
                return Err(AiError::Runtime(msg));
            }
        };

        {
            let mut guard = self.inner.lock().await;
            *guard = Some(RunningServer {
                child,
                model_id: settings.active_model_id.clone(),
                last_used: Instant::now(),
            });
        }

        // Poll /health until ready (up to 15s)
        let health_url = format!("http://127.0.0.1:{LOCAL_LLAMA_PORT}/health");
        for _ in 0..75 {
            // Abort early if child exited unexpectedly
            let exited_status = {
                let mut guard = self.inner.lock().await;
                guard
                    .as_mut()
                    .and_then(|srv| srv.child.try_wait().ok().flatten())
            };
            if let Some(exit) = exited_status {
                let err_msg = format!("llama-server exited unexpectedly during startup ({exit})");
                self.stop_child().await;
                self.transition_status(RuntimeStatus::Error, Some(err_msg.clone()), Some(settings))
                    .await;
                return Err(AiError::Runtime(err_msg));
            }

            if let Ok(resp) = self.http.get(&health_url).send().await {
                if resp.status().is_success() {
                    self.transition_status(RuntimeStatus::Ready, None, Some(settings))
                        .await;
                    return Ok(format!(
                        "http://127.0.0.1:{LOCAL_LLAMA_PORT}/v1/chat/completions"
                    ));
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }

        let err_msg = "Timed out waiting for llama-server /health".to_string();
        self.stop_child().await;
        self.transition_status(RuntimeStatus::Error, Some(err_msg.clone()), Some(settings))
            .await;
        Err(AiError::Runtime(err_msg))
    }

    fn resolve_external_endpoint(settings: &ModelSettings) -> (String, String, Option<String>) {
        let base_override = settings
            .external_base_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match settings.provider {
            ProviderKind::Ollama => (
                normalize_chat_completions_url(
                    base_override.unwrap_or("http://127.0.0.1:11434"),
                ),
                settings
                    .external_model_name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "qwen3.5:2b".into()),
                None,
            ),
            ProviderKind::LmStudio => (
                normalize_chat_completions_url(
                    base_override.unwrap_or("http://127.0.0.1:1234"),
                ),
                settings
                    .external_model_name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "local-model".into()),
                None,
            ),
            ProviderKind::OpenAiCompatible => (
                normalize_chat_completions_url(
                    base_override.unwrap_or("https://api.openai.com/v1"),
                ),
                settings
                    .external_model_name
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "gpt-4o-mini".into()),
                settings.external_api_key.clone(),
            ),
            ProviderKind::LocalLlama => unreachable!(),
        }
    }
}

pub fn normalize_chat_completions_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else if trimmed.ends_with("/v1") {
        format!("{trimmed}/chat/completions")
    } else {
        format!("{trimmed}/v1/chat/completions")
    }
}

pub fn build_chat_completion_body(
    provider: &ProviderKind,
    model_name: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> serde_json::Value {
    let mut body = json!({
        "model": model_name,
        "stream": true,
        "temperature": 0.2,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]
    });

    if *provider == ProviderKind::LocalLlama {
        body["cache_prompt"] = json!(true);
        body["chat_template_kwargs"] = json!({ "enable_thinking": false });
    }

    body
}

#[async_trait]
impl InferenceProvider for LlamaServerManager {
    async fn prewarm(&self, settings: &ModelSettings) -> Result<(), AiError> {
        if settings.provider == ProviderKind::LocalLlama {
            let _ = self.ensure_local_server(settings).await?;
        }
        Ok(())
    }

    async fn unload(&self) -> Result<(), AiError> {
        let _startup_guard = self.startup_lock.lock().await;
        self.unload_locked().await;
        Ok(())
    }

    async fn stream_completion(
        &self,
        settings: &ModelSettings,
        system_prompt: String,
        user_prompt: String,
        mut on_chunk: Box<dyn FnMut(String) + Send>,
    ) -> Result<Option<f32>, AiError> {
        let (endpoint, model_name, api_key) = match settings.provider {
            ProviderKind::LocalLlama => (
                self.ensure_local_server(settings).await?,
                settings.active_model_id.clone(),
                None,
            ),
            _ => Self::resolve_external_endpoint(settings),
        };

        let body = build_chat_completion_body(
            &settings.provider,
            &model_name,
            &system_prompt,
            &user_prompt,
        );

        let mut req = self.http.post(&endpoint).json(&body);
        if let Some(key) = api_key.filter(|k| !k.is_empty()) {
            req = req.bearer_auth(key);
        }

        let started = Instant::now();
        let mut resp = req
            .send()
            .await
            .map_err(|e| AiError::Http(format!("request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(AiError::Http(format!("status {status}: {text}")));
        }

        let mut buffer = String::new();
        let mut token_chunks: usize = 0;

        while let Some(bytes) = resp
            .chunk()
            .await
            .map_err(|e| AiError::Http(format!("stream read error: {e}")))?
        {
            buffer.push_str(&String::from_utf8_lossy(&bytes));
            while let Some(idx) = buffer.find('\n') {
                let line = buffer[..idx].trim().to_string();
                buffer.drain(..=idx);
                if let Some(data) = line.strip_prefix("data:") {
                    let payload = data.trim();
                    if payload == "[DONE]" {
                        break;
                    }
                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(payload) {
                        if let Some(delta) = parsed["choices"][0]["delta"]["content"].as_str() {
                            if !delta.is_empty() {
                                token_chunks += 1;
                                on_chunk(delta.to_string());
                            }
                        }
                    }
                }
            }
        }

        // Update idle timer timestamp (or unload immediately if idle_unload_secs == Some(0))
        if settings.provider == ProviderKind::LocalLlama {
            if settings.idle_unload_secs == Some(0) {
                let _ = self.unload().await;
            } else if let Some(srv) = self.inner.lock().await.as_mut() {
                srv.last_used = Instant::now();
            }
        }

        let elapsed = started.elapsed().as_secs_f32().max(0.001);
        let tps = (token_chunks as f32) / elapsed;
        log::info!(
            "Inference completed ({token_chunks} chunks in {:.0}ms, ~{:.1} tok/s)",
            elapsed * 1000.0,
            tps
        );
        Ok(Some(tps))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_external_chat_completions_urls() {
        assert_eq!(
            normalize_chat_completions_url("http://127.0.0.1:11434"),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
        assert_eq!(
            normalize_chat_completions_url("http://127.0.0.1:1234/"),
            "http://127.0.0.1:1234/v1/chat/completions"
        );
        assert_eq!(
            normalize_chat_completions_url("https://api.openai.com/v1"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            normalize_chat_completions_url("http://127.0.0.1:11434/v1/chat/completions"),
            "http://127.0.0.1:11434/v1/chat/completions"
        );
    }

    #[test]
    fn includes_llama_cpp_extensions_only_for_local_llama() {
        let local = build_chat_completion_body(
            &ProviderKind::LocalLlama,
            "qwen3.5-2b-q4_k_m",
            "sys",
            "usr",
        );
        assert_eq!(local["cache_prompt"], json!(true));
        assert_eq!(local["chat_template_kwargs"]["enable_thinking"], json!(false));

        for external in [
            ProviderKind::Ollama,
            ProviderKind::LmStudio,
            ProviderKind::OpenAiCompatible,
        ] {
            let payload = build_chat_completion_body(&external, "gpt-4o-mini", "sys", "usr");
            assert!(payload.get("cache_prompt").is_none());
            assert!(payload.get("chat_template_kwargs").is_none());
            assert_eq!(payload["stream"], json!(true));
        }
    }
}
