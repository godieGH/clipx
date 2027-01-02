//! The one place core-enforced settings live: `settings.json` next to the
//! identity and trust files.
//!
//! It is a store, not a task. Components hold a clone and call [`SettingsStore::get`]
//! at the moment they enforce something, so a change applies to the next
//! operation. A component that must react to a change awaits
//! [`SettingsStore::subscribe`].
//!
//! UIs read the settings as JSON and change them with a JSON patch, so a new
//! setting needs no protocol or FFI change. To add one:
//! 1. add the field to [`Settings`] and its default,
//! 2. add its range to [`Settings::validate`],
//! 3. read it where it is enforced.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio::sync::watch;

const MIB: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Send copied content by itself. Explicit sends always work.
    pub auto_share: bool,
    /// Send every image as a file offer instead of inline.
    pub images_as_files: bool,
    /// Larger images become file offers. Cannot exceed the protocol cap.
    pub inline_image_limit_mib: u32,
    /// Clipboard history entries kept.
    pub history_limit: u32,
    /// Send copied `http(s)://` text as a link.
    pub detect_links: bool,
    /// How long a file this device offers stays downloadable.
    pub file_offer_ttl_hours: u32,
    /// Downloads running at once on this device; the rest wait.
    pub max_concurrent_downloads: u32,
    /// 1 MiB chunks in flight per upload. 1 means send and wait.
    pub upload_window: u32,
    /// Preferred listening port. Applies when the core next starts.
    pub port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_share: true,
            images_as_files: false,
            inline_image_limit_mib: 10,
            history_limit: 200,
            detect_links: false,
            file_offer_ttl_hours: 24,
            max_concurrent_downloads: 5,
            upload_window: 8,
            port: 8080,
        }
    }
}

pub const MAX_FILE_OFFER_TTL_HOURS: u32 = 168;

impl Settings {
    pub fn inline_image_limit_bytes(&self) -> usize {
        (self.inline_image_limit_mib as usize * MIB)
            .min(crate::device::config::INLINE_IMAGE_CAP_BYTES)
    }

    pub fn file_offer_ttl_ms(&self) -> u64 {
        u64::from(self.file_offer_ttl_hours) * 60 * 60 * 1000
    }

    fn validate(&self) -> Result<(), String> {
        let max_inline = (crate::device::config::INLINE_IMAGE_CAP_BYTES / MIB) as u32;
        let ranges = [
            (
                "inline_image_limit_mib",
                self.inline_image_limit_mib,
                1,
                max_inline,
            ),
            ("history_limit", self.history_limit, 10, 2000),
            (
                "file_offer_ttl_hours",
                self.file_offer_ttl_hours,
                1,
                MAX_FILE_OFFER_TTL_HOURS,
            ),
            (
                "max_concurrent_downloads",
                self.max_concurrent_downloads,
                1,
                20,
            ),
            ("upload_window", self.upload_window, 1, 64),
            ("port", u32::from(self.port), 1024, 65535),
        ];
        for (name, value, min, max) in ranges {
            if value < min || value > max {
                return Err(format!("{name} must be between {min} and {max}"));
            }
        }
        Ok(())
    }

    /// Returns a copy with `patch` applied, or why it was refused.
    fn patched(&self, patch: &Map<String, Value>) -> Result<Self, String> {
        let Ok(Value::Object(mut merged)) = serde_json::to_value(self) else {
            return Err("could not read the current settings".into());
        };
        for (key, value) in patch {
            if !merged.contains_key(key) {
                return Err(format!("unknown setting: {key}"));
            }
            merged.insert(key.clone(), value.clone());
        }
        let next: Self = serde_json::from_value(Value::Object(merged))
            .map_err(|e| format!("invalid setting value: {e}"))?;
        next.validate()?;
        Ok(next)
    }
}

struct Inner {
    /// `None` keeps the settings in memory only (tests).
    path: Option<PathBuf>,
    tx: watch::Sender<Settings>,
    /// The port in use since start, to tell when a restart is needed.
    boot_port: u16,
    write: Mutex<()>,
}

#[derive(Clone)]
pub struct SettingsStore(Arc<Inner>);

impl SettingsStore {
    fn with(path: Option<PathBuf>, settings: Settings) -> Self {
        Self(Arc::new(Inner {
            path,
            boot_port: settings.port,
            tx: watch::channel(settings).0,
            write: Mutex::new(()),
        }))
    }

    pub fn in_memory() -> Self {
        Self::with(None, Settings::default())
    }

    /// A missing file means the defaults. A bad value only loses that one setting.
    pub fn load(path: PathBuf) -> Self {
        let settings = read(&path);
        Self::with(Some(path), settings)
    }

    pub fn get(&self) -> Settings {
        self.0.tx.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Settings> {
        self.0.tx.subscribe()
    }

    /// Applies a JSON object of changes, all or nothing, and saves it.
    pub fn update(&self, patch_json: &str) -> Result<Settings, String> {
        let patch: Map<String, Value> =
            serde_json::from_str(patch_json).map_err(|e| format!("invalid patch: {e}"))?;
        let _guard = self.0.write.lock().unwrap_or_else(|e| e.into_inner());
        let previous = self.get();
        let next = previous.patched(&patch).inspect_err(|error| {
            tracing::warn!(%error, "settings change rejected");
        })?;
        if let Some(path) = &self.0.path {
            save(path, &next).map_err(|e| format!("could not save settings: {e}"))?;
        }
        if let (Ok(old), Ok(new)) = (serde_json::to_value(&previous), serde_json::to_value(&next)) {
            for key in patch.keys() {
                tracing::info!(setting = %key, from = %old[key], to = %new[key], "setting changed");
            }
        }
        self.0.tx.send_replace(next.clone());
        Ok(next)
    }

    /// True when a change will only apply after the core restarts.
    pub fn restart_required(&self) -> bool {
        self.get().port != self.0.boot_port
    }
}

fn read(path: &Path) -> Settings {
    let Ok(bytes) = fs::read(path) else {
        return Settings::default();
    };
    let Ok(saved) = serde_json::from_slice::<Map<String, Value>>(&bytes) else {
        tracing::warn!("settings file is invalid; using defaults");
        return Settings::default();
    };
    saved
        .into_iter()
        .fold(Settings::default(), |settings, entry| {
            let patch = Map::from_iter([entry]);
            settings.patched(&patch).unwrap_or_else(|error| {
                tracing::warn!(%error, "ignoring a saved setting");
                settings
            })
        })
}

fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(settings)?)?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_persist_and_bad_patches_change_nothing() {
        let dir = std::env::temp_dir().join(format!("clipx-settings-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let store = SettingsStore::load(path.clone());

        store.update(r#"{"history_limit":50,"port":9000}"#).unwrap();
        assert!(store.restart_required());
        assert!(
            store
                .update(r#"{"auto_share":false,"history_limit":1}"#)
                .is_err()
        );
        assert!(store.update(r#"{"nope":1}"#).is_err());
        assert!(store.get().auto_share);

        let again = SettingsStore::load(path);
        assert_eq!(again.get().history_limit, 50);
        assert!(!again.restart_required());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn one_bad_saved_value_does_not_lose_the_others() {
        let path = std::env::temp_dir().join(format!("clipx-{}.json", uuid::Uuid::new_v4()));
        fs::write(
            &path,
            r#"{"history_limit":0,"detect_links":true,"old_key":1}"#,
        )
        .unwrap();
        let settings = SettingsStore::load(path.clone()).get();
        assert_eq!(settings.history_limit, 200);
        assert!(settings.detect_links);
        let _ = fs::remove_file(path);
    }
}
