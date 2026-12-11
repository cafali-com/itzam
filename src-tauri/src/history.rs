use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_HISTORY_ENTRIES: usize = 500;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryRetention {
    Off,
    Days1,
    Days5,
    Days30,
    Forever,
}

impl Default for HistoryRetention {
    fn default() -> Self {
        Self::Days30
    }
}

impl HistoryRetention {
    pub fn max_age(self) -> Option<Duration> {
        match self {
            Self::Off => Some(Duration::zero()),
            Self::Days1 => Some(Duration::days(1)),
            Self::Days5 => Some(Duration::days(5)),
            Self::Days30 => Some(Duration::days(30)),
            Self::Forever => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub app_id: Option<String>,
    pub app_name: Option<String>,
    pub action_label: String,
    pub profile_name: String,
    pub original_text: String,
    pub revised_text: String,
    pub is_translation: bool,
    pub word_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryStoreData {
    pub total_rewrites: u64,
    pub total_words: u64,
    pub entries: Vec<HistoryEntry>,
}

pub fn history_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join("history.json")
}

pub fn prune_entries(entries: &mut Vec<HistoryEntry>, retention: HistoryRetention, now: DateTime<Utc>) {
    match retention {
        HistoryRetention::Off => {
            entries.clear();
        }
        HistoryRetention::Forever => {
            if entries.len() > MAX_HISTORY_ENTRIES {
                entries.truncate(MAX_HISTORY_ENTRIES);
            }
        }
        other => {
            if let Some(age) = other.max_age() {
                let cutoff = now - age;
                entries.retain(|e| e.created_at >= cutoff);
            }
            if entries.len() > MAX_HISTORY_ENTRIES {
                entries.truncate(MAX_HISTORY_ENTRIES);
            }
        }
    }
}

pub fn load_history(data_dir: &Path, retention: HistoryRetention) -> HistoryStoreData {
    let path = history_file_path(data_dir);
    let mut data = match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<HistoryStoreData>(&raw).unwrap_or_default(),
        Err(_) => HistoryStoreData::default(),
    };

    let before = data.entries.len();
    prune_entries(&mut data.entries, retention, Utc::now());
    if data.entries.len() != before {
        let _ = save_history(data_dir, &data);
    }
    data
}

pub fn save_history(data_dir: &Path, data: &HistoryStoreData) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|e| format!("create data dir failed: {e}"))?;
    let path = history_file_path(data_dir);
    let tmp = data_dir.join("history.json.tmp");
    let json =
        serde_json::to_string_pretty(data).map_err(|e| format!("serialize history failed: {e}"))?;
    fs::write(&tmp, json).map_err(|e| format!("write temp history failed: {e}"))?;
    fs::rename(&tmp, &path).map_err(|e| format!("commit history failed: {e}"))?;
    Ok(())
}

pub fn append_entry(
    data_dir: &Path,
    retention: HistoryRetention,
    app_id: Option<String>,
    app_name: Option<String>,
    action_label: String,
    profile_name: String,
    original_text: String,
    revised_text: String,
    is_translation: bool,
) -> Result<HistoryStoreData, String> {
    let mut data = load_history(data_dir, retention);
    let word_count = revised_text.split_whitespace().count();
    data.total_rewrites += 1;
    data.total_words += word_count as u64;

    if retention != HistoryRetention::Off {
        data.entries.insert(
            0,
            HistoryEntry {
                id: Uuid::new_v4().to_string(),
                created_at: Utc::now(),
                app_id,
                app_name,
                action_label,
                profile_name,
                original_text,
                revised_text,
                is_translation,
                word_count,
            },
        );
        prune_entries(&mut data.entries, retention, Utc::now());
    }

    save_history(data_dir, &data)?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(days_ago: i64) -> HistoryEntry {
        HistoryEntry {
            id: Uuid::new_v4().to_string(),
            created_at: Utc::now() - Duration::days(days_ago),
            app_id: Some("com.google.Chrome".into()),
            app_name: Some("Google Chrome".into()),
            action_label: "Proofread".into(),
            profile_name: "Default".into(),
            original_text: "hello wrld".into(),
            revised_text: "Hello world.".into(),
            is_translation: false,
            word_count: 2,
        }
    }

    #[test]
    fn retention_prunes_expired_entries_and_respects_forever_and_off() {
        let now = Utc::now();

        let mut list = vec![sample_entry(1), sample_entry(6), sample_entry(35)];
        prune_entries(&mut list, HistoryRetention::Days5, now);
        assert_eq!(list.len(), 1);

        let mut list30 = vec![sample_entry(1), sample_entry(6), sample_entry(35)];
        prune_entries(&mut list30, HistoryRetention::Days30, now);
        assert_eq!(list30.len(), 2);

        let mut list_forever = vec![sample_entry(1), sample_entry(400)];
        prune_entries(&mut list_forever, HistoryRetention::Forever, now);
        assert_eq!(list_forever.len(), 2);

        let mut list_off = vec![sample_entry(0)];
        prune_entries(&mut list_off, HistoryRetention::Off, now);
        assert!(list_off.is_empty());
    }
}
