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
const MAX_DIAGNOSTIC_LOGS: usize = 250;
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
        self.fields.push(format!("{}={}", field.name(), value));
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
        logs.push_back(line);
    }
}
#[uniffi::export]
pub fn recent_log_entries() -> Vec<String> {
    log_buffer()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .cloned()
        .collect()
}
#[uniffi::export]
pub fn clear_log_entries() {
    log_buffer()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clear();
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
                .with_target("clipx_core", Level::DEBUG);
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
                .init();
        }
        #[cfg(target_os = "ios")]
        {
            todo!("Not implemented yet")
        }
    });
}
