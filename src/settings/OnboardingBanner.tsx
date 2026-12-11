import { Show } from "solid-js";
import { CheckIcon, CloseIcon, DownloadIcon, ItzamGlyph } from "../lib/icons";
import { api } from "../lib/ipc";
import type {
  AccessibilityStatus,
  CatalogModel,
  DownloadProgressEvent,
  HardwareRecommendation,
  ModelRuntimeInfo,
  Settings,
} from "../lib/types";

interface OnboardingBannerProps {
  settings: () => Settings;
  ax: () => AccessibilityStatus | null;
  runtime: () => ModelRuntimeInfo | null;
  catalog: () => CatalogModel[];
  hw: () => HardwareRecommendation | null;
  downloads: () => Record<string, DownloadProgressEvent>;
  onRequestAccessibility: () => Promise<void>;
  onInstallRuntime: () => Promise<void>;
  onDownloadRecommended: (modelId: string) => Promise<void>;
  onGoToModels: () => void;
  onDismiss: () => Promise<void>;
}

export function OnboardingBanner(props: OnboardingBannerProps) {
  const hasLocalModel = () =>
    props.catalog().some((m) => m.availability !== "not_downloaded");

  const aiReady = () => {
    const provider = props.settings().models.provider;
    if (provider !== "local_llama") return true;
    return Boolean(props.runtime()?.llama_server_found) && hasLocalModel();
  };

  const recommendedModel = () => {
    const recId = props.hw()?.recommended_model_id ?? props.settings().models.active_model_id;
    return props.catalog().find((m) => m.id === recId) ?? props.catalog()[0] ?? null;
  };

  const isInstallingRuntime = () => {
    const map = props.downloads();
    return Object.values(map).some(
      (ev) => ev.kind === "runtime" && ev.status === "downloading",
    );
  };

  const isDownloadingRecommended = () => {
    const rec = recommendedModel();
    if (!rec) return false;
    return props.downloads()[rec.id]?.status === "downloading";
  };

  return (
    <section class="onboarding-banner" aria-label="First-run setup">
      <div class="onboarding-header">
        <div class="onboarding-title-row">
          <div class="onboarding-icon">
            <ItzamGlyph size={18} />
          </div>
          <div>
            <h2 class="onboarding-title">Welcome to Itzam</h2>
            <p class="onboarding-sub">
              Private, local-first writing assistant. Complete these quick steps to get started.
            </p>
          </div>
        </div>
        <button
          type="button"
          class="icon-btn-sm"
          title="Dismiss onboarding"
          onClick={() => void props.onDismiss()}
        >
          <CloseIcon />
        </button>
      </div>

      <div class="onboarding-steps">
        {/* Step 1: Accessibility */}
        <div class={`onboarding-step ${props.ax()?.granted ? "done" : ""}`}>
          <div class="step-badge">
            <Show when={props.ax()?.granted} fallback={<span>1</span>}>
              <CheckIcon />
            </Show>
          </div>
          <div class="step-content">
            <div class="step-title">Accessibility Permission</div>
            <div class="step-desc">
              {props.ax()?.granted
                ? "Permission granted — Itzam can detect selections and replace text."
                : "Needed to detect text selections and apply rewrites smoothly."}
            </div>
            <Show when={!props.ax()?.granted}>
              <div class="step-actions">
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  onClick={() => void props.onRequestAccessibility()}
                >
                  Request Permission
                </button>
                <button
                  type="button"
                  class="btn btn-sm"
                  onClick={() => void api.openAccessibilitySettings()}
                >
                  Open System Settings
                </button>
              </div>
            </Show>
          </div>
        </div>

        {/* Step 2: Local Engine & Model */}
        <div class={`onboarding-step ${aiReady() ? "done" : ""}`}>
          <div class="step-badge">
            <Show when={aiReady()} fallback={<span>2</span>}>
              <CheckIcon />
            </Show>
          </div>
          <div class="step-content">
            <div class="step-title">Local AI Engine & Model</div>
            <div class="step-desc">
              {aiReady()
                ? "Local engine and model are ready for offline writing assistance."
                : "Install llama-server and download a recommended local model (or link Ollama / LM Studio)."}
            </div>
            <Show when={!aiReady()}>
              <div class="step-actions">
                <Show when={!props.runtime()?.llama_server_found}>
                  <button
                    type="button"
                    class="btn btn-sm btn-primary"
                    disabled={isInstallingRuntime()}
                    onClick={() => void props.onInstallRuntime()}
                  >
                    <DownloadIcon />
                    <span>{isInstallingRuntime() ? "Installing…" : "Install llama-server"}</span>
                  </button>
                </Show>
                <Show when={!hasLocalModel() && recommendedModel()}>
                  {(rec) => (
                    <button
                      type="button"
                      class="btn btn-sm"
                      disabled={isDownloadingRecommended()}
                      onClick={() => void props.onDownloadRecommended(rec().id)}
                    >
                      <DownloadIcon />
                      <span>
                        {isDownloadingRecommended()
                          ? "Downloading…"
                          : `Download ${rec().name} (${rec().size_label})`}
                      </span>
                    </button>
                  )}
                </Show>
                <button type="button" class="btn btn-sm" onClick={props.onGoToModels}>
                  Manage Models
                </button>
              </div>
            </Show>
          </div>
        </div>

        {/* Step 3: Try It */}
        <div class="onboarding-step">
          <div class="step-badge">
            <span>3</span>
          </div>
          <div class="step-content">
            <div class="step-title">Trigger Anywhere</div>
            <div class="step-desc">
              Select text in any app or press{" "}
              <kbd class="kbd-chip">{props.settings().trigger.global_shortcut}</kbd> to launch the
              HUD.
            </div>
            <div class="step-actions">
              <button
                type="button"
                class="btn btn-sm"
                onClick={() => void api.openDemoOverlay()}
              >
                Preview Overlay HUD
              </button>
              <button
                type="button"
                class="btn btn-sm btn-primary"
                onClick={() => void props.onDismiss()}
              >
                Finish Setup
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
