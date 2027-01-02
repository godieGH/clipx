#![allow(unused)]
use std::{
    collections::VecDeque,
    fmt,
    sync::{Mutex, Once, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
use tracing_subscriber::util::SubscriberInitExt;

static INIT: Once = Once::new();
const MAX_DIAGNOSTIC_LOGS: usize = 5000;
const MAX_DAY_FILE_BYTES: u64 = 5 * 1024 * 1024;
const KEPT_DAY_FILES: usize = 7;
static LOG_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Also keep logs on disk, one file per UTC day, for the last few days.
#[uniffi::export]
pub fn set_log_dir(path: String) {
    let dir = std::path::PathBuf::from(path);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let mut files: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        files.sort();
        for old in files.iter().rev().skip(KEPT_DAY_FILES) {
            let _ = std::fs::remove_file(old);
        }
    }
    let _ = LOG_DIR.set(dir);
}

fn append_to_day_file(day: &str, line: &str) {
    use std::io::Write;
    let Some(dir) = LOG_DIR.get() else {
        return;
    };
    let path = dir.join(format!("clipx-{day}.log"));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() >= MAX_DAY_FILE_BYTES) {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{line}");
    }
}
static DIAGNOSTIC_LOGS: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
fn log_buffer() -> &'static Mutex<VecDeque<String>> {
    DIAGNOSTIC_LOGS.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_DIAGNOSTIC_LOGS)))
}
#[derive(Default)]
struct EventFields {
    fields: Vec<String>,
}
impl Visit for EventFields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let key = field.name().to_ascii_lowercase();
        let value = if is_sensitive(&key) {
            "<redacted>".to_string()
        } else {
            scrub_addresses(&format!("{value:?}"))
        };
        if key == "message" {
            self.fields.push(value);
        } else {
            self.fields.push(format!("{}={}", field.name(), value));
        }
    }
}
/// Matched by exact name or suffix, so `description` is not mistaken for `ip`.
fn is_sensitive(name: &str) -> bool {
    const NAMES: [&str; 15] = [
        "addr",
        "address",
        "ip",
        "path",
        "dir",
        "file_name",
        "filename",
        "content",
        "text",
        "payload",
        "token",
        "pairing_code",
        "fingerprint",
        "public_key",
        "clipboard",
    ];
    const SUFFIXES: [&str; 14] = [
        "_addr",
        "_addrs",
        "_address",
        "_ip",
        "_ips",
        "_path",
        "_paths",
        "_dir",
        "_text",
        "_content",
        "_payload",
        "_file_name",
        "_filename",
        "_fingerprint",
    ];
    NAMES.contains(&name) || SUFFIXES.iter().any(|s| name.ends_with(s))
}

/// Hides IP addresses written into messages or error text.
fn scrub_addresses(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            let inner =
                word.trim_matches(|c| matches!(c, ',' | ';' | '.' | '(' | ')' | '"' | '\''));
            let inner = if inner.ends_with("::") {
                inner
            } else {
                inner.strip_suffix(':').unwrap_or(inner)
            };
            if inner.parse::<std::net::IpAddr>().is_ok()
                || inner.parse::<std::net::SocketAddr>().is_ok()
            {
                word.replace(inner, "<redacted>")
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
struct DiagnosticBufferLayer;
impl<S: Subscriber> Layer<S> for DiagnosticBufferLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        let mut fields = EventFields::default();
        event.record(&mut fields);
        let now = chrono::Utc::now();
        let line = format!(
            "{:?} {:<5} {} {}",
            now,
            *metadata.level(),
            metadata.target(),
            fields.fields.join(" ")
        );
        let mut logs = log_buffer().lock().unwrap_or_else(|p| p.into_inner());
        if logs.len() >= MAX_DIAGNOSTIC_LOGS {
            logs.pop_front();
        }
        append_to_day_file(&now.format("%Y-%m-%d").to_string(), &line);
        logs.push_back(line);
    }
}
#[uniffi::export]
pub fn recent_log_entries(limit: u32) -> Vec<String> {
    let logs = log_buffer().lock().unwrap_or_else(|p| p.into_inner());
    let skip = logs.len().saturating_sub(limit as usize);
    logs.iter().skip(skip).cloned().collect()
}
#[uniffi::export]
pub fn clear_log_entries() {
    log_buffer()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
}
#[derive(uniffi::Enum)]
pub enum AppLogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

/// Lets the Kotlin app log through the same subscriber as the core.
#[uniffi::export]
pub fn app_log(level: AppLogLevel, tag: String, message: String) {
    match level {
        AppLogLevel::Trace => tracing::trace!(target: "clipx_app", source = %tag, "{message}"),
        AppLogLevel::Debug => tracing::debug!(target: "clipx_app", source = %tag, "{message}"),
        AppLogLevel::Info => tracing::info!(target: "clipx_app", source = %tag, "{message}"),
        AppLogLevel::Warn => tracing::warn!(target: "clipx_app", source = %tag, "{message}"),
        AppLogLevel::Error => tracing::error!(target: "clipx_app", source = %tag, "{message}"),
    }
}

#[uniffi::export]
pub fn init_logging() {
    INIT.call_once(|| {
        #[cfg(target_os = "android")]
        {
            let bridge_filter = Targets::new().with_target("rust_mobile_ffi_bridge", Level::TRACE);
            let core_filter = Targets::new().with_target("clipx_core", Level::DEBUG);
            let diagnostic_filter = Targets::new()
                .with_target("rust_mobile_ffi_bridge", Level::TRACE)
                .with_target("clipx_core", Level::DEBUG)
                .with_target("clipx_app", Level::DEBUG);
            let app_filter = Targets::new().with_target("clipx_app", Level::TRACE);
            tracing_subscriber::registry()
                .with(DiagnosticBufferLayer.with_filter(diagnostic_filter))
                .with(
                    paranoid_android::layer("rust-mobile-ffi-bridge")
                        .with_ansi(false)
                        .with_filter(bridge_filter),
                )
                .with(
                    paranoid_android::layer("clipx-core")
                        .with_ansi(false)
                        .with_filter(core_filter),
                )
                .with(
                    paranoid_android::layer("clipx-app")
                        .with_ansi(false)
                        .with_filter(app_filter),
                )
                .init();
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                tracing::error!(target: "rust_mobile_ffi_bridge", panic = %info, "native panic");
                default_hook(info);
            }));
        }
        #[cfg(target_os = "ios")]
        {
            todo!("Not implemented yet")
        }
    });
}
