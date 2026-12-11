import { For, Show, createSignal, onCleanup } from "solid-js";
import { AppsGridIcon, FolderIcon, RefreshIcon } from "../lib/icons";
import { api } from "../lib/ipc";
import type {
  AccessibilityStatus,
  HistoryRetention,
  InstalledApp,
  Settings,
} from "../lib/types";
import { AppIconThumb, AppPickerModal, resolveAppDisplay } from "./AppPickerModal";
import { HISTORY_RETENTION_OPTIONS } from "./constants";

interface GeneralTabProps {
  settings: () => Settings;
  ax: () => AccessibilityStatus | null;
  logDir: () => string;
  installedApps: () => InstalledApp[];
  loadingApps: () => boolean;
  onRefreshApps: () => Promise<void>;
  patchSettings: (mutator: (draft: Settings) => void) => Promise<void>;
  onSettingsUpdated: (saved: Settings) => void;
  onRequestAccessibility: () => Promise<void>;
  onRefreshAccessibility: () => Promise<void>;
}

const DEFAULT_SHORTCUT = "CommandOrControl+Shift+G";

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

  return (
    <>
      <div class="page-header">
        <div>
          <h1 class="page-title">General, Permissions & Logs</h1>
          <p class="page-desc">
            Zero-text-persistence privacy guarantee: your writing is never saved to disk or logs.
          </p>
        </div>
      </div>

      {/* Global Shortcut */}
      <div class="section-card">
        <h2 class="section-title">Global Shortcut</h2>

        <div class="setting-row">
          <div style={{ flex: "1" }}>
            <div class="setting-label">Open Action Menu Anywhere</div>
            <div class="setting-help">
              Works in any app — including read-only views and Linux Wayland.
            </div>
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
                    Save
                  </button>
                  <button
                    type="button"
                    class="btn btn-sm"
                    onClick={() => setManualEditing(false)}
                  >
                    Cancel
                  </button>
                </form>
              }
            >
              <kbd class={`kbd-chip ${recording() ? "recording" : ""}`}>
                {recording()
                  ? "Press shortcut… (Esc to cancel)"
                  : props.settings().trigger.global_shortcut}
              </kbd>
              <button
                type="button"
                class={`btn btn-sm ${recording() ? "btn-primary" : ""}`}
                onClick={() => (recording() ? stopRecording() : startRecording())}
              >
                {recording() ? "Listening…" : "Record"}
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
                Edit
              </button>
              <Show when={props.settings().trigger.global_shortcut !== DEFAULT_SHORTCUT}>
                <button
                  type="button"
                  class="btn btn-sm"
                  onClick={() => void applyShortcut(DEFAULT_SHORTCUT)}
                >
                  Reset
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
        <h2 class="section-title">Trigger & Startup</h2>

        <div class="setting-row">
          <div>
            <div class="setting-label">Enable Itzam Triggers</div>
            <div class="setting-help">
              Master switch for selection triggers (re-enable here if you turned off everywhere).
            </div>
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
            <div class="setting-label">Auto-show Pill on Editable Text Selection</div>
            <div class="setting-help">
              Show the small floating button when selecting editable text.
            </div>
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
            <div class="setting-label">Auto-show Pill on Read-Only Text Too</div>
            <div class="setting-help">
              Also show the pill on webpages and PDFs (accept button switches to Copy).
            </div>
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
            <div class="setting-label">Open Action Menu on Pill Hover</div>
            <div class="setting-help">
              Off by default so passing over the pill never interrupts typing.
            </div>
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
            <div class="setting-label">Launch at Login</div>
            <div class="setting-help">
              Start Itzam silently in your menu bar / system tray on startup.
            </div>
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
              <div class="setting-label">Ignored Apps (Auto-Popup Suppressed)</div>
              <div class="setting-help">
                Auto-popup stays quiet here; global shortcut ({props.settings().trigger.global_shortcut}) still works everywhere including Ghostty / terminals via silent clipboard fallback.
              </div>
            </div>
            <button
              type="button"
              class="btn btn-sm"
              onClick={() => setPickingIgnoredApps(true)}
            >
              <AppsGridIcon />
              <span>Pick Apps…</span>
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
        <h2 class="section-title">Permissions & Operational Logging</h2>

        <div class="setting-row">
          <div style={{ flex: "1" }}>
            <div class="model-name-line">
              <span class="setting-label">Accessibility ({props.ax()?.platform ?? "unknown"})</span>
              <span class={`badge ${props.ax()?.granted ? "green" : ""}`}>
                {props.ax()?.granted ? "Granted" : "Needs Permission"}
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
                Install Hyprland Config
              </button>
            </Show>
            <Show when={!props.ax()?.granted && props.ax()?.platform === "macos"}>
              <button
                type="button"
                class="btn btn-sm btn-primary"
                disabled={axBusy()}
                onClick={() => void handleRequestPermission()}
              >
                Request Permission
              </button>
            </Show>
            <Show when={props.ax()?.platform === "macos"}>
              <button
                type="button"
                class="btn btn-sm"
                onClick={() => void api.openAccessibilitySettings()}
              >
                Open System Settings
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
            <div class="setting-label">Local Rewrite History</div>
            <div class="setting-help">
              Stored locally on your device for the Home screen; expired entries are automatically
              deleted. Operational logs never contain user text.
            </div>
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
                {(opt) => <option value={opt.value}>{opt.label}</option>}
              </For>
            </select>
            <button
              type="button"
              class="btn btn-sm"
              onClick={() => void api.clearHistory()}
            >
              Clear
            </button>
          </div>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Log Verbosity</div>
            <div class="setting-help">
              Operational diagnostics only — zero user text is ever written.
            </div>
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
            <div class="setting-label">Operational Logs Folder</div>
            <div class="setting-help mono" style={{ "word-break": "break-all" }}>
              {props.logDir() || "Loading…"}
            </div>
          </div>
          <button
            type="button"
            class="btn"
            onClick={() => void api.openLogDir()}
          >
            <FolderIcon />
            <span>Open Logs Folder</span>
          </button>
        </div>
      </div>
    </>
  );
}
