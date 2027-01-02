//! Keeps the UI backend's own events until the Diagnostics screen collects them.
use std::{
    collections::VecDeque,
    fmt::Debug,
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use tracing::{
    field::{Field, Visit},
    Event, Level, Subscriber,
};
use tracing_subscriber::{
    filter::Targets,
    layer::{Context, Layer, SubscriberExt},
    util::SubscriberInitExt,
};

const CAPACITY: usize = 1000;
static BUFFER: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    time_ms: u64,
    level: &'static str,
    target: String,
    message: String,
}

fn buffer() -> MutexGuard<'static, VecDeque<Entry>> {
    BUFFER.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct Text(String);

impl Visit for Text {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        if field.name() != "message" {
            self.0.push_str(field.name());
            self.0.push('=');
        }
        self.0.push_str(&format!("{value:?}"));
    }
}

struct BufferLayer;

impl<S: Subscriber> Layer<S> for BufferLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let mut text = Text::default();
        event.record(&mut text);
        let mut buffer = buffer();
        if buffer.len() >= CAPACITY {
            buffer.pop_front();
        }
        buffer.push_back(Entry {
            time_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            level: event.metadata().level().as_str(),
            target: event.metadata().target().to_string(),
            message: text.0,
        });
    }
}

pub fn init() {
    let filter = Targets::new()
        .with_target("clipx_app_lib", Level::DEBUG)
        .with_target("clipx_lib", Level::DEBUG);
    let _ = tracing_subscriber::registry()
        .with(BufferLayer.with_filter(filter))
        .with(
            tracing_subscriber::fmt::layer().with_filter(Targets::new().with_default(Level::INFO)),
        )
        .try_init();
}

#[tauri::command]
pub fn diagnostics_app_logs() -> Vec<Entry> {
    buffer().drain(..).collect()
}
