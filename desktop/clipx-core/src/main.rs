#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clipx_core::netio::ipc::endpoint;
use clipx_core::{logging, service::CoreService};
use interprocess::local_socket::ConnectOptions;

/// Checking if there is already another instance of the core running
///
/// This is indirectly assuming that on desktops — one core instance, one
/// ipc listener
async fn already_running() -> bool {
    match endpoint::endpoint_name("clipx") {
        Ok(name) => ConnectOptions::new()
            .name(name)
            .connect_tokio()
            .await
            .is_ok(),
        Err(_) => false,
    }
}

#[tokio::main]
async fn main() {
    let log_guard = logging::init();
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(panic = %info, "core panicked");
        default_hook(info);
    }));
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        pid = std::process::id(),
        debug_build = cfg!(debug_assertions),
        "clipx-core starting"
    );

    if already_running().await {
        tracing::warn!("clipx-core already running, exiting");
        return;
    }

    let service = CoreService::new();
    match service.run().await {
        Ok(()) => tracing::info!("Core exited cleanly"),
        Err(err) => {
            tracing::error!(error = %err, "Core service failed");
            drop(log_guard);
            std::process::exit(1);
        }
    }
}
