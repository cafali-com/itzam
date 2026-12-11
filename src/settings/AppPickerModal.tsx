import { For, Show, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import {
  CategoryIcon,
  CheckIcon,
  CloseIcon,
  PlusIcon,
  RefreshIcon,
  SearchIcon,
} from "../lib/icons";
import type { AppTitleRule, InstalledApp } from "../lib/types";

export interface AppDisplayInfo {
  id: string;
  name: string;
  iconUrl: string | null;
}

const CATEGORIES: Array<{ id: string; label: string }> = [
  { id: "mail", label: "Mail" },
  { id: "messaging", label: "Messaging" },
  { id: "ai", label: "AI chat" },
  { id: "docs", label: "Docs & Notes" },
  { id: "coding", label: "Coding" },
  { id: "terminal", label: "Terminal" },
  { id: "browsers", label: "Browsers" },
  { id: "social", label: "Social media" },
  { id: "design", label: "Design" },
];

/**
 * Resolve a stored app ID (macOS bundle ID, Linux WM class, Windows exe, or short token)
 * to a human-friendly display name and native icon when present in the installed-apps catalog.
 */
export function resolveAppDisplay(appId: string, installedApps: InstalledApp[]): AppDisplayInfo {
  const needle = appId.trim().toLowerCase();
  if (!needle) {
    return { id: appId, name: appId, iconUrl: null };
  }

  const exact = installedApps.find((a) => a.id.toLowerCase() === needle);
  if (exact) {
    return { id: exact.id, name: exact.name, iconUrl: exact.icon_data_url };
  }

  const fuzzy = installedApps.find(
    (a) =>
      a.id.toLowerCase().includes(needle) ||
      a.name.toLowerCase() === needle ||
      needle.includes(a.id.toLowerCase()),
  );
  if (fuzzy) {
    return { id: appId, name: fuzzy.name, iconUrl: fuzzy.icon_data_url };
  }

  // Fallback prettifier for raw bundle IDs / exes when the app isn't installed locally
  const cleaned = appId
    .replace(/\.exe$/i, "")
    .split(".")
    .filter(Boolean)
    .pop();
  const pretty = cleaned
    ? cleaned.charAt(0).toUpperCase() + cleaned.slice(1)
    : appId;
  return { id: appId, name: pretty, iconUrl: null };
}

export function AppIconThumb(props: {
  name: string;
  iconUrl: string | null;
  size?: number;
}) {
  const px = () => props.size ?? 20;
  const initial = () => (props.name.trim()[0] ?? "?").toUpperCase();
  return (
    <Show
      when={props.iconUrl}
      fallback={
        <span
          class="app-icon-fallback"
          style={{
            width: `${px()}px`,
            height: `${px()}px`,
            "font-size": `${Math.max(10, Math.round(px() * 0.52))}px`,
          }}
          aria-hidden="true"
        >
          {initial()}
        </span>
      }
    >
      {(src) => (
        <img
          src={src()}
          alt=""
          class="app-icon-img"
          style={{ width: `${px()}px`, height: `${px()}px` }}
          loading="lazy"
          draggable={false}
        />
      )}
    </Show>
  );
}

interface AppPickerModalProps {
  title: string;
  subtitle: string;
  mode: "profile" | "ignored";
  installedApps: () => InstalledApp[];
  loadingApps?: () => boolean;
  onRefreshApps: () => Promise<void>;
  appIds: string[];
  windowTitlePatterns?: string[];
  appTitleRules?: AppTitleRule[];
  onSave: (result: {
    appIds: string[];
    windowTitlePatterns: string[];
    appTitleRules: AppTitleRule[];
  }) => void | Promise<void>;
  onClose: () => void;
}

export function AppPickerModal(props: AppPickerModalProps) {
  const [query, setQuery] = createSignal("");
  const [selectedAppIds, setSelectedAppIds] = createSignal<string[]>([...props.appIds]);
  const [titlePatterns, setTitlePatterns] = createSignal<string[]>([
    ...(props.windowTitlePatterns ?? []),
  ]);
  const [scopedRules, setScopedRules] = createSignal<AppTitleRule[]>(
    (props.appTitleRules ?? []).map((r) => ({ ...r })),
  );
  const [scopedAppId, setScopedAppId] = createSignal<string>("");
  const [scopedTitle, setScopedTitle] = createSignal<string>("");
  const [showScopedBuilder, setShowScopedBuilder] = createSignal(
    (props.appTitleRules ?? []).length > 0,
  );
  const [refreshing, setRefreshing] = createSignal(false);

  let searchInputRef: HTMLInputElement | undefined;
  let scopedTitleInputRef: HTMLInputElement | undefined;

  onMount(() => {
    searchInputRef?.focus();
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        props.onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => window.removeEventListener("keydown", onKey));
  });

  const isAppSelected = (id: string) => {
    const low = id.toLowerCase();
    return selectedAppIds().some((x) => x.toLowerCase() === low);
  };

  function toggleApp(id: string) {
    const low = id.toLowerCase();
    setSelectedAppIds((prev) =>
      prev.some((x) => x.toLowerCase() === low)
        ? prev.filter((x) => x.toLowerCase() !== low)
        : [...prev, id],
    );
  }

  function removeTitlePattern(pat: string) {
    setTitlePatterns((prev) => prev.filter((p) => p !== pat));
  }

  function addTitlePattern(raw: string) {
    const clean = raw.trim();
    if (!clean) return;
    setTitlePatterns((prev) =>
      prev.some((p) => p.toLowerCase() === clean.toLowerCase()) ? prev : [...prev, clean],
    );
    setQuery("");
  }

  function openScopedForApp(appId: string) {
    setScopedAppId(appId);
    setShowScopedBuilder(true);
    setTimeout(() => scopedTitleInputRef?.focus(), 20);
  }

  function addScopedRule(ev: Event) {
    ev.preventDefault();
    const app = scopedAppId().trim();
    const title = scopedTitle().trim();
    if (!app || !title) return;
    setScopedRules((prev) => {
      const exists = prev.some(
        (r) =>
          r.app_id.toLowerCase() === app.toLowerCase() &&
          r.title_contains.toLowerCase() === title.toLowerCase(),
      );
      return exists ? prev : [...prev, { app_id: app, title_contains: title }];
    });
    setScopedTitle("");
  }

  function removeScopedRule(rule: AppTitleRule) {
    setScopedRules((prev) =>
      prev.filter(
        (r) =>
          !(
            r.app_id.toLowerCase() === rule.app_id.toLowerCase() &&
            r.title_contains.toLowerCase() === rule.title_contains.toLowerCase()
          ),
      ),
    );
  }

  const appsByCategory = createMemo(() => {
    const map = new Map<string, InstalledApp[]>();
    for (const app of props.installedApps()) {
      if (!app.category) continue;
      const list = map.get(app.category) ?? [];
      list.push(app);
      map.set(app.category, list);
    }
    return map;
  });

  const visibleCategories = createMemo(() =>
    CATEGORIES.map((cat) => ({
      ...cat,
      apps: appsByCategory().get(cat.id) ?? [],
    })).filter((c) => c.apps.length > 0),
  );

  function toggleCategory(catApps: InstalledApp[]) {
    if (catApps.length === 0) return;
    const allSelected = catApps.every((a) => isAppSelected(a.id));
    if (allSelected) {
      const ids = new Set(catApps.map((a) => a.id.toLowerCase()));
      setSelectedAppIds((prev) => prev.filter((x) => !ids.has(x.toLowerCase())));
    } else {
      setSelectedAppIds((prev) => {
        const next = [...prev];
        for (const a of catApps) {
          if (!next.some((x) => x.toLowerCase() === a.id.toLowerCase())) {
            next.push(a.id);
          }
        }
        return next;
      });
    }
  }

  const filteredApps = createMemo(() => {
    const q = query().trim().toLowerCase();
    const all = props.installedApps();
    if (!q) return all;
    return all.filter(
      (a) =>
        a.name.toLowerCase().includes(q) ||
        a.id.toLowerCase().includes(q) ||
        (a.category ?? "").toLowerCase().includes(q),
    );
  });

  const totalSelectedCount = () =>
    selectedAppIds().length + titlePatterns().length + scopedRules().length;

  async function handleRefresh() {
    setRefreshing(true);
    try {
      await props.onRefreshApps();
    } finally {
      setRefreshing(false);
    }
  }

  async function handleSave() {
    await props.onSave({
      appIds: selectedAppIds(),
      windowTitlePatterns: titlePatterns(),
      appTitleRules: scopedRules(),
    });
    props.onClose();
  }

  return (
    <div
      class="modal-backdrop"
      onClick={(e) => {
        if (e.target === e.currentTarget) props.onClose();
      }}
    >
      <div class="modal-card app-picker-modal" role="dialog" aria-modal="true" aria-label={props.title}>
        <div class="modal-header">
          <div style={{ "min-width": 0 }}>
            <h2 class="modal-title">{props.title}</h2>
            <p class="modal-subtitle">{props.subtitle}</p>
          </div>
          <div class="row-actions">
            <button
              type="button"
              class="icon-btn-sm"
              title="Rescan installed apps"
              disabled={refreshing()}
              onClick={() => void handleRefresh()}
            >
              <RefreshIcon />
            </button>
            <button
              type="button"
              class="icon-btn-sm"
              title="Close (Esc)"
              onClick={() => props.onClose()}
            >
              <CloseIcon />
            </button>
          </div>
        </div>

        {/* Search Input */}
        <div class="picker-search-wrap">
          <span class="picker-search-icon">
            <SearchIcon />
          </span>
          <input
            ref={searchInputRef}
            type="text"
            class="picker-search-input"
            placeholder={
              props.mode === "profile"
                ? "Search installed apps, or type a website / window title (e.g. Gmail)"
                : "Search installed apps to ignore…"
            }
            value={query()}
            onInput={(e) => setQuery(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && query().trim()) {
                e.preventDefault();
                const matches = filteredApps();
                if (matches.length === 1) {
                  toggleApp(matches[0].id);
                  setQuery("");
                } else if (props.mode === "profile") {
                  addTitlePattern(query());
                } else if (matches.length === 0) {
                  toggleApp(query().trim());
                  setQuery("");
                }
              }
            }}
          />
          <Show when={query().trim().length > 0}>
            <button
              type="button"
              class="icon-btn-sm"
              title="Clear search"
              onClick={() => setQuery("")}
            >
              <CloseIcon />
            </button>
          </Show>
        </div>

        {/* Active Selected Chips */}
        <Show when={totalSelectedCount() > 0}>
          <div class="picker-selected-bar">
            <div class="picker-selected-chips">
              <For each={scopedRules()}>
                {(rule) => {
                  const info = () => resolveAppDisplay(rule.app_id, props.installedApps());
                  return (
                    <button
                      type="button"
                      class="app-chip scoped"
                      title={`Remove rule: ${info().name} when title contains "${rule.title_contains}"`}
                      onClick={() => removeScopedRule(rule)}
                    >
                      <AppIconThumb name={info().name} iconUrl={info().iconUrl} size={16} />
                      <span>
                        {info().name} · <strong>“{rule.title_contains}”</strong>
                      </span>
                      <span class="app-chip-x">×</span>
                    </button>
                  );
                }}
              </For>

              <For each={selectedAppIds()}>
                {(appId) => {
                  const info = () => resolveAppDisplay(appId, props.installedApps());
                  return (
                    <button
                      type="button"
                      class="app-chip"
                      title={`${info().name} (${appId}) — click to remove`}
                      onClick={() => toggleApp(appId)}
                    >
                      <AppIconThumb name={info().name} iconUrl={info().iconUrl} size={16} />
                      <span>{info().name}</span>
                      <span class="app-chip-x">×</span>
                    </button>
                  );
                }}
              </For>

              <For each={titlePatterns()}>
                {(pat) => (
                  <button
                    type="button"
                    class="app-chip title-chip"
                    title={`Window title contains "${pat}" — click to remove`}
                    onClick={() => removeTitlePattern(pat)}
                  >
                    <span>Title: “{pat}”</span>
                    <span class="app-chip-x">×</span>
                  </button>
                )}
              </For>
            </div>
            <button
              type="button"
              class="picker-clear-btn"
              onClick={() => {
                setSelectedAppIds([]);
                setTitlePatterns([]);
                setScopedRules([]);
              }}
            >
              Clear all
            </button>
          </div>
        </Show>

        {/* Scrollable Picker List */}
        <div class="picker-scroll-area">
          <Show when={props.loadingApps?.() && props.installedApps().length === 0}>
            <div class="picker-empty-note">Scanning installed applications…</div>
          </Show>

          {/* Categories (shown when search is empty) */}
          <Show when={!query().trim() && visibleCategories().length > 0}>
            <div class="picker-section-label">Categories</div>
            <div class="picker-list-box">
              <For each={visibleCategories()}>
                {(cat) => {
                  const selectedInCat = () =>
                    cat.apps.filter((a) => isAppSelected(a.id)).length;
                  const allInCat = () =>
                    cat.apps.length > 0 && selectedInCat() === cat.apps.length;

                  return (
                    <button
                      type="button"
                      class={`picker-row ${allInCat() ? "active" : ""}`}
                      onClick={() => toggleCategory(cat.apps)}
                    >
                      <span class="picker-row-left">
                        <span class="picker-cat-icon">
                          <CategoryIcon id={cat.id} />
                        </span>
                        <span class="picker-row-name">{cat.label}</span>
                        <Show when={selectedInCat() > 0}>
                          <span class="badge accent">
                            {selectedInCat()}/{cat.apps.length}
                          </span>
                        </Show>
                      </span>
                      <span class="picker-icon-stack">
                        <For each={cat.apps.slice(0, 4)}>
                          {(app) => (
                            <span class="picker-stack-item" title={app.name}>
                              <AppIconThumb
                                name={app.name}
                                iconUrl={app.icon_data_url}
                                size={20}
                              />
                            </span>
                          )}
                        </For>
                      </span>
                    </button>
                  );
                }}
              </For>
            </div>
          </Show>

          {/* Quick Website / Window Title Action when searching */}
          <Show when={query().trim().length > 0 && props.mode === "profile"}>
            <div class="picker-list-box" style={{ "margin-bottom": "12px" }}>
              <button
                type="button"
                class="picker-row picker-quick-add"
                onClick={() => addTitlePattern(query())}
              >
                <span class="picker-row-left">
                  <span class="picker-cat-icon accent-icon">
                    <PlusIcon />
                  </span>
                  <span class="picker-row-name">
                    Match any window or website title containing <strong>“{query().trim()}”</strong>
                  </span>
                </span>
                <span class="badge accent">Title rule</span>
              </button>
            </div>
          </Show>

          {/* Installed Applications */}
          <div class="picker-section-label">
            {query().trim() ? `Matching Apps (${filteredApps().length})` : `Installed Apps (${filteredApps().length})`}
          </div>
          <div class="picker-list-box">
            <Show
              when={filteredApps().length > 0}
              fallback={
                <div class="picker-empty-note">
                  No installed app matches “{query().trim()}”.
                  <Show when={props.mode === "ignored" && query().trim()}>
                    <button
                      type="button"
                      class="btn btn-sm"
                      style={{ "margin-left": "10px" }}
                      onClick={() => {
                        toggleApp(query().trim());
                        setQuery("");
                      }}
                    >
                      Add “{query().trim()}” anyway
                    </button>
                  </Show>
                </div>
              }
            >
              <For each={filteredApps()}>
                {(app) => {
                  const active = () => isAppSelected(app.id);
                  return (
                    <div
                      class={`picker-row ${active() ? "active" : ""}`}
                      onClick={() => toggleApp(app.id)}
                      role="button"
                      tabIndex={0}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          toggleApp(app.id);
                        }
                      }}
                    >
                      <span class="picker-row-left">
                        <AppIconThumb name={app.name} iconUrl={app.icon_data_url} size={22} />
                        <span class="picker-app-text">
                          <span class="picker-row-name">{app.name}</span>
                          <span class="picker-row-id">{app.id}</span>
                        </span>
                      </span>

                      <span class="picker-row-right">
                        <Show when={props.mode === "profile"}>
                          <button
                            type="button"
                            class="picker-scope-btn"
                            title={`Activate only when ${app.name} window title matches…`}
                            onClick={(e) => {
                              e.stopPropagation();
                              openScopedForApp(app.id);
                            }}
                          >
                            + Title
                          </button>
                        </Show>
                        <span class={`picker-check ${active() ? "checked" : ""}`}>
                          <Show when={active()}>
                            <CheckIcon />
                          </Show>
                        </span>
                      </span>
                    </div>
                  );
                }}
              </For>
            </Show>
          </div>
        </div>

        {/* Middle-ground Scoped "App + Window Title" Builder (Profile mode only) */}
        <Show when={props.mode === "profile"}>
          <div class="scoped-rule-section">
            <Show
              when={showScopedBuilder()}
              fallback={
                <button
                  type="button"
                  class="scoped-toggle-link"
                  onClick={() => {
                    if (!scopedAppId() && props.installedApps().length > 0) {
                      setScopedAppId(props.installedApps()[0].id);
                    }
                    setShowScopedBuilder(true);
                    setTimeout(() => scopedTitleInputRef?.focus(), 20);
                  }}
                >
                  <PlusIcon />
                  <span>Add App + Window Title rule (e.g. Chrome + “Gmail” or WhatsApp + “Work”)</span>
                </button>
              }
            >
              <form class="scoped-rule-form" onSubmit={addScopedRule}>
                <div class="scoped-rule-header">
                  <span class="field-label">App + Window Title Rule (highest priority)</span>
                </div>
                <div class="scoped-rule-inputs">
                  <select
                    class="select-input scoped-app-select"
                    value={scopedAppId()}
                    onChange={(e) => setScopedAppId(e.currentTarget.value)}
                  >
                    <option value="">Choose app…</option>
                    <For each={props.installedApps()}>
                      {(app) => <option value={app.id}>{app.name}</option>}
                    </For>
                  </select>
                  <span class="scoped-connector">title has</span>
                  <input
                    ref={scopedTitleInputRef}
                    type="text"
                    class="text-input scoped-title-input"
                    placeholder="e.g. Gmail, Work Group, PR"
                    value={scopedTitle()}
                    onInput={(e) => setScopedTitle(e.currentTarget.value)}
                  />
                  <button
                    type="submit"
                    class="btn btn-sm btn-primary"
                    disabled={!scopedAppId() || !scopedTitle().trim()}
                  >
                    Add
                  </button>
                </div>
              </form>
            </Show>
          </div>
        </Show>

        {/* Footer */}
        <div class="modal-footer">
          <span class="setting-help" style={{ margin: 0 }}>
            {totalSelectedCount() === 0
              ? props.mode === "profile"
                ? "No apps selected yet."
                : "No ignored apps."
              : `${totalSelectedCount()} rule${totalSelectedCount() === 1 ? "" : "s"} selected`}
          </span>
          <div class="row-actions">
            <button type="button" class="btn" onClick={() => props.onClose()}>
              Cancel
            </button>
            <button type="button" class="btn btn-primary" onClick={() => void handleSave()}>
              Save
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
