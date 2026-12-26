import { For, Show, createSignal, onCleanup } from "solid-js";
import { t, type TranslationKey } from "../i18n";
import {
  AppsGridIcon,
  CopyIcon,
  DownloadIcon,
  ExternalLinkIcon,
  FolderIcon,
  RefreshIcon,
} from "../lib/icons";
import { api } from "../lib/ipc";
import type {
  AccessibilityStatus,
  HistoryRetention,
  InstalledApp,
  Settings,
  UpdateCheckResult,
  UpdateProgressEvent,
  UpdaterEnvironment,
  WebsitePage,
} from "../lib/types";
import { AppIconThumb, AppPickerModal, resolveAppDisplay } from "./AppPickerModal";
import { HISTORY_RETENTION_OPTIONS, formatBytes } from "./constants";

interface GeneralTabProps {
  settings: () => Settings;
  ax: () => AccessibilityStatus | null;
  logDir: () => string;
  installedApps: () => InstalledApp[];
  loadingApps: () => boolean;
  onRefreshApps: () => Promise<void>;
  updaterEnv: () => UpdaterEnvironment | null;
  updateCheck: () => UpdateCheckResult | null;
  updateProgress: () => UpdateProgressEvent | null;
  updateError: () => string | null;
  checkingUpdates: () => boolean;
  installingUpdate: () => boolean;
  onCheckForUpdates: () => Promise<void>;
  onInstallUpdate: () => Promise<void>;
  patchSettings: (mutator: (draft: Settings) => void) => Promise<void>;
  onSettingsUpdated: (saved: Settings) => void;
  onRequestAccessibility: () => Promise<void>;
  onRefreshAccessibility: () => Promise<void>;
}

const RETENTION_KEYS: Record<HistoryRetention, TranslationKey> = {
  off: "retention.off",
  days1: "retention.days1",
  days5: "retention.days5",
  days30: "retention.days30",
  forever: "retention.forever",
};

const INFO_PAGES: Array<{ page: WebsitePage; labelKey: TranslationKey }> = [
  { page: "privacy", labelKey: "about.privacy" },
  { page: "terms", labelKey: "about.terms" },
  { page: "open_source", labelKey: "about.openSource" },
];

function normalizeKeyForTauri(ev: KeyboardEvent): string | null {
  const code = ev.code;
  if (code.startsWith("Key") && code.length === 4) return code.slice(3);
  if (code.startsWith("Digit") && code.length === 6) return code.slice(5);
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (code === "Space") return "Space";
  if (code === "Enter") return "Enter";
  if (code === "Tab") return "Tab";
  if (code === "Backspace") return "Backspace";
  if (code === "ArrowUp") return "Up";
  if (code === "ArrowDown") return "Down";
  if (code === "ArrowLeft") return "Left";
  if (code === "ArrowRight") return "Right";
  if (ev.key.length === 1 && /[a-z0-9]/i.test(ev.key)) return ev.key.toUpperCase();
  return null;
}

export function GeneralTab(props: GeneralTabProps) {
  const [recording, setRecording] = createSignal(false);
  const [manualEditing, setManualEditing] = createSignal(false);
  const [manualValue, setManualValue] = createSignal("");
  const [shortcutFeedback, setShortcutFeedback] = createSignal<{
    kind: "ok" | "error";
    text: string;
  } | null>(null);
  const [autostartFeedback, setAutostartFeedback] = createSignal<string | null>(null);
  const [axBusy, setAxBusy] = createSignal(false);
  const [hyprFeedback, setHyprFeedback] = createSignal<string | null>(null);
  const [pickingIgnoredApps, setPickingIgnoredApps] = createSignal(false);
  const [copiedUpdateCmd, setCopiedUpdateCmd] = createSignal(false);

  const [linkErrorAt, setLinkErrorAt] = createSignal<"history" | "about" | null>(null);

  async function openPage(page: WebsitePage, from: "history" | "about") {
    setLinkErrorAt(null);
    try {
      await api.openWebsitePage(page);
    } catch {
      setLinkErrorAt(from);
    }
  }

  let recordListener: ((ev: KeyboardEvent) => void) | null = null;

  function stopRecording() {
    setRecording(false);
    if (recordListener) {
      window.removeEventListener("keydown", recordListener, true);
      recordListener = null;
    }
  }

  onCleanup(() => {
    stopRecording();
  });

  async function applyShortcut(shortcut: string) {
    const trimmed = shortcut.trim();
    if (!trimmed) return;
    setShortcutFeedback(null);
    try {
      const saved = await api.updateGlobalShortcut(trimmed);
      props.onSettingsUpdated(saved);
      setShortcutFeedback({ kind: "ok", text: `Shortcut updated to ${trimmed}` });
    } catch (err) {
      setShortcutFeedback({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    }
  }

  function startRecording() {
    stopRecording();
    setManualEditing(false);
    setShortcutFeedback(null);
    setRecording(true);

    recordListener = (ev: KeyboardEvent) => {
      ev.preventDefault();
      ev.stopPropagation();

      if (ev.key === "Escape") {
        stopRecording();
        return;
      }

      if (
        ev.key === "Meta" ||
        ev.key === "Control" ||
        ev.key === "Shift" ||
        ev.key === "Alt"
      ) {
        return;
      }

      const mods: string[] = [];
      if (ev.metaKey || ev.ctrlKey) mods.push("CommandOrControl");
      if (ev.altKey) mods.push("Alt");
      if (ev.shiftKey) mods.push("Shift");

      const mainKey = normalizeKeyForTauri(ev);
      if (!mainKey || mods.length === 0) {
        setShortcutFeedback({
          kind: "error",
          text: "Include at least one modifier key (Cmd/Ctrl, Alt, or Shift) plus a key.",
        });
        return;
      }

      const combo = [...mods, mainKey].join("+");
      stopRecording();
      void applyShortcut(combo);
    };

    window.addEventListener("keydown", recordListener, true);
  }

  async function toggleLaunchAtLogin(enabled: boolean) {
    setAutostartFeedback(null);
    try {
      const saved = await api.setLaunchAtLogin(enabled);
      props.onSettingsUpdated(saved);
    } catch (err) {
      setAutostartFeedback(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleRequestPermission() {
    setAxBusy(true);
    try {
      await props.onRequestAccessibility();
    } finally {
      setAxBusy(false);
    }
  }

  const defaultShortcut = () =>
    props.ax()?.platform === "linux-hyprland" ? "Super+Shift+R" : "CommandOrControl+Shift+G";

  return (
    <>
      <div class="page-header">
        <div>
          <h1 class="page-title">{t("general.title")}</h1>
          <p class="page-desc">{t("general.desc")}</p>
        </div>
      </div>

      {/* Global Shortcut */}
      <div class="section-card">
        <h2 class="section-title">{t("general.shortcutSection")}</h2>

        <div class="setting-row">
          <div style={{ flex: "1" }}>
            <div class="setting-label">{t("general.shortcutLabel")}</div>
            <div class="setting-help">{t("general.shortcutHelp")}</div>
          </div>

          <div class="row-actions">
            <Show
              when={!manualEditing()}
              fallback={
                <form
                  class="input-action-row"
                  onSubmit={(ev) => {
                    ev.preventDefault();
                    setManualEditing(false);
                    void applyShortcut(manualValue());
                  }}
                >
                  <input
                    type="text"
                    class="text-input mono"
                    style={{ width: "210px" }}
                    value={manualValue()}
                    onInput={(e) => setManualValue(e.currentTarget.value)}
                  />
                  <button type="submit" class="btn btn-sm btn-primary">
                    {t("general.save")}
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm"
                    onClick={() => setManualEditing(false)}
                  >
                    {t("general.cancel")}
                  </button>
                </form>
              }
            >
              <kbd class={`kbd-chip ${recording() ? "recording" : ""}`}>
                {recording()
                  ? t("general.pressShortcut")
                  : props.settings().trigger.global_shortcut}
              </kbd>
              <button
                type="button"
                class={`btn btn-sm ${recording() ? "btn-primary" : ""}`}
                onClick={() => (recording() ? stopRecording() : startRecording())}
              >
                {recording() ? t("general.listening") : t("general.record")}
              </button>
              <button
                type="button"
                class="btn btn-sm"
                onClick={() => {
                  stopRecording();
                  setManualValue(props.settings().trigger.global_shortcut);
                  setManualEditing(true);
                }}
              >
                {t("general.edit")}
              </button>
              <Show when={props.settings().trigger.global_shortcut !== defaultShortcut()}>
                <button
                  type="button"
                  class="btn btn-sm"
                  onClick={() => void applyShortcut(defaultShortcut())}
                >
                  {t("general.reset")}
                </button>
              </Show>
            </Show>
          </div>
        </div>

        <Show when={shortcutFeedback()}>
          {(fb) => (
            <div
              class={`inline-alert ${fb().kind === "error" ? "danger" : "success"}`}
              style={{ "margin-top": "10px" }}
            >
              {fb().text}
            </div>
          )}
        </Show>
      </div>

      {/* Trigger & Startup */}
      <div class="section-card">
        <h2 class="section-title">{t("general.triggerSection")}</h2>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("general.enableTriggers")}</div>
            <div class="setting-help">{t("general.enableTriggersHelp")}</div>
          </div>
          <input
            type="checkbox"
            checked={props.settings().trigger.enabled}
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.trigger.enabled = e.currentTarget.checked;
              })
            }
          />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("general.autoEditable")}</div>
            <div class="setting-help">{t("general.autoEditableHelp")}</div>
          </div>
          <input
            type="checkbox"
            checked={props.settings().trigger.auto_show_editable}
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.trigger.auto_show_editable = e.currentTarget.checked;
              })
            }
          />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("general.autoReadOnly")}</div>
            <div class="setting-help">{t("general.autoReadOnlyHelp")}</div>
          </div>
          <input
            type="checkbox"
            checked={props.settings().trigger.auto_show_all_apps}
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.trigger.auto_show_all_apps = e.currentTarget.checked;
              })
            }
          />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("general.openOnHover")}</div>
            <div class="setting-help">{t("general.openOnHoverHelp")}</div>
          </div>
          <input
            type="checkbox"
            checked={props.settings().trigger.open_on_hover}
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.trigger.open_on_hover = e.currentTarget.checked;
              })
            }
          />
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("general.launchAtLogin")}</div>
            <div class="setting-help">{t("general.launchAtLoginHelp")}</div>
            <Show when={autostartFeedback()}>
              {(msg) => <div class="inline-error-text">{msg()}</div>}
            </Show>
          </div>
          <input
            type="checkbox"
            checked={props.settings().general.launch_at_login}
            onChange={(e) => void toggleLaunchAtLogin(e.currentTarget.checked)}
          />
        </div>

        <div class="setting-row" style={{ "flex-direction": "column", "align-items": "stretch" }}>
          <div class="setting-row" style={{ padding: 0, "border-bottom": "none" }}>
            <div style={{ flex: "1", "min-width": "0" }}>
              <div class="setting-label">{t("general.ignoredApps")}</div>
              <div class="setting-help">
                {t("general.ignoredAppsHelp", {
                  shortcut: props.settings().trigger.global_shortcut,
                })}
              </div>
            </div>
            <button
              type="button"
              class="btn btn-sm"
              onClick={() => setPickingIgnoredApps(true)}
            >
              <AppsGridIcon />
              <span>{t("general.pickApps")}</span>
            </button>
          </div>
          <Show when={props.settings().trigger.ignored_apps.length > 0}>
            <div class="chip-group" style={{ "margin-top": "10px" }}>
              <For each={props.settings().trigger.ignored_apps}>
                {(appId) => {
                  const info = () => resolveAppDisplay(appId, props.installedApps());
                  return (
                    <button
                      type="button"
                      class="app-chip"
                      title={`${info().name} (${appId}) — click to remove from ignored apps`}
                      onClick={() =>
                        void props.patchSettings((d) => {
                          d.trigger.ignored_apps = d.trigger.ignored_apps.filter(
                            (x) => x !== appId,
                          );
                        })
                      }
                    >
                      <AppIconThumb name={info().name} iconUrl={info().iconUrl} size={16} />
                      <span>{info().name}</span>
                      <span class="app-chip-x">×</span>
                    </button>
                  );
                }}
              </For>
            </div>
          </Show>
        </div>
      </div>

      <Show when={pickingIgnoredApps()}>
        <AppPickerModal
          title="Ignored Apps"
          subtitle="Itzam will stay quiet in these apps during text selection, while still working on demand via your global shortcut."
          mode="ignored"
          installedApps={props.installedApps}
          loadingApps={props.loadingApps}
          onRefreshApps={props.onRefreshApps}
          appIds={props.settings().trigger.ignored_apps}
          onSave={async (next) => {
            await props.patchSettings((d) => {
              d.trigger.ignored_apps = next.appIds;
            });
          }}
          onClose={() => setPickingIgnoredApps(false)}
        />
      </Show>

      {/* Permissions & Logging */}
      <div class="section-card">
        <h2 class="section-title">{t("general.permissionsSection")}</h2>

        <div class="setting-row">
          <div style={{ flex: "1" }}>
            <div class="model-name-line">
              <span class="setting-label">
                {t("general.accessibility", { platform: props.ax()?.platform ?? "unknown" })}
              </span>
              <span class={`badge ${props.ax()?.granted ? "green" : ""}`}>
                {props.ax()?.granted ? t("general.granted") : t("general.needsPermission")}
              </span>
            </div>
            <div class="setting-help">{props.ax()?.instructions}</div>
          </div>

          <div class="row-actions">
            <Show when={props.ax()?.platform === "linux-hyprland"}>
              <button
                type="button"
                class="btn btn-sm btn-primary"
                onClick={async () => {
                  try {
                    const path = await api.installHyprlandConfig();
                    setHyprFeedback(`Installed Hyprland config at ${path}`);
                  } catch (err) {
                    setHyprFeedback(err instanceof Error ? err.message : String(err));
                  }
                }}
              >
                {t("general.installHyprland")}
              </button>
            </Show>
            <Show when={!props.ax()?.granted && props.ax()?.platform === "macos"}>
              <button
                type="button"
                class="btn btn-sm btn-primary"
                disabled={axBusy()}
                onClick={() => void handleRequestPermission()}
              >
                {t("onboarding.requestPerm")}
              </button>
            </Show>
            <Show when={props.ax()?.platform === "macos"}>
              <button
                type="button"
                class="btn btn-sm"
                onClick={() => void api.openAccessibilitySettings()}
              >
                {t("onboarding.openSysSettings")}
              </button>
            </Show>
            <button
              type="button"
              class="icon-btn-sm"
              title="Refresh permission status"
              onClick={() => void props.onRefreshAccessibility()}
            >
              <RefreshIcon />
            </button>
          </div>
        </div>
        <Show when={hyprFeedback()}>
          {(msg) => <div class="inline-feedback" style={{ "margin-bottom": "8px" }}>{msg()}</div>}
        </Show>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("general.localHistory")}</div>
            <div class="setting-help">{t("general.localHistoryHelp")}</div>
            <button
              type="button"
              class="external-link"
              onClick={() => void openPage("privacy", "history")}
            >
              <span>{t("about.privacy")}</span>
              <ExternalLinkIcon />
            </button>
            <Show when={linkErrorAt() === "history"}>
              <div class="inline-error-text" role="alert">{t("about.openFailed")}</div>
            </Show>
          </div>
          <div class="row-actions">
            <select
              class="select-input"
              value={props.settings().general.history_retention}
              onChange={(e) =>
                void props.patchSettings((d) => {
                  d.general.history_retention = e.currentTarget.value as HistoryRetention;
                })
              }
            >
              <For each={HISTORY_RETENTION_OPTIONS}>
                {(opt) => <option value={opt.value}>{t(RETENTION_KEYS[opt.value])}</option>}
              </For>
            </select>
            <button
              type="button"
              class="btn btn-sm"
              onClick={() => void api.clearHistory()}
            >
              {t("general.clear")}
            </button>
          </div>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("general.logVerbosity")}</div>
            <div class="setting-help">{t("general.logVerbosityHelp")}</div>
          </div>
          <select
            class="select-input"
            value={props.settings().general.log_level}
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.general.log_level = e.currentTarget.value;
              })
            }
          >
            <option value="error">Error</option>
            <option value="warn">Warn</option>
            <option value="info">Info (Default)</option>
            <option value="debug">Debug</option>
            <option value="trace">Trace</option>
          </select>
        </div>

        <div class="setting-row">
          <div style={{ flex: "1", "min-width": "0" }}>
            <div class="setting-label">{t("general.logsFolder")}</div>
            <div class="setting-help mono" style={{ "word-break": "break-all" }}>
              {props.logDir() || t("general.loading")}
            </div>
          </div>
          <button
            type="button"
            class="btn"
            onClick={() => void api.openLogDir()}
          >
            <FolderIcon />
            <span>{t("general.openLogsFolder")}</span>
          </button>
        </div>
      </div>

      {/* Software Updates */}
      <div id="software-updates-section" class="section-card">
        <h2 class="section-title">{t("updates.section")}</h2>

        <div class="setting-row">
          <div style={{ flex: "1", "min-width": "0" }}>
            <div class="model-name-line">
              <span class="setting-label">{t("updates.currentVersion")}</span>
              <span class="badge mono">
                v{props.updaterEnv()?.current_version ?? "0.1.0"}
              </span>
              <Show when={props.updaterEnv()?.package_managed && props.updaterEnv()?.package_manager}>
                <span class="badge accent">{props.updaterEnv()!.package_manager}</span>
              </Show>
            </div>
            <Show
              when={props.updateCheck()}
              fallback={
                <div class="setting-help">
                  {props.updaterEnv()?.package_managed && props.updaterEnv()?.update_command
                    ? t("updates.managedBy", {
                        manager: props.updaterEnv()!.package_manager ?? "package manager",
                      })
                    : "GitHub Releases · cafali-com/itzam"}
                </div>
              }
            >
              {(res) => (
                <div class="setting-help">
                  {res().available && res().version
                    ? t("updates.available", { version: res().version! })
                    : t("updates.upToDate", { version: res().current_version })}
                </div>
              )}
            </Show>
          </div>

          <div class="row-actions">
            <Show
              when={
                props.updateCheck()?.available &&
                !props.updaterEnv()?.package_managed &&
                !props.installingUpdate()
              }
            >
              <button
                type="button"
                class="btn btn-sm btn-primary"
                onClick={() => void props.onInstallUpdate()}
              >
                <DownloadIcon />
                <span>{t("updates.installRestart")}</span>
              </button>
            </Show>

            <button
              type="button"
              class="btn btn-sm"
              disabled={props.checkingUpdates() || props.installingUpdate()}
              onClick={() => void props.onCheckForUpdates()}
            >
              <RefreshIcon />
              <span>
                {props.checkingUpdates() ? t("updates.checking") : t("updates.checkNow")}
              </span>
            </button>
          </div>
        </div>

        {/* Live Update Download / Install Progress */}
        <Show when={props.installingUpdate() && props.updateProgress()}>
          {(prog) => (
            <div class="download-progress-row" style={{ "margin-top": "10px", padding: 0 }}>
              <div class="progress-track">
                <div
                  class="progress-fill"
                  style={{ width: `${Math.min(100, Math.max(0, prog().percent))}%` }}
                />
              </div>
              <div class="progress-meta">
                <span>
                  {prog().stage === "installing"
                    ? t("updates.installing")
                    : prog().stage === "relaunching"
                      ? t("updates.relaunching")
                      : t("updates.downloading", {
                          version: prog().version ?? props.updateCheck()?.version ?? "",
                        })}
                  <Show when={prog().stage === "downloading" && prog().downloaded_bytes > 0}>
                    {" · "}
                    {formatBytes(prog().downloaded_bytes)}
                    <Show when={(prog().total_bytes ?? 0) > 0}>
                      {" / "}
                      {formatBytes(prog().total_bytes!)}
                    </Show>
                  </Show>
                </span>
                <span>{Math.round(prog().percent)}%</span>
              </div>
            </div>
          )}
        </Show>

        {/* Package-managed Linux (Omarchy/AUR) update command helper */}
        <Show when={props.updaterEnv()?.package_managed && props.updaterEnv()?.update_command}>
          <div class="folder-item" style={{ "margin-top": "10px" }}>
            <span class="mono" style={{ "user-select": "text" }}>
              {props.updaterEnv()!.update_command}
            </span>
            <button
              type="button"
              class="btn btn-sm"
              onClick={async () => {
                const cmd = props.updaterEnv()?.update_command;
                if (!cmd) return;
                await api.copyText(cmd);
                setCopiedUpdateCmd(true);
                window.setTimeout(() => setCopiedUpdateCmd(false), 1500);
              }}
            >
              <CopyIcon />
              <span>{copiedUpdateCmd() ? t("overlay.copied") : t("overlay.copy")}</span>
            </button>
          </div>
        </Show>

        {/* Release Notes preview when an update is available */}
        <Show when={props.updateCheck()?.available && props.updateCheck()?.notes}>
          <div class="inline-alert" style={{ "margin-top": "10px", "white-space": "pre-wrap" }}>
            {props.updateCheck()!.notes}
          </div>
        </Show>

        <Show when={props.updateError()}>
          {(err) => (
            <div class="inline-alert danger" style={{ "margin-top": "10px" }}>
              {err()}
            </div>
          )}
        </Show>

        <div class="setting-row" style={{ "margin-top": "6px" }}>
          <div>
            <div class="setting-label">{t("updates.autoCheck")}</div>
            <div class="setting-help">{t("updates.autoCheckHelp")}</div>
          </div>
          <input
            type="checkbox"
            checked={props.settings().general.auto_check_updates ?? true}
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.general.auto_check_updates = e.currentTarget.checked;
              })
            }
          />
        </div>
      </div>

      {/* About */}
      <div class="section-card">
        <h2 class="section-title">{t("about.section")}</h2>

        <div class="setting-row">
          <div>
            <div class="setting-label">{t("about.website")}</div>
            <div class="setting-help">{t("about.websiteHelp")}</div>
          </div>
          <button type="button" class="btn btn-sm" onClick={() => void openPage("home", "about")}>
            <span>{t("about.visitWebsite")}</span>
            <ExternalLinkIcon />
          </button>
        </div>

        <div class="setting-row about-links-row">
          <div>
            <div class="setting-label">{t("about.info")}</div>
            <div class="setting-help">{t("about.infoHelp")}</div>
          </div>
          <div class="about-links">
            <For each={INFO_PAGES}>
              {(item) => (
                <button
                  type="button"
                  class="btn btn-sm"
                  onClick={() => void openPage(item.page, "about")}
                >
                  <span>{t(item.labelKey)}</span>
                  <ExternalLinkIcon />
                </button>
              )}
            </For>
          </div>
        </div>

        <Show when={linkErrorAt() === "about"}>
          <div class="inline-error-text" role="alert">{t("about.openFailed")}</div>
        </Show>
      </div>
    </>
  );
}
