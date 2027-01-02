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
    let Some(path) = path() else {
        tracing::warn!("no folder for app settings; using defaults");
        return AppSettings::default();
    };
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(%error, "app settings file is invalid; using defaults");
            AppSettings::default()
        }),
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                tracing::warn!(%error, "could not read app settings; using defaults");
            }
            AppSettings::default()
        }
    }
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
    fs::write(path, bytes).map_err(|e| {
        tracing::error!(error = %e, "could not save app settings");
        e.to_string()
    })?;
    tracing::info!(
        start_minimized = settings.start_minimized,
        close_to_tray = settings.close_to_tray,
        start_core = settings.start_core,
        use_notification_center = settings.use_notification_center,
        "app settings saved"
    );
    Ok(settings)
}
