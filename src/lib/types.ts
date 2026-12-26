export type ThemeMode = "system" | "dark" | "light";
export type UiLocale =
  | "en"
  | "es"
  | "pt"
  | "de"
  | "fr"
  | "it"
  | "ja"
  | "zh-CN"
  | "ko"
  | "hi"
  | "nl"
  | "ru"
  | "pl";
export type UiLanguageSetting = "system" | UiLocale;
export type HistoryRetention = "off" | "days1" | "days5" | "days30" | "forever";
export type ActionKind = "proofread" | "rephrase" | "shorten" | "translate" | "custom";
export type ProviderKind = "local_llama" | "ollama" | "lm_studio" | "open_ai_compatible";
export type ModelAvailability = "not_downloaded" | "managed_local" | "linked_external";
export type RuntimeStatus = "sleeping" | "starting" | "ready" | "error";
export type ApplyOutcome = "replaced_direct" | "replaced_silent_paste" | "copied_read_only";
export type DownloadKind = "model" | "runtime";
export type DownloadStatus = "downloading" | "completed" | "cancelled" | "error";

export interface WritingAction {
  id: string;
  label: string;
  kind: ActionKind;
  icon: string;
  prompt: string;
  enabled: boolean;
  builtin: boolean;
}

export interface AppTitleRule {
  app_id: string;
  title_contains: string;
}

export interface InstalledApp {
  id: string;
  name: string;
  icon_data_url: string | null;
  category: string | null;
}

export interface ContextProfile {
  id: string;
  name: string;
  description: string;
  app_ids: string[];
  window_title_patterns: string[];
  app_title_rules: AppTitleRule[];
  style_prompt: string;
  default_translate_to: string | null;
  enabled: boolean;
  builtin: boolean;
}

export interface Settings {
  version: number;
  theme: ThemeMode;
  trigger: {
    enabled: boolean;
    auto_show_editable: boolean;
    auto_show_all_apps: boolean;
    open_on_hover: boolean;
    global_shortcut: string;
    ignored_apps: string[];
  };
  languages: {
    preferred_languages: string[];
    primary_language: string;
    secondary_language: string;
    always_translate_to: string | null;
    pinned_translate_languages: string[];
  };
  actions: WritingAction[];
  profiles: ContextProfile[];
  models: {
    provider: ProviderKind;
    active_model_id: string;
    idle_unload_secs: number | null;
    models_dir: string | null;
    scan_shared_folders: boolean;
    extra_scan_folders: string[];
    llama_server_path: string | null;
    external_base_url: string | null;
    external_api_key: string | null;
    external_model_name: string | null;
    favorite_model_ids: string[];
  };
  general: {
    launch_at_login: boolean;
    log_level: string;
    onboarding_completed: boolean;
    history_retention: HistoryRetention;
    ui_language?: UiLanguageSetting;
    auto_check_updates?: boolean;
  };
}

export interface HistoryEntry {
  id: string;
  created_at: string;
  app_id: string | null;
  app_name: string | null;
  action_label: string;
  profile_name: string;
  original_text: string;
  revised_text: string;
  is_translation: boolean;
  word_count: number;
}

export interface HistoryStoreData {
  total_rewrites: number;
  total_words: number;
  entries: HistoryEntry[];
}

export interface CatalogModel {
  id: string;
  name: string;
  family: string;
  badge: string | null;
  description: string;
  size_label: string;
  size_bytes: number;
  speed_rating: number;
  quality_rating: number;
  multilingual_label: string;
  filename: string;
  match_tokens: string[];
  download_url: string;
  availability: ModelAvailability;
  local_path: string | null;
  source_label: string | null;
}

export interface HardwareRecommendation {
  total_ram_gb: number;
  recommended_model_id: string;
  tier_label: string;
}

export interface ModelRuntimeInfo {
  status: RuntimeStatus;
  active_model_id: string;
  provider: string;
  llama_server_found: boolean;
  llama_server_path: string | null;
  idle_unload_secs: number | null;
  last_error: string | null;
}

export interface DetectedLanguage {
  name: string | null;
  confidence: number;
  is_mixed_or_uncertain: boolean;
  suggested_translate_target: string;
}

export interface SelectionContext {
  text: string;
  is_editable: boolean;
  bounds: { x: number; y: number; width: number; height: number } | null;
  app_id: string | null;
  app_name: string | null;
  window_title: string | null;
}

export interface OverlaySessionPayload {
  selection: SelectionContext;
  detected_language: DetectedLanguage;
  matched_profile: ContextProfile;
  start_in_menu: boolean;
}

export interface StreamChunkEvent {
  request_id: string;
  delta: string;
  full_text: string;
  done: boolean;
  tokens_per_sec: number | null;
  error: string | null;
}

export interface AccessibilityStatus {
  granted: boolean;
  platform: string;
  instructions: string;
}

export interface DetectedServer {
  provider: "ollama" | "lm_studio";
  base_url: string;
  reachable: boolean;
  models: string[];
}

export interface DownloadProgressEvent {
  id: string;
  kind: DownloadKind;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  status: DownloadStatus;
  error: string | null;
}

export interface UpdaterEnvironment {
  current_version: string;
  platform: string;
  package_managed: boolean;
  package_manager: string | null;
  update_command: string | null;
  can_self_update: boolean;
  just_updated_from: string | null;
}

export interface UpdateCheckResult {
  available: boolean;
  current_version: string;
  version: string | null;
  date: string | null;
  notes: string | null;
  env: UpdaterEnvironment;
}

export interface UpdateProgressEvent {
  stage: "checking" | "downloading" | "installing" | "relaunching" | "up_to_date" | "available" | "error";
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number;
  version: string | null;
  error: string | null;
}

/** Official website pages the backend is allowed to open in the browser. */
export type WebsitePage = "home" | "privacy" | "terms" | "open_source";
