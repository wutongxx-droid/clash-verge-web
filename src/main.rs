mod auth;
mod backup;
mod config;
mod js_engine;
mod kernels;
mod mcp;
mod mihomo;
mod profiles;
mod proxy_api;
mod routes;
mod rules_engine;
mod singbox_compiler;
mod state;
mod telemetry;

use crate::auth::load_or_init_auth;
use crate::config::DataPaths;
use crate::kernels::ensure_default_kernel_registered;
use crate::mihomo::{copy_geo_assets_if_missing, ensure_bootstrap_binary, stop_all_instances};
use crate::profiles::{apply_instance, ensure_default_instance, spawn_scheduler};
use crate::routes::build_router;
use crate::state::AppState;
use anyhow::Result;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
use tracing_subscriber::EnvFilter;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("clash_verge_web=info,tower_http=info")),
        )
        .init();

    let data_dir = std::env::var("CVW_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/opt/clash-verge-web/data"));
    let paths = Arc::new(DataPaths::new(data_dir));
    paths.ensure_dirs()?;

    let mut store_data = paths.load_store()?;
    let auth_data = load_or_init_auth(&paths)?;

    let mihomo_bin = PathBuf::from(&store_data.settings.mihomo_bin);
    if let Err(e) = ensure_bootstrap_binary(&mihomo_bin).await {
        tracing::warn!("Could not bootstrap mihomo binary: {}", e);
    }
    copy_geo_assets_if_missing(&paths.mihomo_home());

    if let Err(e) = ensure_default_kernel_registered(&paths.kernels_dir(), &mut store_data) {
        tracing::warn!("Could not register default kernel: {}", e);
    }
    ensure_default_instance(&mut store_data);
    paths.save_store(&store_data)?;

    let web_bind = store_data.settings.web_bind.clone();
    let web_port = store_data.settings.web_port;
    let auto_start_ids: Vec<String> = store_data
        .instances
        .iter()
        .filter(|i| i.auto_start)
        .map(|i| i.id.clone())
        .collect();

    let http_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;

    let telemetry = telemetry::load_telemetry(paths.root.join("telemetry.db"));

    let state = AppState {
        paths,
        store: Arc::new(RwLock::new(store_data)),
        auth: Arc::new(RwLock::new(auth_data)),
        instances: Arc::new(Mutex::new(HashMap::new())),
        collector_handles: Arc::new(Mutex::new(HashMap::new())),
        http_client,
        backoff: Arc::new(Mutex::new(HashMap::new())),
        telemetry,
    };

    // Start all auto-start instances (default first)
    for iid in auto_start_ids {
        if let Err(e) = apply_instance(&state, &iid).await {
            tracing::warn!("Failed to start instance '{}' on boot: {}", iid, e);
        }
    }

    // Start background auto-update scheduler, telemetry pruning & auto-backup scheduler
    spawn_scheduler(state.clone());
    telemetry::spawn_prune_task(state.clone());
    backup::spawn_backup_scheduler(state.clone());

    let app = build_router(state.clone());
    let addr: SocketAddr = format!("{}:{}", web_bind, web_port).parse()?;
    tracing::info!("clash-verge-web listening on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal(state))
        .await?;
    Ok(())
}

async fn shutdown_signal(state: AppState) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutting down, stopping all kernel instances...");
    stop_all_instances(&state).await;
}
