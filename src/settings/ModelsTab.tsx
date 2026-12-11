import { For, Show, createMemo, createSignal, onMount } from "solid-js";
import {
  CheckIcon,
  DownloadIcon,
  FolderIcon,
  ModelFamilyBadge,
  PlusIcon,
  RefreshIcon,
  TrashIcon,
} from "../lib/icons";
import { t } from "../i18n";
import { api } from "../lib/ipc";
import type {
  CatalogModel,
  DetectedServer,
  DownloadProgressEvent,
  HardwareRecommendation,
  ModelRuntimeInfo,
  ProviderKind,
  Settings,
} from "../lib/types";
import { IDLE_PRESETS, formatBytes } from "./constants";

interface ModelsTabProps {
  settings: () => Settings;
  catalog: () => CatalogModel[];
  hw: () => HardwareRecommendation | null;
  runtime: () => ModelRuntimeInfo | null;
  downloads: () => Record<string, DownloadProgressEvent>;
  pendingActivateModelId: () => string | null;
  patchSettings: (mutator: (draft: Settings) => void) => Promise<void>;
  refreshModelsAndRuntime: () => Promise<void>;
  onStartModelDownload: (modelId: string, activateWhenReady?: boolean) => Promise<void>;
  onCancelDownload: (id: string) => Promise<void>;
  onInstallRuntime: () => Promise<void>;
}

const PROVIDERS: Array<{ id: ProviderKind; label: () => string; desc: () => string }> = [
  {
    id: "local_llama",
    label: () => t("models.provider.local"),
    desc: () => t("models.provider.localDesc"),
  },
  { id: "ollama", label: () => "Ollama", desc: () => t("models.provider.ollamaDesc") },
  { id: "lm_studio", label: () => "LM Studio", desc: () => t("models.provider.lmStudioDesc") },
  {
    id: "open_ai_compatible",
    label: () => t("models.provider.byok"),
    desc: () => t("models.provider.byokDesc"),
  },
];

const DEFAULT_LOCAL_SERVER_URLS = new Set([
  "http://localhost:11434",
  "http://127.0.0.1:11434",
  "http://localhost:1234",
  "http://127.0.0.1:1234",
]);

function MeterBars(props: { value: number; accent?: boolean }) {
  return (
    <div class="meter-line">
      <For each={[1, 2, 3, 4, 5]}>
        {(n) => (
          <span
            class={`meter-seg ${n <= props.value ? "filled" : ""} ${
              props.accent ? "accent" : ""
            }`}
          />
        )}
      </For>
    </div>
  );
}

export function ModelsTab(props: ModelsTabProps) {
  const [servers, setServers] = createSignal<DetectedServer[]>([]);
  const [scanningServers, setScanningServers] = createSignal(false);
  const [serverError, setServerError] = createSignal<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = createSignal<string | null>(null);
  const [deletingId, setDeletingId] = createSignal<string | null>(null);
  const [newFolder, setNewFolder] = createSignal("");
  const [showApiKey, setShowApiKey] = createSignal(false);
  const [actionError, setActionError] = createSignal<string | null>(null);

  async function scanServers() {
    setScanningServers(true);
    setServerError(null);
    try {
      const detected = await api.detectLocalServers();
      setServers(detected);
    } catch (err) {
      setServerError(err instanceof Error ? err.message : String(err));
    } finally {
      setScanningServers(false);
    }
  }

  onMount(() => {
    void scanServers();
  });

  const runtimeDownload = () => {
    const map = props.downloads();
    return (
      map["llama-server"] ??
      Object.values(map).find((ev) => ev.kind === "runtime") ??
      null
    );
  };

  async function handleDeleteModel(modelId: string) {
    setDeletingId(modelId);
    setActionError(null);
    try {
      await api.deleteModel(modelId);
      setConfirmDeleteId(null);
      await props.refreshModelsAndRuntime();
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setDeletingId(null);
    }
  }

  async function addScanFolder(ev: Event) {
    ev.preventDefault();
    const trimmed = newFolder().trim();
    if (!trimmed) return;
    if (props.settings().models.extra_scan_folders.includes(trimmed)) {
      setNewFolder("");
      return;
    }
    setNewFolder("");
    await props.patchSettings((d) => {
      d.models.extra_scan_folders.push(trimmed);
    });
  }

  async function removeScanFolder(folder: string) {
    await props.patchSettings((d) => {
      d.models.extra_scan_folders = d.models.extra_scan_folders.filter((f) => f !== folder);
    });
  }

  async function useDetectedServer(server: DetectedServer, modelName?: string) {
    const chosenModel = modelName ?? server.models[0] ?? "";
    await props.patchSettings((d) => {
      d.models.provider = server.provider;
      d.models.external_base_url = server.base_url;
      if (chosenModel) {
        d.models.external_model_name = chosenModel;
      }
    });
  }

  const serverLabel = (provider: "ollama" | "lm_studio") =>
    provider === "ollama" ? "Ollama" : "LM Studio";

  const sortedCatalog = createMemo(() =>
    [...props.catalog()].sort((a, b) =>
      a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" }),
    ),
  );

  return (
    <>
      <div class="page-header">
        <div>
          <h1 class="page-title">{t("models.title")}</h1>
          <p class="page-desc">
            {t("models.desc")}{" "}
            <Show when={props.hw()}>
              {(h) =>
                t("models.detectedRam", {
                  ram: h().total_ram_gb,
                  tier: h().tier_label,
                })
              }
            </Show>
          </p>
        </div>
      </div>

      <Show when={actionError()}>
        {(msg) => <div class="inline-alert danger">{msg()}</div>}
      </Show>

      {/* Provider Selector — sleek segmented control (never crushes vertically) */}
      <div class="section-card">
        <div class="section-header-row" style={{ "margin-bottom": "10px" }}>
          <h2 class="section-title" style={{ margin: 0 }}>
            {t("models.providerTitle")}
          </h2>
          <span class="setting-help">
            {PROVIDERS.find((p) => p.id === props.settings().models.provider)?.desc()}
          </span>
        </div>
        <div class="provider-segmented" role="tablist">
          <For each={PROVIDERS}>
            {(p) => {
              const active = () => props.settings().models.provider === p.id;
              return (
                <button
                  type="button"
                  role="tab"
                  aria-selected={active()}
                  class={`provider-seg-btn ${active() ? "active" : ""}`}
                  onClick={() =>
                    void props.patchSettings((d) => {
                      d.models.provider = p.id;
                      const normalized = (d.models.external_base_url ?? "")
                        .trim()
                        .replace(/\/+$/, "");
                      const isEmptyOrLocalDefault =
                        !normalized || DEFAULT_LOCAL_SERVER_URLS.has(normalized);
                      if (p.id === "ollama" && isEmptyOrLocalDefault) {
                        d.models.external_base_url = "http://127.0.0.1:11434";
                      } else if (p.id === "lm_studio" && isEmptyOrLocalDefault) {
                        d.models.external_base_url = "http://127.0.0.1:1234";
                      } else if (
                        p.id === "open_ai_compatible" &&
                        DEFAULT_LOCAL_SERVER_URLS.has(normalized)
                      ) {
                        d.models.external_base_url = null;
                      }
                    })
                  }
                >
                  {p.label()}
                </button>
              );
            }}
          </For>
        </div>

        {/* BYOK / OpenAI-Compatible & External Provider Config */}
        <Show when={props.settings().models.provider === "open_ai_compatible"}>
          <div class="provider-config">
            <div class="inline-alert">
              Remote endpoints send your selected text to the configured API URL. Local providers
              keep all text on-device.
            </div>
            <div class="form-grid">
              <label class="field-group">
                <span class="field-label">{t("models.baseUrl")}</span>
                <input
                  type="text"
                  class="text-input"
                  placeholder="https://api.openai.com/v1"
                  value={props.settings().models.external_base_url ?? ""}
                  onBlur={(e) =>
                    void props.patchSettings((d) => {
                      d.models.external_base_url = e.currentTarget.value.trim() || null;
                    })
                  }
                />
              </label>

              <label class="field-group">
                <span class="field-label">{t("models.modelName")}</span>
                <input
                  type="text"
                  class="text-input"
                  placeholder="gpt-4o-mini"
                  value={props.settings().models.external_model_name ?? ""}
                  onBlur={(e) =>
                    void props.patchSettings((d) => {
                      d.models.external_model_name = e.currentTarget.value.trim() || null;
                    })
                  }
                />
              </label>

              <label class="field-group field-span-2">
                <span class="field-label">{t("models.apiKey")}</span>
                <div class="input-action-row">
                  <input
                    type={showApiKey() ? "text" : "password"}
                    class="text-input"
                    style={{ flex: "1" }}
                    placeholder="sk-..."
                    value={props.settings().models.external_api_key ?? ""}
                    onBlur={(e) =>
                      void props.patchSettings((d) => {
                        d.models.external_api_key = e.currentTarget.value.trim() || null;
                      })
                    }
                  />
                  <button
                    type="button"
                    class="btn"
                    onClick={() => setShowApiKey((v) => !v)}
                  >
                    {showApiKey() ? t("models.hide") : t("models.show")}
                  </button>
                </div>
              </label>
            </div>
          </div>
        </Show>

        <Show
          when={
            props.settings().models.provider === "ollama" ||
            props.settings().models.provider === "lm_studio"
          }
        >
          <div class="provider-config">
            <div class="form-grid">
              <label class="field-group">
                <span class="field-label">{t("models.serverBaseUrl")}</span>
                <input
                  type="text"
                  class="text-input"
                  placeholder={
                    props.settings().models.provider === "ollama"
                      ? "http://localhost:11434"
                      : "http://localhost:1234"
                  }
                  value={props.settings().models.external_base_url ?? ""}
                  onBlur={(e) =>
                    void props.patchSettings((d) => {
                      d.models.external_base_url = e.currentTarget.value.trim() || null;
                    })
                  }
                />
              </label>
              <label class="field-group">
                <span class="field-label">{t("models.activeServerModel")}</span>
                <input
                  type="text"
                  class="text-input"
                  placeholder="e.g. qwen2.5:3b"
                  value={props.settings().models.external_model_name ?? ""}
                  onBlur={(e) =>
                    void props.patchSettings((d) => {
                      d.models.external_model_name = e.currentTarget.value.trim() || null;
                    })
                  }
                />
              </label>
            </div>
          </div>
        </Show>
      </div>

      {/* Curated Local Models — compact Superwhisper-style table */}
      <div class="section-card" style={{ padding: "12px 10px" }}>
        <div class="model-table-header">
          <span />
          <span>{t("models.colName")}</span>
          <span class="model-col-meters">{t("models.colMeters")}</span>
          <span class="model-col-size">{t("models.colSize")}</span>
          <span style={{ "text-align": "right" }}>{t("models.colStatus")}</span>
        </div>

        <div class="model-list">
          <For each={sortedCatalog()}>
            {(m) => {
              const isActive = () =>
                props.settings().models.provider === "local_llama" &&
                props.settings().models.active_model_id === m.id;
              const isReadyLocally = () => m.availability !== "not_downloaded";
              const isFav = () => props.settings().models.favorite_model_ids.includes(m.id);
              const isRecommended = () => props.hw()?.recommended_model_id === m.id;
              const dl = () => props.downloads()[m.id];
              const isDownloading = () => dl()?.status === "downloading";
              const willActivate = () => props.pendingActivateModelId() === m.id;
              const isConfirmingDelete = () => confirmDeleteId() === m.id;

              function activateModel() {
                void props.patchSettings((d) => {
                  d.models.provider = "local_llama";
                  d.models.active_model_id = m.id;
                });
              }

              function handleRowClick() {
                if (isReadyLocally()) {
                  activateModel();
                } else if (!isDownloading()) {
                  void props.onStartModelDownload(m.id, true);
                }
              }

              return (
                <div
                  class={`model-row-card ${isActive() ? "selected" : ""}`}
                  title={
                    isReadyLocally()
                      ? isActive()
                        ? `${m.name} is your active model — ${m.description}`
                        : `Click to switch to ${m.name} — ${m.description}`
                      : `Click to download and activate ${m.name} (${m.size_label}) — ${m.description}`
                  }
                  onClick={handleRowClick}
                >
                  <div class="model-row">
                    <button
                      type="button"
                      class="star-btn"
                      title={isFav() ? "Remove from favorites" : "Add to favorites"}
                      style={{
                        color: isFav() ? "var(--accent)" : "var(--text-muted)",
                      }}
                      onClick={(ev) => {
                        ev.stopPropagation();
                        void props.patchSettings((d) => {
                          const idx = d.models.favorite_model_ids.indexOf(m.id);
                          if (idx >= 0) d.models.favorite_model_ids.splice(idx, 1);
                          else d.models.favorite_model_ids.push(m.id);
                        });
                      }}
                    >
                      {isFav() ? "★" : "☆"}
                    </button>

                    <div class="model-name-wrap">
                      <ModelFamilyBadge family={m.family} />
                      <span class="model-title-text">{m.name}</span>
                      <Show when={m.badge}>
                        <span class="badge accent">{m.badge}</span>
                      </Show>
                      <Show when={isRecommended() && !m.badge}>
                        <span class="badge accent">REC</span>
                      </Show>
                    </div>

                    <div class="meters model-col-meters" title="Top: Speed, Bottom: Quality">
                      <MeterBars value={m.speed_rating} accent />
                      <MeterBars value={m.quality_rating} />
                    </div>

                    <div class="model-size model-col-size">{m.size_label}</div>

                    <div
                      class="model-actions-cell"
                      onClick={(ev) => ev.stopPropagation()}
                    >
                      <Show when={isDownloading()}>
                        <button
                          type="button"
                          class="btn btn-sm"
                          onClick={() => void props.onCancelDownload(dl()!.id)}
                        >
                          Cancel
                        </button>
                      </Show>

                      <Show when={!isDownloading() && m.availability === "managed_local"}>
                        <Show
                          when={!isConfirmingDelete()}
                          fallback={
                            <div class="confirm-delete-group">
                              <button
                                type="button"
                                class="btn btn-sm btn-danger"
                                disabled={deletingId() === m.id}
                                onClick={() => void handleDeleteModel(m.id)}
                              >
                                {deletingId() === m.id ? "…" : "Delete"}
                              </button>
                              <button
                                type="button"
                                class="btn btn-sm"
                                onClick={() => setConfirmDeleteId(null)}
                              >
                                No
                              </button>
                            </div>
                          }
                        >
                          <Show
                            when={isActive()}
                            fallback={
                              <button
                                type="button"
                                class="btn btn-sm"
                                title={`Switch active model to ${m.name}`}
                                onClick={activateModel}
                              >
                                Use
                              </button>
                            }
                          >
                            <span class="badge green active-model-pill">
                              <CheckIcon />
                              <span>Active</span>
                            </span>
                          </Show>
                          <button
                            type="button"
                            class="icon-btn-sm danger-icon"
                            title="Delete local model file"
                            onClick={() => setConfirmDeleteId(m.id)}
                          >
                            <TrashIcon />
                          </button>
                        </Show>
                      </Show>

                      <Show when={!isDownloading() && m.availability === "linked_external"}>
                        <Show
                          when={isActive()}
                          fallback={
                            <button
                              type="button"
                              class="btn btn-sm"
                              title={`Switch active model to linked ${m.name}`}
                              onClick={activateModel}
                            >
                              Use
                            </button>
                          }
                        >
                          <span
                            class="badge green active-model-pill"
                            title={m.local_path ?? "Linked external GGUF file (read-only)"}
                          >
                            <CheckIcon />
                            <span>Active</span>
                          </span>
                        </Show>
                      </Show>

                      <Show when={!isDownloading() && m.availability === "not_downloaded"}>
                        <button
                          type="button"
                          class="circle-dl-btn"
                          title={`Download & activate ${m.name} (${m.size_label})`}
                          onClick={() => void props.onStartModelDownload(m.id, true)}
                        >
                          <DownloadIcon />
                        </button>
                      </Show>
                    </div>
                  </div>

                  {/* Live Download Progress Bar */}
                  <Show when={dl() && (dl()!.status === "downloading" || dl()!.status === "error")}>
                    <div class="download-progress-row" onClick={(ev) => ev.stopPropagation()}>
                      <Show when={dl()!.status === "downloading"}>
                        <div class="progress-track">
                          <div
                            class="progress-fill"
                            style={{ width: `${Math.min(100, Math.max(0, dl()!.percent))}%` }}
                          />
                        </div>
                        <div class="progress-meta">
                          <span>
                            {formatBytes(dl()!.downloaded_bytes)}
                            <Show when={dl()!.total_bytes > 0}>
                              {" / "}
                              {formatBytes(dl()!.total_bytes)}
                            </Show>
                            <Show when={willActivate()}> · Will activate when ready</Show>
                          </span>
                          <span>{Math.round(dl()!.percent)}%</span>
                        </div>
                      </Show>
                      <Show when={dl()!.status === "error"}>
                        <div class="progress-error">
                          <span>Download failed: {dl()!.error ?? "Unknown error"}</span>
                          <button
                            type="button"
                            class="btn btn-sm"
                            onClick={() => void props.onStartModelDownload(m.id, true)}
                          >
                            Retry
                          </button>
                        </div>
                      </Show>
                    </div>
                  </Show>
                </div>
              );
            }}
          </For>
        </div>
      </div>

      {/* Detect Local Servers (Ollama & LM Studio) */}
      <div class="section-card">
        <div class="section-header-row">
          <div>
            <h2 class="section-title" style={{ margin: 0 }}>
              Detect Local Servers
            </h2>
            <p class="setting-help" style={{ margin: "2px 0 0" }}>
              Reuse models already loaded in Ollama or LM Studio with zero extra RAM or disk usage.
            </p>
          </div>
          <button
            type="button"
            class="btn btn-sm"
            disabled={scanningServers()}
            onClick={() => void scanServers()}
          >
            <RefreshIcon />
            <span>{scanningServers() ? "Scanning…" : "Detect Servers"}</span>
          </button>
        </div>

        <Show when={serverError()}>
          {(err) => <div class="inline-alert danger" style={{ "margin-top": "10px" }}>{err()}</div>}
        </Show>

        <div class="server-list">
          <Show
            when={servers().length > 0}
            fallback={
              <div class="setting-help" style={{ padding: "6px 0" }}>
                {scanningServers()
                  ? "Checking localhost ports for Ollama (11434) and LM Studio (1234)…"
                  : "Click Detect Servers to scan for running Ollama or LM Studio instances."}
              </div>
            }
          >
            <For each={servers()}>
              {(srv) => {
                const isProviderActive = () =>
                  props.settings().models.provider === srv.provider;
                return (
                  <div class={`server-card ${srv.reachable ? "reachable" : ""}`}>
                    <div class="server-card-top">
                      <div class="server-info">
                        <span class={`status-dot ${srv.reachable ? "ready" : "sleeping"}`} />
                        <div>
                          <div class="setting-label">
                            {serverLabel(srv.provider)}{" "}
                            <span class={`badge ${srv.reachable ? "green" : ""}`}>
                              {srv.reachable ? "Running" : "Not running"}
                            </span>
                          </div>
                          <div class="setting-help mono">{srv.base_url}</div>
                        </div>
                      </div>

                      <Show when={srv.reachable}>
                        <button
                          type="button"
                          class={`btn btn-sm ${isProviderActive() ? "btn-primary" : ""}`}
                          onClick={() => void useDetectedServer(srv)}
                        >
                          {isProviderActive() ? "Active Provider" : `Switch to ${serverLabel(srv.provider)}`}
                        </button>
                      </Show>
                    </div>

                    <Show when={srv.reachable && srv.models.length > 0}>
                      <div class="server-models">
                        <div class="setting-help" style={{ "margin-bottom": "6px" }}>
                          Discovered models (click to switch):
                        </div>
                        <div class="chip-group">
                          <For each={srv.models}>
                            {(modelName) => {
                              const activeModel = () =>
                                isProviderActive() &&
                                props.settings().models.external_model_name === modelName;
                              return (
                                <button
                                  type="button"
                                  class={`chip ${activeModel() ? "active" : ""}`}
                                  onClick={() => void useDetectedServer(srv, modelName)}
                                >
                                  {modelName}
                                </button>
                              );
                            }}
                          </For>
                        </div>
                      </div>
                    </Show>
                  </div>
                );
              }}
            </For>
          </Show>
        </div>
      </div>

      {/* Memory, Runtime & Model Deduplication */}
      <div class="section-card">
        <h2 class="section-title">Runtime, Memory & Shared Folders</h2>

        <div class="setting-row">
          <div style={{ flex: "1", "min-width": "0" }}>
            <div class="setting-label">Built-in llama-server Runtime</div>
            <div class="setting-help">
              {props.runtime()?.llama_server_found
                ? `Ready at ${props.runtime()!.llama_server_path}`
                : "llama-server binary not found locally. Install the official hardware-accelerated build in one click."}
            </div>
            <Show when={props.runtime()?.last_error}>
              {(err) => <div class="inline-error-text">{err()}</div>}
            </Show>

            <Show when={runtimeDownload()?.status === "downloading"}>
              <div class="download-progress-row" style={{ "margin-top": "8px", padding: 0 }}>
                <div class="progress-track">
                  <div
                    class="progress-fill"
                    style={{
                      width: `${Math.min(100, Math.max(0, runtimeDownload()!.percent))}%`,
                    }}
                  />
                </div>
                <div class="progress-meta">
                  <span>
                    Installing llama-server · {formatBytes(runtimeDownload()!.downloaded_bytes)}
                    <Show when={runtimeDownload()!.total_bytes > 0}>
                      {" / "}
                      {formatBytes(runtimeDownload()!.total_bytes)}
                    </Show>
                  </span>
                  <span>{Math.round(runtimeDownload()!.percent)}%</span>
                </div>
              </div>
            </Show>

            <Show when={runtimeDownload()?.status === "error"}>
              <div class="inline-error-text">
                Install failed: {runtimeDownload()!.error ?? "Unknown error"}
              </div>
            </Show>
          </div>

          <div class="row-actions">
            <Show
              when={runtimeDownload()?.status === "downloading"}
              fallback={
                <Show
                  when={props.runtime()?.llama_server_found}
                  fallback={
                    <button
                      type="button"
                      class="btn btn-primary"
                      onClick={() => void props.onInstallRuntime()}
                    >
                      <DownloadIcon />
                      <span>Install llama-server</span>
                    </button>
                  }
                >
                  <span class="badge green">Ready</span>
                </Show>
              }
            >
              <button
                type="button"
                class="btn btn-sm"
                onClick={() => void props.onCancelDownload(runtimeDownload()!.id)}
              >
                Cancel
              </button>
            </Show>
          </div>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Model active duration</div>
            <div class="setting-help">
              How long local models stay loaded and ready after you stop using them.
            </div>
          </div>
          <select
            class="select-input"
            value={
              props.settings().models.idle_unload_secs === null
                ? "always"
                : String(props.settings().models.idle_unload_secs)
            }
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.models.idle_unload_secs =
                  e.currentTarget.value === "always" ? null : Number(e.currentTarget.value);
              })
            }
          >
            <For each={IDLE_PRESETS}>
              {(p) => (
                <option value={p.value === null ? "always" : String(p.value)}>
                  {p.label}
                </option>
              )}
            </For>
          </select>
        </div>

        <div class="setting-row">
          <div>
            <div class="setting-label">Scan Shared Local Folders (Read-Only)</div>
            <div class="setting-help">
              Reuse existing .gguf files from llama.cpp cache, LM Studio, Hugging Face, and
              Superwhisper without duplicating storage.
            </div>
          </div>
          <input
            type="checkbox"
            checked={props.settings().models.scan_shared_folders}
            onChange={(e) =>
              void props.patchSettings((d) => {
                d.models.scan_shared_folders = e.currentTarget.checked;
              })
            }
          />
        </div>

        {/* Custom External Scan Folders */}
        <div class="setting-block">
          <div class="setting-label">Custom External Scan Folders</div>
          <div class="setting-help">
            Add extra directories containing .gguf models to link read-only.
          </div>

          <form class="input-action-row" style={{ "margin-top": "8px" }} onSubmit={addScanFolder}>
            <input
              type="text"
              class="text-input"
              style={{ flex: "1" }}
              placeholder="/path/to/your/gguf-models"
              value={newFolder()}
              onInput={(e) => setNewFolder(e.currentTarget.value)}
            />
            <button type="submit" class="btn" disabled={!newFolder().trim()}>
              <PlusIcon />
              <span>Add Folder</span>
            </button>
          </form>

          <Show when={props.settings().models.extra_scan_folders.length > 0}>
            <div class="folder-list">
              <For each={props.settings().models.extra_scan_folders}>
                {(folder) => (
                  <div class="folder-item">
                    <span class="folder-path">
                      <FolderIcon />
                      <span class="mono">{folder}</span>
                    </span>
                    <button
                      type="button"
                      class="icon-btn-sm danger-icon"
                      title="Remove folder"
                      onClick={() => void removeScanFolder(folder)}
                    >
                      <TrashIcon />
                    </button>
                  </div>
                )}
              </For>
            </div>
          </Show>
        </div>
      </div>
    </>
  );
}
