import { For, Show, createMemo, createSignal } from "solid-js";
import { t } from "../i18n";
import { CheckIcon, CopyIcon, TrashIcon } from "../lib/icons";
import { api } from "../lib/ipc";
import type {
  CatalogModel,
  HistoryEntry,
  HistoryStoreData,
  ModelRuntimeInfo,
  Settings,
} from "../lib/types";
import { computeWordDiff } from "../overlay/wordDiff";

interface HomeTabProps {
  settings: () => Settings;
  history: () => HistoryStoreData;
  catalog: () => CatalogModel[];
  runtime: () => ModelRuntimeInfo | null;
  onNavigate: (tab: "models" | "general") => void;
  onHistoryUpdated: (next: HistoryStoreData) => void;
}

function formatRelativeTime(iso: string): string {
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return "";
  const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
  if (diffSec < 60) return t("home.justNow");
  const mins = Math.floor(diffSec / 60);
  if (mins < 60) return `${mins}m ago`;
  const hrs = Math.floor(mins / 60);
  if (hrs < 24) return `${hrs}h ago`;
  const days = Math.floor(hrs / 24);
  return `${days}d ago`;
}

function dayGroupKey(iso: string): "today" | "yesterday" | "earlier" {
  const d = new Date(iso);
  const now = new Date();
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  const startOfYesterday = startOfToday - 24 * 60 * 60 * 1000;
  const ts = d.getTime();
  if (ts >= startOfToday) return "today";
  if (ts >= startOfYesterday) return "yesterday";
  return "earlier";
}

function retentionSummary(val: Settings["general"]["history_retention"]): string {
  switch (val) {
    case "off":
      return t("home.retentionOff");
    case "days1":
      return t("home.retention1d");
    case "days5":
      return t("home.retention5d");
    case "days30":
      return t("home.retention30d");
    case "forever":
      return t("home.retentionForever");
  }
}

export function HomeTab(props: HomeTabProps) {
  const [expandedId, setExpandedId] = createSignal<string | null>(null);
  const [copiedId, setCopiedId] = createSignal<string | null>(null);

  const activeModelLabel = createMemo(() => {
    const s = props.settings();
    if (s.models.provider !== "local_llama") {
      return s.models.external_model_name || s.models.provider.replace("_", " ");
    }
    const found = props.catalog().find((m) => m.id === s.models.active_model_id);
    return found?.name ?? s.models.active_model_id;
  });

  const groupedEntries = createMemo(() => {
    const groups: Array<{ label: string; items: HistoryEntry[] }> = [];
    const map = new Map<"today" | "yesterday" | "earlier", HistoryEntry[]>();
    for (const entry of props.history().entries) {
      const key = dayGroupKey(entry.created_at);
      const list = map.get(key) ?? [];
      list.push(entry);
      map.set(key, list);
    }
    const order: Array<{ key: "today" | "yesterday" | "earlier"; label: string }> = [
      { key: "today", label: t("home.today") },
      { key: "yesterday", label: t("home.yesterday") },
      { key: "earlier", label: t("home.earlier") },
    ];
    for (const { key, label } of order) {
      const items = map.get(key);
      if (items && items.length > 0) {
        groups.push({ label, items });
      }
    }
    return groups;
  });

  async function copyEntry(entry: HistoryEntry, ev: MouseEvent) {
    ev.stopPropagation();
    await api.copyText(entry.revised_text);
    setCopiedId(entry.id);
    window.setTimeout(() => {
      if (copiedId() === entry.id) setCopiedId(null);
    }, 1200);
  }

  async function deleteEntry(id: string, ev: MouseEvent) {
    ev.stopPropagation();
    const updated = await api.deleteHistoryEntry(id);
    props.onHistoryUpdated(updated);
  }

  return (
    <>
      <div class="page-header">
        <div>
          <h1 class="page-title">{t("home.title")}</h1>
        </div>
        <button
          type="button"
          class="btn btn-sm"
          onClick={() => props.onNavigate("general")}
        >
          {retentionSummary(props.settings().general.history_retention)}
        </button>
      </div>

      {/* Superwhisper-inspired compact top status strip */}
      <div class="home-stats-strip">
        <button
          type="button"
          class="stat-cell"
          onClick={() => props.onNavigate("general")}
        >
          <span class="stat-label">{t("home.shortcut")}</span>
          <span class="stat-value mono">
            {props.settings().trigger.global_shortcut.replace("CommandOrControl", "⌘")}
          </span>
        </button>

        <button
          type="button"
          class="stat-cell"
          onClick={() => props.onNavigate("models")}
        >
          <span class="stat-label">{t("home.model")}</span>
          <span class="stat-value">
            <span class={`status-dot ${props.runtime()?.status ?? "sleeping"}`} />
            {activeModelLabel()}
          </span>
        </button>

        <div class="stat-cell">
          <span class="stat-label">{t("home.stats")}</span>
          <span class="stat-value">
            <strong>{props.history().total_words.toLocaleString()}</strong>{" "}
            <span class="stat-sub">
              {t("home.wordsFixes", { count: props.history().total_rewrites })}
            </span>
          </span>
        </div>
      </div>

      {/* Recent Rewrites Feed */}
      <div class="home-feed-header">
        <h2 class="home-feed-title">{t("home.recentRewrites")}</h2>
        <Show when={props.history().entries.length > 0}>
          <button
            type="button"
            class="btn btn-sm"
            onClick={async () => {
              const cleared = await api.clearHistory();
              props.onHistoryUpdated(cleared);
            }}
          >
            {t("home.clearAll")}
          </button>
        </Show>
      </div>

      <Show
        when={props.settings().general.history_retention !== "off"}
        fallback={
          <div class="empty-card">
            <div class="empty-card-title">{t("home.historyPaused")}</div>
            <p class="empty-card-desc">{t("home.historyPausedDesc")}</p>
            <button
              type="button"
              class="btn btn-sm"
              onClick={() => props.onNavigate("general")}
            >
              {t("home.configureRetention")}
            </button>
          </div>
        }
      >
        <Show
          when={groupedEntries().length > 0}
          fallback={
            <div class="empty-card">
              <div class="empty-card-title">{t("home.noRewrites")}</div>
              <p class="empty-card-desc">
                {t("home.noRewritesDesc", {
                  shortcut: props.settings().trigger.global_shortcut,
                })}
              </p>
            </div>
          }
        >
          <For each={groupedEntries()}>
            {(group) => (
              <div class="history-group">
                <div class="history-group-label">{group.label}</div>
                <div class="history-list">
                  <For each={group.items}>
                    {(entry) => {
                      const isOpen = () => expandedId() === entry.id;
                      const diff = createMemo(() =>
                        isOpen() && !entry.is_translation
                          ? computeWordDiff(entry.original_text, entry.revised_text)
                          : [],
                      );
                      return (
                        <div
                          class={`history-card ${isOpen() ? "expanded" : ""}`}
                          onClick={() => setExpandedId((cur) => (cur === entry.id ? null : entry.id))}
                        >
                          <div class="history-card-top">
                            <div class="history-text">{entry.revised_text}</div>
                            <div class="history-card-actions">
                              <button
                                type="button"
                                class="icon-btn-sm"
                                title="Copy revised text"
                                onClick={(ev) => void copyEntry(entry, ev)}
                              >
                                <Show when={copiedId() === entry.id} fallback={<CopyIcon />}>
                                  <CheckIcon />
                                </Show>
                              </button>
                              <button
                                type="button"
                                class="icon-btn-sm danger"
                                title="Delete entry"
                                onClick={(ev) => void deleteEntry(entry.id, ev)}
                              >
                                <TrashIcon />
                              </button>
                            </div>
                          </div>

                          <Show when={isOpen()}>
                            <div class="history-diff-box">
                              <div class="history-diff-label">
                                {entry.is_translation ? t("home.original") : t("home.changes")}
                              </div>
                              <Show
                                when={!entry.is_translation}
                                fallback={<div class="history-original">{entry.original_text}</div>}
                              >
                                <div class="history-diff-body">
                                  <For each={diff()}>
                                    {(seg) => (
                                      <span
                                        class={
                                          seg.kind === "delete"
                                            ? "diff-del"
                                            : seg.kind === "insert"
                                              ? "diff-add"
                                              : undefined
                                        }
                                      >
                                        {seg.text}
                                      </span>
                                    )}
                                  </For>
                                </div>
                              </Show>
                            </div>
                          </Show>

                          <div class="history-meta">
                            <span>{entry.app_name ?? entry.app_id ?? t("home.unknownApp")}</span>
                            <span>·</span>
                            <span>{entry.action_label}</span>
                            <Show when={entry.profile_name !== "Default"}>
                              <span>·</span>
                              <span class="history-profile-tag">{entry.profile_name}</span>
                            </Show>
                            <span>·</span>
                            <span>{formatRelativeTime(entry.created_at)}</span>
                          </div>
                        </div>
                      );
                    }}
                  </For>
                </div>
              </div>
            )}
          </For>
        </Show>
      </Show>
    </>
  );
}
