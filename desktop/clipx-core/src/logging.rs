use std::{
    collections::VecDeque,
    fmt::{self as std_fmt, Write as _},
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::{Mutex, MutexGuard, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::sync::broadcast;
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
};
use tracing_appender::{non_blocking::WorkerGuard, rolling};
use tracing_subscriber::{
    EnvFilter, Registry,
    field::MakeExt,
    filter::Targets,
    fmt::{self, FormatFields, format::Writer},
    layer::{Context, Layer, SubscriberExt},
    util::SubscriberInitExt,
};

/// Entries kept in memory for the live diagnostics view.
const FEED_CAPACITY: usize = 1000;

#[derive(Clone, Debug)]
pub struct LogRecord {
    pub seq: u64,
    pub time_ms: u64,
    pub level: &'static str,
    pub target: String,
    pub message: String,
}

#[derive(Default)]
struct FeedState {
    entries: VecDeque<LogRecord>,
    last_seq: u64,
}

struct Feed {
    session_id: u64,
    state: Mutex<FeedState>,
    live: broadcast::Sender<LogRecord>,
}

impl Feed {
    fn state(&self) -> MutexGuard<'_, FeedState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn feed() -> &'static Feed {
    static FEED: OnceLock<Feed> = OnceLock::new();
    FEED.get_or_init(|| Feed {
        session_id: now_ms(),
        state: Mutex::default(),
        live: broadcast::channel(256).0,
    })
}

/// New entries as they happen. A slow receiver lags; it never blocks logging.
pub fn subscribe() -> broadcast::Receiver<LogRecord> {
    feed().live.subscribe()
}

/// This run's id, and the buffered entries after `after_seq`. A cursor from
/// another run is ignored.
pub fn entries_after(session_id: u64, after_seq: u64) -> (u64, Vec<LogRecord>) {
    let feed = feed();
    let after = if session_id == feed.session_id {
        after_seq
    } else {
        0
    };
    let entries = feed
        .state()
        .entries
        .iter()
        .filter(|r| r.seq > after)
        .cloned()
        .collect();
    (feed.session_id, entries)
}

/// Empties the live buffer (log files are untouched). Returns the last cleared seq.
pub fn clear() -> u64 {
    let mut state = feed().state();
    state.entries.clear();
    state.last_seq
}

/// Fields whose values never reach the log file or the live view. Matched by
/// exact name or suffix, so `description` is not mistaken for `ip`.
fn is_sensitive(name: &str) -> bool {
    const NAMES: [&str; 14] = [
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
    ];
    const SUFFIXES: [&str; 6] = ["_addr", "_address", "_ip", "_path", "_dir", "_text"];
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
            if inner.parse::<IpAddr>().is_ok() || inner.parse::<SocketAddr>().is_ok() {
                word.replace(inner, "<redacted>")
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn write_field(
    out: &mut dyn std_fmt::Write,
    name: &str,
    value: &dyn std_fmt::Debug,
) -> std_fmt::Result {
    if name.starts_with("log.") {
        return Ok(());
    }
    if is_sensitive(name) {
        return write!(out, "{name}=<redacted>");
    }
    let value = scrub_addresses(&format!("{value:?}"));
    if name == "message" {
        out.write_str(&value)
    } else {
        write!(out, "{name}={value}")
    }
}

fn file_field(out: &mut Writer<'_>, field: &Field, value: &dyn std_fmt::Debug) -> std_fmt::Result {
    write_field(out, field.name(), value)
}

fn redacted_fields() -> impl for<'w> FormatFields<'w> + Send + Sync + 'static {
    fmt::format::debug_fn(file_field).delimited(" ")
}

#[derive(Default)]
struct RecordText {
    message: String,
    fields: String,
}

impl Visit for RecordText {
    fn record_debug(&mut self, field: &Field, value: &dyn std_fmt::Debug) {
        let out = if field.name() == "message" {
            &mut self.message
        } else {
            &mut self.fields
        };
        if !out.is_empty() {
            let _ = out.write_char(' ');
        }
        let _ = write_field(out, field.name(), value);
    }
}

struct FeedLayer;

impl<S: Subscriber> Layer<S> for FeedLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut text = RecordText::default();
        event.record(&mut text);
        let mut message = text.message;
        if !text.fields.is_empty() {
            if !message.is_empty() {
                message.push(' ');
            }
            message.push_str(&text.fields);
        }

        // Nothing in here may log, or it would feed itself.
        let feed = feed();
        let mut state = feed.state();
        state.last_seq += 1;
        let record = LogRecord {
            seq: state.last_seq,
            time_ms: now_ms(),
            level: event.metadata().level().as_str(),
            target: event.metadata().target().to_string(),
            message,
        };
        if state.entries.len() >= FEED_CAPACITY {
            state.entries.pop_front();
        }
        state.entries.push_back(record.clone());
        // Sent under the lock so subscribers see entries in order.
        let _ = feed.live.send(record);
    }
}

/// Only the core's own events: dependency logs (including the WebSocket library
/// carrying this feed) stay out.
fn feed_layer() -> impl Layer<Registry> + Send + Sync {
    let filter = Targets::new().with_target("clipx_core", Level::DEBUG);
    Layer::<Registry>::with_filter(FeedLayer, filter)
}

fn env_filter() -> EnvFilter {
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,clipx_core=debug"))
}

fn init_without_file() {
    tracing_subscriber::registry()
        .with(feed_layer())
        .with(fmt::layer().with_filter(env_filter()))
        .init();
}

pub fn log_directory() -> PathBuf {
    directories::ProjectDirs::from("com", "godiegh", "clipx")
        .map(|dirs| dirs.data_local_dir().join("logs"))
        .unwrap_or_else(|| std::env::temp_dir().join("clipx-logs"))
}

const MAX_DAY_LOG_BYTES: u64 = 10 * 1024 * 1024;
static DAY_LOG_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn utc_day(time: std::time::SystemTime) -> u64 {
    time.duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0)
}

/// Stops writing to the day's file once it is full.
struct Capped<W> {
    inner: W,
    day: u64,
}

impl<W: std::io::Write> std::io::Write for Capped<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        use std::sync::atomic::Ordering::Relaxed;
        let today = utc_day(std::time::SystemTime::now());
        if today != self.day {
            self.day = today;
            DAY_LOG_BYTES.store(0, Relaxed);
        }
        if DAY_LOG_BYTES.fetch_add(buf.len() as u64, Relaxed) < MAX_DAY_LOG_BYTES {
            self.inner.write_all(buf)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Bytes already in today's file, so a restart doesn't reset the cap.
fn todays_log_bytes(dir: &std::path::Path) -> u64 {
    let today = utc_day(std::time::SystemTime::now());
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.modified().is_ok_and(|t| utc_day(t) == today))
        .map(|m| m.len())
        .max()
        .unwrap_or(0)
}

/// Empties the log files. They are truncated, not deleted, because one is open.
pub fn clear_log_files() -> std::io::Result<()> {
    for entry in std::fs::read_dir(log_directory())? {
        std::fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(entry?.path())?;
    }
    DAY_LOG_BYTES.store(0, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// Keeps a rolling file and the live feed; debug builds also log to stderr.
///
/// `RUST_LOG` controls the file and stderr. Without it they get DEBUG for the
/// core and INFO for dependencies. The live feed always holds core DEBUG and up.
pub fn init() -> Option<WorkerGuard> {
    let dir = log_directory();
    if let Err(error) = std::fs::create_dir_all(&dir) {
        eprintln!(
            "Clipx: could not create log directory {}: {error}",
            dir.display()
        );
        init_without_file();
        return None;
    }
    let appender = rolling::Builder::new()
        .rotation(rolling::Rotation::DAILY)
        .filename_prefix("clipx-core")
        .filename_suffix("log")
        .max_log_files(7)
        .build(&dir);
    let Ok(appender) = appender else {
        init_without_file();
        return None;
    };
    DAY_LOG_BYTES.store(todays_log_bytes(&dir), std::sync::atomic::Ordering::Relaxed);
    let (writer, guard) = tracing_appender::non_blocking(Capped {
        inner: appender,
        day: utc_day(std::time::SystemTime::now()),
    });
    let file = fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .fmt_fields(redacted_fields())
        .with_filter(env_filter());
    let registry = tracing_subscriber::registry().with(feed_layer());
    if cfg!(debug_assertions) {
        // The developer's own terminal is left unredacted.
        registry
            .with(file)
            .with(fmt::layer().with_filter(env_filter()))
            .init();
    } else {
        registry.with(file).init();
    }
    std::panic::set_hook(Box::new(|info| tracing::error!("panic: {info}")));
    Some(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_by_exact_name_or_suffix() {
        assert!(is_sensitive("ip") && is_sensitive("peer_addr"));
        assert!(!is_sensitive("description") && !is_sensitive("device_id"));
    }

    #[test]
    fn hides_addresses_inside_messages() {
        assert_eq!(
            scrub_addresses("connect to abc at 192.168.1.4:8080: timed out"),
            "connect to abc at <redacted>: timed out"
        );
        assert_eq!(scrub_addresses("version 1.2 ready"), "version 1.2 ready");
    }
}
