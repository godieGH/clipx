use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, fs, path::PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClipKind {
    Text,
    RichText,
    Image,
    File,
    Link,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClipItem {
    pub id: String,
    pub content: String,
    pub source_device: String,
    #[serde(default)]
    pub source_device_id: String,
    pub received_at_ms: u64,
    #[serde(default = "default_kind")]
    pub kind: ClipKind,
    #[serde(default)]
    pub html: Option<String>,
    #[serde(default)]
    pub file_id: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub file_size: u64,
    #[serde(default)]
    pub file_expires_at_ms: u64,
    #[serde(default)]
    pub file_downloaded: bool,
    #[serde(default)]
    pub local_file_path: Option<String>,
    #[serde(default)]
    pub image_path: Option<String>,
}

fn default_kind() -> ClipKind {
    ClipKind::Text
}

/// Copies a history file this build could not fully read to `<file>.bak`.
///
/// The next save rewrites the file and would drop whatever was skipped, so the
/// original is kept first. An existing backup is never overwritten (delete it to
/// allow a new one).
fn back_up_unreadable_history(path: &std::path::Path) {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    let backup = PathBuf::from(name);
    if backup.exists() {
        return;
    }
    match fs::copy(path, &backup) {
        Ok(_) => tracing::warn!(
            backup = %backup.display(),
            "saved a copy of the clipboard history that could not be fully read"
        ),
        Err(error) => tracing::warn!(%error, "could not back up the unreadable clipboard history"),
    }
}

pub struct ClipboardStore {
    path: PathBuf,
    pub history: VecDeque<ClipItem>,
    max_capacity: usize,
}

impl ClipboardStore {
    pub fn load(path: PathBuf, max_capacity: usize) -> Self {
        let history: VecDeque<ClipItem> = match fs::read_to_string(&path) {
            // Parse entry by entry so one entry this build does not understand
            // (a kind added by a newer build) does not discard the whole history.
            Ok(data) => match serde_json::from_str::<Vec<serde_json::Value>>(&data) {
                Ok(values) => {
                    let total = values.len();
                    let history: VecDeque<ClipItem> = values
                        .into_iter()
                        .filter_map(|value| serde_json::from_value::<ClipItem>(value).ok())
                        .collect();
                    if history.len() != total {
                        tracing::warn!(
                            skipped = total - history.len(),
                            "clipboard history entries could not be read and were skipped"
                        );
                        back_up_unreadable_history(&path);
                    }
                    tracing::debug!(entries = history.len(), "clipboard history loaded");
                    history
                }
                Err(error) => {
                    tracing::warn!(%error, "clipboard history is invalid; starting empty");
                    back_up_unreadable_history(&path);
                    VecDeque::new()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                tracing::trace!("clipboard history does not exist yet");
                VecDeque::new()
            }
            Err(error) => {
                tracing::warn!(%error, "could not read clipboard history; starting empty");
                VecDeque::new()
            }
        };
        Self {
            path,
            history,
            max_capacity,
        }
    }

    /// Changes how many entries are kept. True if old ones were dropped.
    pub fn set_capacity(&mut self, max_capacity: usize) -> bool {
        self.max_capacity = max_capacity;
        if self.history.len() <= max_capacity {
            return false;
        }
        self.history.truncate(max_capacity);
        self.persist();
        true
    }

    pub fn add(&mut self, item: ClipItem) -> bool {
        if self
            .history
            .front()
            .is_some_and(|top| same_clip(top, &item))
        {
            tracing::trace!(entry_id = %item.id, "duplicate clipboard history head ignored");
            return false;
        }
        let entry_id = item.id.clone();
        let kind = item.kind.clone();
        self.history.push_front(item);
        while self.history.len() > self.max_capacity {
            self.history.pop_back();
        }
        self.persist();
        tracing::trace!(%entry_id, ?kind, entries = self.history.len(), "clipboard history entry added");
        true
    }

    pub fn update(&mut self, item: ClipItem) -> bool {
        let Some(pos) = self.history.iter().position(|v| v.id == item.id) else {
            return false;
        };
        let id = item.id.clone();
        self.history[pos] = item;
        self.persist();
        tracing::trace!(%id, "clipboard history entry updated");
        true
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.history.len();
        self.history.retain(|i| i.id != id);
        let removed = self.history.len() != before;
        if removed {
            self.persist();
            tracing::trace!(%id, "clipboard history entry removed");
        }
        removed
    }

    pub fn clear(&mut self) {
        let entries = self.history.len();
        self.history.clear();
        self.persist();
        tracing::debug!(entries, "clipboard history cleared");
    }

    pub(super) fn persist(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.history) {
            if let Err(e) = fs::write(&self.path, json) {
                tracing::error!(error = %e, "failed to persist clipboard history");
            } else {
                tracing::trace!(entries = self.history.len(), "clipboard history persisted");
            }
        } else {
            tracing::error!("failed to serialize clipboard history");
        }
    }
}

fn same_clip(a: &ClipItem, b: &ClipItem) -> bool {
    a.kind == b.kind && a.content == b.content && a.html == b.html && a.file_id == b.file_id
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_history_path() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("clipx-store-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("history.json")
    }

    fn backup_of(path: &std::path::Path) -> PathBuf {
        PathBuf::from(format!("{}.bak", path.display()))
    }

    #[test]
    fn an_unreadable_entry_is_skipped_and_the_original_file_is_kept_as_a_backup() {
        let path = temp_history_path();
        let data = r#"[{"id":"a","content":"hello","source_device":"pc","received_at_ms":1},{"id":"b","content":"x","source_device":"pc","received_at_ms":2,"kind":"from_a_newer_build"}]"#;
        fs::write(&path, data).unwrap();

        let store = ClipboardStore::load(path.clone(), 50);

        assert_eq!(store.history.len(), 1);
        assert_eq!(fs::read_to_string(backup_of(&path)).unwrap(), data);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_invalid_history_file_is_backed_up_before_starting_empty() {
        let path = temp_history_path();
        fs::write(&path, "not json").unwrap();

        let store = ClipboardStore::load(path.clone(), 50);

        assert!(store.history.is_empty());
        assert_eq!(fs::read_to_string(backup_of(&path)).unwrap(), "not json");
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_fully_readable_history_makes_no_backup_and_an_old_backup_is_not_overwritten() {
        let path = temp_history_path();
        fs::write(
            &path,
            r#"[{"id":"a","content":"hello","source_device":"pc","received_at_ms":1}]"#,
        )
        .unwrap();
        let store = ClipboardStore::load(path.clone(), 50);
        assert_eq!(store.history.len(), 1);
        assert!(!backup_of(&path).exists());

        fs::write(backup_of(&path), "first backup").unwrap();
        fs::write(&path, "not json").unwrap();
        let _ = ClipboardStore::load(path.clone(), 50);
        assert_eq!(
            fs::read_to_string(backup_of(&path)).unwrap(),
            "first backup"
        );
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
