//! Settings the app needs before any window exists, so they can't live in the
//! UI's localStorage.

use std::{fs, path::PathBuf};

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub start_minimized: bool,
    pub close_to_tray: bool,
    pub start_core: bool,
    pub use_notification_center: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            start_minimized: false,
            close_to_tray: true,
            start_core: true,
            use_notification_center: true,
        }
    }
}

fn path() -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "godiegh", "clipx")
        .map(|dirs| dirs.data_local_dir().join("app-settings.json"))
}

/// A missing or unreadable file means the defaults.
pub fn load() -> AppSettings {
    path()
        .and_then(|p| fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn get_app_settings() -> AppSettings {
    load()
}

#[tauri::command]
pub fn set_app_settings(settings: AppSettings) -> Result<AppSettings, String> {
    let path = path().ok_or("no folder to save settings in")?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    fs::write(path, bytes).map_err(|e| e.to_string())?;
    Ok(settings)
}
