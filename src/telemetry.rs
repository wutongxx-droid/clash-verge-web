use crate::config::now_ts;
use crate::state::AppState;
use futures_util::StreamExt;
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use tokio_tungstenite::{connect_async, tungstenite::client::IntoClientRequest, tungstenite::Message};

const RETENTION_SEC_WINDOW: i64 = 900; // 15 min
const RETENTION_MIN_WINDOW: i64 = 86400; // 24 h
const RETENTION_DAYS: i64 = 30;
const MAX_INFO_LOGS: i64 = 10_000;
const MAX_DEBUG_LOGS: i64 = 1_000;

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

#[derive(Debug, Clone, Serialize)]
pub struct LogCounts {
    pub debug: u64,
    pub info: u64,
    pub warning: u64,
    pub error: u64,
    pub total: u64,
}

/// Only the tiny live snapshot stays in RAM; all traffic history and logs live on disk in SQLite.
#[derive(Default)]
pub struct LiveSnapshot {
    pub current_up: u64,
    pub current_down: u64,
    pub memory_inuse: u64,
    pub conn_count: usize,
    pub upload_total: u64,
    pub download_total: u64,
    pub top_hosts: Vec<RankItem>,
    pub top_nodes: Vec<RankItem>,
    pub top_rules: Vec<RankItem>,
    pub ws_connected: bool,
}

enum DbWrite {
    Traffic { ts: i64, up: u64, down: u64, date: String },
    Log { ts: i64, level: String, payload: String },
    ClearLogs,
    Prune { now: i64 },
}

pub struct TelemetryHandle {
    pub db_path: PathBuf,
    pub live: RwLock<LiveSnapshot>,
    tx: mpsc::UnboundedSender<DbWrite>,
}

pub type SharedTelemetry = Arc<TelemetryHandle>;

fn today_key() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn init_db(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA busy_timeout = 3000;

        CREATE TABLE IF NOT EXISTS traffic_sec (
            ts INTEGER PRIMARY KEY,
            up INTEGER NOT NULL,
            down INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS traffic_min (
            ts INTEGER PRIMARY KEY,
            up INTEGER NOT NULL,
            down INTEGER NOT NULL,
            samples INTEGER NOT NULL DEFAULT 1
        );

        CREATE TABLE IF NOT EXISTS traffic_daily (
            date TEXT PRIMARY KEY,
            up INTEGER NOT NULL,
            down INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            level TEXT NOT NULL,
            payload TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_logs_level_id ON logs(level, id DESC);
        ",
    )?;
    Ok(conn)
}

fn spawn_db_writer(db_path: PathBuf, mut rx: mpsc::UnboundedReceiver<DbWrite>) {
    std::thread::Builder::new()
        .name("cvw-sqlite-writer".to_string())
        .spawn(move || {
            let conn = match init_db(&db_path) {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!("Failed to initialize telemetry SQLite {:?}: {}", db_path, e);
                    return;
                }
            };
            while let Some(msg) = rx.blocking_recv() {
                match msg {
                    DbWrite::Traffic { ts, up, down, date } => {
                        let min_ts = (ts / 60) * 60;
                        let _ = conn.execute(
                            "INSERT INTO traffic_sec (ts, up, down) VALUES (?1, ?2, ?3)
                             ON CONFLICT(ts) DO UPDATE SET up = excluded.up, down = excluded.down",
                            params![ts, up as i64, down as i64],
                        );
                        let _ = conn.execute(
                            "INSERT INTO traffic_min (ts, up, down, samples) VALUES (?1, ?2, ?3, 1)
                             ON CONFLICT(ts) DO UPDATE SET
                               up = up + excluded.up,
                               down = down + excluded.down,
                               samples = samples + 1",
                            params![min_ts, up as i64, down as i64],
                        );
                        let _ = conn.execute(
                            "INSERT INTO traffic_daily (date, up, down) VALUES (?1, ?2, ?3)
                             ON CONFLICT(date) DO UPDATE SET
                               up = up + excluded.up,
                               down = down + excluded.down",
                            params![date, up as i64, down as i64],
                        );
                    }
                    DbWrite::Log { ts, level, payload } => {
                        let _ = conn.execute(
                            "INSERT INTO logs (ts, level, payload) VALUES (?1, ?2, ?3)",
                            params![ts, level, payload],
                        );
                    }
                    DbWrite::ClearLogs => {
                        let _ = conn.execute("DELETE FROM logs", []);
                    }
                    DbWrite::Prune { now } => {
                        let _ = conn.execute(
                            "DELETE FROM traffic_sec WHERE ts < ?1",
                            params![now - RETENTION_SEC_WINDOW],
                        );
                        let _ = conn.execute(
                            "DELETE FROM traffic_min WHERE ts < ?1",
                            params![now - RETENTION_MIN_WINDOW],
                        );
                        let _ = conn.execute(
                            "DELETE FROM traffic_daily WHERE date NOT IN (
                               SELECT date FROM traffic_daily ORDER BY date DESC LIMIT ?1
                             )",
                            params![RETENTION_DAYS],
                        );
                        let _ = conn.execute(
                            "DELETE FROM logs WHERE level != 'debug' AND id NOT IN (
                               SELECT id FROM logs WHERE level != 'debug' ORDER BY id DESC LIMIT ?1
                             )",
                            params![MAX_INFO_LOGS],
                        );
                        let _ = conn.execute(
                            "DELETE FROM logs WHERE level = 'debug' AND id NOT IN (
                               SELECT id FROM logs WHERE level = 'debug' ORDER BY id DESC LIMIT ?1
                             )",
                            params![MAX_DEBUG_LOGS],
                        );
                    }
                }
            }
        })
        .expect("spawn sqlite writer thread");
}

pub fn load_telemetry(db_path: PathBuf) -> SharedTelemetry {
    // Ensure schema exists synchronously before readers run
    if let Err(e) = init_db(&db_path) {
        tracing::error!("SQLite init error on {:?}: {}", db_path, e);
    }
    let (tx, rx) = mpsc::unbounded_channel();
    spawn_db_writer(db_path.clone(), rx);
    Arc::new(TelemetryHandle {
        db_path,
        live: RwLock::new(LiveSnapshot::default()),
        tx,
    })
}

impl TelemetryHandle {
    fn open_ro(&self) -> rusqlite::Result<Connection> {
        let conn = Connection::open_with_flags(&self.db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
        Ok(conn)
    }

    pub fn query_traffic(&self, window: &str, now: i64) -> Vec<TrafficPoint> {
        let Ok(conn) = self.open_ro() else {
            return Vec::new();
        };
        let (sql, cutoff) = match window {
            "1m" => ("SELECT ts, up, down FROM traffic_sec WHERE ts >= ?1 ORDER BY ts ASC", now - 60),
            "5m" => ("SELECT ts, up, down FROM traffic_sec WHERE ts >= ?1 ORDER BY ts ASC", now - 300),
            "15m" => ("SELECT ts, up, down FROM traffic_sec WHERE ts >= ?1 ORDER BY ts ASC", now - 900),
            "1h" => (
                "SELECT ts, up / MAX(samples, 1), down / MAX(samples, 1) FROM traffic_min WHERE ts >= ?1 ORDER BY ts ASC",
                now - 3600,
            ),
            "6h" => (
                "SELECT ts, up / MAX(samples, 1), down / MAX(samples, 1) FROM traffic_min WHERE ts >= ?1 ORDER BY ts ASC",
                now - 21600,
            ),
            "24h" => (
                "SELECT ts, up / MAX(samples, 1), down / MAX(samples, 1) FROM traffic_min WHERE ts >= ?1 ORDER BY ts ASC",
                now - 86400,
            ),
            _ => ("SELECT ts, up, down FROM traffic_sec WHERE ts >= ?1 ORDER BY ts ASC", now - 300),
        };
        let Ok(mut stmt) = conn.prepare(sql) else {
            return Vec::new();
        };
        stmt.query_map(params![cutoff], |row| {
            Ok(TrafficPoint {
                ts: row.get(0)?,
                up: row.get::<_, i64>(1)?.max(0) as u64,
                down: row.get::<_, i64>(2)?.max(0) as u64,
            })
        })
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    pub fn query_daily(&self) -> Vec<DailyTraffic> {
        let Ok(conn) = self.open_ro() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT date, up, down FROM traffic_daily ORDER BY date ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], |row| {
            Ok(DailyTraffic {
                date: row.get(0)?,
                up: row.get::<_, i64>(1)?.max(0) as u64,
                down: row.get::<_, i64>(2)?.max(0) as u64,
            })
        })
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    pub fn query_logs(
        &self,
        level_filter: &str,
        keyword: &str,
        limit: usize,
    ) -> (LogCounts, Vec<LogRecord>) {
        let mut counts = LogCounts {
            debug: 0,
            info: 0,
            warning: 0,
            error: 0,
            total: 0,
        };
        let Ok(conn) = self.open_ro() else {
            return (counts, Vec::new());
        };
        if let Ok(mut stmt) = conn.prepare("SELECT level, COUNT(*) FROM logs GROUP BY level") {
            if let Ok(rows) = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?.max(0) as u64))
            }) {
                for r in rows.flatten() {
                    counts.total += r.1;
                    match r.0.as_str() {
                        "debug" => counts.debug = r.1,
                        "info" => counts.info = r.1,
                        "warning" => counts.warning = r.1,
                        "error" => counts.error = r.1,
                        _ => {}
                    }
                }
            }
        }

        let like = format!("%{}%", keyword.trim());
        let has_kw = !keyword.trim().is_empty();
        let has_lv = level_filter != "all" && !level_filter.is_empty();

        let (sql, p_vec): (&str, Vec<rusqlite::types::Value>) = match (has_lv, has_kw) {
            (true, true) => (
                "SELECT id, ts, level, payload FROM logs WHERE level = ?1 AND payload LIKE ?2 ORDER BY id DESC LIMIT ?3",
                vec![level_filter.to_string().into(), like.into(), (limit as i64).into()],
            ),
            (true, false) => (
                "SELECT id, ts, level, payload FROM logs WHERE level = ?1 ORDER BY id DESC LIMIT ?2",
                vec![level_filter.to_string().into(), (limit as i64).into()],
            ),
            (false, true) => (
                "SELECT id, ts, level, payload FROM logs WHERE payload LIKE ?1 ORDER BY id DESC LIMIT ?2",
                vec![like.into(), (limit as i64).into()],
            ),
            (false, false) => (
                "SELECT id, ts, level, payload FROM logs ORDER BY id DESC LIMIT ?1",
                vec![(limit as i64).into()],
            ),
        };

        let logs = conn
            .prepare(sql)
            .and_then(|mut stmt| {
                let rows = stmt.query_map(rusqlite::params_from_iter(p_vec), |row| {
                    Ok(LogRecord {
                        id: row.get::<_, i64>(0)?.max(0) as u64,
                        ts: row.get(1)?,
                        level: row.get(2)?,
                        payload: row.get(3)?,
                    })
                })?;
                Ok(rows.filter_map(|r| r.ok()).collect())
            })
            .unwrap_or_default();

        (counts, logs)
    }

    pub fn export_logs_text(&self) -> String {
        let Ok(conn) = self.open_ro() else {
            return String::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT ts, level, payload FROM logs WHERE level != 'debug' ORDER BY id ASC",
        ) else {
            return String::new();
        };
        stmt.query_map([], |row| {
            let ts: i64 = row.get(0)?;
            let level: String = row.get(1)?;
            let payload: String = row.get(2)?;
            let dt = chrono::DateTime::from_timestamp(ts, 0)
                .map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_default();
            Ok(format!("[{}] [{}] {}", dt, level.to_ascii_uppercase(), payload))
        })
        .map(|rows| rows.filter_map(|r| r.ok()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
    }

    pub fn clear_logs(&self) {
        let _ = self.tx.send(DbWrite::ClearLogs);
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
    // 1. Traffic collector WS -> writes straight to SQLite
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
                    st_t.telemetry.live.write().await.ws_connected = true;
                    let (_, mut rx) = ws.split();
                    while let Some(Ok(msg)) = rx.next().await {
                        if let Message::Text(txt) = msg {
                            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                                let up = v["up"].as_u64().unwrap_or(0);
                                let down = v["down"].as_u64().unwrap_or(0);
                                {
                                    let mut live = st_t.telemetry.live.write().await;
                                    live.current_up = up;
                                    live.current_down = down;
                                }
                                let _ = st_t.telemetry.tx.send(DbWrite::Traffic {
                                    ts: now_ts(),
                                    up,
                                    down,
                                    date: today_key(),
                                });
                            }
                        }
                    }
                    st_t.telemetry.live.write().await.ws_connected = false;
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 2. Connections collector WS (keeps only top-12 snapshot in RAM)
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
                                let mut live = st_c.telemetry.live.write().await;
                                live.upload_total = up_total;
                                live.download_total = down_total;
                                live.conn_count = count;
                                live.top_hosts = rank_from_map(hosts);
                                live.top_nodes = rank_from_map(nodes);
                                live.top_rules = rank_from_map(rules);
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 3. Memory collector WS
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
                                    st_m.telemetry.live.write().await.memory_inuse = inuse;
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 4. Logs collector WS -> writes straight to SQLite (zero log queue in RAM!)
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
                                    let _ = st_l.telemetry.tx.send(DbWrite::Log {
                                        ts: now_ts(),
                                        level,
                                        payload,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        }
    });

    // 5. Periodic retention pruning every 5 minutes
    let st_p = state;
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            ticker.tick().await;
            let _ = st_p.telemetry.tx.send(DbWrite::Prune { now: now_ts() });
        }
    });
}
