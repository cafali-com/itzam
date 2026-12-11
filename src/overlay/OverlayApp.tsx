import { For, Show, createEffect, createMemo, createSignal, onCleanup, onMount } from "solid-js";
import { listen } from "@tauri-apps/api/event";
import {
  ActionIcon,
  ArrowLeftIcon,
  BanIcon,
  CheckIcon,
  ChevronDownIcon,
  ChevronRightIcon,
  ClockIcon,
  CloseIcon,
  CopyIcon,
  DotsIcon,
  ItzamGlyph,
  PauseBoxIcon,
} from "../lib/icons";
import { applyUiLanguage, localizeActionLabel, localizeProfileName, t } from "../i18n";
import { api, applyTheme } from "../lib/ipc";
import type {
  ContextProfile,
  OverlaySessionPayload,
  Settings,
  StreamChunkEvent,
  WritingAction,
} from "../lib/types";
import { computeWordDiff } from "./wordDiff";

type OverlayPhase = "pill" | "menu" | "diff";
type SidePanel = "none" | "snooze" | "translate";

interface LastRunState {
  actionId: string;
  customInstruction: string | null;
  targetLanguage: string | null;
  label: string;
}

export function OverlayApp() {
  const [settings, setSettings] = createSignal<Settings | null>(null);
  const [session, setSession] = createSignal<OverlaySessionPayload | null>(null);
  const [phase, setPhase] = createSignal<OverlayPhase>("pill");
  const [sidePanel, setSidePanel] = createSignal<SidePanel>("none");
  const [focusedIdx, setFocusedIdx] = createSignal(0);
  const [submenuIdx, setSubmenuIdx] = createSignal(0);

  const [rewritePrompt, setRewritePrompt] = createSignal("");
  const [refinePrompt, setRefinePrompt] = createSignal("");
  const [activeActionLabel, setActiveActionLabel] = createSignal("Rephrase");
  const [activeProfileId, setActiveProfileId] = createSignal<string>("default");
  const [profileMenuOpen, setProfileMenuOpen] = createSignal(false);
  const [lastRun, setLastRun] = createSignal<LastRunState | null>(null);

  const [activeRequestId, setActiveRequestId] = createSignal<string | null>(null);
  const [suggestion, setSuggestion] = createSignal("");
  const [isStreaming, setIsStreaming] = createSignal(false);
  const [tps, setTps] = createSignal<number | null>(null);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [copiedFeedback, setCopiedFeedback] = createSignal(false);

  let lastOverlaySize: [number, number] | null = null;
  let copiedTimer: number | undefined;
  let resizeDebounceTimer: number | undefined;
  let stageRef: HTMLElement | undefined;

  function requestOverlayResize(width: number, height: number, minDelta = 2) {
    const w = Math.max(64, Math.min(680, Math.ceil(width)));
    const h = Math.max(64, Math.min(580, Math.ceil(height)));
    if (
      lastOverlaySize &&
      Math.abs(lastOverlaySize[0] - w) < minDelta &&
      Math.abs(lastOverlaySize[1] - h) < minDelta
    ) {
      return;
    }
    lastOverlaySize = [w, h];
    void api.resizeOverlay(w, h).catch(() => {});
  }

  function measureStageAndResize(minDelta = 2) {
    if (!stageRef) return;
    const rect = stageRef.getBoundingClientRect();
    const w = Math.max(rect.width, stageRef.scrollWidth);
    const h = Math.max(rect.height, stageRef.scrollHeight);
    if (w >= 40 && h >= 40) {
      requestOverlayResize(w + 2, h + 2, minDelta);
    }
  }

  const enabledActions = createMemo<WritingAction[]>(() =>
    (settings()?.actions ?? []).filter((a) => a.enabled),
  );

  const enabledProfiles = createMemo<ContextProfile[]>(() => {
    const list = (settings()?.profiles ?? []).filter((p) => p.enabled);
    if (list.length > 0) return list;
    const matched = session()?.matched_profile;
    return matched ? [matched] : [];
  });

  const activeProfile = createMemo<ContextProfile | null>(() => {
    const id = activeProfileId();
    return (
      enabledProfiles().find((p) => p.id === id) ??
      session()?.matched_profile ??
      enabledProfiles()[0] ??
      null
    );
  });

  const isTranslationRun = createMemo(
    () =>
      lastRun()?.targetLanguage !== null && lastRun()?.targetLanguage !== undefined
        ? true
        : lastRun()?.actionId === "translate",
  );

  const diffSegments = createMemo(() => {
    if (isTranslationRun()) return [];
    const orig = session()?.selection.text ?? "";
    const rev = suggestion();
    if (!rev) return [];
    return computeWordDiff(orig, rev);
  });

  const pinnedLanguages = createMemo(
    () => settings()?.languages.pinned_translate_languages ?? ["English", "Spanish"],
  );

  // Measure the rendered DOM once per phase/panel transition (avoiding double estimate+DOM jumps
  // and preventing per-token resize storms while streaming on Wayland/Hyprland).
  createEffect(() => {
    const _phase = phase();
    const _side = sidePanel();
    const _actionCount = enabledActions().length;
    const _langCount = pinnedLanguages().length;
    const _err = errorMsg();
    const _profileOpen = profileMenuOpen();
    void _phase;
    void _side;
    void _actionCount;
    void _langCount;
    void _err;
    void _profileOpen;

    requestAnimationFrame(() => measureStageAndResize(2));
  });

  onMount(async () => {
    const loaded = await api.getSettings();
    setSettings(loaded);
    applyTheme(loaded.theme);
    applyUiLanguage(loaded.general.ui_language);

    const unlistenSettings = await listen<Settings>("itzam://settings-updated", (e) => {
      setSettings(e.payload);
      applyTheme(e.payload.theme);
      applyUiLanguage(e.payload.general.ui_language);
    });

    const unlistenSession = await listen<OverlaySessionPayload>("itzam://session", (e) => {
      clearCopiedTimer();
      lastOverlaySize = null;
      setSession(e.payload);
      setPhase(e.payload.start_in_menu ? "menu" : "pill");
      setSidePanel("none");
      setFocusedIdx(0);
      setSubmenuIdx(0);
      setActiveProfileId(e.payload.matched_profile.id);
      setProfileMenuOpen(false);
      setLastRun(null);
      setRewritePrompt("");
      setRefinePrompt("");
      setSuggestion("");
      setErrorMsg(null);
      setTps(null);
      setCopiedFeedback(false);
      if (e.payload.start_in_menu) {
        void api.prewarmModel();
      }
    });

    const unlistenDemo = await listen("itzam://trigger-demo", () => {
      void api.openDemoOverlay();
    });

    const unlistenStream = await listen<StreamChunkEvent>("itzam://stream-chunk", (e) => {
      if (e.payload.request_id !== activeRequestId()) return;
      if (e.payload.error) {
        setErrorMsg(e.payload.error);
        setIsStreaming(false);
        return;
      }
      setSuggestion(e.payload.full_text);
      if (e.payload.done) {
        setIsStreaming(false);
        setTps(e.payload.tokens_per_sec);
      }
    });

    const onKeyDown = (ev: KeyboardEvent) => {
      const target = ev.target as HTMLElement | null;
      const inInput = target?.tagName === "INPUT" || target?.tagName === "TEXTAREA";

      if (ev.key === "Escape") {
        ev.preventDefault();
        if (profileMenuOpen()) {
          setProfileMenuOpen(false);
          return;
        }
        if (sidePanel() !== "none") {
          setSidePanel("none");
          return;
        }
        clearCopiedTimer();
        void api.hideOverlay();
        return;
      }

      if (phase() === "pill") {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          openMenuFromPill();
        }
        return;
      }

      if (phase() === "menu") {
        if (inInput) {
          if (ev.key === "ArrowDown") {
            ev.preventDefault();
            target?.blur();
            setFocusedIdx(0);
          }
          return;
        }

        const currentSide = sidePanel();
        if (currentSide !== "none") {
          const itemCount = currentSide === "snooze" ? 3 : pinnedLanguages().length;
          if (ev.key === "ArrowDown") {
            ev.preventDefault();
            setSubmenuIdx((i) => (i + 1) % Math.max(itemCount, 1));
          } else if (ev.key === "ArrowUp") {
            ev.preventDefault();
            setSubmenuIdx((i) => (i - 1 + Math.max(itemCount, 1)) % Math.max(itemCount, 1));
          } else if (ev.key === "ArrowLeft") {
            ev.preventDefault();
            setSidePanel("none");
          } else if (ev.key === "Enter") {
            ev.preventDefault();
            executeFocusedSubmenuItem(currentSide, submenuIdx());
          }
          return;
        }

        const list = enabledActions();
        if (ev.key === "ArrowDown") {
          ev.preventDefault();
          setFocusedIdx((i) => (i + 1) % Math.max(list.length, 1));
        } else if (ev.key === "ArrowUp") {
          ev.preventDefault();
          setFocusedIdx((i) => (i - 1 + Math.max(list.length, 1)) % Math.max(list.length, 1));
        } else if (ev.key === "ArrowRight") {
          const current = list[focusedIdx()];
          if (current?.kind === "translate") {
            ev.preventDefault();
            setSubmenuIdx(0);
            setSidePanel("translate");
          }
        } else if (ev.key === "Enter" && list[focusedIdx()]) {
          ev.preventDefault();
          void triggerAction(list[focusedIdx()]);
        } else if (ev.key >= "1" && ev.key <= "9") {
          const idx = Number(ev.key) - 1;
          if (list[idx]) {
            ev.preventDefault();
            void triggerAction(list[idx]);
          }
        }
        return;
      }

      if (phase() === "diff") {
        if ((ev.metaKey || ev.ctrlKey) && ev.key === "Enter" && !isStreaming() && suggestion()) {
          ev.preventDefault();
          void acceptSuggestion();
          return;
        }
        if (!inInput && ev.key === "Enter" && !isStreaming() && suggestion()) {
          ev.preventDefault();
          void acceptSuggestion();
        } else if (!inInput && ev.key === "Backspace") {
          ev.preventDefault();
          returnToMenu();
        } else if (
          !inInput &&
          (ev.metaKey || ev.ctrlKey) &&
          ev.key.toLowerCase() === "c" &&
          !window.getSelection()?.toString() &&
          !isStreaming() &&
          suggestion()
        ) {
          ev.preventDefault();
          void acceptSuggestion();
        }
      }
    };

    const onWindowClick = () => {
      if (profileMenuOpen()) {
        setProfileMenuOpen(false);
      }
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("click", onWindowClick);

    const resizeObserver =
      typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => {
            if (resizeDebounceTimer !== undefined) {
              window.clearTimeout(resizeDebounceTimer);
            }
            const delay = isStreaming() ? 90 : 16;
            const threshold = isStreaming() ? 10 : 3;
            resizeDebounceTimer = window.setTimeout(() => {
              resizeDebounceTimer = undefined;
              measureStageAndResize(threshold);
            }, delay);
          })
        : null;
    if (resizeObserver && stageRef) {
      resizeObserver.observe(stageRef);
    }

    onCleanup(() => {
      if (resizeDebounceTimer !== undefined) {
        window.clearTimeout(resizeDebounceTimer);
      }
      resizeObserver?.disconnect();
      unlistenSettings();
      unlistenSession();
      unlistenDemo();
      unlistenStream();
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("click", onWindowClick);
      if (copiedTimer !== undefined) window.clearTimeout(copiedTimer);
    });
  });

  createEffect(() => {
    const mode = settings()?.theme;
    if (mode) applyTheme(mode);
  });

  function clearCopiedTimer() {
    if (copiedTimer !== undefined) {
      window.clearTimeout(copiedTimer);
      copiedTimer = undefined;
    }
  }

  function openMenuFromPill() {
    void api.prewarmModel();
    setPhase("menu");
    setSidePanel("none");
    setFocusedIdx(0);
  }

  function returnToMenu() {
    clearCopiedTimer();
    setCopiedFeedback(false);
    setProfileMenuOpen(false);
    setSidePanel("none");
    setPhase("menu");
  }

  function executeFocusedSubmenuItem(panel: "snooze" | "translate", index: number) {
    if (panel === "snooze") {
      if (index === 0) void api.snoozeGlobal(60);
      else if (index === 1) void api.snoozeApp(session()?.selection.app_id ?? "unknown-app", 60);
      else if (index === 2) void api.turnOffEverywhere();
      return;
    }
    const lang = pinnedLanguages()[index];
    const translateAction = enabledActions().find((a) => a.kind === "translate");
    if (lang && translateAction) {
      void triggerAction(translateAction, lang);
    }
  }

  async function executeRewrite(params: LastRunState, profileOverrideId?: string) {
    const s = session();
    if (!s) return;
    const profileId = profileOverrideId ?? activeProfileId();

    clearCopiedTimer();
    setSidePanel("none");
    setProfileMenuOpen(false);
    setPhase("diff");
    setLastRun(params);
    setActiveActionLabel(params.label);
    setErrorMsg(null);
    setSuggestion("");
    setTps(null);
    setCopiedFeedback(false);
    setIsStreaming(true);

    try {
      const reqId = await api.runRewrite({
        actionId: params.actionId,
        originalText: s.selection.text,
        customInstruction: params.customInstruction,
        targetLanguage: params.targetLanguage,
        profileId,
      });
      setActiveRequestId(reqId);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
      setIsStreaming(false);
    }
  }

  async function triggerAction(action: WritingAction, targetLangOverride?: string) {
    const s = session();
    if (!s) return;
    const targetLang =
      action.kind === "translate"
        ? targetLangOverride ??
          activeProfile()?.default_translate_to ??
          s.detected_language.suggested_translate_target
        : null;

    const displayLabel = localizeActionLabel(action);
    const label =
      action.kind === "translate" && targetLang ? `${displayLabel} → ${targetLang}` : displayLabel;

    await executeRewrite({
      actionId: action.id,
      customInstruction: null,
      targetLanguage: targetLang,
      label,
    });
  }

  async function submitCustomRewrite(ev: Event) {
    ev.preventDefault();
    const instr = rewritePrompt().trim();
    if (!session() || !instr) return;

    await executeRewrite({
      actionId: "rephrase",
      customInstruction: instr,
      targetLanguage: null,
      label: "Custom Edit",
    });
  }

  async function switchProfileAndRerun(profile: ContextProfile) {
    setActiveProfileId(profile.id);
    setProfileMenuOpen(false);
    setRefinePrompt("");
    const prev = lastRun();
    if (prev) {
      await executeRewrite(prev, profile.id);
    }
  }

  async function submitRefinement(ev: Event) {
    ev.preventDefault();
    const s = session();
    const change = refinePrompt().trim();
    const current = suggestion().trim();
    if (!s || !current || isStreaming()) return;
    if (!change) {
      await acceptSuggestion();
      return;
    }

    clearCopiedTimer();
    setRefinePrompt("");
    setErrorMsg(null);
    setCopiedFeedback(false);
    setIsStreaming(true);
    setTps(null);

    try {
      const reqId = await api.runRefine({
        originalText: s.selection.text,
        currentSuggestion: current,
        changeInstruction: change,
        profileId: activeProfileId(),
      });
      setActiveRequestId(reqId);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
      setIsStreaming(false);
    }
  }

  async function acceptSuggestion() {
    const s = session();
    const final = suggestion().trim();
    if (!s || !final) return;

    clearCopiedTimer();

    try {
      const outcome = await api.applySuggestion(final, s.selection.is_editable);
      void api
        .recordHistoryEntry({
          appId: s.selection.app_id,
          appName: s.selection.app_name,
          actionLabel: activeActionLabel(),
          profileName: activeProfile()?.name ?? s.matched_profile.name,
          originalText: s.selection.text,
          revisedText: final,
          isTranslation: isTranslationRun(),
        })
        .catch(() => {});
      if (outcome === "copied_read_only") {
        setCopiedFeedback(true);
        copiedTimer = window.setTimeout(() => {
          copiedTimer = undefined;
          setCopiedFeedback(false);
          void api.hideOverlay();
        }, 700);
      }
    } catch (err) {
      setCopiedFeedback(false);
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  }

  const translateSubtitle = () =>
    activeProfile()?.default_translate_to ??
    session()?.detected_language.suggested_translate_target ??
    settings()?.languages.secondary_language ??
    "Spanish";

  return (
    <main class="overlay-stage" ref={stageRef}>
      <Show when={phase() === "pill"}>
        <button
          class="trigger-pill"
          title={t("overlay.openTitle")}
          onMouseEnter={() => {
            void api.prewarmModel();
            if (settings()?.trigger.open_on_hover) {
              openMenuFromPill();
            }
          }}
          onClick={openMenuFromPill}
        >
          <ItzamGlyph size={16} />
        </button>
      </Show>

      <Show when={phase() === "menu"}>
        <section class="hud-card action-menu" role="menu" aria-label="Itzam actions">
          <form class="rewrite-header" onSubmit={submitCustomRewrite}>
            <ItzamGlyph size={15} />
            <input
              class="rewrite-input"
              type="text"
              placeholder={t("overlay.askPlaceholder")}
              value={rewritePrompt()}
              onInput={(e) => setRewritePrompt(e.currentTarget.value)}
            />
            <button
              type="button"
              class={`icon-btn ${sidePanel() === "snooze" ? "active" : ""}`}
              title={t("overlay.snoozeTooltip")}
              onClick={() => {
                setSubmenuIdx(0);
                setSidePanel((p) => (p === "snooze" ? "none" : "snooze"));
              }}
            >
              <DotsIcon />
            </button>
          </form>

          <div class="action-list">
            <For each={enabledActions()}>
              {(action, idx) => (
                <div
                  class={`action-row ${focusedIdx() === idx() ? "focused" : ""}`}
                  role="menuitem"
                  onMouseEnter={() => setFocusedIdx(idx())}
                  onClick={() => void triggerAction(action)}
                >
                  <span class="action-row-main">
                    <ActionIcon name={action.icon} />
                    <span class="action-label-wrap">
                      {localizeActionLabel(action)}
                      <Show when={action.kind === "translate"}>
                        <span class="action-sub-label">→ {translateSubtitle()}</span>
                      </Show>
                    </span>
                  </span>

                  <span class="action-row-right">
                    <Show when={idx() < 9 && action.kind !== "translate"}>
                      <span class="kbd-hint">{idx() + 1}</span>
                    </Show>
                    <Show when={action.kind === "translate"}>
                      <button
                        type="button"
                        class="action-chevron"
                        title={t("overlay.chooseLangTooltip")}
                        onClick={(ev) => {
                          ev.stopPropagation();
                          setSubmenuIdx(0);
                          setSidePanel((p) => (p === "translate" ? "none" : "translate"));
                        }}
                      >
                        <ChevronRightIcon />
                      </button>
                    </Show>
                  </span>
                </div>
              )}
            </For>
          </div>
        </section>

        <Show when={sidePanel() === "snooze"}>
          <aside class="hud-card side-submenu" role="menu" aria-label={t("overlay.snoozeTooltip")}>
            <button
              type="button"
              class={`submenu-item ${submenuIdx() === 0 ? "focused" : ""}`}
              onMouseEnter={() => setSubmenuIdx(0)}
              onClick={() => void api.snoozeGlobal(60)}
            >
              <ClockIcon />
              <span>{t("overlay.snooze1h")}</span>
            </button>
            <button
              type="button"
              class={`submenu-item ${submenuIdx() === 1 ? "focused" : ""}`}
              onMouseEnter={() => setSubmenuIdx(1)}
              onClick={() =>
                void api.snoozeApp(session()?.selection.app_id ?? "unknown-app", 60)
              }
            >
              <PauseBoxIcon />
              <span>{t("overlay.snoozeApp1h")}</span>
            </button>
            <button
              type="button"
              class={`submenu-item danger ${submenuIdx() === 2 ? "focused" : ""}`}
              onMouseEnter={() => setSubmenuIdx(2)}
              onClick={() => void api.turnOffEverywhere()}
            >
              <BanIcon />
              <span>{t("overlay.turnOffEverywhere")}</span>
            </button>
          </aside>
        </Show>

        <Show when={sidePanel() === "translate"}>
          <aside class="hud-card side-submenu" role="menu" aria-label="Translate language">
            <For each={pinnedLanguages()}>
              {(lang, idx) => (
                <button
                  type="button"
                  class={`submenu-item ${submenuIdx() === idx() ? "focused" : ""}`}
                  onMouseEnter={() => setSubmenuIdx(idx())}
                  onClick={() => executeFocusedSubmenuItem("translate", idx())}
                >
                  <span>{lang}</span>
                </button>
              )}
            </For>
          </aside>
        </Show>
      </Show>

      <Show when={phase() === "diff"}>
        <section class="hud-card diff-card" aria-label="Suggested edit">
          <header class="diff-header">
            <div class="diff-title-group">
              <button
                type="button"
                class="icon-btn"
                title={t("overlay.backTooltip")}
                onClick={returnToMenu}
              >
                <ArrowLeftIcon />
              </button>
              <span class="diff-title">{activeActionLabel()}</span>

              <Show when={activeProfile()}>
                {(prof) => (
                  <div class="profile-picker-wrap">
                    <button
                      type="button"
                      class={`profile-pill ${profileMenuOpen() ? "open" : ""}`}
                      title={t("overlay.switchProfileTooltip")}
                      onClick={(ev) => {
                        ev.stopPropagation();
                        setProfileMenuOpen((open) => !open);
                      }}
                    >
                      <span>{localizeProfileName(prof())}</span>
                      <ChevronDownIcon />
                    </button>

                    <Show when={profileMenuOpen()}>
                      <div
                        class="profile-popover"
                        role="menu"
                        aria-label={t("overlay.switchProfileTooltip")}
                        onClick={(ev) => ev.stopPropagation()}
                      >
                        <For each={enabledProfiles()}>
                          {(p) => {
                            const selected = () => p.id === activeProfileId();
                            return (
                              <button
                                type="button"
                                class={`profile-option ${selected() ? "selected" : ""}`}
                                onClick={() => void switchProfileAndRerun(p)}
                              >
                                <span class="profile-option-name">{localizeProfileName(p)}</span>
                                <Show when={selected()}>
                                  <CheckIcon />
                                </Show>
                              </button>
                            );
                          }}
                        </For>
                      </div>
                    </Show>
                  </div>
                )}
              </Show>
            </div>

            <div class="diff-actions">
              <Show when={!session()?.selection.is_editable && !copiedFeedback()}>
                <button
                  type="button"
                  class="diff-accept-btn"
                  disabled={isStreaming() || !suggestion()}
                  title={t("overlay.acceptTooltip")}
                  onClick={() => {
                    const final = suggestion().trim();
                    if (!final) return;
                    void api.applySuggestion(final, true);
                  }}
                >
                  <span>{t("overlay.paste")}</span>
                </button>
              </Show>
              <button
                type="button"
                class={`diff-accept-btn ${copiedFeedback() ? "copied" : ""}`}
                disabled={isStreaming() || !suggestion()}
                title={
                  session()?.selection.is_editable
                    ? t("overlay.acceptTooltip")
                    : t("overlay.copyTooltip")
                }
                onClick={() => void acceptSuggestion()}
              >
                <Show
                  when={copiedFeedback()}
                  fallback={
                    <>
                      <Show when={session()?.selection.is_editable} fallback={<CopyIcon />}>
                        <CheckIcon />
                      </Show>
                      <Show when={!session()?.selection.is_editable}>
                        <span>{t("overlay.copy")}</span>
                      </Show>
                    </>
                  }
                >
                  <CheckIcon />
                  <span>{t("overlay.copied")}</span>
                </Show>
              </button>
              <button
                type="button"
                class="icon-btn"
                title={t("overlay.dismissTooltip")}
                onClick={() => {
                  clearCopiedTimer();
                  void api.hideOverlay();
                }}
              >
                <CloseIcon />
              </button>
            </div>
          </header>

          <div class="diff-body">
            <Show when={errorMsg()}>
              <div class="diff-error">{errorMsg()}</div>
            </Show>
            <Show when={!errorMsg()}>
              <Show
                when={suggestion().length > 0}
                fallback={
                  <span style={{ color: "var(--text-secondary)" }}>
                    {t("overlay.thinking")}
                    <span class="diff-streaming-dot" />
                  </span>
                }
              >
                <Show
                  when={!isTranslationRun()}
                  fallback={<span class="translation-output">{suggestion()}</span>}
                >
                  <For each={diffSegments()}>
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
                </Show>
                <Show when={isStreaming()}>
                  <span class="diff-streaming-dot" />
                </Show>
              </Show>
            </Show>
          </div>

          <form class="refine-bar" onSubmit={submitRefinement}>
            <ItzamGlyph size={14} />
            <input
              class="refine-input"
              type="text"
              placeholder={t("overlay.refinePlaceholder")}
              value={refinePrompt()}
              onInput={(e) => setRefinePrompt(e.currentTarget.value)}
            />
            <Show when={!session()?.selection.is_editable && !tps()}>
              <span class="readonly-tag">Read-only</span>
            </Show>
            <Show when={tps() !== null}>
              <span class="tps-tag">{tps()!.toFixed(0)} tok/s</span>
            </Show>
          </form>
        </section>
      </Show>
    </main>
  );
}
