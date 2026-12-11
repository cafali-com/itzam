import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import type { JSX } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import {
  ActionsNavIcon,
  AppearanceNavIcon,
  CpuNavIcon,
  GeneralNavIcon,
  HomeNavIcon,
  ItzamWordmark,
  LanguagesNavIcon,
  ProfilesNavIcon,
} from "../lib/icons";
import { api, applyTheme } from "../lib/ipc";
import type {
  AccessibilityStatus,
  CatalogModel,
  DownloadProgressEvent,
  HardwareRecommendation,
  HistoryStoreData,
  InstalledApp,
  ModelRuntimeInfo,
  Settings,
  ThemeMode,
} from "../lib/types";
import { ActionsTab } from "./ActionsTab";
import { SUPPORTED_LANGUAGES } from "./constants";
import { GeneralTab } from "./GeneralTab";
import { HomeTab } from "./HomeTab";
import { ItzamLoreModal } from "./ItzamLoreModal";
import { ModelsTab } from "./ModelsTab";
import { OnboardingBanner } from "./OnboardingBanner";
import { ProfilesTab } from "./ProfilesTab";

type TabId = "home" | "models" | "profiles" | "languages" | "actions" | "appearance" | "general";

export function SettingsApp() {
  const [tab, setTab] = createSignal<TabId>("home");
  const [settings, setSettings] = createSignal<Settings | null>(null);
  const [history, setHistory] = createSignal<HistoryStoreData>({
    total_rewrites: 0,
    total_words: 0,
    entries: [],
  });
  const [catalog, setCatalog] = createSignal<CatalogModel[]>([]);
  const [hw, setHw] = createSignal<HardwareRecommendation | null>(null);
  const [runtime, setRuntime] = createSignal<ModelRuntimeInfo | null>(null);
  const [ax, setAx] = createSignal<AccessibilityStatus | null>(null);
  const [logDir, setLogDir] = createSignal("");
  const [downloads, setDownloads] = createSignal<Record<string, DownloadProgressEvent>>({});
  const [pendingActivateModelId, setPendingActivateModelId] = createSignal<string | null>(null);
  const [installedApps, setInstalledApps] = createSignal<InstalledApp[]>([]);
  const [loadingApps, setLoadingApps] = createSignal(false);
  const [showLoreModal, setShowLoreModal] = createSignal(false);
  const [logoTapCount, setLogoTapCount] = createSignal(0);

  let logoClickResetTimer: number | undefined;

  function handleBrandClick() {
    const next = logoTapCount() + 1;
    if (logoClickResetTimer !== undefined) {
      window.clearTimeout(logoClickResetTimer);
    }
    if (next >= 3) {
      setLogoTapCount(0);
      setShowLoreModal(true);
      return;
    }
    setLogoTapCount(next);
    logoClickResetTimer = window.setTimeout(() => {
      setLogoTapCount(0);
    }, 1800);
  }

  const brandSubText = () => {
    const taps = logoTapCount();
    if (taps === 1) return "Keep tapping… 2 more";
    if (taps === 2) return "One more tap…";
    return "v0.1.0 · GPLv3";
  };

  async function loadInstalledApps(refresh = false) {
    setLoadingApps(true);
    try {
      const list = await api.listInstalledApps(refresh);
      setInstalledApps(list);
    } catch {
      // Non-fatal: app discovery can be retried from the picker modal.
    } finally {
      setLoadingApps(false);
    }
  }

  async function refreshModelsAndRuntime() {
    const [c, r] = await Promise.all([api.getCatalog(), api.getRuntimeInfo()]);
    setCatalog(c);
    setRuntime(r);
  }

  async function refreshAccessibility() {
    setAx(await api.getAccessibilityStatus());
  }

  async function handleRequestAccessibility() {
    const status = await api.requestAccessibilityPrompt();
    setAx(status);
  }

  async function refreshAll() {
    const [s, hist, c, h, r, a, l] = await Promise.all([
      api.getSettings(),
      api.getHistory(),
      api.getCatalog(),
      api.getHardwareRecommendation(),
      api.getRuntimeInfo(),
      api.getAccessibilityStatus(),
      api.getLogDir(),
    ]);
    setSettings(s);
    applyTheme(s.theme);
    setHistory(hist);
    setCatalog(c);
    setHw(h);
    setRuntime(r);
    setAx(a);
    setLogDir(l);
  }

  onMount(async () => {
    void refreshAll();
    void loadInstalledApps(false);

    const unlistenSettings = await listen<Settings>("itzam://settings-updated", (e) => {
      setSettings(e.payload);
      applyTheme(e.payload.theme);
    });

    const unlistenHistory = await listen<HistoryStoreData>("itzam://history-updated", (e) => {
      setHistory(e.payload);
    });

    const unlistenRuntime = await listen<ModelRuntimeInfo>("itzam://runtime-status", (e) => {
      setRuntime(e.payload);
    });

    const unlistenDownload = await listen<DownloadProgressEvent>(
      "itzam://download-progress",
      (e) => {
        const ev = e.payload;
        if (ev.status === "completed") {
          setDownloads((prev) => {
            const next = { ...prev };
            delete next[ev.id];
            return next;
          });
          if (ev.kind === "model" && pendingActivateModelId() === ev.id) {
            setPendingActivateModelId(null);
            void patchSettings((d) => {
              d.models.provider = "local_llama";
              d.models.active_model_id = ev.id;
            });
          } else {
            void refreshModelsAndRuntime();
          }
        } else if (ev.status === "cancelled") {
          setDownloads((prev) => {
            const next = { ...prev };
            delete next[ev.id];
            return next;
          });
          if (pendingActivateModelId() === ev.id) {
            setPendingActivateModelId(null);
          }
        } else {
          setDownloads((prev) => ({ ...prev, [ev.id]: ev }));
        }
      },
    );

    onCleanup(() => {
      unlistenSettings();
      unlistenHistory();
      unlistenRuntime();
      unlistenDownload();
    });
  });

  async function patchSettings(mutator: (draft: Settings) => void) {
    const cur = settings();
    if (!cur) return;
    const next: Settings = structuredClone(cur);
    mutator(next);
    const saved = await api.updateSettings(next);
    setSettings(saved);
    applyTheme(saved.theme);
    await refreshModelsAndRuntime();
  }

  async function handleStartModelDownload(modelId: string, activateWhenReady = false) {
    if (activateWhenReady) {
      setPendingActivateModelId(modelId);
    }
    setDownloads((prev) => ({
      ...prev,
      [modelId]: {
        id: modelId,
        kind: "model",
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 0,
        status: "downloading",
        error: null,
      },
    }));
    try {
      await api.downloadModel(modelId);
    } catch (err) {
      setDownloads((prev) => ({
        ...prev,
        [modelId]: {
          id: modelId,
          kind: "model",
          downloaded_bytes: 0,
          total_bytes: 0,
          percent: 0,
          status: "error",
          error: err instanceof Error ? err.message : String(err),
        },
      }));
    }
  }

  async function handleInstallRuntime() {
    const runtimeId = "llama-server";
    setDownloads((prev) => ({
      ...prev,
      [runtimeId]: {
        id: runtimeId,
        kind: "runtime",
        downloaded_bytes: 0,
        total_bytes: 0,
        percent: 0,
        status: "downloading",
        error: null,
      },
    }));
    try {
      await api.installLlamaServer();
    } catch (err) {
      setDownloads((prev) => ({
        ...prev,
        [runtimeId]: {
          id: runtimeId,
          kind: "runtime",
          downloaded_bytes: 0,
          total_bytes: 0,
          percent: 0,
          status: "error",
          error: err instanceof Error ? err.message : String(err),
        },
      }));
    }
  }

  async function handleCancelDownload(id: string) {
    try {
      await api.cancelDownload(id);
    } finally {
      setDownloads((prev) => {
        const next = { ...prev };
        delete next[id];
        return next;
      });
    }
  }

  const navItems: Array<{ id: TabId; label: string; icon: () => JSX.Element }> = [
    { id: "home", label: "Home", icon: HomeNavIcon },
    { id: "models", label: "Models", icon: CpuNavIcon },
    { id: "profiles", label: "Profiles", icon: ProfilesNavIcon },
    { id: "languages", label: "Languages", icon: LanguagesNavIcon },
    { id: "actions", label: "Actions", icon: ActionsNavIcon },
    { id: "appearance", label: "Appearance", icon: AppearanceNavIcon },
    { id: "general", label: "General & Privacy", icon: GeneralNavIcon },
  ];

  const runtimeLabel = () => {
    const status = runtime()?.status;
    if (status === "ready") return "Model Loaded";
    if (status === "starting") return "Waking…";
    if (status === "error") return "Runtime Error";
    return "Sleeping · 0 MB";
  };

  return (
    <div class="settings-shell">
      <aside class="settings-sidebar">
        <div>
          <button
            type="button"
            class={`brand-header brand-header-btn ${logoTapCount() > 0 ? "hint-active" : ""}`}
            onClick={handleBrandClick}
            aria-label="Itzam"
          >
            <ItzamWordmark height={24} />
            <div class={`brand-sub ${logoTapCount() > 0 ? "brand-sub-hint" : ""}`}>
              {brandSubText()}
            </div>
          </button>

          <nav class="nav-list">
            <For each={navItems}>
              {(item) => (
                <button
                  type="button"
                  class={`nav-item ${tab() === item.id ? "active" : ""}`}
                  onClick={() => setTab(item.id)}
                >
                  <span class="nav-item-icon">{item.icon()}</span>
                  <span class="nav-item-label">{item.label}</span>
                </button>
              )}
            </For>
          </nav>
        </div>

        <div class="sidebar-footer">
          <div class="runtime-pill" title={runtime()?.last_error ?? undefined}>
            <span>
              <span class={`status-dot ${runtime()?.status ?? "sleeping"}`} />
              {runtimeLabel()}
            </span>
            <Show when={runtime()?.status === "ready"}>
              <button
                type="button"
                class="btn"
                style={{ padding: "3px 7px", "font-size": "11px" }}
                onClick={async () => {
                  await api.unloadModel();
                  setRuntime(await api.getRuntimeInfo());
                }}
              >
                Unload
              </button>
            </Show>
          </div>
          <button type="button" class="btn" onClick={() => void api.openDemoOverlay()}>
            Preview Overlay HUD
          </button>
        </div>
      </aside>

      <main class="settings-main">
        <Show when={settings()}>
          {(s) => (
            <>
              <Show when={!s().general.onboarding_completed}>
                <OnboardingBanner
                  settings={s}
                  ax={ax}
                  runtime={runtime}
                  catalog={catalog}
                  hw={hw}
                  downloads={downloads}
                  onRequestAccessibility={handleRequestAccessibility}
                  onInstallRuntime={handleInstallRuntime}
                  onDownloadRecommended={handleStartModelDownload}
                  onGoToModels={() => setTab("models")}
                  onDismiss={() =>
                    patchSettings((d) => {
                      d.general.onboarding_completed = true;
                    })
                  }
                />
              </Show>

              <Show when={tab() === "home"}>
                <HomeTab
                  settings={s}
                  history={history}
                  catalog={catalog}
                  runtime={runtime}
                  onNavigate={(target) => setTab(target)}
                  onHistoryUpdated={(next) => setHistory(next)}
                />
              </Show>

              <Show when={tab() === "models"}>
                <ModelsTab
                  settings={s}
                  catalog={catalog}
                  hw={hw}
                  runtime={runtime}
                  downloads={downloads}
                  pendingActivateModelId={pendingActivateModelId}
                  patchSettings={patchSettings}
                  refreshModelsAndRuntime={refreshModelsAndRuntime}
                  onStartModelDownload={handleStartModelDownload}
                  onCancelDownload={handleCancelDownload}
                  onInstallRuntime={handleInstallRuntime}
                />
              </Show>

              <Show when={tab() === "profiles"}>
                <ProfilesTab
                  settings={s}
                  installedApps={installedApps}
                  loadingApps={loadingApps}
                  onRefreshApps={() => loadInstalledApps(true)}
                  patchSettings={patchSettings}
                />
              </Show>

              <Show when={tab() === "languages"}>
                <div class="page-header">
                  <div>
                    <h1 class="page-title">Languages & Translation</h1>
                    <p class="page-desc">
                      Select the languages you write in to make local language detection faster and
                      more accurate.
                    </p>
                  </div>
                </div>

                <div class="section-card">
                  <h2 class="section-title">Preferred Writing Languages</h2>
                  <div class="chip-group">
                    <For each={SUPPORTED_LANGUAGES}>
                      {(lang) => {
                        const active = () => s().languages.preferred_languages.includes(lang);
                        return (
                          <button
                            type="button"
                            class={`chip ${active() ? "active" : ""}`}
                            onClick={() =>
                              void patchSettings((d) => {
                                const list = d.languages.preferred_languages;
                                const i = list.indexOf(lang);
                                if (i >= 0 && list.length > 1) list.splice(i, 1);
                                else if (i < 0) list.push(lang);
                              })
                            }
                          >
                            {lang}
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </div>

                <div class="section-card">
                  <h2 class="section-title">1-Click Translate Behavior</h2>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">Primary Language</div>
                      <div class="setting-help">
                        Auto-flip target when writing in secondary language.
                      </div>
                    </div>
                    <select
                      class="select-input"
                      value={s().languages.primary_language}
                      onChange={(e) =>
                        void patchSettings((d) => {
                          d.languages.primary_language = e.currentTarget.value;
                        })
                      }
                    >
                      <For each={SUPPORTED_LANGUAGES}>
                        {(l) => <option value={l}>{l}</option>}
                      </For>
                    </select>
                  </div>

                  <div class="setting-row">
                    <div>
                      <div class="setting-label">Secondary Language</div>
                      <div class="setting-help">
                        Auto-flip target when writing in primary language.
                      </div>
                    </div>
                    <select
                      class="select-input"
                      value={s().languages.secondary_language}
                      onChange={(e) =>
                        void patchSettings((d) => {
                          d.languages.secondary_language = e.currentTarget.value;
                        })
                      }
                    >
                      <For each={SUPPORTED_LANGUAGES}>
                        {(l) => <option value={l}>{l}</option>}
                      </For>
                    </select>
                  </div>

                  <div class="setting-row">
                    <div>
                      <div class="setting-label">Always Translate To (Override)</div>
                      <div class="setting-help">
                        Leave on Auto-Flip to switch between Primary and Secondary automatically.
                      </div>
                    </div>
                    <select
                      class="select-input"
                      value={s().languages.always_translate_to ?? ""}
                      onChange={(e) =>
                        void patchSettings((d) => {
                          d.languages.always_translate_to = e.currentTarget.value || null;
                        })
                      }
                    >
                      <option value="">
                        Auto-Flip ({s().languages.primary_language} ↔{" "}
                        {s().languages.secondary_language})
                      </option>
                      <For each={SUPPORTED_LANGUAGES}>
                        {(l) => <option value={l}>{l}</option>}
                      </For>
                    </select>
                  </div>
                </div>

                <div class="section-card">
                  <h2 class="section-title">Pinned Translate Submenu Languages</h2>
                  <p class="setting-help" style={{ "margin-top": 0, "margin-bottom": "10px" }}>
                    Languages shown when expanding the Translate submenu (›) in the overlay HUD.
                  </p>
                  <div class="chip-group">
                    <For each={SUPPORTED_LANGUAGES}>
                      {(lang) => {
                        const pinned = () => s().languages.pinned_translate_languages.includes(lang);
                        return (
                          <button
                            type="button"
                            class={`chip ${pinned() ? "active" : ""}`}
                            onClick={() =>
                              void patchSettings((d) => {
                                const list = d.languages.pinned_translate_languages;
                                const i = list.indexOf(lang);
                                if (i >= 0 && list.length > 1) list.splice(i, 1);
                                else if (i < 0) list.push(lang);
                              })
                            }
                          >
                            {lang}
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </div>
              </Show>

              <Show when={tab() === "actions"}>
                <ActionsTab settings={s} patchSettings={patchSettings} />
              </Show>

              <Show when={tab() === "appearance"}>
                <div class="page-header">
                  <div>
                    <h1 class="page-title">Appearance</h1>
                    <p class="page-desc">
                      Zero-runtime CSS design tokens with System, Dark, and Light themes.
                    </p>
                  </div>
                </div>

                <div class="section-card">
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">Theme</div>
                      <div class="setting-help">
                        Defaults to Dark Glass matching the floating HUD.
                      </div>
                    </div>
                    <div class="chip-group">
                      <For each={["dark", "light", "system"] as ThemeMode[]}>
                        {(mode) => (
                          <button
                            type="button"
                            class={`chip ${s().theme === mode ? "active" : ""}`}
                            onClick={() =>
                              void patchSettings((d) => {
                                d.theme = mode;
                              })
                            }
                          >
                            {mode[0].toUpperCase() + mode.slice(1)}
                          </button>
                        )}
                      </For>
                    </div>
                  </div>
                </div>
              </Show>

              <Show when={tab() === "general"}>
                <GeneralTab
                  settings={s}
                  ax={ax}
                  logDir={logDir}
                  installedApps={installedApps}
                  loadingApps={loadingApps}
                  onRefreshApps={() => loadInstalledApps(true)}
                  patchSettings={patchSettings}
                  onSettingsUpdated={(saved) => {
                    setSettings(saved);
                    applyTheme(saved.theme);
                  }}
                  onRequestAccessibility={handleRequestAccessibility}
                  onRefreshAccessibility={refreshAccessibility}
                />
              </Show>
            </>
          )}
        </Show>
      </main>

      <Show when={showLoreModal()}>
        <ItzamLoreModal onClose={() => setShowLoreModal(false)} />
      </Show>
    </div>
  );
}
