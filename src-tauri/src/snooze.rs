use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SnoozeState {
    pub global_until: Option<DateTime<Utc>>,
    pub app_until: HashMap<String, DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnoozeStatus {
    pub global_snoozed: bool,
    pub global_until: Option<DateTime<Utc>>,
    pub snoozed_apps: HashMap<String, DateTime<Utc>>,
}

impl SnoozeState {
    pub fn snooze_global(&mut self, minutes: i64) {
        self.global_until = Some(Utc::now() + Duration::minutes(minutes));
        log::info!("Global snooze enabled for {minutes} minutes");
    }

    pub fn snooze_app(&mut self, app_id: String, minutes: i64) {
        let key = app_id.to_ascii_lowercase();
        self.app_until
            .insert(key, Utc::now() + Duration::minutes(minutes));
        log::info!("Per-app snooze enabled for {minutes} minutes");
    }

    pub fn clear_all(&mut self) {
        self.global_until = None;
        self.app_until.clear();
        log::info!("All snoozes cleared");
    }

    pub fn prune_expired(&mut self) {
        let now = Utc::now();
        if self.global_until.is_some_and(|t| t <= now) {
            self.global_until = None;
        }
        self.app_until.retain(|_, until| *until > now);
    }

    pub fn is_suppressed(&mut self, app_id: Option<&str>) -> bool {
        self.prune_expired();
        let now = Utc::now();
        if self.global_until.is_some_and(|t| t > now) {
            return true;
        }
        if let Some(id) = app_id {
            let key = id.to_ascii_lowercase();
            if self.app_until.get(&key).is_some_and(|t| *t > now) {
                return true;
            }
        }
        false
    }

    pub fn status(&mut self) -> SnoozeStatus {
        self.prune_expired();
        SnoozeStatus {
            global_snoozed: self.global_until.is_some(),
            global_until: self.global_until,
            snoozed_apps: self.app_until.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_is_not_suppressed_and_has_empty_status() {
        let mut state = SnoozeState::default();
        assert!(!state.is_suppressed(None));
        assert!(!state.is_suppressed(Some("com.tinyspeck.slackmacgap")));

        let status = state.status();
        assert!(!status.global_snoozed);
        assert!(status.global_until.is_none());
        assert!(status.snoozed_apps.is_empty());
    }

    #[test]
    fn global_snooze_suppresses_all_apps_and_none() {
        let mut state = SnoozeState::default();
        state.snooze_global(60);

        assert!(state.is_suppressed(None));
        assert!(state.is_suppressed(Some("com.google.Chrome")));
        assert!(state.is_suppressed(Some("com.apple.mail")));

        let status = state.status();
        assert!(status.global_snoozed);
        assert!(status.global_until.is_some());
        assert!(status.snoozed_apps.is_empty());
    }

    #[test]
    fn per_app_snooze_is_case_insensitive_and_isolated() {
        let mut state = SnoozeState::default();
        state.snooze_app("com.tinyspeck.SlackMacGap".into(), 60);

        assert!(state.is_suppressed(Some("com.tinyspeck.slackmacgap")));
        assert!(state.is_suppressed(Some("COM.TINYSPECK.SLACKMACGAP")));
        assert!(state.is_suppressed(Some("com.tinyspeck.SlackMacGap")));
        assert!(!state.is_suppressed(Some("com.google.Chrome")));
        assert!(!state.is_suppressed(None));

        let status = state.status();
        assert!(!status.global_snoozed);
        assert!(status.global_until.is_none());
        assert_eq!(status.snoozed_apps.len(), 1);
        assert!(status
            .snoozed_apps
            .contains_key("com.tinyspeck.slackmacgap"));
    }

    #[test]
    fn clear_all_removes_global_and_per_app_snoozes() {
        let mut state = SnoozeState::default();
        state.snooze_global(30);
        state.snooze_app("slack".into(), 60);
        state.snooze_app("discord".into(), 45);

        state.clear_all();

        assert!(!state.is_suppressed(None));
        assert!(!state.is_suppressed(Some("slack")));
        assert!(!state.is_suppressed(Some("discord")));

        let status = state.status();
        assert!(!status.global_snoozed);
        assert!(status.global_until.is_none());
        assert!(status.snoozed_apps.is_empty());
    }

    #[test]
    fn expired_snoozes_are_pruned_automatically() {
        let mut state = SnoozeState::default();
        let past = Utc::now() - Duration::minutes(5);
        state.global_until = Some(past);
        state.app_until.insert("expired.app".into(), past);
        state.snooze_app("active.app".into(), 30);

        assert!(!state.is_suppressed(None));
        assert!(!state.is_suppressed(Some("expired.app")));
        assert!(state.is_suppressed(Some("active.app")));

        let status = state.status();
        assert!(!status.global_snoozed);
        assert!(status.global_until.is_none());
        assert_eq!(status.snoozed_apps.len(), 1);
        assert!(status.snoozed_apps.contains_key("active.app"));
        assert!(!status.snoozed_apps.contains_key("expired.app"));
    }
}
