mod auth;
mod backup;
mod config;
mod js_engine;
mod mihomo;
mod profiles;
mod proxy_api;
mod routes;
mod rules_engine;
mod state;
mod telemetry;

use crate::auth::load_or_init_auth;
use crate::config::DataPaths;
use crate::mihomo::{copy_geo_assets_if_missing, ensure_bootstrap_binary, start_core};
use crate::profiles::{reapply_active_profile, spawn_scheduler};
use crate::routes::build_router;
use crate::state::{AppState, MihomoProcess};
use anyhow::Result;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
use tracing_subscriber::EnvFilter;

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

    let store_data = paths.load_store()?;
    let auth_data = load_or_init_auth(&paths)?;

    let mihomo_bin = PathBuf::from(&store_data.settings.mihomo_bin);
    if let Err(e) = ensure_bootstrap_binary(&mihomo_bin).await {
        tracing::warn!("Could not bootstrap mihomo binary: {}", e);
    }
    copy_geo_assets_if_missing(&paths.mihomo_home());

    let web_bind = store_data.settings.web_bind.clone();
    let web_port = store_data.settings.web_port;

    let http_client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;

    let telemetry = telemetry::load_telemetry(&paths.root.join("telemetry.json"));

    let state = AppState {
        paths,
        store: Arc::new(RwLock::new(store_data)),
        auth: Arc::new(RwLock::new(auth_data)),
        mihomo: Arc::new(Mutex::new(MihomoProcess::default())),
        http_client,
        backoff: Arc::new(Mutex::new(HashMap::new())),
        telemetry,
    };

    // Start Mihomo core with active profile (or minimal fallback)
    if let Err(e) = reapply_active_profile(&state).await {
        tracing::warn!("Initial profile apply failed ({}), trying bare start", e);
        if let Err(e2) = start_core(&state).await {
            tracing::error!("Failed to start mihomo core on boot: {}", e2);
        }
    }

    // Start background auto-update scheduler & telemetry collectors
    spawn_scheduler(state.clone());
    telemetry::spawn_collectors(state.clone());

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
    tracing::info!("Shutting down, stopping mihomo subprocess...");
    let _ = crate::mihomo::stop_core(&state).await;
}
