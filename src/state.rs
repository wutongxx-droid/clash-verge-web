use crate::config::{AuthStore, DataPaths, EngineType, StoreData};
use crate::telemetry::SharedTelemetry;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::process::Child;
use tokio::sync::{Mutex, RwLock};
use tokio::task::JoinHandle;

#[derive(Clone)]
pub struct AppState {
    pub paths: Arc<DataPaths>,
    pub store: Arc<RwLock<StoreData>>,
    pub auth: Arc<RwLock<AuthStore>>,
    pub instances: Arc<Mutex<HashMap<String, InstanceProcess>>>,
    pub collector_handles: Arc<Mutex<HashMap<String, Vec<JoinHandle<()>>>>>,
    pub http_client: reqwest::Client,
    pub backoff: Arc<Mutex<HashMap<String, BackoffState>>>,
    pub telemetry: SharedTelemetry,
}

#[derive(Default)]
pub struct InstanceProcess {
    pub child: Option<Child>,
    pub pid: Option<u32>,
    pub started_at: Option<i64>,
    pub version: Option<String>,
    pub last_error: Option<String>,
    pub engine: EngineType,
    pub last_warnings: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BackoffState {
    pub failures: u32,
    pub next_retry_at: i64,
}
