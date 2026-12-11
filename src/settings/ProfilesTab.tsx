import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import { AppsGridIcon, CloseIcon, PlusIcon, TrashIcon } from "../lib/icons";
import type { ContextProfile, InstalledApp, Settings } from "../lib/types";
import { AppIconThumb, AppPickerModal, resolveAppDisplay } from "./AppPickerModal";
import { SUPPORTED_LANGUAGES } from "./constants";

interface ProfilesTabProps {
  settings: () => Settings;
  installedApps: () => InstalledApp[];
  loadingApps: () => boolean;
  onRefreshApps: () => Promise<void>;
  patchSettings: (mutator: (draft: Settings) => void) => Promise<void>;
}

interface ProfileEditorState {
  mode: "create" | "edit";
  profileId: string | null;
  name: string;
  description: string;
  stylePrompt: string;
  defaultTranslateTo: string;
}

function slugify(name: string): string {
  const base = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return `${base || "profile"}-${Date.now().toString(36).slice(-4)}`;
}

export function ProfilesTab(props: ProfilesTabProps) {
  const [editor, setEditor] = createSignal<ProfileEditorState | null>(null);
  const [pickerProfileId, setPickerProfileId] = createSignal<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = createSignal<string | null>(null);

  onMount(() => {
    const onKey = (ev: KeyboardEvent) => {
      if (ev.key === "Escape" && editor() && !pickerProfileId()) {
        ev.preventDefault();
        setEditor(null);
      }
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => window.removeEventListener("keydown", onKey));
  });

  function openCreateModal() {
    setConfirmDeleteId(null);
    setEditor({
      mode: "create",
      profileId: null,
      name: "",
      description: "",
      stylePrompt: "",
      defaultTranslateTo: "",
    });
  }

  function openEditModal(profile: ContextProfile) {
    setConfirmDeleteId(null);
    setEditor({
      mode: "edit",
      profileId: profile.id,
      name: profile.name,
      description: profile.description,
      stylePrompt: profile.style_prompt,
      defaultTranslateTo: profile.default_translate_to ?? "",
    });
  }

  async function saveEditor(openAppsAfter: boolean) {
    const state = editor();
    if (!state || !state.name.trim()) return;

    if (state.mode === "create") {
      const newId = slugify(state.name);
      const newProfile: ContextProfile = {
        id: newId,
        name: state.name.trim(),
        description: state.description.trim() || "Custom context profile.",
        app_ids: [],
        window_title_patterns: [],
        app_title_rules: [],
        style_prompt:
          state.stylePrompt.trim() ||
          "Keep the writing clear, natural, and tailored to this context.",
        default_translate_to: state.defaultTranslateTo || null,
        enabled: true,
        builtin: false,
      };
      await props.patchSettings((d) => {
        d.profiles.push(newProfile);
      });
      setEditor(null);
      if (openAppsAfter) {
        setPickerProfileId(newId);
      }
    } else if (state.profileId) {
      const targetId = state.profileId;
      await props.patchSettings((d) => {
        const target = d.profiles.find((p) => p.id === targetId);
        if (!target) return;
        target.name = state.name.trim();
        target.description = state.description.trim();
        target.style_prompt = state.stylePrompt.trim();
        target.default_translate_to = state.defaultTranslateTo || null;
      });
      setEditor(null);
      if (openAppsAfter && targetId !== "default") {
        setPickerProfileId(targetId);
      }
    }
  }

  async function deleteProfile(profileId: string) {
    await props.patchSettings((d) => {
      d.profiles = d.profiles.filter((p) => p.id !== profileId || p.builtin);
    });
    setConfirmDeleteId(null);
  }

  const activePickerProfile = () => {
    const id = pickerProfileId();
    if (!id) return null;
    return props.settings().profiles.find((p) => p.id === id) ?? null;
  };

  return (
    <>
      <div class="page-header">
        <div>
          <h1 class="page-title">Context Profiles</h1>
          <p class="page-desc">
            Automatically adapt tone, style rules, and translate targets based on which app or
            window you’re writing in.
          </p>
        </div>
        <button type="button" class="btn btn-primary" onClick={openCreateModal}>
          <PlusIcon />
          <span>New Profile</span>
        </button>
      </div>

      {/* Profile Cards */}
      <For each={props.settings().profiles}>
        {(profile, idx) => {
          const isConfirmingDelete = () => confirmDeleteId() === profile.id;
          const scopedRules = () => profile.app_title_rules ?? [];
          const ruleCount = () =>
            profile.app_ids.length +
            profile.window_title_patterns.length +
            scopedRules().length;

          return (
            <div class={`section-card profile-card ${!profile.enabled ? "disabled-card" : ""}`}>
              <div class="profile-card-top">
                <div style={{ flex: "1", "min-width": "0" }}>
                  <div class="model-name-line">
                    <span class="setting-label">{profile.name}</span>
                    <Show when={profile.builtin}>
                      <span class="badge">Built-in</span>
                    </Show>
                    <Show when={profile.id === "default"}>
                      <span class="badge">Fallback</span>
                    </Show>
                    <Show when={profile.default_translate_to}>
                      <span class="badge accent">→ {profile.default_translate_to}</span>
                    </Show>
                  </div>
                  <div class="setting-help">{profile.description}</div>
                </div>

                <div class="row-actions">
                  <Show when={profile.id !== "default"}>
                    <button
                      type="button"
                      class="btn btn-sm"
                      onClick={() => setPickerProfileId(profile.id)}
                    >
                      <AppsGridIcon />
                      <span>Apps</span>
                      <Show when={ruleCount() > 0}>
                        <span class="btn-count-pill">{ruleCount()}</span>
                      </Show>
                    </button>
                  </Show>

                  <button
                    type="button"
                    class="btn btn-sm"
                    onClick={() => openEditModal(profile)}
                  >
                    Edit
                  </button>

                  <Show when={!profile.builtin}>
                    <Show
                      when={!isConfirmingDelete()}
                      fallback={
                        <div class="confirm-delete-group">
                          <button
                            type="button"
                            class="btn btn-sm btn-danger"
                            onClick={() => void deleteProfile(profile.id)}
                          >
                            Delete
                          </button>
                          <button
                            type="button"
                            class="btn btn-sm"
                            onClick={() => setConfirmDeleteId(null)}
                          >
                            Cancel
                          </button>
                        </div>
                      }
                    >
                      <button
                        type="button"
                        class="icon-btn-sm danger-icon"
                        title="Delete custom profile"
                        onClick={() => setConfirmDeleteId(profile.id)}
                      >
                        <TrashIcon />
                      </button>
                    </Show>
                  </Show>

                  <input
                    type="checkbox"
                    title={
                      profile.id === "default"
                        ? "Default profile is always active as fallback"
                        : "Enable or disable profile"
                    }
                    checked={profile.enabled}
                    disabled={profile.id === "default"}
                    onChange={(e) =>
                      void props.patchSettings((d) => {
                        d.profiles[idx()].enabled = e.currentTarget.checked;
                      })
                    }
                  />
                </div>
              </div>

              <div class="profile-meta-summary">
                <div class="profile-prompt-preview">{profile.style_prompt}</div>

                <Show when={profile.id !== "default"}>
                  <Show
                    when={ruleCount() > 0}
                    fallback={
                      <button
                        type="button"
                        class="profile-empty-apps-btn"
                        onClick={() => setPickerProfileId(profile.id)}
                      >
                        <PlusIcon />
                        <span>Activate for specific apps or window titles…</span>
                      </button>
                    }
                  >
                    <div
                      class="profile-rules-row"
                      onClick={() => setPickerProfileId(profile.id)}
                      title="Click to edit activation apps & window rules"
                    >
                      <For each={scopedRules()}>
                        {(rule) => {
                          const info = () =>
                            resolveAppDisplay(rule.app_id, props.installedApps());
                          return (
                            <span class="app-chip static scoped">
                              <AppIconThumb
                                name={info().name}
                                iconUrl={info().iconUrl}
                                size={15}
                              />
                              <span>
                                {info().name} · <strong>“{rule.title_contains}”</strong>
                              </span>
                            </span>
                          );
                        }}
                      </For>

                      <For each={profile.app_ids}>
                        {(appId) => {
                          const info = () => resolveAppDisplay(appId, props.installedApps());
                          return (
                            <span class="app-chip static" title={appId}>
                              <AppIconThumb
                                name={info().name}
                                iconUrl={info().iconUrl}
                                size={15}
                              />
                              <span>{info().name}</span>
                            </span>
                          );
                        }}
                      </For>

                      <For each={profile.window_title_patterns}>
                        {(pat) => (
                          <span class="app-chip static title-chip">Title: “{pat}”</span>
                        )}
                      </For>
                    </div>
                  </Show>
                </Show>
              </div>
            </div>
          );
        }}
      </For>

      {/* Profile Editor Modal (Create & Edit) */}
      <Show when={editor()}>
        {(ed) => (
          <div
            class="modal-backdrop"
            onClick={(e) => {
              if (e.target === e.currentTarget) setEditor(null);
            }}
          >
            <form
              class="modal-card profile-editor-modal"
              role="dialog"
              aria-modal="true"
              onSubmit={(ev) => {
                ev.preventDefault();
                void saveEditor(false);
              }}
            >
              <div class="modal-header">
                <div>
                  <h2 class="modal-title">
                    {ed().mode === "create" ? "New Context Profile" : `Edit “${ed().name || "Profile"}”`}
                  </h2>
                  <p class="modal-subtitle">
                    Define the tone and writing instructions used whenever this profile activates.
                  </p>
                </div>
                <button
                  type="button"
                  class="icon-btn-sm"
                  title="Close (Esc)"
                  onClick={() => setEditor(null)}
                >
                  <CloseIcon />
                </button>
              </div>

              <div class="modal-body">
                <div class="form-grid">
                  <label class="field-group">
                    <span class="field-label">Profile Name *</span>
                    <input
                      type="text"
                      class="text-input"
                      required
                      placeholder="e.g. Support Tickets, Family WhatsApp"
                      value={ed().name}
                      onInput={(e) =>
                        setEditor((prev) => (prev ? { ...prev, name: e.currentTarget.value } : null))
                      }
                    />
                  </label>

                  <label class="field-group">
                    <span class="field-label">Default Translate To (Optional)</span>
                    <select
                      class="select-input"
                      value={ed().defaultTranslateTo}
                      onChange={(e) =>
                        setEditor((prev) =>
                          prev ? { ...prev, defaultTranslateTo: e.currentTarget.value } : null,
                        )
                      }
                    >
                      <option value="">Use global setting</option>
                      <For each={SUPPORTED_LANGUAGES}>
                        {(lang) => <option value={lang}>{lang}</option>}
                      </For>
                    </select>
                  </label>

                  <label class="field-group field-span-2">
                    <span class="field-label">Description</span>
                    <input
                      type="text"
                      class="text-input"
                      placeholder="Short summary of when to use this profile."
                      value={ed().description}
                      onInput={(e) =>
                        setEditor((prev) =>
                          prev ? { ...prev, description: e.currentTarget.value } : null,
                        )
                      }
                    />
                  </label>

                  <label class="field-group field-span-2">
                    <span class="field-label">Style Prompt</span>
                    <textarea
                      class="textarea-input"
                      rows={4}
                      placeholder="Describe tone, formatting, or constraints appended to the AI prompt…"
                      value={ed().stylePrompt}
                      onInput={(e) =>
                        setEditor((prev) =>
                          prev ? { ...prev, stylePrompt: e.currentTarget.value } : null,
                        )
                      }
                    />
                  </label>
                </div>
              </div>

              <div class="modal-footer">
                <button type="button" class="btn" onClick={() => setEditor(null)}>
                  Cancel
                </button>
                <div class="row-actions">
                  <Show when={ed().mode === "create"}>
                    <button
                      type="button"
                      class="btn"
                      disabled={!ed().name.trim()}
                      onClick={() => void saveEditor(true)}
                    >
                      <AppsGridIcon />
                      <span>Create & Pick Apps</span>
                    </button>
                  </Show>
                  <button type="submit" class="btn btn-primary" disabled={!ed().name.trim()}>
                    {ed().mode === "create" ? "Create Profile" : "Save Changes"}
                  </button>
                </div>
              </div>
            </form>
          </div>
        )}
      </Show>

      {/* Activate for Apps Modal */}
      <Show when={activePickerProfile()}>
        {(profile) => (
          <AppPickerModal
            title={`Activate “${profile().name}” for apps`}
            subtitle="Choose installed apps, 1-click categories, or specific App + Window Title rules (like Chrome + Gmail)."
            mode="profile"
            installedApps={props.installedApps}
            loadingApps={props.loadingApps}
            onRefreshApps={props.onRefreshApps}
            appIds={profile().app_ids}
            windowTitlePatterns={profile().window_title_patterns}
            appTitleRules={profile().app_title_rules ?? []}
            onSave={async (next) => {
              const targetId = profile().id;
              await props.patchSettings((d) => {
                const target = d.profiles.find((p) => p.id === targetId);
                if (!target) return;
                target.app_ids = next.appIds;
                target.window_title_patterns = next.windowTitlePatterns;
                target.app_title_rules = next.appTitleRules;
              });
            }}
            onClose={() => setPickerProfileId(null)}
          />
        )}
      </Show>
    </>
  );
}
