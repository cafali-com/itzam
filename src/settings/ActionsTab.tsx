import { For, Show, createSignal } from "solid-js";
import { localizeActionLabel, t } from "../i18n";
import { ActionIcon, ArrowDownIcon, ArrowUpIcon, PlusIcon, TrashIcon } from "../lib/icons";
import type { Settings, WritingAction } from "../lib/types";

interface ActionsTabProps {
  settings: () => Settings;
  patchSettings: (mutator: (draft: Settings) => void) => Promise<void>;
}

const ICON_CHOICES = [
  { id: "custom", label: "Itzam Glyph" },
  { id: "proofread", label: "Grammar Check" },
  { id: "rephrase", label: "Editorial Pen" },
  { id: "shorten", label: "Condense" },
  { id: "translate", label: "Translate" },
];

interface ActionFormState {
  label: string;
  icon: string;
  prompt: string;
}

function emptyActionForm(): ActionFormState {
  return {
    label: "",
    icon: "custom",
    prompt: "",
  };
}

function slugifyAction(label: string): string {
  const base = label
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  return `custom-${base || "action"}-${Date.now().toString(36).slice(-4)}`;
}

export function ActionsTab(props: ActionsTabProps) {
  const [creating, setCreating] = createSignal(false);
  const [createForm, setCreateForm] = createSignal<ActionFormState>(emptyActionForm());
  const [editingId, setEditingId] = createSignal<string | null>(null);
  const [editForm, setEditForm] = createSignal<ActionFormState>(emptyActionForm());
  const [confirmDeleteId, setConfirmDeleteId] = createSignal<string | null>(null);

  function startCreate() {
    setEditingId(null);
    setConfirmDeleteId(null);
    setCreateForm(emptyActionForm());
    setCreating(true);
  }

  function startEdit(action: WritingAction) {
    setCreating(false);
    setConfirmDeleteId(null);
    setEditingId(action.id);
    setEditForm({
      label: action.label,
      icon: action.icon,
      prompt: action.prompt,
    });
  }

  async function submitCreate(ev: Event) {
    ev.preventDefault();
    const f = createForm();
    if (!f.label.trim() || !f.prompt.trim()) return;

    const newAction: WritingAction = {
      id: slugifyAction(f.label),
      label: f.label.trim(),
      kind: "custom",
      icon: f.icon,
      prompt: f.prompt.trim(),
      enabled: true,
      builtin: false,
    };

    await props.patchSettings((d) => {
      d.actions.push(newAction);
    });
    setCreating(false);
    setCreateForm(emptyActionForm());
  }

  async function submitEdit(ev: Event, actionId: string) {
    ev.preventDefault();
    const f = editForm();
    if (!f.label.trim() || !f.prompt.trim()) return;

    await props.patchSettings((d) => {
      const target = d.actions.find((a) => a.id === actionId);
      if (!target) return;
      target.label = f.label.trim();
      target.prompt = f.prompt.trim();
      if (!target.builtin) {
        target.icon = f.icon;
      }
    });
    setEditingId(null);
  }

  async function moveAction(index: number, delta: -1 | 1) {
    const nextIdx = index + delta;
    const total = props.settings().actions.length;
    if (nextIdx < 0 || nextIdx >= total) return;

    await props.patchSettings((d) => {
      const [item] = d.actions.splice(index, 1);
      d.actions.splice(nextIdx, 0, item);
    });
  }

  async function deleteAction(actionId: string) {
    await props.patchSettings((d) => {
      d.actions = d.actions.filter((a) => a.id !== actionId || a.builtin);
    });
    setConfirmDeleteId(null);
    if (editingId() === actionId) setEditingId(null);
  }

  return (
    <>
      <div class="page-header">
        <div>
          <h1 class="page-title">{t("actions.title")}</h1>
          <p class="page-desc">{t("actions.desc")}</p>
        </div>
        <button type="button" class="btn btn-primary" onClick={startCreate}>
          <PlusIcon />
          <span>{t("actions.newAction")}</span>
        </button>
      </div>

      {/* Add Custom Action Form */}
      <Show when={creating()}>
        <form class="section-card editor-card" onSubmit={submitCreate}>
          <h2 class="section-title">{t("actions.newCustomTitle")}</h2>
          <div class="form-grid">
            <label class="field-group">
              <span class="field-label">{t("actions.labelField")}</span>
              <input
                type="text"
                class="text-input"
                required
                placeholder={t("actions.labelPlaceholder")}
                value={createForm().label}
                onInput={(e) =>
                  setCreateForm((prev) => ({ ...prev, label: e.currentTarget.value }))
                }
              />
            </label>

            <div class="field-group">
              <span class="field-label">{t("actions.iconField")}</span>
              <div class="chip-group">
                <For each={ICON_CHOICES}>
                  {(ic) => (
                    <button
                      type="button"
                      class={`chip icon-choice-chip ${createForm().icon === ic.id ? "active" : ""}`}
                      onClick={() => setCreateForm((prev) => ({ ...prev, icon: ic.id }))}
                    >
                      <ActionIcon name={ic.id} />
                      <span>{ic.label}</span>
                    </button>
                  )}
                </For>
              </div>
            </div>

            <label class="field-group field-span-2">
              <span class="field-label">{t("actions.promptField")}</span>
              <textarea
                class="textarea-input"
                required
                placeholder={t("actions.promptPlaceholder")}
                value={createForm().prompt}
                onInput={(e) =>
                  setCreateForm((prev) => ({ ...prev, prompt: e.currentTarget.value }))
                }
              />
            </label>
          </div>

          <div class="editor-footer">
            <button type="button" class="btn" onClick={() => setCreating(false)}>
              {t("general.cancel")}
            </button>
            <button
              type="submit"
              class="btn btn-primary"
              disabled={!createForm().label.trim() || !createForm().prompt.trim()}
            >
              {t("actions.create")}
            </button>
          </div>
        </form>
      </Show>

      {/* Action List */}
      <div class="section-card">
        <For each={props.settings().actions}>
          {(action, idx) => {
            const isEditing = () => editingId() === action.id;
            const isConfirmingDelete = () => confirmDeleteId() === action.id;

            return (
              <div class="action-manage-item">
                <Show
                  when={!isEditing()}
                  fallback={
                    <form
                      class="action-edit-form"
                      onSubmit={(ev) => void submitEdit(ev, action.id)}
                    >
                      <div class="form-grid">
                        <label class="field-group">
                          <span class="field-label">Action Label *</span>
                          <input
                            type="text"
                            class="text-input"
                            required
                            value={editForm().label}
                            onInput={(e) =>
                              setEditForm((prev) => ({ ...prev, label: e.currentTarget.value }))
                            }
                          />
                        </label>

                        <Show when={!action.builtin}>
                          <div class="field-group">
                            <span class="field-label">Icon</span>
                            <div class="chip-group">
                              <For each={ICON_CHOICES}>
                                {(ic) => (
                                  <button
                                    type="button"
                                    class={`chip icon-choice-chip ${
                                      editForm().icon === ic.id ? "active" : ""
                                    }`}
                                    onClick={() =>
                                      setEditForm((prev) => ({ ...prev, icon: ic.id }))
                                    }
                                  >
                                    <ActionIcon name={ic.id} />
                                    <span>{ic.label}</span>
                                  </button>
                                )}
                              </For>
                            </div>
                          </div>
                        </Show>

                        <label class="field-group field-span-2">
                          <span class="field-label">Instruction Prompt *</span>
                          <textarea
                            class="textarea-input"
                            required
                            value={editForm().prompt}
                            onInput={(e) =>
                              setEditForm((prev) => ({ ...prev, prompt: e.currentTarget.value }))
                            }
                          />
                        </label>
                      </div>

                      <div class="editor-footer">
                        <button type="button" class="btn" onClick={() => setEditingId(null)}>
                          Cancel
                        </button>
                        <button
                          type="submit"
                          class="btn btn-primary"
                          disabled={!editForm().label.trim() || !editForm().prompt.trim()}
                        >
                          Save Changes
                        </button>
                      </div>
                    </form>
                  }
                >
                  <div class="action-manage-row">
                    <div class="reorder-btns">
                      <button
                        type="button"
                        class="icon-btn-sm"
                        title="Move up"
                        disabled={idx() === 0}
                        onClick={() => void moveAction(idx(), -1)}
                      >
                        <ArrowUpIcon />
                      </button>
                      <button
                        type="button"
                        class="icon-btn-sm"
                        title="Move down"
                        disabled={idx() === props.settings().actions.length - 1}
                        onClick={() => void moveAction(idx(), 1)}
                      >
                        <ArrowDownIcon />
                      </button>
                    </div>

                    <div class="action-icon-box">
                      <ActionIcon name={action.icon} />
                    </div>

                    <div style={{ flex: "1", "min-width": "0" }}>
                      <div class="model-name-line">
                        <span class="setting-label">{localizeActionLabel(action)}</span>
                        <Show when={action.builtin}>
                          <span class="badge">Built-in</span>
                        </Show>
                      </div>
                      <div class="setting-help">{action.prompt}</div>
                    </div>

                    <div class="row-actions">
                      <button
                        type="button"
                        class="btn btn-sm"
                        onClick={() => startEdit(action)}
                      >
                        {t("general.edit")}
                      </button>

                      <Show when={!action.builtin}>
                        <Show
                          when={!isConfirmingDelete()}
                          fallback={
                            <div class="confirm-delete-group">
                              <button
                                type="button"
                                class="btn btn-sm btn-danger"
                                onClick={() => void deleteAction(action.id)}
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
                            title="Delete custom action"
                            onClick={() => setConfirmDeleteId(action.id)}
                          >
                            <TrashIcon />
                          </button>
                        </Show>
                      </Show>

                      <input
                        type="checkbox"
                        title="Show in overlay menu"
                        checked={action.enabled}
                        onChange={(e) =>
                          void props.patchSettings((d) => {
                            d.actions[idx()].enabled = e.currentTarget.checked;
                          })
                        }
                      />
                    </div>
                  </div>
                </Show>
              </div>
            );
          }}
        </For>
      </div>
    </>
  );
}
