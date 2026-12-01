use std::{
    collections::HashMap,
    future::Future,
    pin::Pin,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use crate::platform::NotificationPrompter;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::{
    IncomingClipboardDecision, IncomingClipboardKind, PairDecision, Prompt,
    TransferNotificationOverride,
};

pub type NotificationFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait NotificationEngine: Send + Sync {
    fn ask_pair<'a>(
        &'a self,
        prompt: Prompt,
        timeout: Duration,
    ) -> NotificationFuture<'a, PairDecision>;

    fn ask_clipboard<'a>(
        &'a self,
        prompt: Prompt,
        timeout: Duration,
    ) -> NotificationFuture<'a, IncomingClipboardDecision>;

    fn notify_info<'a>(&'a self, title: &'a str, body: String) -> NotificationFuture<'a, ()>;

    /// Optional native transfer notification. Platforms without a native
    /// progress notification simply inherit this no-op implementation.
    fn notify_file_transfer(
        &self,
        _file_id: String,
        _file_name: String,
        _direction: String,
        _done: u64,
        _total: u64,
        _state: String,
        _message: String,
        _override: Option<TransferNotificationOverride>,
    ) -> NotificationFuture<'static, ()> {
        Box::pin(async {})
    }
}

#[derive(Debug, Clone, Copy)]
pub enum PromptResult {
    Pair(PairDecision),
    Clipboard(IncomingClipboardDecision),
}

static PENDING_PROMPTS: LazyLock<Mutex<HashMap<String, oneshot::Sender<PromptResult>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Clone)]
pub struct PlatformNotificationEngine<T: NotificationPrompter> {
    notifier: Arc<T>,
}

impl<T: NotificationPrompter> PlatformNotificationEngine<T> {
    pub fn new(notifier: Arc<T>) -> Self {
        Self { notifier }
    }

    fn register_prompt() -> (String, oneshot::Receiver<PromptResult>) {
        let prompt_id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        PENDING_PROMPTS
            .lock()
            .unwrap()
            .insert(prompt_id.clone(), tx);
        tracing::trace!(%prompt_id, "notification prompt registered");
        (prompt_id, rx)
    }

    fn remove_prompt(prompt_id: &str) {
        PENDING_PROMPTS.lock().unwrap().remove(prompt_id);
    }
}

/// Registers a prompt for an engine that is not a [`PlatformNotificationEngine`]
/// (the IPC engine). Answered through [`resolve_prompt`] like any other.
pub(crate) fn register_pending_prompt() -> (String, oneshot::Receiver<PromptResult>) {
    let prompt_id = Uuid::new_v4().to_string();
    let (tx, rx) = oneshot::channel();
    PENDING_PROMPTS
        .lock()
        .unwrap()
        .insert(prompt_id.clone(), tx);
    (prompt_id, rx)
}

pub(crate) fn remove_pending_prompt(prompt_id: &str) {
    PENDING_PROMPTS.lock().unwrap().remove(prompt_id);
}

pub fn resolve_prompt(prompt_id: String, result: PromptResult) {
    let result_kind = match &result {
        PromptResult::Pair(_) => "pair",
        PromptResult::Clipboard(_) => "clipboard",
    };
    let sender = PENDING_PROMPTS.lock().unwrap().remove(&prompt_id);
    if let Some(sender) = sender {
        tracing::trace!(%prompt_id, result_kind, "notification prompt resolved");
        let _ = sender.send(result);
    } else {
        tracing::debug!(%prompt_id, "notification prompt was already resolved or timed out");
    }
}

impl<T: NotificationPrompter> NotificationEngine for PlatformNotificationEngine<T> {
    fn ask_pair<'a>(
        &'a self,
        prompt: Prompt,
        timeout: Duration,
    ) -> NotificationFuture<'a, PairDecision> {
        Box::pin(async move {
            let (prompt_id, rx) = Self::register_prompt();
            let prompt_kind = match &prompt {
                Prompt::PairRequest { .. } => "pair_request",
                Prompt::ConfirmCode { .. } => "pair_code_confirmation",
                Prompt::IncomingClipboard { .. } => "incoming_clipboard",
            };
            tracing::debug!(%prompt_id, prompt_kind, timeout_ms = timeout.as_millis() as u64, "showing notification prompt");

            match prompt {
                Prompt::PairRequest { peer_name } => {
                    self.notifier
                        .show_pair_request(prompt_id.clone(), peer_name);
                }
                Prompt::ConfirmCode { peer_name, code } => {
                    self.notifier
                        .show_pair_code(prompt_id.clone(), peer_name, code);
                }
                _ => {
                    Self::remove_prompt(&prompt_id);
                    return PairDecision::NoResponse;
                }
            }

            let result = tokio::time::timeout(timeout, rx).await;
            Self::remove_prompt(&prompt_id);
            let decision = match result {
                Ok(Ok(PromptResult::Pair(decision))) => decision,
                _ => PairDecision::NoResponse,
            };
            tracing::debug!(%prompt_id, ?decision, "pairing notification completed");
            decision
        })
    }

    fn ask_clipboard<'a>(
        &'a self,
        prompt: Prompt,
        timeout: Duration,
    ) -> NotificationFuture<'a, IncomingClipboardDecision> {
        Box::pin(async move {
            let (prompt_id, rx) = Self::register_prompt();
            tracing::debug!(%prompt_id, timeout_ms = timeout.as_millis() as u64, "showing incoming clipboard prompt");

            match prompt {
                Prompt::IncomingClipboard {
                    peer_name,
                    content,
                    kind,
                } => {
                    let (action, is_link, content) = match kind {
                        IncomingClipboardKind::Image => ("Copy Image", false, String::new()),
                        IncomingClipboardKind::File => ("Download file", false, String::new()),
                        IncomingClipboardKind::Link => ("Open link", true, content),
                        IncomingClipboardKind::Text | IncomingClipboardKind::RichText => {
                            ("Copy to clipboard", false, String::new())
                        }
                    };
                    self.notifier.show_received_clipboard(
                        prompt_id.clone(),
                        peer_name,
                        action.to_string(),
                        content,
                        is_link,
                    );
                }
                _ => {
                    Self::remove_prompt(&prompt_id);
                    return IncomingClipboardDecision::Ignore;
                }
            }

            let result = tokio::time::timeout(timeout, rx).await;
            Self::remove_prompt(&prompt_id);
            let decision = match result {
                Ok(Ok(PromptResult::Clipboard(decision))) => decision,
                _ => IncomingClipboardDecision::Ignore,
            };
            tracing::debug!(%prompt_id, ?decision, "clipboard notification completed");
            decision
        })
    }

    fn notify_info<'a>(&'a self, title: &'a str, body: String) -> NotificationFuture<'a, ()> {
        Box::pin(async move {
            self.notifier.notify_info(title.to_string(), body);
        })
    }
}
