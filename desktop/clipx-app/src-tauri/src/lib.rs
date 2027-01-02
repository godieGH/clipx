mod app_log;
mod app_settings;
mod core_supervisor;
mod firewall;
mod nc_store;
mod notification_center;

#[cfg(windows)]
mod error_dialog;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use clipx_lib::{clipx, ipc, message::types, message::IpcCmdBridge};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    async_runtime::Mutex,
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{self, MouseButton, MouseButtonState},
    Emitter, Manager, State,
};
#[cfg(windows)]
use webview2_com::{
    take_pwstr, ContextMenuRequestedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_11, COREWEBVIEW2_PERMISSION_KIND_CAMERA, COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    },
    PermissionRequestedEventHandler,
};
#[cfg(windows)]
use windows::core::Interface;

#[cfg(desktop)]
use tauri_plugin_autostart::ManagerExt;

pub struct AppState {
    ipc: Mutex<ipc::non_blocking::Client>,
    supervisor: Arc<core_supervisor::CoreSupervisor>,
}

static EXIT_SHUTDOWN_STARTED: AtomicBool = AtomicBool::new(false);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticSnapshot {
    app_version: String,
    core_status: String,
    log_directory: String,
    latest_log_file: Option<String>,
    recent_logs: Vec<String>,
}

fn logs_directory() -> PathBuf {
    directories::ProjectDirs::from("com", "godiegh", "clipx")
        .map(|dirs| dirs.data_local_dir().join("logs"))
        .unwrap_or_else(|| std::env::temp_dir().join("clipx-logs"))
}

fn newest_log_file(directory: &Path) -> Option<PathBuf> {
    fs::read_dir(directory)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("clipx-core"))
                && path.extension().and_then(|ext| ext.to_str()) == Some("log")
        })
        .max_by_key(|path| {
            fs::metadata(path)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH)
        })
}

fn read_recent_log_lines(path: &Path) -> Result<Vec<String>, String> {
    const MAX_BYTES: u64 = 256 * 1024;
    const MAX_LINES: usize = 200;
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let length = file.metadata().map_err(|e| e.to_string())?.len();
    let truncated = length > MAX_BYTES;
    if truncated {
        file.seek(SeekFrom::Start(length - MAX_BYTES))
            .map_err(|e| e.to_string())?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let mut content = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        if let Some(newline) = content.find('\n') {
            content.drain(..=newline);
        }
    }
    let lines: Vec<String> = content.lines().map(str::to_owned).collect();
    let skip = lines.len().saturating_sub(MAX_LINES);
    Ok(lines.into_iter().skip(skip).collect())
}

fn reveal_logs_folder() -> Result<String, String> {
    let path = logs_directory();
    fs::create_dir_all(&path)
        .map_err(|e| format!("Could not create logs folder {}: {e}", path.display()))?;
    #[cfg(windows)]
    Command::new("explorer.exe")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Could not open logs folder: {e}"))?;
    #[cfg(target_os = "macos")]
    Command::new("open")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Could not open logs folder: {e}"))?;
    #[cfg(all(unix, not(target_os = "macos")))]
    Command::new("xdg-open")
        .arg(&path)
        .spawn()
        .map_err(|e| format!("Could not open logs folder: {e}"))?;
    Ok(path.to_string_lossy().into_owned())
}

fn mime_from_name(name: &str) -> String {
    match std::path::Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" => "text/plain",
        "html" | "htm" => "text/html",
        _ => "application/octet-stream",
    }
    .to_string()
}

/// Grants the camera to the main window up front, the same way
/// `enable_clipboard_access` does for the clipboard, so the QR scanner never
/// shows a permission prompt. Only the camera is answered here: every other
/// permission (microphone, location, ...) keeps WebView2's normal behaviour.
#[cfg(windows)]
fn allow_windows_camera(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|webview| unsafe {
        let core = match webview.controller().CoreWebView2() {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!("Clipx: unable to access WebView2: {error}");
                return;
            }
        };
        let handler = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let mut kind = Default::default();
            args.PermissionKind(&mut kind)?;
            if kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
                args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(error) = core.add_PermissionRequested(&handler, &mut token) {
            tracing::warn!("Clipx: unable to install WebView2 camera permission: {error}");
        }
    })
}

#[cfg(windows)]
fn configure_windows_context_menu(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.with_webview(|webview| unsafe {
        let core = match webview.controller().CoreWebView2() {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!("Clipx: unable to access WebView2: {error}");
                return;
            }
        };
        let core11: ICoreWebView2_11 = match core.cast() {
            Ok(value) => value,
            Err(error) => {
                tracing::warn!("Clipx: WebView2 context-menu API unavailable: {error}");
                return;
            }
        };
        let handler = ContextMenuRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            let items = args.MenuItems()?;
            let mut count = 0u32;
            items.Count(&mut count)?;
            let mut remove = Vec::new();
            for i in 0..count {
                let item = items.GetValueAtIndex(i)?;
                let mut name = windows::core::PWSTR::null();
                item.Name(&mut name)?;
                // Only "Refresh" stays; everything else (and the separators) goes.
                if take_pwstr(name).as_str() != "reload" {
                    remove.push(i);
                }
            }
            for i in remove.into_iter().rev() {
                items.RemoveValueAtIndex(i)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(error) = core11.add_ContextMenuRequested(&handler, &mut token) {
            tracing::warn!("Clipx: unable to install WebView2 context-menu filter: {error}");
        }
    })
}

/// The tray's "Start with system" item, kept in step with the settings window.
struct TrayAutostart(CheckMenuItem<tauri::Wry>);

#[tauri::command]
fn get_autostart(app: tauri::AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_autostart(app: tauri::AppHandle, enabled: bool) -> Result<bool, String> {
    let al = app.autolaunch();
    let res = if enabled { al.enable() } else { al.disable() };
    res.map_err(|e| e.to_string())?;
    let now = al.is_enabled().map_err(|e| e.to_string())?;
    if let Some(item) = app.try_state::<TrayAutostart>() {
        let _ = item.0.set_checked(now);
    }
    Ok(now)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    app_log::init();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, "app panicked");
        default_hook(info);
    }));
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        "clipx app starting"
    );
    let supervisor = Arc::new(core_supervisor::CoreSupervisor::new());
    let mut client = ipc::non_blocking::Client::new("clipx");
    // Show the core's prompts (pairing, code confirmation, incoming files) in the
    // notification center window instead of the OS notification system. The
    // client re-attaches by itself on every reconnect.
    if app_settings::load().use_notification_center {
        client.enable_notification_center();
    }
    let events_rx = client.take_events();
    let ipc = Mutex::new(client);

    let started = tauri::async_runtime::block_on(async {
        if app_settings::load().start_core {
            supervisor.ensure_running(&ipc).await
        } else {
            supervisor.attach(&ipc).await;
            Ok(())
        }
    });
    if let Err(e) = started {
        #[cfg(windows)]
        error_dialog::show_core_error(&e);
        #[cfg(not(windows))]
        tracing::warn!("Failed to start core: {e}");
        return;
    }

    // A core left over from an older install can still be running; say so,
    // without holding up startup.
    if let Ok(identity) =
        tauri::async_runtime::block_on(async { ipc.lock().await.get_this_device_identity().await })
    {
        if let Some(message) = clipx_lib::message::core_version_mismatch(&identity.core_version) {
            #[cfg(windows)]
            std::thread::spawn(move || error_dialog::show_core_version_mismatch(&message));
            #[cfg(not(windows))]
            tracing::warn!("{message}");
        }
    }

    let state = AppState {
        ipc,
        supervisor: supervisor.clone(),
    };

    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        builder = builder
            // must be the FIRST plugin
            .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }))
            .plugin(tauri_plugin_autostart::init(
                tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                Some(vec!["--autostart"]),
            ));
    }

    builder
        .manage(state)
        .setup(|app| {
            let main_config = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == "main")
                .expect("main window configuration missing");

            tauri::WebviewWindowBuilder::from_config(app.handle(), main_config)?
                .enable_clipboard_access()
                .build()?;
            // Forward every push from the core onto the webview as a plain
            // Tauri event. The frontend swaps its setInterval polling for
            // `listen("devices-changed" | "clipboard-changed", ...)` and
            // re-fetches on demand — same invoke commands as before, just
            // triggered by a push instead of a timer.
            let notification_center =
                notification_center::NotificationCenter::new(app.handle().clone());
            app.manage(notification_center.clone());

            if let Some(mut events_rx) = events_rx {
                let app_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    while let Some(event) = events_rx.recv().await {
                        // The notification center keeps its own list of prompts,
                        // messages and transfers from the same stream.
                        if let Some(inner) = &event.event {
                            notification_center.handle_event(inner);
                        }
                        match event.event {
                            Some(clipx::ipc_event::Event::DevicesChanged(_)) => {
                                let _ = app_handle.emit("devices-changed", ());
                            }
                            Some(clipx::ipc_event::Event::ClipboardChanged(_)) => {
                                let _ = app_handle.emit("clipboard-changed", ());
                            }
                            Some(clipx::ipc_event::Event::PairingEvent(payload)) => {
                                let _ = app_handle.emit("pairing-event", payload);
                            }
                            Some(clipx::ipc_event::Event::FileTransfer(payload)) => {
                                let _ = app_handle.emit("file-transfer", payload);
                            }
                            // Payload-free, like devices-changed: the UI fetches the
                            // guidance itself, so credentials never ride on an event.
                            Some(clipx::ipc_event::Event::NetworkGuidanceChanged(_)) => {
                                let _ = app_handle.emit("network-guidance-changed", ());
                            }
                            Some(clipx::ipc_event::Event::DiagnosticLog(payload)) => {
                                if let Some(entry) = payload.entry {
                                    let _ = app_handle.emit("diagnostic-log", entry);
                                }
                            }
                            // Includes event kinds this UI does not handle (yet), such as
                            // the notification-center prompts it has not attached for.
                            _ => continue,
                        }
                    }
                });
            }

            #[cfg(windows)]
            if let Some(main_window) = app.get_webview_window("main") {
                configure_windows_context_menu(&main_window)?;
                allow_windows_camera(&main_window)?;
            }

            let show_item = MenuItem::with_id(app, "show", "Open", true, None::<&str>)?;
            let diagnostics_item =
                MenuItem::with_id(app, "diagnostics", "Help & diagnostics", true, None::<&str>)?;
            let notifications_item =
                MenuItem::with_id(app, "notifications", "Notifications", true, None::<&str>)?;
            let logs_item = MenuItem::with_id(app, "logs", "Open logs folder", true, None::<&str>)?;
            // let settings_item = MenuItem::with_id(app, "settings", "Settings", true, None::<&str>)?;
            let status_item =
                MenuItem::with_id(app, "core_status", "Core: running", false, None::<&str>)?;
            let restart_item =
                MenuItem::with_id(app, "core_restart", "Restart core", true, None::<&str>)?;
            let stop_item = MenuItem::with_id(app, "core_stop", "Stop core", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let autostart_item = CheckMenuItem::with_id(
                app,
                "autostart",
                "Start with system",
                true,
                app.autolaunch().is_enabled().unwrap_or(false),
                None::<&str>,
            )?;

            let menu = Menu::with_items(
                app,
                &[
                    &show_item,
                    &notifications_item,
                    &diagnostics_item,
                    &logs_item,
                    //&settings_item,
                    &status_item,
                    &restart_item,
                    &stop_item,
                    &autostart_item,
                    &quit_item,
                ],
            )?;

            let sup = app.state::<AppState>().supervisor.clone();
            sup.attach_label(status_item.clone());
            sup.spawn_watchdog(app.handle().clone());

            app.manage(TrayAutostart(autostart_item.clone()));
            let autostart_item_for_event = autostart_item.clone();

            tray::TrayIconBuilder::with_id(notification_center::TRAY_ID)
                .tooltip("Clipx")
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, evt| match evt.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "notifications" => {
                        if let Err(error) = notification_center::show_center(app) {
                            tracing::warn!(
                                "Clipx: could not show the notification center: {error}"
                            );
                        }
                    }
                    "diagnostics" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                            let _ = app.emit("open-diagnostics", ());
                        }
                    }
                    "logs" => {
                        if let Err(error) = reveal_logs_folder() {
                            tracing::warn!("Clipx: {error}");
                        }
                    }
                    "core_restart" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let st = app.state::<AppState>();
                            if let Err(error) = st.supervisor.restart(&st.ipc).await {
                                tracing::error!(%error, "core restart from the tray failed");
                            }
                        });
                    }
                    "core_stop" => {
                        let app = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let st = app.state::<AppState>();
                            st.supervisor.stop(&st.ipc, true).await;
                        });
                    }
                    "autostart" => {
                        let al = app.autolaunch();
                        let res = if al.is_enabled().unwrap_or(false) {
                            al.disable()
                        } else {
                            al.enable()
                        };
                        if let Err(e) = res {
                            tracing::warn!("Clipx: autostart toggle failed: {e}");
                        }
                        let _ =
                            autostart_item_for_event.set_checked(al.is_enabled().unwrap_or(false));
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {
                        tracing::debug!("Unknown tray event!");
                    }
                })
                .on_tray_icon_event(|tray, evt| {
                    if let tray::TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = evt
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            if window.is_visible().unwrap_or(false) {
                                let _ = window.hide();
                            } else {
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    }
                })
                .build(app)?;
            app.state::<Arc<notification_center::NotificationCenter>>()
                .attach_tray_item(notifications_item.clone());
            Ok(())
        })
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            app_log::diagnostics_app_logs,
            firewall::get_firewall_guidance,
            get_this_device_identity,
            get_paired_devices,
            get_available_devices,
            get_network_guidance,
            network_action,
            set_ui_visible,
            connect_device,
            disconnect_device,
            pair_device,
            set_auto_connect,
            set_send_prefs,
            forget_device,
            get_clipboard_history,
            remove_clipboard_entry,
            clear_clipboard_history,
            send_text,
            send_link,
            open_clipboard_link,
            send_rich_text,
            send_image,
            send_file,
            pick_files,
            get_dropped_files,
            files_identical,
            send_file_path,
            download_clipboard_file,
            copy_clipboard_entry,
            save_clipboard_image,
            reveal_file_location,
            open_downloads_folder,
            get_diagnostic_snapshot,
            diagnostics_subscribe,
            diagnostics_unsubscribe,
            diagnostics_clear,
            open_logs_folder,
            start_hidden,
            get_autostart,
            set_autostart,
            app_settings::get_app_settings,
            app_settings::set_app_settings,
            set_use_notification_center,
            core_settings,
            core_run_action,
            restart_core_for_settings,
            notification_center::nc_set_keep_on_top,
            notification_center::open_notification_center,
            notification_center::nc_list,
            notification_center::nc_resolve,
            notification_center::nc_transfer_action,
            notification_center::nc_mark_read,
            notification_center::nc_mark_all_read,
            notification_center::nc_clear_read,
            notification_center::nc_remove,
            notification_center::nc_reveal_download,
            notification_center::nc_badge,
            notification_center::nc_refresh_transfers,
            notification_center::nc_play_sound,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();

                // Only the main window can quit the app.
                if window.label() == "main" && !app_settings::load().close_to_tray {
                    window.app_handle().exit(0);
                } else if let Err(error) = window.hide() {
                    tracing::warn!("Clipx: failed to hide window on close request: {error}");
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                // Keep WebView teardown from racing the IPC shutdown. Tauri's
                // documented ExitRequested API lets us defer the actual exit
                // until the IPC client has closed cleanly. The second exit
                // request is allowed through by the atomic guard below.
                if !EXIT_SHUTDOWN_STARTED.swap(true, Ordering::AcqRel) {
                    api.prevent_exit();
                    let app_handle = app_handle.clone();
                    tauri::async_runtime::spawn(async move {
                        let state = app_handle.state::<AppState>();
                        state.supervisor.stop(&state.ipc, false).await;

                        for (_, w) in app_handle.webview_windows() {
                            let _ = w.destroy();
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                        app_handle.exit(0);
                    });
                }
            }
        });
}

/// Saves the choice and applies it at once. Off, the core uses the system's
/// own notifications.
#[tauri::command]
async fn set_use_notification_center(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<app_settings::AppSettings, String> {
    let mut settings = app_settings::load();
    settings.use_notification_center = enabled;
    let settings = app_settings::set_app_settings(settings)?;
    state
        .ipc
        .lock()
        .await
        .set_notification_center(enabled)
        .await?;
    Ok(settings)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CoreSettings {
    settings: serde_json::Value,
    restart_required: bool,
}

/// Reads the core's settings, or changes the ones named in `patch`.
#[tauri::command]
async fn core_settings(
    state: State<'_, AppState>,
    patch: Option<serde_json::Value>,
) -> Result<CoreSettings, String> {
    let patch = patch.map(|p| p.to_string());
    let (json, restart_required) = state.ipc.lock().await.settings(patch).await?;
    Ok(CoreSettings {
        settings: serde_json::from_str(&json).map_err(|e| e.to_string())?,
        restart_required,
    })
}

/// Runs a settings action. The core is restarted here when it asks for that.
#[tauri::command]
async fn core_run_action(
    state: State<'_, AppState>,
    action: String,
) -> Result<serde_json::Value, String> {
    let reply = state.ipc.lock().await.run_action(action).await?;
    if !reply.ok {
        return Err(reply.message);
    }
    if reply.restart_required {
        state.supervisor.restart(&state.ipc).await?;
    }
    Ok(serde_json::json!({
        "message": reply.message,
        "data": serde_json::from_str::<serde_json::Value>(&reply.data_json).ok(),
    }))
}

/// Applies settings that wait for a restart, such as the port.
#[tauri::command]
async fn restart_core_for_settings(state: State<'_, AppState>) -> Result<(), String> {
    state.supervisor.restart(&state.ipc).await.map(|_| ())
}

/// Opens the folder received files are saved in. Mirrors the core's choice
/// (platform.rs, `dirs_fallback`).
#[tauri::command]
fn open_downloads_folder() -> Result<(), String> {
    use std::path::PathBuf;
    let dir = std::env::var_os("XDG_DOWNLOAD_DIR")
        .map(|v| PathBuf::from(v).join("Clipx"))
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|v| PathBuf::from(v).join("Downloads").join("Clipx"))
        })
        .ok_or("Could not find the Downloads folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create the folder: {e}"))?;

    #[cfg(windows)]
    let opener = "explorer.exe";
    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let opener = "xdg-open";

    std::process::Command::new(opener)
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the folder: {e}"))
}

#[tauri::command]
fn reveal_file_location(path: String) -> Result<(), String> {
    let path = std::path::PathBuf::from(path);
    if !path.is_file() {
        return Err("The saved file is no longer available".into());
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let escaped = path.to_string_lossy().replace('"', r#"\""#);
        std::process::Command::new("explorer.exe")
            .raw_arg(format!(r#"/select,"{}""#, escaped))
            .spawn()
            .map_err(|e| format!("Could not open File Explorer: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("Could not reveal file: {e}"))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path.parent().unwrap_or_else(|| std::path::Path::new(".")))
            .spawn()
            .map_err(|e| format!("Could not open file location: {e}"))?;
        return Ok(());
    }
    #[allow(unreachable_code)]
    Err("Opening file locations is not supported on this platform".into())
}

#[tauri::command]
async fn get_this_device_identity(
    state: State<'_, AppState>,
) -> Result<types::OwnIdentity, String> {
    state.ipc.lock().await.get_this_device_identity().await
}

#[tauri::command]
async fn get_paired_devices(
    state: State<'_, AppState>,
) -> Result<Vec<types::PairedDevice>, String> {
    state.ipc.lock().await.get_paired_devices().await
}

#[tauri::command]
async fn get_available_devices(
    state: State<'_, AppState>,
) -> Result<Vec<types::AvailableDevice>, String> {
    state.ipc.lock().await.get_available_devices().await
}

#[tauri::command]
async fn get_network_guidance(
    state: State<'_, AppState>,
) -> Result<types::NetworkGuidance, String> {
    state.ipc.lock().await.get_network_guidance().await
}

/// `action` is `enable_wifi`, `start_group`, `start_hotspot`, `stop_group` or
/// `join`. Returns once the core accepted or refused it; the outcome arrives
/// as guidance. `five_ghz` only matters for `start_hotspot`.
#[tauri::command]
async fn network_action(
    state: State<'_, AppState>,
    action: String,
    ssid: Option<String>,
    passphrase: Option<String>,
    five_ghz: Option<bool>,
) -> Result<(), String> {
    state
        .ipc
        .lock()
        .await
        .network_action(action, ssid, passphrase, five_ghz.unwrap_or(false))
        .await
}

/// Tells the core whether the user can see the window, so it stays quiet when
/// nobody is looking.
#[tauri::command]
async fn set_ui_visible(state: State<'_, AppState>, visible: bool) -> Result<(), String> {
    state.ipc.lock().await.set_ui_visible(visible).await
}

#[tauri::command]
async fn connect_device(state: State<'_, AppState>, device_id: String) -> Result<String, String> {
    state.ipc.lock().await.connect_device(device_id).await
}

#[tauri::command]
async fn disconnect_device(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<String, String> {
    state.ipc.lock().await.disconnect_device(device_id).await
}

#[tauri::command]
async fn pair_device(state: State<'_, AppState>, device_id: String) -> Result<String, String> {
    state.ipc.lock().await.pair_device(device_id).await
}

#[tauri::command]
async fn set_auto_connect(
    state: State<'_, AppState>,
    device_id: String,
    auto_connect: bool,
) -> Result<bool, String> {
    state
        .ipc
        .lock()
        .await
        .set_auto_connect(device_id, auto_connect)
        .await
}

#[tauri::command]
async fn set_send_prefs(
    state: State<'_, AppState>,
    device_id: String,
    auto_send: Option<bool>,
    send_kinds: Option<u32>,
) -> Result<types::SendPrefs, String> {
    state
        .ipc
        .lock()
        .await
        .set_send_prefs(device_id, auto_send, send_kinds)
        .await
}

#[tauri::command]
async fn forget_device(state: State<'_, AppState>, device_id: String) -> Result<String, String> {
    state.ipc.lock().await.forget_device(device_id).await
}

#[tauri::command]
async fn get_clipboard_history(
    state: State<'_, AppState>,
    limit: Option<u32>,
) -> Result<Vec<types::ClipHistoryEntry>, String> {
    state.ipc.lock().await.get_clipboard_history(limit).await
}

#[tauri::command]
async fn remove_clipboard_entry(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    state.ipc.lock().await.remove_clipboard_entry(id).await
}

#[tauri::command]
async fn clear_clipboard_history(state: State<'_, AppState>) -> Result<(), String> {
    state.ipc.lock().await.clear_clipboard_history().await
}
#[tauri::command]
async fn send_text(
    state: State<'_, AppState>,
    content: String,
    targets: Option<Vec<String>>,
) -> Result<String, String> {
    state
        .ipc
        .lock()
        .await
        .send_text(content, targets.unwrap_or_default())
        .await
}

#[tauri::command]
async fn send_link(
    state: State<'_, AppState>,
    content: String,
    targets: Option<Vec<String>>,
) -> Result<String, String> {
    state
        .ipc
        .lock()
        .await
        .send_link(content, targets.unwrap_or_default())
        .await
}

#[tauri::command]
async fn open_clipboard_link(state: State<'_, AppState>, id: String) -> Result<String, String> {
    state.ipc.lock().await.open_clipboard_link(id).await
}

#[tauri::command]
async fn send_image(
    state: State<'_, AppState>,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    targets: Option<Vec<String>>,
) -> Result<String, String> {
    state
        .ipc
        .lock()
        .await
        .send_image(width, height, rgba, targets.unwrap_or_default())
        .await
}

#[tauri::command]
async fn send_rich_text(
    state: State<'_, AppState>,
    text: String,
    html: String,
    targets: Option<Vec<String>>,
) -> Result<String, String> {
    state
        .ipc
        .lock()
        .await
        .send_rich_text(text, html, targets.unwrap_or_default())
        .await
}

#[tauri::command]
async fn send_file(
    state: State<'_, AppState>,
    name: String,
    mime_type: String,
    data: Vec<u8>,
    targets: Option<Vec<String>>,
) -> Result<String, String> {
    state
        .ipc
        .lock()
        .await
        .send_file(name, mime_type, data, targets.unwrap_or_default())
        .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PickedFile {
    path: String,
    name: String,
    size: u64,
    mime_type: String,
}

#[tauri::command]
fn pick_files() -> Vec<PickedFile> {
    rfd::FileDialog::new()
        .pick_files()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|path| {
            let metadata = std::fs::metadata(&path).ok()?;
            if !metadata.is_file() {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(PickedFile {
                path: path.to_string_lossy().into_owned(),
                name: name.clone(),
                size: metadata.len(),
                mime_type: mime_from_name(&name),
            })
        })
        .collect()
}

#[tauri::command]
fn get_dropped_files(paths: Vec<String>) -> Vec<PickedFile> {
    paths
        .into_iter()
        .filter_map(|raw| {
            let path = std::path::PathBuf::from(raw);
            let metadata = std::fs::metadata(&path).ok()?;
            if !metadata.is_file() {
                return None;
            }
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(PickedFile {
                path: path.to_string_lossy().into_owned(),
                name: name.clone(),
                size: metadata.len(),
                mime_type: mime_from_name(&name),
            })
        })
        .collect()
}

fn read_full(r: &mut fs::File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let k = r.read(&mut buf[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    Ok(n)
}

fn files_equal(a: &Path, b: &Path) -> std::io::Result<bool> {
    let mut fa = fs::File::open(a)?;
    let mut fb = fs::File::open(b)?;
    if fa.metadata()?.len() != fb.metadata()?.len() {
        return Ok(false);
    }
    let mut ba = vec![0u8; 256 * 1024];
    let mut bb = vec![0u8; 256 * 1024];
    loop {
        let na = read_full(&mut fa, &mut ba)?;
        let nb = read_full(&mut fb, &mut bb)?;
        if na != nb || ba[..na] != bb[..nb] {
            return Ok(false);
        }
        if na == 0 {
            return Ok(true);
        }
    }
}

#[tauri::command]
async fn files_identical(a: String, b: String) -> bool {
    tauri::async_runtime::spawn_blocking(move || {
        files_equal(Path::new(&a), Path::new(&b)).unwrap_or(false)
    })
    .await
    .unwrap_or(false)
}

#[tauri::command]
async fn send_file_path(
    state: State<'_, AppState>,
    name: String,
    mime_type: String,
    path: String,
    targets: Option<Vec<String>>,
) -> Result<String, String> {
    state
        .ipc
        .lock()
        .await
        .send_file_path(name, mime_type, path, targets.unwrap_or_default())
        .await
}

#[tauri::command]
async fn copy_clipboard_entry(state: State<'_, AppState>, id: String) -> Result<String, String> {
    state.ipc.lock().await.copy_clipboard_entry(id).await
}

#[tauri::command]
async fn save_clipboard_image(state: State<'_, AppState>, id: String) -> Result<String, String> {
    state.ipc.lock().await.save_clipboard_image(id).await
}

#[tauri::command]
async fn download_clipboard_file(state: State<'_, AppState>, id: String) -> Result<String, String> {
    state.ipc.lock().await.download_clipboard_file(id).await
}

#[tauri::command]
fn get_diagnostic_snapshot(state: State<'_, AppState>) -> DiagnosticSnapshot {
    let log_directory = logs_directory();
    let latest_log_file = newest_log_file(&log_directory);
    let recent_logs = latest_log_file
        .as_deref()
        .map(|p| {
            read_recent_log_lines(p)
                .unwrap_or_else(|e| vec![format!("Could not read log file: {e}")])
        })
        .unwrap_or_default();
    DiagnosticSnapshot {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        core_status: format!("{:?}", state.supervisor.status()).to_lowercase(),
        log_directory: log_directory.to_string_lossy().into_owned(),
        latest_log_file: latest_log_file.map(|p| p.to_string_lossy().into_owned()),
        recent_logs,
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LogFeed {
    session_id: u64,
    entries: Vec<clipx::LogEntry>,
}

/// Sends a diagnostics request. Never starts the core: the screen falls back to
/// the log file when it is down.
async fn diagnostics_request(
    state: &State<'_, AppState>,
    request: clipx::ipc_request::Request,
) -> Result<Option<clipx::ipc_response::Response>, String> {
    let request = clipx::IpcRequest {
        request: Some(request),
    };
    let response = state.ipc.lock().await.send(request).await;
    response.map(|r| r.response).map_err(|e| e.to_string())
}

#[tauri::command]
async fn diagnostics_subscribe(
    state: State<'_, AppState>,
    session_id: u64,
    after_seq: u64,
) -> Result<LogFeed, String> {
    let request =
        clipx::ipc_request::Request::DiagnosticsSubscribe(clipx::DiagnosticsSubscribeRequest {
            session_id,
            after_seq,
            stop: false,
        });
    match diagnostics_request(&state, request).await? {
        Some(clipx::ipc_response::Response::DiagnosticsSubscribe(r)) => Ok(LogFeed {
            session_id: r.session_id,
            entries: r.entries,
        }),
        _ => Err("Unexpected diagnostics response".into()),
    }
}

#[tauri::command]
async fn diagnostics_unsubscribe(state: State<'_, AppState>) -> Result<(), String> {
    let request =
        clipx::ipc_request::Request::DiagnosticsSubscribe(clipx::DiagnosticsSubscribeRequest {
            session_id: 0,
            after_seq: 0,
            stop: true,
        });
    diagnostics_request(&state, request).await.map(|_| ())
}

#[tauri::command]
async fn diagnostics_clear(state: State<'_, AppState>) -> Result<u64, String> {
    let request = clipx::ipc_request::Request::DiagnosticsClear(clipx::DiagnosticsClearRequest {});
    match diagnostics_request(&state, request).await? {
        Some(clipx::ipc_response::Response::DiagnosticsClear(r)) => Ok(r.last_seq),
        _ => Err("Unexpected diagnostics response".into()),
    }
}

#[tauri::command]
fn open_logs_folder() -> Result<String, String> {
    reveal_logs_folder()
}

/// Whether a system tray is reachable from this session.
///
/// Windows and macOS always have one. On Linux the tray needs a
/// StatusNotifier host on the session bus, and plenty of setups have none
/// (WSLg, minimal window managers, stock GNOME without the AppIndicator
/// extension). A window hidden with no tray is unreachable, so when this
/// cannot confirm a tray it answers false and the window gets shown.
#[cfg(all(unix, not(target_os = "macos")))]
fn tray_available() -> bool {
    [
        "org.kde.StatusNotifierWatcher",
        "org.freedesktop.StatusNotifierWatcher",
    ]
    .iter()
    .any(|name| dbus_name_has_owner(name))
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn tray_available() -> bool {
    true
}

/// Asks the session bus whether `name` currently has an owner, via the
/// `dbus-send` tool. Any failure (tool missing, no session bus) is "no".
#[cfg(all(unix, not(target_os = "macos")))]
fn dbus_name_has_owner(name: &str) -> bool {
    Command::new("dbus-send")
        .args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus.NameHasOwner",
        ])
        .arg(format!("string:{name}"))
        .output()
        .map(|out| {
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("boolean true")
        })
        .unwrap_or(false)
}

/// True when the main window should stay hidden at startup: the app was
/// launched at login (`--autostart`) AND there is a tray to reopen it from.
/// A manual launch, or a login launch without a tray, shows the window.
#[tauri::command]
fn start_hidden() -> bool {
    let login_launch = std::env::args().any(|a| a == "--autostart");
    (login_launch || app_settings::load().start_minimized) && tray_available()
}
