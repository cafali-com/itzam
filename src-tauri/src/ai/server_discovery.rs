use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const OLLAMA_DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";
pub const LM_STUDIO_DEFAULT_BASE_URL: &str = "http://127.0.0.1:1234";
pub const DISCOVERY_TIMEOUT: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DetectedServer {
    /// Matches `ProviderKind` snake_case values: `"ollama"` or `"lm_studio"`.
    pub provider: String,
    pub base_url: String,
    pub reachable: bool,
    pub models: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct OllamaTagsResponse {
    #[serde(default)]
    models: Vec<OllamaModelEntry>,
}

#[derive(Debug, Deserialize)]
struct OllamaModelEntry {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAiModelsResponse {
    #[serde(default)]
    data: Vec<OpenAiModelEntry>,
}

#[derive(Debug, Deserialize)]
struct OpenAiModelEntry {
    #[serde(default)]
    id: String,
}

/// Fast (~600ms timeout) concurrent auto-detection of locally running Ollama and LM Studio servers.
pub async fn detect_local_servers() -> Vec<DetectedServer> {
    detect_local_servers_with_urls(
        OLLAMA_DEFAULT_BASE_URL,
        LM_STUDIO_DEFAULT_BASE_URL,
        DISCOVERY_TIMEOUT,
    )
    .await
}

pub async fn detect_local_servers_with_urls(
    ollama_base_url: &str,
    lm_studio_base_url: &str,
    timeout: Duration,
) -> Vec<DetectedServer> {
    let client = match reqwest::Client::builder()
        .connect_timeout(timeout)
        .timeout(timeout)
        .no_proxy()
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return vec![
                DetectedServer {
                    provider: "ollama".into(),
                    base_url: ollama_base_url.to_string(),
                    reachable: false,
                    models: vec![],
                },
                DetectedServer {
                    provider: "lm_studio".into(),
                    base_url: lm_studio_base_url.to_string(),
                    reachable: false,
                    models: vec![],
                },
            ];
        }
    };

    let (ollama, lm_studio) = tokio::join!(
        probe_ollama(&client, ollama_base_url),
        probe_lm_studio(&client, lm_studio_base_url),
    );

    vec![ollama, lm_studio]
}

async fn probe_ollama(client: &reqwest::Client, base_url: &str) -> DetectedServer {
    let trimmed = base_url.trim_end_matches('/');
    let url = format!("{trimmed}/api/tags");

    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => {
            let models = resp
                .text()
                .await
                .ok()
                .and_then(|body| parse_ollama_tags(&body).ok())
                .unwrap_or_default();
            DetectedServer {
                provider: "ollama".into(),
                base_url: trimmed.to_string(),
                reachable: true,
                models,
            }
        }
        _ => DetectedServer {
            provider: "ollama".into(),
            base_url: trimmed.to_string(),
            reachable: false,
            models: vec![],
        },
    }
}

async fn probe_lm_studio(client: &reqwest::Client, base_url: &str) -> DetectedServer {
    let trimmed = base_url.trim_end_matches('/');
    let url = format!("{trimmed}/v1/models");

    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => {
            let models = resp
                .text()
                .await
                .ok()
                .and_then(|body| parse_lm_studio_models(&body).ok())
                .unwrap_or_default();
            DetectedServer {
                provider: "lm_studio".into(),
                base_url: trimmed.to_string(),
                reachable: true,
                models,
            }
        }
        _ => DetectedServer {
            provider: "lm_studio".into(),
            base_url: trimmed.to_string(),
            reachable: false,
            models: vec![],
        },
    }
}

/// Parses Ollama's `GET /api/tags` JSON payload into a deduplicated list of model identifiers.
pub fn parse_ollama_tags(body: &str) -> Result<Vec<String>, serde_json::Error> {
    let parsed: OllamaTagsResponse = serde_json::from_str(body)?;
    let mut models = Vec::new();
    for entry in parsed.models {
        let candidate = entry
            .name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| entry.model.filter(|s| !s.trim().is_empty()));
        if let Some(name) = candidate {
            let trimmed = name.trim().to_string();
            if !models.contains(&trimmed) {
                models.push(trimmed);
            }
        }
    }
    Ok(models)
}

/// Parses LM Studio's OpenAI-compatible `GET /v1/models` JSON payload into a deduplicated list of model IDs.
pub fn parse_lm_studio_models(body: &str) -> Result<Vec<String>, serde_json::Error> {
    let parsed: OpenAiModelsResponse = serde_json::from_str(body)?;
    let mut models = Vec::new();
    for entry in parsed.data {
        let trimmed = entry.id.trim().to_string();
        if !trimmed.is_empty() && !models.contains(&trimmed) {
            models.push(trimmed);
        }
    }
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ollama_tags_response() {
        let raw = r#"{
            "models": [
                { "name": "qwen3.5:2b", "model": "qwen3.5:2b", "size": 1450000000 },
                { "model": "gemma4:e2b" },
                { "name": "qwen3.5:2b" },
                { "name": "   " }
            ]
        }"#;

        let models = parse_ollama_tags(raw).expect("valid ollama json");
        assert_eq!(models, vec!["qwen3.5:2b", "gemma4:e2b"]);
    }

    #[test]
    fn parses_empty_ollama_tags_response() {
        let models = parse_ollama_tags(r#"{"models":[]}"#).expect("valid empty ollama json");
        assert!(models.is_empty());
    }

    #[test]
    fn parses_lm_studio_models_response() {
        let raw = r#"{
            "object": "list",
            "data": [
                { "id": "qwen/qwen3.5-2b-instruct", "object": "model", "owned_by": "organization_owner" },
                { "id": "google/gemma-4-e2b-it", "object": "model" },
                { "id": "qwen/qwen3.5-2b-instruct", "object": "model" },
                { "id": "" }
            ]
        }"#;

        let models = parse_lm_studio_models(raw).expect("valid lm studio json");
        assert_eq!(
            models,
            vec!["qwen/qwen3.5-2b-instruct", "google/gemma-4-e2b-it"]
        );
    }

    #[test]
    fn rejects_invalid_json_for_server_discovery() {
        assert!(parse_ollama_tags("not json").is_err());
        assert!(parse_lm_studio_models("<html>502</html>").is_err());
    }

    #[test]
    fn detected_server_serializes_with_canonical_schema() {
        let server = DetectedServer {
            provider: "ollama".into(),
            base_url: "http://127.0.0.1:11434".into(),
            reachable: true,
            models: vec!["qwen3.5:2b".into()],
        };
        let value = serde_json::to_value(&server).expect("serialize DetectedServer");
        assert_eq!(value["provider"], "ollama");
        assert_eq!(value["base_url"], "http://127.0.0.1:11434");
        assert_eq!(value["reachable"], true);
        assert_eq!(value["models"], serde_json::json!(["qwen3.5:2b"]));
    }
}
