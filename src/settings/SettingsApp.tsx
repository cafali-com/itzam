import { For, Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import type { JSX } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import {
  ActionsNavIcon,
  AppearanceNavIcon,
  CheckIcon,
  CloseIcon,
  CpuNavIcon,
  GeneralNavIcon,
  HomeNavIcon,
  ItzamGlyph,
  ItzamWordmark,
  LanguagesNavIcon,
  ProfilesNavIcon,
} from "../lib/icons";
import {
  UI_LANGUAGE_OPTIONS,
  applyUiLanguage,
  t,
  type TranslationKey,
} from "../i18n";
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
  UiLanguageSetting,
  UpdateCheckResult,
  UpdateProgressEvent,
  UpdaterEnvironment,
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
  const [updaterEnv, setUpdaterEnv] = createSignal<UpdaterEnvironment | null>(null);
  const [updateCheck, setUpdateCheck] = createSignal<UpdateCheckResult | null>(null);
  const [updateProgress, setUpdateProgress] = createSignal<UpdateProgressEvent | null>(null);
  const [updateError, setUpdateError] = createSignal<string | null>(null);
  const [checkingUpdates, setCheckingUpdates] = createSignal(false);
  const [installingUpdate, setInstallingUpdate] = createSignal(false);
  const [axPromptDismissed, setAxPromptDismissed] = createSignal(false);
  const [axJustGranted, setAxJustGranted] = createSignal(false);
  const [axRequestBusy, setAxRequestBusy] = createSignal(false);

  // Auto-poll macOS Accessibility permission while missing so the prompt clears automatically
  // the moment the user toggles Itzam on in System Settings.
  createEffect(() => {
    const status = ax();
    if (!status || status.platform !== "macos" || status.granted) return;

    const timer = window.setInterval(async () => {
      try {
        const fresh = await api.getAccessibilityStatus();
        setAx(fresh);
        if (fresh.granted) {
          setAxJustGranted(true);
          window.setTimeout(() => {
            setAxJustGranted(false);
            setAxPromptDismissed(false);
          }, 1400);
        }
      } catch {
        // Ignore transient IPC error
      }
    }, 2000);

    onCleanup(() => window.clearInterval(timer));
  });

  async function handleDismissUpdatedBanner() {
    setUpdaterEnv((prev) => (prev ? { ...prev, just_updated_from: null } : prev));
    try {
      await api.dismissUpdateBanner();
    } catch {
      // Non-fatal
    }
  }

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
    return `v${updaterEnv()?.current_version ?? "0.1.2"} · GPLv3`;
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
    setAxRequestBusy(true);
    try {
      const status = await api.requestAccessibilityPrompt();
      setAx(status);
    } finally {
      setAxRequestBusy(false);
    }
  }

  async function refreshAll() {
    const [s, hist, c, h, r, a, l, uEnv] = await Promise.all([
      api.getSettings(),
      api.getHistory(),
      api.getCatalog(),
      api.getHardwareRecommendation(),
      api.getRuntimeInfo(),
      api.getAccessibilityStatus(),
      api.getLogDir(),
      api.getUpdaterInfo(),
    ]);
    setSettings(s);
    applyTheme(s.theme);
    applyUiLanguage(s.general.ui_language);
    setHistory(hist);
    setCatalog(c);
    setHw(h);
    setRuntime(r);
    setAx(a);
    setLogDir(l);
    setUpdaterEnv(uEnv);
  }

  onMount(async () => {
    void refreshAll();
    void loadInstalledApps(false);

    const unlistenSettings = await listen<Settings>("itzam://settings-updated", (e) => {
      setSettings(e.payload);
      applyTheme(e.payload.theme);
      applyUiLanguage(e.payload.general.ui_language);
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

    const unlistenUpdateAvailable = await listen<UpdateCheckResult>(
      "itzam://update-available",
      (e) => {
        setUpdateCheck(e.payload);
        setUpdaterEnv(e.payload.env);
        setUpdateError(null);
      },
    );

    const unlistenUpdateProgress = await listen<UpdateProgressEvent>(
      "itzam://update-progress",
      (e) => {
        setUpdateProgress(e.payload);
        if (e.payload.stage === "error") {
          setUpdateError(e.payload.error ?? "Update failed");
          setInstallingUpdate(false);
        } else if (e.payload.stage === "up_to_date") {
          setInstallingUpdate(false);
        }
      },
    );

    onCleanup(() => {
      unlistenSettings();
      unlistenHistory();
      unlistenRuntime();
      unlistenDownload();
      unlistenUpdateAvailable();
      unlistenUpdateProgress();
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
    applyUiLanguage(saved.general.ui_language);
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

  async function handleCheckForUpdates() {
    setCheckingUpdates(true);
    setUpdateError(null);
    try {
      const res = await api.checkForUpdates();
      setUpdateCheck(res);
      setUpdaterEnv(res.env);
    } catch (err) {
      setUpdateError(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingUpdates(false);
    }
  }

  async function handleInstallUpdate() {
    setInstallingUpdate(true);
    setUpdateError(null);
    setUpdateProgress({
      stage: "downloading",
      downloaded_bytes: 0,
      total_bytes: null,
      percent: 0,
      version: updateCheck()?.version ?? null,
      error: null,
    });
    try {
      await api.installUpdate();
    } catch (err) {
      setUpdateError(err instanceof Error ? err.message : String(err));
      setInstallingUpdate(false);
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

  const navItems: Array<{ id: TabId; labelKey: TranslationKey; icon: () => JSX.Element }> = [
    { id: "home", labelKey: "nav.home", icon: HomeNavIcon },
    { id: "models", labelKey: "nav.models", icon: CpuNavIcon },
    { id: "profiles", labelKey: "nav.profiles", icon: ProfilesNavIcon },
    { id: "languages", labelKey: "nav.languages", icon: LanguagesNavIcon },
    { id: "actions", labelKey: "nav.actions", icon: ActionsNavIcon },
    { id: "appearance", labelKey: "nav.appearance", icon: AppearanceNavIcon },
    { id: "general", labelKey: "nav.general", icon: GeneralNavIcon },
  ];

  const runtimeLabel = () => {
    const status = runtime()?.status;
    if (status === "ready") return t("sidebar.runtimeLoaded");
    if (status === "starting") return t("sidebar.runtimeWaking");
    if (status === "error") return t("sidebar.runtimeError");
    return t("sidebar.runtimeSleeping");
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
                  <span class="nav-item-label">{t(item.labelKey)}</span>
                </button>
              )}
            </For>
          </nav>
        </div>

        <div class="sidebar-footer">
          <Show when={updateCheck()?.available && updateCheck()?.version}>
            <button
              type="button"
              class="btn btn-primary"
              style={{ "font-size": "12px" }}
              onClick={() => {
                setTab("general");
                requestAnimationFrame(() => {
                  requestAnimationFrame(() => {
                    const el = document.getElementById("software-updates-section");
                    if (!el) return;
                    el.scrollIntoView({ behavior: "smooth", block: "start" });
                    el.classList.remove("section-flash");
                    void el.offsetWidth;
                    el.classList.add("section-flash");
                  });
                });
              }}
            >
              {t("updates.sidebarBadge", { version: updateCheck()!.version! })}
            </button>
          </Show>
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
                {t("sidebar.unload")}
              </button>
            </Show>
          </div>
          <button type="button" class="btn" onClick={() => void api.openDemoOverlay()}>
            {t("sidebar.previewHud")}
          </button>
        </div>
      </aside>

      <main class="settings-main">
        <div class="settings-content">
          <Show when={settings()}>
          {(s) => (
            <>
              <Show when={updaterEnv()?.just_updated_from}>
                {(prevVer) => (
                  <div class="updated-banner" role="status">
                    <div class="updated-banner-main">
                      <span class="updated-banner-icon">
                        <CheckIcon />
                      </span>
                      <div>
                        <div class="updated-banner-title">
                          Updated to Itzam v{updaterEnv()!.current_version}
                        </div>
                        <div class="updated-banner-sub">
                          Successfully upgraded from v{prevVer()}. You’re all set.
                        </div>
                      </div>
                    </div>
                    <button
                      type="button"
                      class="icon-btn-sm"
                      title="Dismiss"
                      onClick={() => void handleDismissUpdatedBanner()}
                    >
                      <CloseIcon />
                    </button>
                  </div>
                )}
              </Show>

              <Show
                when={
                  s().general.onboarding_completed &&
                  ax()?.platform === "macos" &&
                  !ax()?.granted &&
                  axPromptDismissed()
                }
              >
                <div class="ax-inline-banner" role="alert">
                  <div class="ax-inline-banner-text">
                    <strong>Accessibility permission required</strong> to detect text selections
                    and replace text in other apps.
                  </div>
                  <div class="row-actions">
                    <button
                      type="button"
                      class="btn btn-sm btn-primary"
                      disabled={axRequestBusy()}
                      onClick={() => void handleRequestAccessibility()}
                    >
                      {t("onboarding.requestPerm")}
                    </button>
                    <button
                      type="button"
                      class="btn btn-sm"
                      onClick={() => void api.openAccessibilitySettings()}
                    >
                      {t("onboarding.openSysSettings")}
                    </button>
                  </div>
                </div>
              </Show>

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
                    <h1 class="page-title">{t("languages.title")}</h1>
                    <p class="page-desc">{t("languages.desc")}</p>
                  </div>
                </div>

                <div class="section-card">
                  <h2 class="section-title">{t("languages.preferredTitle")}</h2>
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
                  <h2 class="section-title">{t("languages.translateTitle")}</h2>
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{t("languages.primary")}</div>
                      <div class="setting-help">{t("languages.primaryHelp")}</div>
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
                      <div class="setting-label">{t("languages.secondary")}</div>
                      <div class="setting-help">{t("languages.secondaryHelp")}</div>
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
                      <div class="setting-label">{t("languages.alwaysTo")}</div>
                      <div class="setting-help">{t("languages.alwaysToHelp")}</div>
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
                        {t("languages.autoFlip", {
                          primary: s().languages.primary_language,
                          secondary: s().languages.secondary_language,
                        })}
                      </option>
                      <For each={SUPPORTED_LANGUAGES}>
                        {(l) => <option value={l}>{l}</option>}
                      </For>
                    </select>
                  </div>
                </div>

                <div class="section-card">
                  <h2 class="section-title">{t("languages.pinnedTitle")}</h2>
                  <p class="setting-help" style={{ "margin-top": 0, "margin-bottom": "10px" }}>
                    {t("languages.pinnedHelp")}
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
                    <h1 class="page-title">{t("appearance.title")}</h1>
                    <p class="page-desc">{t("appearance.desc")}</p>
                  </div>
                </div>

                <div class="section-card">
                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{t("appearance.theme")}</div>
                      <div class="setting-help">{t("appearance.themeHelp")}</div>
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
                            {t(`appearance.${mode}` as TranslationKey)}
                          </button>
                        )}
                      </For>
                    </div>
                  </div>

                  <div class="setting-row">
                    <div>
                      <div class="setting-label">{t("appearance.uiLanguage")}</div>
                      <div class="setting-help">{t("appearance.uiLanguageHelp")}</div>
                    </div>
                    <select
                      class="select-input"
                      value={s().general.ui_language ?? "system"}
                      onChange={(e) => {
                        const val = e.currentTarget.value as UiLanguageSetting;
                        applyUiLanguage(val);
                        void patchSettings((d) => {
                          d.general.ui_language = val;
                        });
                      }}
                    >
                      <option value="system">{t("appearance.systemAuto")}</option>
                      <For each={UI_LANGUAGE_OPTIONS}>
                        {(opt) => <option value={opt.value}>{opt.label}</option>}
                      </For>
                    </select>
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
                  updaterEnv={updaterEnv}
                  updateCheck={updateCheck}
                  updateProgress={updateProgress}
                  updateError={updateError}
                  checkingUpdates={checkingUpdates}
                  installingUpdate={installingUpdate}
                  onCheckForUpdates={handleCheckForUpdates}
                  onInstallUpdate={handleInstallUpdate}
                  patchSettings={patchSettings}
                  onSettingsUpdated={(saved) => {
                    setSettings(saved);
                    applyTheme(saved.theme);
                    applyUiLanguage(saved.general.ui_language);
                  }}
                  onRequestAccessibility={handleRequestAccessibility}
                  onRefreshAccessibility={refreshAccessibility}
                />
              </Show>
            </>
          )}
          </Show>
        </div>
      </main>

      <Show when={showLoreModal()}>
        <ItzamLoreModal onClose={() => setShowLoreModal(false)} />
      </Show>

      {/* Focused macOS Accessibility Permission Modal (when missing after onboarding) */}
      <Show
        when={
          settings()?.general.onboarding_completed &&
          ax()?.platform === "macos" &&
          ((!ax()?.granted && !axPromptDismissed()) || axJustGranted())
        }
      >
        <div class="modal-backdrop">
          <div class="modal-card ax-modal" role="dialog" aria-modal="true" aria-label="Accessibility Permission Required">
            <div class="modal-header">
              <div class="ax-modal-title-row">
                <span class={`ax-modal-icon ${axJustGranted() ? "granted" : ""}`}>
                  <Show when={axJustGranted()} fallback={<ItzamGlyph size={18} />}>
                    <CheckIcon />
                  </Show>
                </span>
                <div>
                  <h2 class="modal-title">
                    {axJustGranted()
                      ? "Accessibility Permission Granted!"
                      : "Enable Accessibility Permission"}
                  </h2>
                  <p class="modal-subtitle">
                    {axJustGranted()
                      ? "Itzam is active and ready whenever you select text."
                      : "macOS requires Accessibility access after installing or updating Itzam."}
                  </p>
                </div>
              </div>
              <Show when={!axJustGranted()}>
                <button
                  type="button"
                  class="icon-btn-sm"
                  title="Remind me later"
                  onClick={() => setAxPromptDismissed(true)}
                >
                  <CloseIcon />
                </button>
              </Show>
            </div>

            <Show when={!axJustGranted()}>
              <div class="modal-body">
                <p class="ax-modal-copy">
                  Without Accessibility access, Itzam cannot detect selected text or replace edits
                  in other apps. Click <strong>Grant Permission</strong> below and toggle{" "}
                  <strong>Itzam</strong> on under{" "}
                  <strong>System Settings → Privacy &amp; Security → Accessibility</strong>.
                </p>
                <p class="ax-modal-hint">
                  This window will automatically detect when you turn it on (no restart needed).
                </p>
              </div>

              <div class="modal-footer">
                <button
                  type="button"
                  class="btn btn-sm"
                  onClick={() => setAxPromptDismissed(true)}
                >
                  Later
                </button>
                <div class="row-actions">
                  <button
                    type="button"
                    class="btn btn-sm"
                    onClick={() => void api.openAccessibilitySettings()}
                  >
                    {t("onboarding.openSysSettings")}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm btn-primary"
                    disabled={axRequestBusy()}
                    onClick={() => void handleRequestAccessibility()}
                  >
                    {t("onboarding.requestPerm")}
                  </button>
                </div>
              </div>
            </Show>
          </div>
        </div>
      </Show>
    </div>
  );
}
