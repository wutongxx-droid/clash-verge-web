use crate::config::{AuthStore, DataPaths, StoreData};
use crate::telemetry::SharedTelemetry;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::process::Child;
use tokio::sync::{Mutex, RwLock};

#[derive(Clone)]
pub struct AppState {
    pub paths: Arc<DataPaths>,
    pub store: Arc<RwLock<StoreData>>,
    pub auth: Arc<RwLock<AuthStore>>,
    pub mihomo: Arc<Mutex<MihomoProcess>>,
    pub http_client: reqwest::Client,
    pub backoff: Arc<Mutex<HashMap<String, BackoffState>>>,
    pub telemetry: SharedTelemetry,
}

#[derive(Default)]
pub struct MihomoProcess {
    pub child: Option<Child>,
    pub pid: Option<u32>,
    pub started_at: Option<i64>,
    pub version: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BackoffState {
    pub failures: u32,
    pub next_retry_at: i64,
}
