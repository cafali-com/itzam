pub mod catalog;
pub mod downloader;
pub mod llama_server;
pub mod prompts;
pub mod runtime_installer;
pub mod server_discovery;

pub use downloader::{DownloadManager, DownloadProgressEvent, DOWNLOAD_PROGRESS_EVENT};
pub use runtime_installer::{install_llama_server, RUNTIME_DOWNLOAD_ID};
pub use server_discovery::{detect_local_servers, DetectedServer};

use crate::language::DetectedLanguage;
use crate::settings::{ContextProfile, ModelSettings, WritingAction};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sysinfo::System;

pub const RUNTIME_STATUS_EVENT: &str = "itzam://runtime-status";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeStatus {
    Sleeping,
    Starting,
    Ready,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelRuntimeInfo {
    pub status: RuntimeStatus,
    pub active_model_id: String,
    pub provider: String,
    pub llama_server_found: bool,
    pub llama_server_path: Option<String>,
    pub idle_unload_secs: Option<u64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareRecommendation {
    pub total_ram_gb: u64,
    pub recommended_model_id: String,
    pub tier_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewriteRequest {
    pub request_id: String,
    pub original_text: String,
    pub action: WritingAction,
    pub custom_instruction: Option<String>,
    pub target_language: Option<String>,
    pub detected_language: DetectedLanguage,
    pub profile: ContextProfile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefineRequest {
    pub request_id: String,
    pub original_text: String,
    pub current_suggestion: String,
    pub change_instruction: String,
    pub detected_language: DetectedLanguage,
    pub profile: ContextProfile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamChunkEvent {
    pub request_id: String,
    pub delta: String,
    pub full_text: String,
    pub done: bool,
    pub tokens_per_sec: Option<f32>,
    pub error: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AiError {
    #[error("No local model file found for '{0}'. Download or link a GGUF model in Settings -> Models.")]
    ModelNotFound(String),
    #[error("llama-server runtime not found. Install or download llama-server in Settings -> Models.")]
    RuntimeNotFound,
    #[error("Inference HTTP error: {0}")]
    Http(String),
    #[error("Runtime error: {0}")]
    Runtime(String),
    #[error("I/O error: {0}")]
    Io(String),
    #[error("Download cancelled")]
    Cancelled,
    #[error("{0}")]
    DeleteRefused(String),
}

#[async_trait]
pub trait InferenceProvider: Send + Sync {
    async fn prewarm(&self, settings: &ModelSettings) -> Result<(), AiError>;
    async fn unload(&self) -> Result<(), AiError>;
    async fn stream_completion(
        &self,
        settings: &ModelSettings,
        system_prompt: String,
        user_prompt: String,
        on_chunk: Box<dyn FnMut(String) + Send>,
    ) -> Result<Option<f32>, AiError>;
}

pub fn detect_hardware_recommendation() -> HardwareRecommendation {
    let mut sys = System::new();
    sys.refresh_memory();
    let total_ram_gb = (sys.total_memory() as f64 / (1024.0 * 1024.0 * 1024.0)).round() as u64;

    let (recommended_model_id, tier_label) = if total_ram_gb >= 16 {
        ("qwen3.5-4b-q4_k_m".to_string(), "Balanced (16 GB+ RAM)".to_string())
    } else if total_ram_gb >= 8 {
        ("qwen3.5-2b-q4_k_m".to_string(), "Fast Default (8 GB+ RAM)".to_string())
    } else {
        ("qwen3.5-0.8b-q4_k_m".to_string(), "Ultra-Light (<8 GB RAM)".to_string())
    };

    HardwareRecommendation {
        total_ram_gb,
        recommended_model_id,
        tier_label,
    }
}
