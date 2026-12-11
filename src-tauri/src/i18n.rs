/// Minimal Rust-side i18n for OS locale detection and native system tray labels.
/// Supports the same 10 UI locales as the frontend (`en`, `es`, `pt`, `de`, `fr`, `it`, `ja`, `zh-CN`, `ko`, `hi`).

#[derive(Debug, Clone, Copy)]
pub struct TrayLabels {
    pub tooltip: &'static str,
    pub open_settings: &'static str,
    pub preview_overlay: &'static str,
    pub unload_model: &'static str,
    pub quit: &'static str,
}

/// Normalize any BCP-47 / POSIX locale tag (e.g. `es_MX.UTF-8`, `pt-BR`, `zh_Hans_CN`, `hi_IN`)
/// into one of Itzam's 10 supported UI locale codes, defaulting to `"en"`.
pub fn normalize_locale_tag(raw: &str) -> &'static str {
    let clean = raw
        .trim()
        .split('.')
        .next()
        .unwrap_or("")
        .split('@')
        .next()
        .unwrap_or("")
        .replace('_', "-")
        .to_ascii_lowercase();

    if clean.is_empty() || clean == "c" || clean == "posix" {
        return "en";
    }
    if clean.starts_with("es") {
        return "es";
    }
    if clean.starts_with("pt") {
        return "pt";
    }
    if clean.starts_with("de") {
        return "de";
    }
    if clean.starts_with("fr") {
        return "fr";
    }
    if clean.starts_with("it") {
        return "it";
    }
    if clean.starts_with("ja") {
        return "ja";
    }
    if clean.starts_with("zh") {
        return "zh-CN";
    }
    if clean.starts_with("ko") {
        return "ko";
    }
    if clean.starts_with("hi") {
        return "hi";
    }
    if clean.starts_with("nl") {
        return "nl";
    }
    if clean.starts_with("ru") {
        return "ru";
    }
    if clean.starts_with("pl") {
        return "pl";
    }
    "en"
}

/// Detect the current OS UI locale from environment variables (Linux/Unix) or system defaults.
pub fn detect_os_locale() -> &'static str {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(val) = std::env::var(key) {
            let first = val.split(':').next().unwrap_or("").trim();
            if !first.is_empty() {
                let normalized = normalize_locale_tag(first);
                if normalized != "en" || first.to_ascii_lowercase().starts_with("en") {
                    return normalized;
                }
            }
        }
    }
    "en"
}

/// Resolve the active UI locale from `settings.general.ui_language` (`"system"` auto-detects).
pub fn resolve_ui_locale(setting: &str) -> &'static str {
    let trimmed = setting.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        detect_os_locale()
    } else {
        normalize_locale_tag(trimmed)
    }
}

pub fn tray_labels(locale: &str) -> TrayLabels {
    match normalize_locale_tag(locale) {
        "es" => TrayLabels {
            tooltip: "Itzam — Asistente de escritura local",
            open_settings: "Abrir configuración…",
            preview_overlay: "Vista previa del HUD",
            unload_model: "Descargar modelo local",
            quit: "Salir de Itzam",
        },
        "pt" => TrayLabels {
            tooltip: "Itzam — Assistente de escrita local",
            open_settings: "Abrir configurações…",
            preview_overlay: "Visualizar HUD",
            unload_model: "Descarregar modelo local",
            quit: "Sair do Itzam",
        },
        "de" => TrayLabels {
            tooltip: "Itzam — Lokaler Schreibassistent",
            open_settings: "Einstellungen öffnen…",
            preview_overlay: "HUD-Vorschau",
            unload_model: "Lokales Modell entladen",
            quit: "Itzam beenden",
        },
        "fr" => TrayLabels {
            tooltip: "Itzam — Assistant d’écriture local",
            open_settings: "Ouvrir les paramètres…",
            preview_overlay: "Aperçu du HUD",
            unload_model: "Décharger le modèle local",
            quit: "Quitter Itzam",
        },
        "it" => TrayLabels {
            tooltip: "Itzam — Assistente di scrittura locale",
            open_settings: "Apri impostazioni…",
            preview_overlay: "Anteprima HUD",
            unload_model: "Scarica modello locale",
            quit: "Esci da Itzam",
        },
        "ja" => TrayLabels {
            tooltip: "Itzam — ローカル文章アシスタント",
            open_settings: "設定を開く…",
            preview_overlay: "HUDをプレビュー",
            unload_model: "ローカルモデルをアンロード",
            quit: "Itzamを終了",
        },
        "zh-CN" => TrayLabels {
            tooltip: "Itzam — 本地写作助手",
            open_settings: "打开设置…",
            preview_overlay: "预览悬浮窗",
            unload_model: "卸载本地模型",
            quit: "退出 Itzam",
        },
        "ko" => TrayLabels {
            tooltip: "Itzam — 로컬 글쓰기 도우미",
            open_settings: "설정 열기…",
            preview_overlay: "HUD 미리보기",
            unload_model: "로컬 모델 언로드",
            quit: "Itzam 종료",
        },
        "hi" => TrayLabels {
            tooltip: "Itzam — लोकल लेखन सहायक",
            open_settings: "सेटिंग्स खोलें…",
            preview_overlay: "HUD पूर्वावलोकन",
            unload_model: "लोकल मॉडल अनलोड करें",
            quit: "Itzam बंद करें",
        },
        "nl" => TrayLabels {
            tooltip: "Itzam — Lokale schrijfassistent",
            open_settings: "Instellingen openen…",
            preview_overlay: "HUD-voorbeeld",
            unload_model: "Lokaal model ontladen",
            quit: "Itzam afsluiten",
        },
        "ru" => TrayLabels {
            tooltip: "Itzam — Локальный помощник по письму",
            open_settings: "Открыть настройки…",
            preview_overlay: "Предпросмотр HUD",
            unload_model: "Выгрузить локальную модель",
            quit: "Выйти из Itzam",
        },
        "pl" => TrayLabels {
            tooltip: "Itzam — Lokalny asystent pisania",
            open_settings: "Otwórz ustawienia…",
            preview_overlay: "Podgląd HUD",
            unload_model: "Zwolnij lokalny model",
            quit: "Zakończ Itzam",
        },
        _ => TrayLabels {
            tooltip: "Itzam — Local Writing Assistant",
            open_settings: "Open Settings…",
            preview_overlay: "Preview Overlay HUD",
            unload_model: "Unload Local Model",
            quit: "Quit Itzam",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_os_locale_tags() {
        assert_eq!(normalize_locale_tag("en_US.UTF-8"), "en");
        assert_eq!(normalize_locale_tag("es_MX.UTF-8"), "es");
        assert_eq!(normalize_locale_tag("pt_BR.UTF-8"), "pt");
        assert_eq!(normalize_locale_tag("de-AT"), "de");
        assert_eq!(normalize_locale_tag("fr_CA.UTF-8"), "fr");
        assert_eq!(normalize_locale_tag("it_IT"), "it");
        assert_eq!(normalize_locale_tag("ja_JP.UTF-8"), "ja");
        assert_eq!(normalize_locale_tag("zh_CN.UTF-8"), "zh-CN");
        assert_eq!(normalize_locale_tag("zh-Hans"), "zh-CN");
        assert_eq!(normalize_locale_tag("ko_KR.UTF-8"), "ko");
        assert_eq!(normalize_locale_tag("hi_IN.UTF-8"), "hi");
        assert_eq!(normalize_locale_tag("nl_NL.UTF-8"), "nl");
        assert_eq!(normalize_locale_tag("ru_RU.UTF-8"), "ru");
        assert_eq!(normalize_locale_tag("pl_PL.UTF-8"), "pl");
        assert_eq!(normalize_locale_tag("C.UTF-8"), "en");
    }

    #[test]
    fn provides_localized_tray_labels_for_all_thirteen_locales() {
        for loc in [
            "en", "es", "pt", "de", "fr", "it", "ja", "zh-CN", "ko", "hi", "nl", "ru", "pl",
        ] {
            let labels = tray_labels(loc);
            assert!(!labels.open_settings.is_empty());
            assert!(!labels.quit.is_empty());
        }
    }
}
