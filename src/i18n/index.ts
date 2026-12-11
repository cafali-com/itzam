import { createSignal } from "solid-js";
import type { ContextProfile, UiLanguageSetting, UiLocale, WritingAction } from "../lib/types";
import { de } from "./locales/de";
import { en, type TranslationDict, type TranslationKey } from "./locales/en";
import { es } from "./locales/es";
import { fr } from "./locales/fr";
import { hi } from "./locales/hi";
import { it } from "./locales/it";
import { ja } from "./locales/ja";
import { ko } from "./locales/ko";
import { nl } from "./locales/nl";
import { pl } from "./locales/pl";
import { pt } from "./locales/pt";
import { ru } from "./locales/ru";
import { zhCN } from "./locales/zh-CN";

export type { TranslationKey };

const DICTS: Record<UiLocale, TranslationDict> = {
  en,
  es,
  pt,
  de,
  fr,
  it,
  ja,
  "zh-CN": zhCN,
  ko,
  hi,
  nl,
  ru,
  pl,
};

export const UI_LANGUAGE_OPTIONS: Array<{ value: UiLocale; label: string }> = [
  { value: "en", label: "English" },
  { value: "es", label: "Español (Spanish)" },
  { value: "pt", label: "Português (Portuguese)" },
  { value: "de", label: "Deutsch (German)" },
  { value: "fr", label: "Français (French)" },
  { value: "it", label: "Italiano (Italian)" },
  { value: "nl", label: "Nederlands (Dutch)" },
  { value: "pl", label: "Polski (Polish)" },
  { value: "ru", label: "Русский (Russian)" },
  { value: "ja", label: "日本語 (Japanese)" },
  { value: "zh-CN", label: "简体中文 (Chinese)" },
  { value: "ko", label: "한국어 (Korean)" },
  { value: "hi", label: "हिन्दी (Hindi)" },
];

export function normalizeUiLocale(tag: string | null | undefined): UiLocale {
  const clean = (tag ?? "").trim().replace(/_/g, "-").toLowerCase();
  if (!clean) return "en";
  if (clean.startsWith("es")) return "es";
  if (clean.startsWith("pt")) return "pt";
  if (clean.startsWith("de")) return "de";
  if (clean.startsWith("fr")) return "fr";
  if (clean.startsWith("it")) return "it";
  if (clean.startsWith("ja")) return "ja";
  if (clean.startsWith("zh")) return "zh-CN";
  if (clean.startsWith("ko")) return "ko";
  if (clean.startsWith("hi")) return "hi";
  if (clean.startsWith("nl")) return "nl";
  if (clean.startsWith("ru")) return "ru";
  if (clean.startsWith("pl")) return "pl";
  return "en";
}

export function detectSystemLocale(): UiLocale {
  if (typeof navigator === "undefined") return "en";
  const candidates =
    Array.isArray(navigator.languages) && navigator.languages.length > 0
      ? navigator.languages
      : [navigator.language];
  for (const cand of candidates) {
    const clean = (cand ?? "").trim().toLowerCase();
    if (!clean) continue;
    const norm = normalizeUiLocale(clean);
    if (norm !== "en" || clean.startsWith("en")) {
      return norm;
    }
  }
  return "en";
}

const [uiLocale, setUiLocaleSignal] = createSignal<UiLocale>(detectSystemLocale());

export { uiLocale };

export function applyUiLanguage(setting: UiLanguageSetting | string | null | undefined) {
  const trimmed = (setting ?? "system").trim();
  const resolved: UiLocale =
    !trimmed || trimmed.toLowerCase() === "system"
      ? detectSystemLocale()
      : normalizeUiLocale(trimmed);
  setUiLocaleSignal(resolved);
  if (typeof document !== "undefined") {
    document.documentElement.lang = resolved;
  }
}

export function t(key: TranslationKey, vars?: Record<string, string | number>): string {
  const dict = DICTS[uiLocale()] ?? en;
  let text = dict[key] ?? en[key] ?? key;
  if (vars) {
    for (const [k, v] of Object.entries(vars)) {
      text = text.replace(new RegExp(`\\{${k}\\}`, "g"), String(v));
    }
  }
  return text;
}

const DEFAULT_ACTION_LABELS: Record<string, { defaultEn: string; key: TranslationKey }> = {
  proofread: { defaultEn: "Fix Grammar", key: "action.builtin.proofread" },
  rephrase: { defaultEn: "Refine", key: "action.builtin.rephrase" },
  shorten: { defaultEn: "Concise", key: "action.builtin.shorten" },
  translate: { defaultEn: "Translate", key: "action.builtin.translate" },
};

const DEFAULT_PROFILE_NAMES: Record<string, { defaultEn: string; key: TranslationKey }> = {
  default: { defaultEn: "Default", key: "profile.builtin.default" },
  email: { defaultEn: "Email", key: "profile.builtin.email" },
  messages: { defaultEn: "Messages", key: "profile.builtin.messages" },
  code: { defaultEn: "Code & Docs", key: "profile.builtin.code" },
};

/**
 * Localize built-in action labels only when unmodified by the user,
 * preserving custom renames verbatim.
 */
export function localizeActionLabel(action: Pick<WritingAction, "id" | "label" | "builtin">): string {
  const mapping = DEFAULT_ACTION_LABELS[action.id];
  if (action.builtin && mapping && action.label === mapping.defaultEn) {
    return t(mapping.key);
  }
  return action.label;
}

/**
 * Localize built-in profile names only when unmodified by the user.
 */
export function localizeProfileName(profile: Pick<ContextProfile, "id" | "name" | "builtin">): string {
  const mapping = DEFAULT_PROFILE_NAMES[profile.id];
  if (profile.builtin && mapping && profile.name === mapping.defaultEn) {
    return t(mapping.key);
  }
  return profile.name;
}
