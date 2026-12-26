import { invoke } from "@tauri-apps/api/core";
import type {
  AccessibilityStatus,
  ApplyOutcome,
  CatalogModel,
  DetectedServer,
  HardwareRecommendation,
  HistoryStoreData,
  InstalledApp,
  ModelRuntimeInfo,
  Settings,
  ThemeMode,
  UpdateCheckResult,
  UpdaterEnvironment,
  WebsitePage,
} from "./types";

export function applyTheme(mode: ThemeMode): void {
  const root = document.documentElement;
  if (mode === "system") {
    const prefersLight = window.matchMedia("(prefers-color-scheme: light)").matches;
    root.dataset.theme = prefersLight ? "light" : "dark";
  } else {
    root.dataset.theme = mode;
  }
}

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  updateSettings: (newSettings: Settings) =>
    invoke<Settings>("update_settings", { newSettings }),
  getHistory: () => invoke<HistoryStoreData>("get_history"),
  recordHistoryEntry: (params: {
    appId: string | null;
    appName: string | null;
    actionLabel: string;
    profileName: string;
    originalText: string;
    revisedText: string;
    isTranslation: boolean;
  }) => invoke<HistoryStoreData>("record_history_entry", params),
  deleteHistoryEntry: (id: string) =>
    invoke<HistoryStoreData>("delete_history_entry", { id }),
  clearHistory: () => invoke<HistoryStoreData>("clear_history"),
  copyText: (text: string) => invoke<void>("copy_text", { text }),
  getCatalog: () => invoke<CatalogModel[]>("get_catalog"),
  getHardwareRecommendation: () =>
    invoke<HardwareRecommendation>("get_hardware_recommendation"),
  getRuntimeInfo: () => invoke<ModelRuntimeInfo>("get_runtime_info"),
  prewarmModel: () => invoke<void>("prewarm_model"),
  unloadModel: () => invoke<void>("unload_model"),
  downloadModel: (modelId: string) => invoke<string>("download_model", { modelId }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),
  deleteModel: (modelId: string) => invoke<void>("delete_model", { modelId }),
  installLlamaServer: () => invoke<string>("install_llama_server"),
  detectLocalServers: () => invoke<DetectedServer[]>("detect_local_servers"),
  getAccessibilityStatus: () =>
    invoke<AccessibilityStatus>("get_accessibility_status"),
  openAccessibilitySettings: () => invoke<void>("open_accessibility_settings"),
  requestAccessibilityPrompt: () =>
    invoke<AccessibilityStatus>("request_accessibility_prompt"),
  getUpdaterInfo: () => invoke<UpdaterEnvironment>("get_updater_info"),
  dismissUpdateBanner: () => invoke<void>("dismiss_update_banner"),
  checkForUpdates: () => invoke<UpdateCheckResult>("check_for_updates"),
  installUpdate: () => invoke<void>("install_update"),
  installHyprlandConfig: () => invoke<string>("install_hyprland_config"),
  setLaunchAtLogin: (enabled: boolean) =>
    invoke<Settings>("set_launch_at_login", { enabled }),
  updateGlobalShortcut: (shortcut: string) =>
    invoke<Settings>("update_global_shortcut", { shortcut }),
  getLogDir: () => invoke<string>("get_log_dir"),
  openLogDir: () => invoke<void>("open_log_dir"),
  openWebsitePage: (page: WebsitePage) => invoke<void>("open_website_page", { page }),
  listInstalledApps: (refresh?: boolean) =>
    invoke<InstalledApp[]>("list_installed_apps", { refresh: refresh ?? false }),
  snoozeGlobal: (minutes: number) => invoke("snooze_global", { minutes }),
  snoozeApp: (appId: string, minutes: number) =>
    invoke("snooze_app", { appId, minutes }),
  turnOffEverywhere: () => invoke<Settings>("turn_off_everywhere"),
  runRewrite: (params: {
    actionId: string;
    originalText: string;
    customInstruction?: string | null;
    targetLanguage?: string | null;
    profileId?: string | null;
  }) => invoke<string>("run_rewrite", params),
  runRefine: (params: {
    originalText: string;
    currentSuggestion: string;
    changeInstruction: string;
    profileId?: string | null;
  }) => invoke<string>("run_refine", params),
  applySuggestion: (text: string, isEditable: boolean) =>
    invoke<ApplyOutcome>("apply_suggestion", { text, isEditable }),
  resizeOverlay: (width: number, height: number) =>
    invoke<void>("resize_overlay", { width, height }),
  hideOverlay: () => invoke<void>("hide_overlay"),
  showSettings: () => invoke<void>("show_settings"),
  openDemoOverlay: () => invoke<void>("open_demo_overlay"),
};
