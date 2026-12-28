use crate::config::{atomic_write, now_ts};
use crate::state::AppState;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::sync::Arc;
use tokio::sync::RwLock;
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest, tungstenite::Message};

const MAX_SEC_SAMPLES: usize = 900; // 15 min @ 1s
const MAX_MIN_SAMPLES: usize = 1440; // 24 h @ 1m
const MAX_MIHOMO_LOGS: usize = 2000;
const MAX_DEBUG_LOGS: usize = 500;
const MAX_DAYS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficPoint {
    pub ts: i64,
    pub up: u64,
    pub down: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyTraffic {
    pub date: String,
    pub up: u64,
    pub down: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankItem {
    pub name: String,
    pub up: u64,
    pub down: u64,
    pub total: u64,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogRecord {
    pub id: u64,
    pub ts: i64,
    pub level: String,
    pub payload: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PersistedTelemetry {
    daily: Vec<DailyTraffic>,
    minute_points: Vec<TrafficPoint>,
}

#[derive(Default)]
pub struct TelemetryStore {
    pub sec_points: VecDeque<TrafficPoint>,
    pub min_points: VecDeque<TrafficPoint>,
    pub min_acc_up: u64,
    pub min_acc_down: u64,
    pub min_acc_count: u64,
    pub min_bucket_ts: i64,
    pub daily: Vec<DailyTraffic>,
    pub memory_inuse: u64,
    pub conn_count: usize,
    pub upload_total: u64,
    pub download_total: u64,
    pub top_hosts: Vec<RankItem>,
    pub top_nodes: Vec<RankItem>,
    pub top_rules: Vec<RankItem>,
    pub logs: VecDeque<LogRecord>,
    pub debug_logs: VecDeque<LogRecord>,
    pub next_log_id: u64,
    pub ws_connected: bool,
}

pub type SharedTelemetry = Arc<RwLock<TelemetryStore>>;

fn today_key() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn load_telemetry(path: &std::path::Path) -> SharedTelemetry {
    let mut store = TelemetryStore::default();
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(p) = serde_json::from_str::<PersistedTelemetry>(&raw) {
            store.daily = p.daily;
            for pt in p.minute_points.into_iter().rev().take(MAX_MIN_SAMPLES).rev() {
                store.min_points.push_back(pt);
            }
        }
    }
    Arc::new(RwLock::new(store))
}

fn save_telemetry(path: &std::path::Path, store: &TelemetryStore) {
    let payload = PersistedTelemetry {
        daily: store.daily.clone(),
        minute_points: store.min_points.iter().cloned().collect(),
    };
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let _ = atomic_write(path, &bytes);
    }
}

fn add_daily(store: &mut TelemetryStore, up: u64, down: u64) {
    let key = today_key();
    if let Some(entry) = store.daily.iter_mut().find(|d| d.date == key) {
        entry.up = entry.up.saturating_add(up);
        entry.down = entry.down.saturating_add(down);
    } else {
        store.daily.push(DailyTraffic {
            date: key,
            up,
            down,
        });
        if store.daily.len() > MAX_DAYS {
            let drop_n = store.daily.len() - MAX_DAYS;
            store.daily.drain(0..drop_n);
        }
    }
}

fn record_traffic(store: &mut TelemetryStore, up: u64, down: u64) {
    let ts = now_ts();
    store.sec_points.push_back(TrafficPoint { ts, up, down });
    while store.sec_points.len() > MAX_SEC_SAMPLES {
        store.sec_points.pop_front();
    }

    let bucket = (ts / 60) * 60;
    if store.min_bucket_ts == 0 {
        store.min_bucket_ts = bucket;
    }
    if bucket != store.min_bucket_ts {
        if store.min_acc_count > 0 {
            let avg_up = store.min_acc_up / store.min_acc_count;
            let avg_down = store.min_acc_down / store.min_acc_count;
            store.min_points.push_back(TrafficPoint {
                ts: store.min_bucket_ts,
                up: avg_up,
                down: avg_down,
            });
            while store.min_points.len() > MAX_MIN_SAMPLES {
                store.min_points.pop_front();
            }
        }
        store.min_bucket_ts = bucket;
        store.min_acc_up = 0;
        store.min_acc_down = 0;
        store.min_acc_count = 0;
    }
    store.min_acc_up = store.min_acc_up.saturating_add(up);
    store.min_acc_down = store.min_acc_down.saturating_add(down);
    store.min_acc_count += 1;

    add_daily(store, up, down);
}

fn push_log(store: &mut TelemetryStore, level: String, payload: String) {
    store.next_log_id += 1;
    let id = store.next_log_id;
    let rec = LogRecord {
        id,
        ts: now_ts(),
        level: level.clone(),
        payload,
    };
    if level == "debug" {
        store.debug_logs.push_back(rec);
        while store.debug_logs.len() > MAX_DEBUG_LOGS {
            store.debug_logs.pop_front();
        }
    } else {
        store.logs.push_back(rec);
        while store.logs.len() > MAX_MIHOMO_LOGS {
            store.logs.pop_front();
        }
    }
}

fn rank_from_map(map: HashMap<String, (u64, u64, usize)>) -> Vec<RankItem> {
    let mut items: Vec<RankItem> = map
        .into_iter()
        .map(|(name, (up, down, count))| RankItem {
            name,
            up,
            down,
            total: up.saturating_add(down),
            count,
        })
        .collect();
    items.sort_by(|a, b| b.total.cmp(&a.total));
    items.truncate(12);
    items
}

pub fn spawn_collectors(state: AppState) {
    let persist_path = state.paths.root.join("telemetry.json");

    // 1. Traffic collector WS
    let st_t = state.clone();
    tokio::spawn(async move {
        loop {
            let (port, secret) = {
                let s = st_t.store.read().await;
                (s.settings.controller_port, s.settings.controller_secret.clone())
            };
            let url = format!(
                "ws://127.0.0.1:{}/traffic?token={}",
                port,
                urlencoding::encode(&secret)
            );
            if let Ok(req) = url.into_client_request() {
                if let Ok((ws, _)) = connect_async(req).await {
                    st_t.telemetry.write().await.ws_connected = true;
                    let (_, mut rx) = ws.split();
                    while let Some(Ok(msg)) = rx.next().await {
                        if let Message::Text(txt) = msg {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                                let up = v["up"].as_u64().unwrap_or(0);
                                let down = v["down"].as_u64().unwrap_or(0);
                                let mut t = st_t.telemetry.write().await;
                                record_traffic(&mut t, up, down);
                            }
                        }
                    }
                    st_t.telemetry.write().await.ws_connected = false;
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 2. Connections & memory collector WS
    let st_c = state.clone();
    tokio::spawn(async move {
        loop {
            let (port, secret) = {
                let s = st_c.store.read().await;
                (s.settings.controller_port, s.settings.controller_secret.clone())
            };
            let url = format!(
                "ws://127.0.0.1:{}/connections?token={}",
                port,
                urlencoding::encode(&secret)
            );
            if let Ok(req) = url.into_client_request() {
                if let Ok((ws, _)) = connect_async(req).await {
                    let (_, mut rx) = ws.split();
                    while let Some(Ok(msg)) = rx.next().await {
                        if let Message::Text(txt) = msg {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                                let up_total = v["uploadTotal"].as_u64().unwrap_or(0);
                                let down_total = v["downloadTotal"].as_u64().unwrap_or(0);
                                let mem = v["memory"].as_u64().unwrap_or(0);
                                let arr = v["connections"].as_array();
                                let mut hosts: HashMap<String, (u64, u64, usize)> = HashMap::new();
                                let mut nodes: HashMap<String, (u64, u64, usize)> = HashMap::new();
                                let mut rules: HashMap<String, (u64, u64, usize)> = HashMap::new();
                                let count = arr.map(|a| a.len()).unwrap_or(0);
                                if let Some(list) = arr {
                                    for c in list {
                                        let u = c["upload"].as_u64().unwrap_or(0);
                                        let d = c["download"].as_u64().unwrap_or(0);
                                        let host = c["metadata"]["host"]
                                            .as_str()
                                            .filter(|s| !s.is_empty())
                                            .or_else(|| c["metadata"]["destinationIP"].as_str())
                                            .unwrap_or("unknown")
                                            .to_string();
                                        let he = hosts.entry(host).or_default();
                                        he.0 += u;
                                        he.1 += d;
                                        he.2 += 1;

                                        if let Some(chains) = c["chains"].as_array() {
                                            if let Some(node) = chains.first().and_then(|x| x.as_str()) {
                                                let ne = nodes.entry(node.to_string()).or_default();
                                                ne.0 += u;
                                                ne.1 += d;
                                                ne.2 += 1;
                                            }
                                        }

                                        let rule = c["rule"].as_str().unwrap_or("OTHER");
                                        let rp = c["rulePayload"].as_str().unwrap_or("");
                                        let rkey = if rp.is_empty() {
                                            rule.to_string()
                                        } else {
                                            format!("{}: {}", rule, rp)
                                        };
                                        let re = rules.entry(rkey).or_default();
                                        re.0 += u;
                                        re.1 += d;
                                        re.2 += 1;
                                    }
                                }
                                let mut t = st_c.telemetry.write().await;
                                t.upload_total = up_total;
                                t.download_total = down_total;
                                if mem > 0 {
                                    t.memory_inuse = mem;
                                }
                                t.conn_count = count;
                                t.top_hosts = rank_from_map(hosts);
                                t.top_nodes = rank_from_map(nodes);
                                t.top_rules = rank_from_map(rules);
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 3. Log buffer collector WS (captures debug+ so UI can filter any level retroactively!)
    let st_l = state.clone();
    tokio::spawn(async move {
        loop {
            let (port, secret) = {
                let s = st_l.store.read().await;
                (s.settings.controller_port, s.settings.controller_secret.clone())
            };
            let url = format!(
                "ws://127.0.0.1:{}/logs?level=debug&token={}",
                port,
                urlencoding::encode(&secret)
            );
            if let Ok(req) = url.into_client_request() {
                if let Ok((ws, _)) = connect_async(req).await {
                    let (_, mut rx) = ws.split();
                    while let Some(Ok(msg)) = rx.next().await {
                        if let Message::Text(txt) = msg {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                                let level = v["type"].as_str().unwrap_or("info").to_string();
                                let payload = v["payload"].as_str().unwrap_or("").to_string();
                                if !payload.is_empty() {
                                    let mut t = st_l.telemetry.write().await;
                                    push_log(&mut t, level, payload);
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 3b. Memory collector WS (dedicated endpoint in Mihomo)
    let st_m = state.clone();
    tokio::spawn(async move {
        loop {
            let (port, secret) = {
                let s = st_m.store.read().await;
                (s.settings.controller_port, s.settings.controller_secret.clone())
            };
            let url = format!(
                "ws://127.0.0.1:{}/memory?token={}",
                port,
                urlencoding::encode(&secret)
            );
            if let Ok(req) = url.into_client_request() {
                if let Ok((ws, _)) = connect_async(req).await {
                    let (_, mut rx) = ws.split();
                    while let Some(Ok(msg)) = rx.next().await {
                        if let Message::Text(txt) = msg {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                                if let Some(inuse) = v["inuse"].as_u64() {
                                    st_m.telemetry.write().await.memory_inuse = inuse;
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 4. Periodic disk persistence every 60s
    let st_p = state;
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(60));
        ticker.tick().await;
        loop {
            ticker.tick().await;
            let t = st_p.telemetry.read().await;
            save_telemetry(&persist_path, &t);
        }
    });
}
