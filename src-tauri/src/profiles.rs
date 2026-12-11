use crate::settings::ContextProfile;

/// Match the most specific enabled Profile for the active application & window title.
/// Specificity order:
///   4 = explicit scoped `AppTitleRule` (specific app AND specific title)
///   3 = both `app_ids` AND `window_title_patterns` match
///   2 = `window_title_patterns` match
///   1 = `app_ids` match
///   0 = Default fallback
pub fn match_profile<'a>(
    profiles: &'a [ContextProfile],
    app_id: Option<&str>,
    window_title: Option<&str>,
) -> &'a ContextProfile {
    let app_lower = app_id.map(|s| s.to_ascii_lowercase());
    let title_lower = window_title.map(|s| s.to_ascii_lowercase());

    let mut best: Option<(u8, &'a ContextProfile)> = None;

    for profile in profiles.iter().filter(|p| p.enabled && p.id != "default") {
        let scoped_rule_hit = match (app_lower.as_deref(), title_lower.as_deref()) {
            (Some(app), Some(title)) => profile.app_title_rules.iter().any(|rule| {
                let a = rule.app_id.trim();
                let t = rule.title_contains.trim();
                !a.is_empty()
                    && !t.is_empty()
                    && app.contains(&a.to_ascii_lowercase())
                    && title.contains(&t.to_ascii_lowercase())
            }),
            _ => false,
        };

        let app_hit = app_lower.as_deref().is_some_and(|app| {
            profile
                .app_ids
                .iter()
                .any(|pat| !pat.is_empty() && app.contains(&pat.to_ascii_lowercase()))
        });
        let title_hit = title_lower.as_deref().is_some_and(|title| {
            profile
                .window_title_patterns
                .iter()
                .any(|pat| !pat.is_empty() && title.contains(&pat.to_ascii_lowercase()))
        });

        let score = if scoped_rule_hit {
            4
        } else {
            match (app_hit, title_hit) {
                (true, true) => 3,
                (false, true) => 2,
                (true, false) => 1,
                (false, false) => 0,
            }
        };

        if score > 0 && best.is_none_or(|(best_score, _)| score > best_score) {
            best = Some((score, profile));
        }
    }

    if let Some((_, matched)) = best {
        return matched;
    }

    profiles
        .iter()
        .find(|p| p.id == "default")
        .unwrap_or(&profiles[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::default_profiles;

    fn make_profile(
        id: &str,
        app_ids: &[&str],
        window_titles: &[&str],
        enabled: bool,
    ) -> ContextProfile {
        ContextProfile {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            app_ids: app_ids.iter().map(|s| (*s).into()).collect(),
            window_title_patterns: window_titles.iter().map(|s| (*s).into()).collect(),
            app_title_rules: vec![],
            style_prompt: String::new(),
            default_translate_to: None,
            enabled,
            builtin: false,
        }
    }

    #[test]
    fn browser_window_title_matches_email_profile() {
        let profiles = default_profiles();
        let matched = match_profile(
            &profiles,
            Some("com.google.Chrome"),
            Some("Inbox - Gmail - Google Chrome"),
        );
        assert_eq!(matched.id, "work-email");
    }

    #[test]
    fn slack_app_id_matches_messages_profile() {
        let profiles = default_profiles();
        let matched = match_profile(
            &profiles,
            Some("com.tinyspeck.slackmacgap"),
            Some("Slack | #general"),
        );
        assert_eq!(matched.id, "messages");
    }

    #[test]
    fn scoped_app_title_rule_outranks_generic_matches() {
        use crate::settings::AppTitleRule;
        let mut scoped = make_profile("whatsapp-work", &[], &[], true);
        scoped.app_title_rules = vec![AppTitleRule {
            app_id: "net.whatsapp.WhatsApp".into(),
            title_contains: "Engineering".into(),
        }];
        let profiles = vec![
            make_profile("default", &[], &[], true),
            make_profile("messages", &["net.whatsapp.WhatsApp"], &["WhatsApp"], true),
            scoped,
        ];

        let work_chat = match_profile(
            &profiles,
            Some("net.whatsapp.WhatsApp"),
            Some("Engineering Team - WhatsApp"),
        );
        assert_eq!(work_chat.id, "whatsapp-work");

        let casual_chat = match_profile(
            &profiles,
            Some("net.whatsapp.WhatsApp"),
            Some("Family - WhatsApp"),
        );
        assert_eq!(casual_chat.id, "messages");
    }

    #[test]
    fn enforces_strict_specificity_ordering_app_plus_title_gt_title_gt_app_gt_default() {
        // Deliberately order less-specific profiles first to ensure score wins over slice order.
        let profiles = vec![
            make_profile("default", &[], &[], true),
            make_profile("app-only", &["chrome"], &[], true),
            make_profile("title-only", &[], &["gmail"], true),
            make_profile("app-and-title", &["chrome"], &["gmail"], true),
        ];

        // 1. app_id + window_title (score 3) wins over title-only (2) and app-only (1)
        let both = match_profile(
            &profiles,
            Some("com.google.Chrome"),
            Some("Compose - Gmail"),
        );
        assert_eq!(both.id, "app-and-title");

        // 2. window_title only (score 2) wins over app_id only (score 1)
        let profiles_no_both = vec![
            make_profile("default", &[], &[], true),
            make_profile("app-only", &["chrome"], &[], true),
            make_profile("title-only", &[], &["gmail"], true),
        ];
        let title_wins = match_profile(
            &profiles_no_both,
            Some("com.google.Chrome"),
            Some("Inbox - Gmail"),
        );
        assert_eq!(title_wins.id, "title-only");

        // 3. app_id only (score 1) wins over default (score 0)
        let app_wins = match_profile(
            &profiles_no_both,
            Some("com.google.Chrome"),
            Some("New Tab"),
        );
        assert_eq!(app_wins.id, "app-only");

        // 4. Unmatched falls back to default
        let fallback = match_profile(&profiles_no_both, Some("com.apple.Notes"), Some("Notes"));
        assert_eq!(fallback.id, "default");

        let none_ctx = match_profile(&profiles_no_both, None, None);
        assert_eq!(none_ctx.id, "default");
    }

    #[test]
    fn skips_disabled_profiles_even_with_higher_specificity() {
        let profiles = vec![
            make_profile("default", &[], &[], true),
            make_profile("app-only", &["chrome"], &[], true),
            make_profile("disabled-exact", &["chrome"], &["github"], false),
        ];

        let matched = match_profile(
            &profiles,
            Some("com.google.Chrome"),
            Some("Pull Requests - GitHub"),
        );
        assert_eq!(matched.id, "app-only");

        // If all matching profiles are disabled, falls back to default
        let all_disabled = vec![
            make_profile("default", &[], &[], true),
            make_profile("disabled-app", &["chrome"], &[], false),
            make_profile("disabled-title", &[], &["github"], false),
        ];
        let fallback = match_profile(
            &all_disabled,
            Some("com.google.Chrome"),
            Some("GitHub"),
        );
        assert_eq!(fallback.id, "default");
    }

    #[test]
    fn matching_is_case_insensitive_and_ignores_empty_patterns() {
        let profiles = vec![
            make_profile("default", &[], &[], true),
            make_profile("empty-patterns", &[""], &[""], true),
            make_profile("dev", &["VSCode"], &["Pull Request"], true),
        ];

        // Empty patterns must never match
        let no_match = match_profile(&profiles, Some("com.apple.TextEdit"), Some("Untitled"));
        assert_eq!(no_match.id, "default");

        // Mixed case matches cleanly
        let case_match = match_profile(
            &profiles,
            Some("com.microsoft.vscode"),
            Some("reviewing pull request #42"),
        );
        assert_eq!(case_match.id, "dev");
    }
}
