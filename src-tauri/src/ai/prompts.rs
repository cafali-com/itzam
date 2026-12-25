use crate::ai::{RefineRequest, RewriteRequest};
use crate::settings::ActionKind;

/// Build surgical system + user prompts designed for 0.8B–4B local models.
/// Output contract: return ONLY the final rewritten text, with zero markdown fences or commentary.
pub fn build_rewrite_prompts(req: &RewriteRequest) -> (String, String) {
    let mut system = String::from(
        "You are Itzam, a fast, precise writing assistant. \
         Output ONLY the revised text with no explanations, no quotes, no preamble, and no added markdown. \
         Keep existing `backticks`, **bold**, and list markers.\n",
    );

    if !req.profile.style_prompt.trim().is_empty() {
        system.push_str(&format!(
            "Context profile ({}): {}\n",
            req.profile.name,
            req.profile.style_prompt.trim()
        ));
    }

    match req.action.kind {
        ActionKind::Translate => {
            let target = req
                .target_language
                .as_deref()
                .unwrap_or(&req.detected_language.suggested_translate_target);
            system.push_str(&format!(
                "Task: Translate the user's text naturally into {target}. Preserve tone, meaning, and formatting."
            ));
        }
        _ => {
            // Anti-drift language safeguard for non-translation tasks
            if req.detected_language.is_mixed_or_uncertain {
                system.push_str(
                    "Language rule: Preserve the exact language(s) of the input, including any borrowed technical or mixed-language terms. Do NOT translate.\n",
                );
            } else if let Some(lang) = &req.detected_language.name {
                system.push_str(&format!(
                    "Language rule: The input is in {lang}. You MUST respond strictly in {lang}. Never switch languages.\n"
                ));
            }

            if let Some(custom) = req
                .custom_instruction
                .as_deref()
                .filter(|s| !s.trim().is_empty())
            {
                system.push_str(&format!("Task: {}", custom.trim()));
            } else {
                system.push_str(&format!("Task: {}", req.action.prompt.trim()));
            }
        }
    }

    let user = req.original_text.clone();
    (system, user)
}

/// Build prompt for the iterative `Describe changes` refinement loop.
pub fn build_refine_prompts(req: &RefineRequest) -> (String, String) {
    let mut system = String::from(
        "You are Itzam, a fast, precise writing assistant. \
         Apply the user's requested refinement to the current draft. \
         Output ONLY the updated text with no explanations, quotes, or preamble.\n",
    );

    if !req.profile.style_prompt.trim().is_empty() {
        system.push_str(&format!(
            "Context profile ({}): {}\n",
            req.profile.name,
            req.profile.style_prompt.trim()
        ));
    }

    if !req.detected_language.is_mixed_or_uncertain {
        if let Some(lang) = &req.detected_language.name {
            system.push_str(&format!(
                "Unless the user explicitly asks to translate, keep the response strictly in {lang}.\n"
            ));
        }
    }

    let user = format!(
        "Original text:\n{}\n\nCurrent draft:\n{}\n\nRequested changes:\n{}",
        req.original_text, req.current_suggestion, req.change_instruction
    );

    (system, user)
}
