use crate::history::HistoryRetention;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const SETTINGS_SCHEMA_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Proofread,
    Rephrase,
    Shorten,
    Translate,
    Custom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WritingAction {
    pub id: String,
    pub label: String,
    pub kind: ActionKind,
    pub icon: String,
    pub prompt: String,
    pub enabled: bool,
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppTitleRule {
    /// App identifier (e.g. `com.google.Chrome`, `net.whatsapp.WhatsApp`).
    pub app_id: String,
    /// Substring matched against the window title (e.g. `Gmail`, `Work Group`, `GitHub`).
    pub title_contains: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextProfile {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Matched against platform app bundle ID / executable name (case-insensitive substring).
    pub app_ids: Vec<String>,
    /// Matched against active window title (e.g. "Gmail", "GitHub", "WhatsApp").
    pub window_title_patterns: Vec<String>,
    /// Scoped "App + Window Title" rules (e.g. Chrome + "Gmail", WhatsApp + "Work").
    #[serde(default)]
    pub app_title_rules: Vec<AppTitleRule>,
    /// Additional style/tone guidance appended to the system prompt.
    pub style_prompt: String,
    /// Optional per-profile target language override for Translate.
    pub default_translate_to: Option<String>,
    pub enabled: bool,
    pub builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TriggerSettings {
    pub enabled: bool,
    pub auto_show_editable: bool,
    pub auto_show_all_apps: bool,
    pub open_on_hover: bool,
    pub global_shortcut: String,
    pub ignored_apps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageSettings {
    /// Narrows lingua-rs candidate set for faster, higher-accuracy short-text detection.
    pub preferred_languages: Vec<String>,
    pub primary_language: String,
    pub secondary_language: String,
    /// When set, 1-click Translate always targets this language instead of auto-flipping.
    pub always_translate_to: Option<String>,
    pub pinned_translate_languages: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    LocalLlama,
    Ollama,
    LmStudio,
    OpenAiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelSettings {
    pub provider: ProviderKind,
    pub active_model_id: String,
    /// Idle timeout in seconds before unloading llama-server (`0` = unload immediately, `None` = always loaded).
    pub idle_unload_secs: Option<u64>,
    /// Dedicated folder for Itzam-managed GGUF downloads (empty = default app data models dir).
    pub models_dir: Option<String>,
    /// Read-only scan of standard shared GGUF directories to avoid duplicate downloads.
    pub scan_shared_folders: bool,
    pub extra_scan_folders: Vec<String>,
    pub llama_server_path: Option<String>,
    pub external_base_url: Option<String>,
    pub external_api_key: Option<String>,
    pub external_model_name: Option<String>,
    pub favorite_model_ids: Vec<String>,
}

fn default_ui_language() -> String {
    "system".into()
}

fn default_auto_check_updates() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneralSettings {
    pub launch_at_login: bool,
    /// Operational log verbosity: "error" | "warn" | "info" | "debug" | "trace"
    pub log_level: String,
    pub onboarding_completed: bool,
    #[serde(default)]
    pub history_retention: HistoryRetention,
    /// UI locale: "system" (OS auto-detect) or one of en, es, pt, de, fr, it, ja, zh-CN, ko, hi, nl, ru, pl.
    #[serde(default = "default_ui_language")]
    pub ui_language: String,
    /// Check GitHub Releases quietly on startup and notify when a newer version is available.
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    /// Last app version launched with this settings file (used to show a one-time "Updated!" banner).
    #[serde(default)]
    pub last_seen_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub version: u32,
    pub theme: ThemeMode,
    pub trigger: TriggerSettings,
    pub languages: LanguageSettings,
    pub actions: Vec<WritingAction>,
    pub profiles: Vec<ContextProfile>,
    pub models: ModelSettings,
    pub general: GeneralSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_SCHEMA_VERSION,
            theme: ThemeMode::Dark,
            trigger: TriggerSettings {
                enabled: true,
                auto_show_editable: true,
                auto_show_all_apps: false,
                open_on_hover: false,
                #[cfg(target_os = "linux")]
                global_shortcut: "Super+Shift+R".into(),
                #[cfg(not(target_os = "linux"))]
                global_shortcut: "CommandOrControl+Shift+G".into(),
                ignored_apps: vec![
                    "com.apple.Terminal".into(),
                    "com.googlecode.iterm2".into(),
                    "dev.warp.Warp-Stable".into(),
                    "com.mitchellh.ghostty".into(),
                    "com.1password.1password".into(),
                    "com.bitwarden.desktop".into(),
                ],
            },
            languages: LanguageSettings {
                preferred_languages: vec!["English".into(), "Spanish".into()],
                primary_language: "English".into(),
                secondary_language: "Spanish".into(),
                always_translate_to: None,
                pinned_translate_languages: vec![
                    "English".into(),
                    "Spanish".into(),
                    "French".into(),
                    "German".into(),
                    "Portuguese".into(),
                    "Japanese".into(),
                ],
            },
            actions: default_actions(),
            profiles: default_profiles(),
            models: ModelSettings {
                provider: ProviderKind::LocalLlama,
                active_model_id: "gemma4-e2b-qat-q4_k_xl".into(),
                idle_unload_secs: Some(60), // 1 minute default (Superwhisper-style)
                models_dir: None,
                scan_shared_folders: true,
                extra_scan_folders: vec![],
                llama_server_path: None,
                external_base_url: None,
                external_api_key: None,
                external_model_name: None,
                favorite_model_ids: vec!["gemma4-e2b-qat-q4_k_xl".into()],
            },
            general: GeneralSettings {
                launch_at_login: false,
                log_level: "info".into(),
                onboarding_completed: false,
                history_retention: HistoryRetention::Days30,
                ui_language: default_ui_language(),
                auto_check_updates: default_auto_check_updates(),
                last_seen_version: Some(env!("CARGO_PKG_VERSION").into()),
            },
        }
    }
}

pub fn default_actions() -> Vec<WritingAction> {
    vec![
        WritingAction {
            id: "proofread".into(),
            label: "Fix Grammar".into(),
            kind: ActionKind::Proofread,
            icon: "proofread".into(),
            prompt: "Fix spelling, grammar, and punctuation errors with minimal edits. Preserve the author's exact tone, meaning, and formatting.".into(),
            enabled: true,
            builtin: true,
        },
        WritingAction {
            id: "rephrase".into(),
            label: "Refine".into(),
            kind: ActionKind::Rephrase,
            icon: "rephrase".into(),
            prompt: "Refine the text to read more naturally, clearly, and smoothly while keeping the same meaning and tone.".into(),
            enabled: true,
            builtin: true,
        },
        WritingAction {
            id: "shorten".into(),
            label: "Concise".into(),
            kind: ActionKind::Shorten,
            icon: "shorten".into(),
            prompt: "Make the text more concise and direct without losing key information.".into(),
            enabled: true,
            builtin: true,
        },
        WritingAction {
            id: "translate".into(),
            label: "Translate".into(),
            kind: ActionKind::Translate,
            icon: "translate".into(),
            prompt: "Translate the text naturally and idiomatically while preserving tone and meaning.".into(),
            enabled: true,
            builtin: true,
        },
    ]
}

pub fn default_profiles() -> Vec<ContextProfile> {
    vec![
        ContextProfile {
            id: "default".into(),
            name: "Default".into(),
            description: "Balanced, natural writing that preserves your personal voice.".into(),
            app_ids: vec![],
            window_title_patterns: vec![],
            app_title_rules: vec![],
            style_prompt: "Keep the writing clear, natural, and faithful to the user's voice.".into(),
            default_translate_to: None,
            enabled: true,
            builtin: true,
        },
        ContextProfile {
            id: "messages".into(),
            name: "Messages".into(),
            description: "Casual, punchy tone for chat apps — avoids sounding stiff or robotic.".into(),
            app_ids: vec![
                "com.tinyspeck.slackmacgap".into(),
                "slack".into(),
                "net.whatsapp.WhatsApp".into(),
                "whatsapp".into(),
                "com.hnc.Discord".into(),
                "discord".into(),
                "com.apple.MobileSMS".into(),
                "ru.keepcoder.Telegram".into(),
                "telegram".into(),
            ],
            window_title_patterns: vec!["WhatsApp".into(), "Slack".into(), "Discord".into()],
            app_title_rules: vec![],
            style_prompt: "Keep it casual, conversational, and concise for chat. Preserve emojis and natural contractions; do not add unnecessary formality or force trailing periods on short messages.".into(),
            default_translate_to: None,
            enabled: true,
            builtin: true,
        },
        ContextProfile {
            id: "work-email".into(),
            name: "Work / Email".into(),
            description: "Polished, polite, and structured for emails and docs.".into(),
            app_ids: vec![
                "com.apple.mail".into(),
                "com.superhuman.electron".into(),
                "com.microsoft.Outlook".into(),
                "notion.id".into(),
                "com.linear".into(),
            ],
            window_title_patterns: vec![
                "Gmail".into(),
                "Outlook".into(),
                "Superhuman".into(),
                "Notion".into(),
                "Linear".into(),
            ],
            app_title_rules: vec![],
            style_prompt: "Keep the tone polished, polite, clear, and concise for professional communication.".into(),
            default_translate_to: None,
            enabled: true,
            builtin: true,
        },
        ContextProfile {
            id: "technical".into(),
            name: "Technical".into(),
            description: "Protects code snippets, identifiers, CLI flags, and technical terms.".into(),
            app_ids: vec![
                "com.microsoft.VSCode".into(),
                "com.todesktop.230313mzl4w4u92".into(),
                "dev.zed.Zed".into(),
            ],
            window_title_patterns: vec!["GitHub".into(), "GitLab".into(), "Jira".into()],
            app_title_rules: vec![],
            style_prompt: "Keep prose crisp and technical. Never alter code identifiers, backtick blocks, URLs, file paths, or CLI flags.".into(),
            default_translate_to: None,
            enabled: true,
            builtin: true,
        },
    ]
}

pub fn settings_file_path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

fn migrate_settings(settings: &mut Settings) -> bool {
    let mut changed = false;
    if settings.version < 2 {
        for action in &mut settings.actions {
            if !action.builtin {
                continue;
            }
            match (action.id.as_str(), action.label.as_str()) {
                ("proofread", "Proofread") => action.label = "Fix Grammar".into(),
                ("rephrase", "Rephrase") => action.label = "Refine".into(),
                ("shorten", "Shorten") => action.label = "Concise".into(),
                _ => {}
            }
        }
        settings.version = SETTINGS_SCHEMA_VERSION;
        changed = true;
    }
    changed
}

pub fn load_settings(config_dir: &Path) -> Settings {
    let path = settings_file_path(config_dir);
    match fs::read_to_string(&path) {
        Ok(raw) => {
            let mut loaded = serde_json::from_str::<Settings>(&raw).unwrap_or_else(|err| {
                log::warn!("Failed to parse settings.json, falling back to defaults: {err}");
                Settings::default()
            });
            if migrate_settings(&mut loaded) {
                let _ = save_settings(config_dir, &loaded);
            }
            loaded
        }
        Err(_) => {
            let defaults = Settings::default();
            let _ = save_settings(config_dir, &defaults);
            defaults
        }
    }
}

/// Detect if the running binary is a newer version than the one that last opened `settings.json`,
/// persist `last_seen_version`, and return the previous version string when an upgrade occurred.
pub fn detect_and_record_upgrade(
    config_dir: &Path,
    settings: &mut Settings,
    existed_on_disk: bool,
) -> Option<String> {
    let current = env!("CARGO_PKG_VERSION");
    if !existed_on_disk {
        if settings.general.last_seen_version.as_deref() != Some(current) {
            settings.general.last_seen_version = Some(current.into());
            let _ = save_settings(config_dir, settings);
        }
        return None;
    }

    let upgraded_from = match settings.general.last_seen_version.as_deref() {
        Some(prev) if prev == current => return None,
        Some(prev) => Some(prev.to_string()),
        // v0.1.0 predates `last_seen_version`; upgrading from it to a newer version shows the notice.
        None if current != "0.1.0" => Some("0.1.0".into()),
        None => None,
    };

    settings.general.last_seen_version = Some(current.into());
    let _ = save_settings(config_dir, settings);
    upgraded_from
}

pub fn save_settings(config_dir: &Path, settings: &Settings) -> Result<(), String> {
    fs::create_dir_all(config_dir).map_err(|e| format!("create config dir failed: {e}"))?;
    let path = settings_file_path(config_dir);
    let tmp_path = config_dir.join("settings.json.tmp");
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("serialize settings failed: {e}"))?;
    fs::write(&tmp_path, json).map_err(|e| format!("write temp settings failed: {e}"))?;
    fs::rename(&tmp_path, &path).map_err(|e| format!("commit settings failed: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrade_detection_reports_once_and_skips_fresh_installs() {
        let dir = std::env::temp_dir().join(format!("itzam-upgrade-test-{}", uuid::Uuid::new_v4()));
        let mut fresh = Settings::default();
        assert_eq!(detect_and_record_upgrade(&dir, &mut fresh, false), None);

        // Simulate upgrading from v0.1.0 (which had no `last_seen_version` field)
        let mut legacy = Settings::default();
        legacy.general.last_seen_version = None;
        assert_eq!(
            detect_and_record_upgrade(&dir, &mut legacy, true),
            Some("0.1.0".into())
        );
        // Second launch at same version should not show the banner again
        assert_eq!(detect_and_record_upgrade(&dir, &mut legacy, true), None);

        let _ = fs::remove_dir_all(&dir);
    }
}
