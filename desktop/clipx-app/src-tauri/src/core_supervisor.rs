use clipx_lib::ipc::non_blocking::Client;
use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex as StdMutex,
    },
    time::Duration,
};
use tauri::{async_runtime::Mutex, menu::MenuItem, AppHandle, Emitter, Manager, Wry};

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CoreStatus {
    Running,
    Stopped,
    Restarting,
    Failed,
}

pub struct CoreSupervisor {
    child: StdMutex<Option<Child>>,
    /// true while the user/app stopped the core on purpose: watchdog must not revive it
    paused: AtomicBool,
    status: StdMutex<CoreStatus>,
    label: StdMutex<Option<MenuItem<Wry>>>,
}

fn core_exe() -> Result<PathBuf, String> {
    let dir = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("no exe directory")?
        .to_path_buf();
    Ok(dir.join(if cfg!(windows) {
        "clipx-core.exe"
    } else {
        "clipx-core"
    }))
}

fn spawn_child() -> Result<Child, String> {
    let mut cmd = Command::new(core_exe()?);
    cmd.stdin(Stdio::null());

    if cfg!(debug_assertions) {
        // dev: core logs print in the `pnpm tauri dev` terminal
        cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    } else {
        // release: silent, the core writes its own log file
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
    }

    cmd.spawn()
        .inspect(|child| tracing::info!(pid = child.id(), "clipx-core launched"))
        .inspect_err(|error| tracing::error!(%error, "could not launch clipx-core"))
        .map_err(|e| format!("could not launch clipx-core: {e}"))
}

async fn connect_with_retry(client: &mut Client, tries: u32) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..tries {
        let _ = client.shutdown().await; // reset any dead connection state
        match client.start().await {
            Ok(()) => return Ok(()),
            Err(e) => {
                tracing::debug!(error = %e, "core connection attempt failed");
                last = e;
            }
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err(last)
}

/// Last ERROR line of the newest core log, to show the user why the core died.
fn last_core_error() -> Option<String> {
    let file = crate::newest_log_file(&crate::logs_directory())?;
    let lines = crate::read_recent_log_lines(&file).ok()?;
    lines.into_iter().rev().find(|l| l.contains(" ERROR "))
}

impl CoreSupervisor {
    pub fn new() -> Self {
        Self {
            child: StdMutex::new(None),
            paused: AtomicBool::new(false),
            status: StdMutex::new(CoreStatus::Stopped),
            label: StdMutex::new(None),
        }
    }

    pub fn attach_label(&self, item: MenuItem<Wry>) {
        let _ = item.set_text(format!("core: {:?}", self.status()).to_lowercase());
        *self.label.lock().unwrap() = Some(item);
    }

    pub fn status(&self) -> CoreStatus {
        *self.status.lock().unwrap()
    }

    fn set(&self, s: CoreStatus) {
        let previous = std::mem::replace(&mut *self.status.lock().unwrap(), s);
        if previous != s {
            tracing::info!(from = ?previous, to = ?s, "core status changed");
        }
        if let Some(item) = self.label.lock().unwrap().as_ref() {
            let _ = item.set_text(format!("Core: {:?}", s).to_lowercase());
        }
    }

    /// Attach to a core that is already running, without launching one.
    pub async fn attach(&self, ipc: &Mutex<Client>) {
        let mut c = ipc.lock().await;
        let running = connect_with_retry(&mut c, 1).await.is_ok();
        self.set(if running {
            CoreStatus::Running
        } else {
            CoreStatus::Stopped
        });
    }

    /// Attach to a running core, or launch one and attach.
    pub async fn ensure_running(&self, ipc: &Mutex<Client>) -> Result<(), String> {
        self.paused.store(false, Ordering::SeqCst);
        let mut c = ipc.lock().await;

        if c.is_connected() || connect_with_retry(&mut c, 1).await.is_ok() {
            tracing::debug!("connected to a running core");
            self.set(CoreStatus::Running);
            return Ok(());
        }

        // reap a dead child from a previous launch
        if let Some(mut old) = self.child.lock().unwrap().take() {
            tracing::warn!(pid = old.id(), "removing the previous core process");
            let _ = old.kill();
            let _ = old.wait();
        }
        *self.child.lock().unwrap() = Some(spawn_child()?);

        let mut result = Err(String::new());
        for _ in 0..20 {
            // about 5 seconds
            result = connect_with_retry(&mut c, 1).await;
            if result.is_ok() {
                break;
            }
            let exited = match self.child.lock().unwrap().as_mut() {
                Some(ch) => ch.try_wait().ok().flatten(),
                None => None,
            };
            if let Some(status) = exited {
                let detail = last_core_error().unwrap_or_else(|| "no error found in log".into());
                result = Err(format!(
                    "core exited ({status}): {detail}\nLogs: {}",
                    crate::logs_directory().display()
                ));
                break;
            }
        }
        match result {
            // about 5 seconds
            Ok(()) => {
                self.set(CoreStatus::Running);
                Ok(())
            }
            Err(e) => {
                tracing::error!(error = %e, "core did not become ready");
                if let Some(mut ch) = self.child.lock().unwrap().take() {
                    let _ = ch.kill();
                    let _ = ch.wait();
                }
                self.set(CoreStatus::Failed);
                Err(e)
            }
        }
    }
    fn owns_child(&self) -> bool {
        self.child.lock().unwrap().is_some()
    }

    pub async fn stop(&self, ipc: &Mutex<Client>, include_attached: bool) {
        self.paused.store(true, Ordering::SeqCst);
        let owned = self.owns_child();
        tracing::info!(owned, include_attached, "stopping core");
        {
            let mut c = ipc.lock().await;
            if c.is_connected() && (owned || include_attached) {
                if let Err(error) = c.request_shutdown().await {
                    tracing::warn!(?error, "core did not accept the shutdown request");
                }
            }
            let _ = c.shutdown().await;
        }
        let child = self.child.lock().unwrap().take();
        if let Some(mut child) = child {
            for _ in 0..12 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
            if matches!(child.try_wait(), Ok(None)) {
                tracing::warn!("core did not exit in time; killing it");
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        self.set(CoreStatus::Stopped);
    }

    pub async fn restart(&self, ipc: &Mutex<Client>) -> Result<(), String> {
        tracing::info!("restarting core");
        self.stop(ipc, true).await;
        self.ensure_running(ipc).await
    }

    /// Every 2s: if the core vanished and we didn't stop it, bring it back.
    pub fn spawn_watchdog(self: Arc<Self>, app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            let mut failures = 0u32;
            let mut last = self.status();
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                if !self.paused.load(Ordering::SeqCst) {
                    let state = app.state::<crate::AppState>();
                    let alive = state.ipc.lock().await.is_connected();

                    if alive {
                        failures = 0;
                        self.set(CoreStatus::Running);
                    } else if self.owns_child() && failures < 5 {
                        // our own core died: bring it back
                        failures += 1;
                        tracing::warn!(attempt = failures, "lost the core; restarting it");
                        self.set(CoreStatus::Restarting);
                        let _ = app.emit("core-status", self.status());
                        if let Err(error) = self.ensure_running(&state.ipc).await {
                            tracing::error!(%error, attempt = failures, "core restart failed");
                            tokio::time::sleep(Duration::from_secs(1u64 << failures.min(4))).await;
                        }
                    } else if !self.owns_child() {
                        // an attached core went away: just report it, don't take over
                        self.set(CoreStatus::Stopped);
                    }
                }
                let now = self.status();
                if now != last {
                    last = now;
                    let _ = app.emit("core-status", now);
                }
            }
        });
    }
}
