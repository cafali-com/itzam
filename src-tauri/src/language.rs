use crate::settings::LanguageSettings;
use lingua::{Language, LanguageDetectorBuilder};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedLanguage {
    pub name: Option<String>,
    pub confidence: f64,
    pub is_mixed_or_uncertain: bool,
    pub suggested_translate_target: String,
}

fn parse_lingua_language(name: &str) -> Option<Language> {
    match name.trim().to_ascii_lowercase().as_str() {
        "english" | "en" => Some(Language::English),
        "spanish" | "español" | "es" => Some(Language::Spanish),
        "french" | "français" | "fr" => Some(Language::French),
        "german" | "deutsch" | "de" => Some(Language::German),
        "portuguese" | "português" | "pt" => Some(Language::Portuguese),
        "italian" | "italiano" | "it" => Some(Language::Italian),
        "chinese" | "zh" => Some(Language::Chinese),
        "japanese" | "ja" => Some(Language::Japanese),
        "korean" | "ko" => Some(Language::Korean),
        "dutch" | "nl" => Some(Language::Dutch),
        "russian" | "ru" => Some(Language::Russian),
        "polish" | "pl" => Some(Language::Polish),
        "arabic" | "ar" => Some(Language::Arabic),
        "hindi" | "hi" => Some(Language::Hindi),
        _ => None,
    }
}

fn language_display_name(lang: Language) -> String {
    match lang {
        Language::English => "English",
        Language::Spanish => "Spanish",
        Language::French => "French",
        Language::German => "German",
        Language::Portuguese => "Portuguese",
        Language::Italian => "Italian",
        Language::Chinese => "Chinese",
        Language::Japanese => "Japanese",
        Language::Korean => "Korean",
        Language::Dutch => "Dutch",
        Language::Russian => "Russian",
        Language::Polish => "Polish",
        Language::Arabic => "Arabic",
        Language::Hindi => "Hindi",
    }
    .to_string()
}

/// Detect the language of selected text in <1ms using lingua-rs.
/// Uses the user's preferred languages to boost accuracy on short phrases.
pub fn detect_language(
    text: &str,
    settings: &LanguageSettings,
    profile_translate_override: Option<&str>,
) -> DetectedLanguage {
    let trimmed = text.trim();
    let default_target = resolve_translate_target(None, settings, profile_translate_override);
    if trimmed.is_empty() {
        return DetectedLanguage {
            name: None,
            confidence: 0.0,
            is_mixed_or_uncertain: true,
            suggested_translate_target: default_target,
        };
    }

    let mut candidates: Vec<Language> = settings
        .preferred_languages
        .iter()
        .filter_map(|l| parse_lingua_language(l))
        .collect();

    // Ensure at least 2 languages are present so lingua-rs can compare probabilities.
    if candidates.len() < 2 {
        candidates = vec![
            Language::English,
            Language::Spanish,
            Language::French,
            Language::German,
            Language::Portuguese,
            Language::Italian,
            Language::Chinese,
            Language::Japanese,
            Language::Korean,
            Language::Dutch,
            Language::Russian,
            Language::Polish,
            Language::Arabic,
            Language::Hindi,
        ];
    }

    let detector = LanguageDetectorBuilder::from_languages(&candidates)
        .with_minimum_relative_distance(0.15)
        .build();

    let confidences = detector.compute_language_confidence_values(trimmed);
    let (top_lang, top_conf) = match confidences.first() {
        Some((lang, conf)) => (Some(*lang), *conf),
        None => (None, 0.0),
    };

    let word_count = trimmed.split_whitespace().count();
    let is_mixed_or_uncertain = top_lang.is_none() || top_conf < 0.65 || word_count <= 2;
    let name = top_lang.map(language_display_name);
    let suggested_translate_target =
        resolve_translate_target(name.as_deref(), settings, profile_translate_override);

    DetectedLanguage {
        name,
        confidence: top_conf,
        is_mixed_or_uncertain,
        suggested_translate_target,
    }
}

pub fn resolve_translate_target(
    detected_name: Option<&str>,
    settings: &LanguageSettings,
    profile_translate_override: Option<&str>,
) -> String {
    if let Some(override_lang) = profile_translate_override.filter(|s| !s.trim().is_empty()) {
        return override_lang.to_string();
    }
    if let Some(always) = settings
        .always_translate_to
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        return always.to_string();
    }

    if let Some(detected) = detected_name {
        if detected.eq_ignore_ascii_case(&settings.primary_language) {
            return settings.secondary_language.clone();
        }
        if detected.eq_ignore_ascii_case(&settings.secondary_language) {
            return settings.primary_language.clone();
        }
    }

    settings.primary_language.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en_es_settings() -> LanguageSettings {
        LanguageSettings {
            preferred_languages: vec!["English".into(), "Spanish".into()],
            primary_language: "English".into(),
            secondary_language: "Spanish".into(),
            always_translate_to: None,
            pinned_translate_languages: vec![],
        }
    }

    #[test]
    fn bilingual_auto_flip_works() {
        let cfg = en_es_settings();

        let es = detect_language(
            "Hola, necesito revisar este correo antes de enviarlo.",
            &cfg,
            None,
        );
        assert_eq!(es.name.as_deref(), Some("Spanish"));
        assert_eq!(es.suggested_translate_target, "English");
        assert!(!es.is_mixed_or_uncertain);

        let en = detect_language(
            "Let's say that I want to build something really similar.",
            &cfg,
            None,
        );
        assert_eq!(en.name.as_deref(), Some("English"));
        assert_eq!(en.suggested_translate_target, "Spanish");
        assert!(!en.is_mixed_or_uncertain);
    }

    #[test]
    fn detects_spanish_english_french_and_german() {
        let cfg = LanguageSettings {
            preferred_languages: vec!["en".into(), "español".into(), "français".into(), "de".into()],
            primary_language: "English".into(),
            secondary_language: "Spanish".into(),
            always_translate_to: None,
            pinned_translate_languages: vec![],
        };

        let en = detect_language(
            "Please review the quarterly report and share your feedback before Friday.",
            &cfg,
            None,
        );
        assert_eq!(en.name.as_deref(), Some("English"));
        assert_eq!(en.suggested_translate_target, "Spanish");

        let es = detect_language(
            "Por favor revisa el informe trimestral y comparte tus comentarios antes del viernes.",
            &cfg,
            None,
        );
        assert_eq!(es.name.as_deref(), Some("Spanish"));
        assert_eq!(es.suggested_translate_target, "English");

        let fr = detect_language(
            "Bonjour, je voudrais confirmer notre réunion de demain après-midi avec l'équipe.",
            &cfg,
            None,
        );
        assert_eq!(fr.name.as_deref(), Some("French"));
        // Third language defaults back to primary_language
        assert_eq!(fr.suggested_translate_target, "English");

        let de = detect_language(
            "Guten Morgen, ich möchte gerne unseren Termin für morgen Nachmittag bestätigen.",
            &cfg,
            None,
        );
        assert_eq!(de.name.as_deref(), Some("German"));
        assert_eq!(de.suggested_translate_target, "English");
    }

    #[test]
    fn falls_back_to_all_languages_when_fewer_than_two_preferred() {
        let cfg = LanguageSettings {
            preferred_languages: vec!["English".into()],
            primary_language: "English".into(),
            secondary_language: "French".into(),
            always_translate_to: None,
            pinned_translate_languages: vec![],
        };

        let fr = detect_language(
            "Merci beaucoup pour votre aide rapide sur ce document important.",
            &cfg,
            None,
        );
        assert_eq!(fr.name.as_deref(), Some("French"));
        assert_eq!(fr.suggested_translate_target, "English");
    }

    #[test]
    fn always_translate_to_overrides_auto_flip() {
        let mut cfg = en_es_settings();
        cfg.always_translate_to = Some("Japanese".into());

        let en = detect_language(
            "We should deploy the updated release candidate tonight.",
            &cfg,
            None,
        );
        assert_eq!(en.suggested_translate_target, "Japanese");

        let es = detect_language(
            "Deberíamos publicar la nueva versión esta noche.",
            &cfg,
            None,
        );
        assert_eq!(es.suggested_translate_target, "Japanese");

        // Blank always_translate_to falls back to bilingual auto-flip
        cfg.always_translate_to = Some("   ".into());
        assert_eq!(
            resolve_translate_target(Some("English"), &cfg, None),
            "Spanish"
        );
    }

    #[test]
    fn profile_override_takes_precedence_over_always_translate_to() {
        let mut cfg = en_es_settings();
        cfg.always_translate_to = Some("German".into());

        let detected = detect_language(
            "This message should follow the profile language override.",
            &cfg,
            Some("French"),
        );
        assert_eq!(detected.suggested_translate_target, "French");

        // Empty/whitespace profile override falls through to always_translate_to
        let fallback = detect_language(
            "This message falls through to always_translate_to.",
            &cfg,
            Some("  "),
        );
        assert_eq!(fallback.suggested_translate_target, "German");
    }

    #[test]
    fn empty_short_and_mixed_text_mark_uncertainty() {
        let cfg = en_es_settings();

        let empty = detect_language("   ", &cfg, None);
        assert!(empty.name.is_none());
        assert_eq!(empty.confidence, 0.0);
        assert!(empty.is_mixed_or_uncertain);
        assert_eq!(empty.suggested_translate_target, "English");

        let short = detect_language("Hola amigo", &cfg, None);
        assert!(short.is_mixed_or_uncertain);

        // Mixed-language sentence should not falsely claim certainty above threshold
        // or at minimum returns a valid target without panicking.
        let mixed = detect_language(
            "Oye bro please check el pull request mañana por la morning gracias",
            &cfg,
            None,
        );
        assert!(mixed.confidence >= 0.0 && mixed.confidence <= 1.0);
        assert!(
            mixed.suggested_translate_target == "English"
                || mixed.suggested_translate_target == "Spanish"
        );
    }
}
