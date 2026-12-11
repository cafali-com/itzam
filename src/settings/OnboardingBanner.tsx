import { Show } from "solid-js";
import { t } from "../i18n";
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
            <h2 class="onboarding-title">{t("onboarding.title")}</h2>
            <p class="onboarding-sub">{t("onboarding.sub")}</p>
          </div>
        </div>
        <button
          type="button"
          class="icon-btn-sm"
          title={t("onboarding.dismiss")}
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
            <div class="step-title">{t("onboarding.step1Title")}</div>
            <div class="step-desc">
              {props.ax()?.granted ? t("onboarding.step1Done") : t("onboarding.step1Pending")}
            </div>
            <Show when={!props.ax()?.granted}>
              <div class="step-actions">
                <button
                  type="button"
                  class="btn btn-sm btn-primary"
                  onClick={() => void props.onRequestAccessibility()}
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
            <div class="step-title">{t("onboarding.step2Title")}</div>
            <div class="step-desc">
              {aiReady() ? t("onboarding.step2Done") : t("onboarding.step2Pending")}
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
                    <span>
                      {isInstallingRuntime()
                        ? t("onboarding.installing")
                        : t("onboarding.installRuntime")}
                    </span>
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
                          ? t("onboarding.downloading")
                          : t("onboarding.downloadModel", {
                              name: rec().name,
                              size: rec().size_label,
                            })}
                      </span>
                    </button>
                  )}
                </Show>
                <button type="button" class="btn btn-sm" onClick={props.onGoToModels}>
                  {t("onboarding.manageModels")}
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
            <div class="step-title">{t("onboarding.step3Title")}</div>
            <div class="step-desc">
              {t("onboarding.step3Desc", {
                shortcut: props.settings().trigger.global_shortcut,
              })}
            </div>
            <div class="step-actions">
              <button
                type="button"
                class="btn btn-sm"
                onClick={() => void api.openDemoOverlay()}
              >
                {t("sidebar.previewHud")}
              </button>
              <button
                type="button"
                class="btn btn-sm btn-primary"
                onClick={() => void props.onDismiss()}
              >
                {t("onboarding.finish")}
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
