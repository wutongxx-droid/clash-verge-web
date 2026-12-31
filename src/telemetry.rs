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
const MAX_MCP_AUDIT_LOGS: i64 = 2_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpAuditRecord {
    pub id: u64,
    pub ts: i64,
    pub token_id: String,
    pub token_name: String,
    pub tool_name: String,
    pub instance_id: String,
    pub ok: bool,
    pub duration_ms: u64,
    pub error_msg: String,
}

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
#[derive(Clone, Default)]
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
    Traffic {
        instance_id: String,
        ts: i64,
        up: u64,
        down: u64,
        date: String,
    },
    Log {
        instance_id: String,
        ts: i64,
        level: String,
        payload: String,
    },
    ClearLogs {
        instance_id: String,
    },
    McpAudit {
        ts: i64,
        token_id: String,
        token_name: String,
        tool_name: String,
        instance_id: String,
        ok: bool,
        duration_ms: u64,
        error_msg: String,
    },
    ClearMcpAudit,
    Prune {
        now: i64,
    },
    Checkpoint,
    Compact,
}

pub struct TelemetryHandle {
    pub db_path: PathBuf,
    pub live: RwLock<HashMap<String, LiveSnapshot>>,
    tx: mpsc::UnboundedSender<DbWrite>,
}

pub type SharedTelemetry = Arc<TelemetryHandle>;

fn today_key() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

fn table_has_column(conn: &Connection, table: &str, col: &str) -> bool {
    let sql = format!("PRAGMA table_info({})", table);
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return false;
    };
    let rows = stmt.query_map([], |r| r.get::<_, String>(1));
    if let Ok(iter) = rows {
        for name in iter.flatten() {
            if name == col {
                return true;
            }
        }
    }
    false
}

fn table_exists(conn: &Connection, table: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
        params![table],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
        > 0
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
        ",
    )?;

    // Migrate legacy v0.2.0 tables without instance_id to composite-key schema
    if table_exists(&conn, "traffic_sec") && !table_has_column(&conn, "traffic_sec", "instance_id") {
        tracing::info!("Migrating telemetry.db tables to multi-instance schema...");
        conn.execute_batch(
            "
            BEGIN IMMEDIATE;
            CREATE TABLE traffic_sec_v3 (
                instance_id TEXT NOT NULL DEFAULT 'default',
                ts INTEGER NOT NULL,
                up INTEGER NOT NULL,
                down INTEGER NOT NULL,
                PRIMARY KEY (instance_id, ts)
            );
            INSERT OR IGNORE INTO traffic_sec_v3 (instance_id, ts, up, down)
                SELECT 'default', ts, up, down FROM traffic_sec;
            DROP TABLE traffic_sec;
            ALTER TABLE traffic_sec_v3 RENAME TO traffic_sec;

            CREATE TABLE traffic_min_v3 (
                instance_id TEXT NOT NULL DEFAULT 'default',
                ts INTEGER NOT NULL,
                up INTEGER NOT NULL,
                down INTEGER NOT NULL,
                samples INTEGER NOT NULL DEFAULT 1,
                PRIMARY KEY (instance_id, ts)
            );
            INSERT OR IGNORE INTO traffic_min_v3 (instance_id, ts, up, down, samples)
                SELECT 'default', ts, up, down, samples FROM traffic_min;
            DROP TABLE traffic_min;
            ALTER TABLE traffic_min_v3 RENAME TO traffic_min;

            CREATE TABLE traffic_daily_v3 (
                instance_id TEXT NOT NULL DEFAULT 'default',
                date TEXT NOT NULL,
                up INTEGER NOT NULL,
                down INTEGER NOT NULL,
                PRIMARY KEY (instance_id, date)
            );
            INSERT OR IGNORE INTO traffic_daily_v3 (instance_id, date, up, down)
                SELECT 'default', date, up, down FROM traffic_daily;
            DROP TABLE traffic_daily;
            ALTER TABLE traffic_daily_v3 RENAME TO traffic_daily;
            COMMIT;
            ",
        )?;
    }

    if table_exists(&conn, "logs") && !table_has_column(&conn, "logs", "instance_id") {
        conn.execute_batch(
            "ALTER TABLE logs ADD COLUMN instance_id TEXT NOT NULL DEFAULT 'default';",
        )?;
    }

    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS traffic_sec (
            instance_id TEXT NOT NULL DEFAULT 'default',
            ts INTEGER NOT NULL,
            up INTEGER NOT NULL,
            down INTEGER NOT NULL,
            PRIMARY KEY (instance_id, ts)
        );

        CREATE TABLE IF NOT EXISTS traffic_min (
            instance_id TEXT NOT NULL DEFAULT 'default',
            ts INTEGER NOT NULL,
            up INTEGER NOT NULL,
            down INTEGER NOT NULL,
            samples INTEGER NOT NULL DEFAULT 1,
            PRIMARY KEY (instance_id, ts)
        );

        CREATE TABLE IF NOT EXISTS traffic_daily (
            instance_id TEXT NOT NULL DEFAULT 'default',
            date TEXT NOT NULL,
            up INTEGER NOT NULL,
            down INTEGER NOT NULL,
            PRIMARY KEY (instance_id, date)
        );

        CREATE TABLE IF NOT EXISTS logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            instance_id TEXT NOT NULL DEFAULT 'default',
            ts INTEGER NOT NULL,
            level TEXT NOT NULL,
            payload TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_logs_inst_level_id ON logs(instance_id, level, id DESC);

        CREATE TABLE IF NOT EXISTS mcp_audit_logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            ts INTEGER NOT NULL,
            token_id TEXT NOT NULL,
            token_name TEXT NOT NULL,
            tool_name TEXT NOT NULL,
            instance_id TEXT NOT NULL DEFAULT 'default',
            ok INTEGER NOT NULL DEFAULT 1,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            error_msg TEXT NOT NULL DEFAULT ''
        );

        CREATE INDEX IF NOT EXISTS idx_mcp_audit_id ON mcp_audit_logs(id DESC);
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
                    DbWrite::Traffic {
                        instance_id,
                        ts,
                        up,
                        down,
                        date,
                    } => {
                        let min_ts = (ts / 60) * 60;
                        let _ = conn.execute(
                            "INSERT INTO traffic_sec (instance_id, ts, up, down) VALUES (?1, ?2, ?3, ?4)
                             ON CONFLICT(instance_id, ts) DO UPDATE SET up = excluded.up, down = excluded.down",
                            params![instance_id, ts, up as i64, down as i64],
                        );
                        let _ = conn.execute(
                            "INSERT INTO traffic_min (instance_id, ts, up, down, samples) VALUES (?1, ?2, ?3, ?4, 1)
                             ON CONFLICT(instance_id, ts) DO UPDATE SET
                               up = up + excluded.up,
                               down = down + excluded.down,
                               samples = samples + 1",
                            params![instance_id, min_ts, up as i64, down as i64],
                        );
                        let _ = conn.execute(
                            "INSERT INTO traffic_daily (instance_id, date, up, down) VALUES (?1, ?2, ?3, ?4)
                             ON CONFLICT(instance_id, date) DO UPDATE SET
                               up = up + excluded.up,
                               down = down + excluded.down",
                            params![instance_id, date, up as i64, down as i64],
                        );
                    }
                    DbWrite::Log {
                        instance_id,
                        ts,
                        level,
                        payload,
                    } => {
                        let _ = conn.execute(
                            "INSERT INTO logs (instance_id, ts, level, payload) VALUES (?1, ?2, ?3, ?4)",
                            params![instance_id, ts, level, payload],
                        );
                    }
                    DbWrite::ClearLogs { instance_id } => {
                        let _ = conn.execute(
                            "DELETE FROM logs WHERE instance_id = ?1",
                            params![instance_id],
                        );
                    }
                    DbWrite::McpAudit {
                        ts,
                        token_id,
                        token_name,
                        tool_name,
                        instance_id,
                        ok,
                        duration_ms,
                        error_msg,
                    } => {
                        let _ = conn.execute(
                            "INSERT INTO mcp_audit_logs (ts, token_id, token_name, tool_name, instance_id, ok, duration_ms, error_msg)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                            params![
                                ts,
                                token_id,
                                token_name,
                                tool_name,
                                instance_id,
                                if ok { 1i64 } else { 0i64 },
                                duration_ms as i64,
                                error_msg
                            ],
                        );
                    }
                    DbWrite::ClearMcpAudit => {
                        let _ = conn.execute("DELETE FROM mcp_audit_logs", []);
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
                        // Prune daily & logs per distinct instance_id
                        let inst_ids: Vec<String> = conn
                            .prepare("SELECT DISTINCT instance_id FROM traffic_daily UNION SELECT DISTINCT instance_id FROM logs")
                            .and_then(|mut s| {
                                let rows = s.query_map([], |r| r.get::<_, String>(0))?;
                                Ok(rows.filter_map(|r| r.ok()).collect())
                            })
                            .unwrap_or_default();
                        for iid in inst_ids {
                            let _ = conn.execute(
                                "DELETE FROM traffic_daily WHERE instance_id = ?1 AND date NOT IN (
                                   SELECT date FROM traffic_daily WHERE instance_id = ?1 ORDER BY date DESC LIMIT ?2
                                 )",
                                params![iid, RETENTION_DAYS],
                            );
                            let _ = conn.execute(
                                "DELETE FROM logs WHERE instance_id = ?1 AND level != 'debug' AND id NOT IN (
                                   SELECT id FROM logs WHERE instance_id = ?1 AND level != 'debug' ORDER BY id DESC LIMIT ?2
                                 )",
                                params![iid, MAX_INFO_LOGS],
                            );
                            let _ = conn.execute(
                                "DELETE FROM logs WHERE instance_id = ?1 AND level = 'debug' AND id NOT IN (
                                   SELECT id FROM logs WHERE instance_id = ?1 AND level = 'debug' ORDER BY id DESC LIMIT ?2
                                 )",
                                params![iid, MAX_DEBUG_LOGS],
                            );
                        }
                        let _ = conn.execute(
                            "DELETE FROM mcp_audit_logs WHERE id NOT IN (
                               SELECT id FROM mcp_audit_logs ORDER BY id DESC LIMIT ?1
                             )",
                            params![MAX_MCP_AUDIT_LOGS],
                        );
                    }
                    DbWrite::Checkpoint => {
                        if let Err(e) = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);") {
                            tracing::warn!("telemetry WAL checkpoint failed: {}", e);
                        }
                    }
                    DbWrite::Compact => {
                        if let Err(e) = conn.execute_batch("VACUUM;") {
                            tracing::warn!("telemetry VACUUM failed: {}", e);
                        }
                    }
                }
            }
        })
        .expect("spawn sqlite writer thread");
}

pub fn load_telemetry(db_path: PathBuf) -> SharedTelemetry {
    if let Err(e) = init_db(&db_path) {
        tracing::error!("SQLite init error on {:?}: {}", db_path, e);
    }
    let (tx, rx) = mpsc::unbounded_channel();
    spawn_db_writer(db_path.clone(), rx);
    Arc::new(TelemetryHandle {
        db_path,
        live: RwLock::new(HashMap::new()),
        tx,
    })
}

impl TelemetryHandle {
    fn open_ro(&self) -> rusqlite::Result<Connection> {
        let conn = Connection::open_with_flags(&self.db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let _ = conn.busy_timeout(std::time::Duration::from_secs(2));
        Ok(conn)
    }

    pub async fn get_live(&self, instance_id: &str) -> LiveSnapshot {
        self.live
            .read()
            .await
            .get(instance_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn query_traffic(&self, instance_id: &str, window: &str, now: i64) -> Vec<TrafficPoint> {
        let Ok(conn) = self.open_ro() else {
            return Vec::new();
        };
        let (sql, cutoff) = match window {
            "1m" => (
                "SELECT ts, up, down FROM traffic_sec WHERE instance_id = ?1 AND ts >= ?2 ORDER BY ts ASC",
                now - 60,
            ),
            "5m" => (
                "SELECT ts, up, down FROM traffic_sec WHERE instance_id = ?1 AND ts >= ?2 ORDER BY ts ASC",
                now - 300,
            ),
            "15m" => (
                "SELECT ts, up, down FROM traffic_sec WHERE instance_id = ?1 AND ts >= ?2 ORDER BY ts ASC",
                now - 900,
            ),
            "1h" => (
                "SELECT ts, up / MAX(samples, 1), down / MAX(samples, 1) FROM traffic_min WHERE instance_id = ?1 AND ts >= ?2 ORDER BY ts ASC",
                now - 3600,
            ),
            "6h" => (
                "SELECT ts, up / MAX(samples, 1), down / MAX(samples, 1) FROM traffic_min WHERE instance_id = ?1 AND ts >= ?2 ORDER BY ts ASC",
                now - 21600,
            ),
            "24h" => (
                "SELECT ts, up / MAX(samples, 1), down / MAX(samples, 1) FROM traffic_min WHERE instance_id = ?1 AND ts >= ?2 ORDER BY ts ASC",
                now - 86400,
            ),
            _ => (
                "SELECT ts, up, down FROM traffic_sec WHERE instance_id = ?1 AND ts >= ?2 ORDER BY ts ASC",
                now - 300,
            ),
        };
        let Ok(mut stmt) = conn.prepare(sql) else {
            return Vec::new();
        };
        stmt.query_map(params![instance_id, cutoff], |row| {
            Ok(TrafficPoint {
                ts: row.get(0)?,
                up: row.get::<_, i64>(1)?.max(0) as u64,
                down: row.get::<_, i64>(2)?.max(0) as u64,
            })
        })
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    pub fn query_daily(&self, instance_id: &str) -> Vec<DailyTraffic> {
        let Ok(conn) = self.open_ro() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT date, up, down FROM traffic_daily WHERE instance_id = ?1 ORDER BY date ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![instance_id], |row| {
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
        instance_id: &str,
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
        if let Ok(mut stmt) =
            conn.prepare("SELECT level, COUNT(*) FROM logs WHERE instance_id = ?1 GROUP BY level")
        {
            if let Ok(rows) = stmt.query_map(params![instance_id], |row| {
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
                "SELECT id, ts, level, payload FROM logs WHERE instance_id = ?1 AND level = ?2 AND payload LIKE ?3 ORDER BY id DESC LIMIT ?4",
                vec![
                    instance_id.to_string().into(),
                    level_filter.to_string().into(),
                    like.into(),
                    (limit as i64).into(),
                ],
            ),
            (true, false) => (
                "SELECT id, ts, level, payload FROM logs WHERE instance_id = ?1 AND level = ?2 ORDER BY id DESC LIMIT ?3",
                vec![
                    instance_id.to_string().into(),
                    level_filter.to_string().into(),
                    (limit as i64).into(),
                ],
            ),
            (false, true) => (
                "SELECT id, ts, level, payload FROM logs WHERE instance_id = ?1 AND payload LIKE ?2 ORDER BY id DESC LIMIT ?3",
                vec![
                    instance_id.to_string().into(),
                    like.into(),
                    (limit as i64).into(),
                ],
            ),
            (false, false) => (
                "SELECT id, ts, level, payload FROM logs WHERE instance_id = ?1 ORDER BY id DESC LIMIT ?2",
                vec![instance_id.to_string().into(), (limit as i64).into()],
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

    pub fn export_logs_text(&self, instance_id: &str) -> String {
        let Ok(conn) = self.open_ro() else {
            return String::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT ts, level, payload FROM logs WHERE instance_id = ?1 AND level != 'debug' ORDER BY id ASC",
        ) else {
            return String::new();
        };
        stmt.query_map(params![instance_id], |row| {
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

    pub fn clear_logs(&self, instance_id: &str) {
        let _ = self.tx.send(DbWrite::ClearLogs {
            instance_id: instance_id.to_string(),
        });
    }

    pub fn log_mcp_audit(
        &self,
        token_id: String,
        token_name: String,
        tool_name: String,
        instance_id: String,
        ok: bool,
        duration_ms: u64,
        error_msg: String,
    ) {
        let _ = self.tx.send(DbWrite::McpAudit {
            ts: now_ts(),
            token_id,
            token_name,
            tool_name,
            instance_id,
            ok,
            duration_ms,
            error_msg,
        });
    }

    pub fn query_mcp_audit(&self, limit: usize) -> Vec<McpAuditRecord> {
        let Ok(conn) = self.open_ro() else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, ts, token_id, token_name, tool_name, instance_id, ok, duration_ms, error_msg
             FROM mcp_audit_logs ORDER BY id DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![limit as i64], |row| {
            Ok(McpAuditRecord {
                id: row.get::<_, i64>(0)?.max(0) as u64,
                ts: row.get(1)?,
                token_id: row.get(2)?,
                token_name: row.get(3)?,
                tool_name: row.get(4)?,
                instance_id: row.get(5)?,
                ok: row.get::<_, i64>(6)? != 0,
                duration_ms: row.get::<_, i64>(7)?.max(0) as u64,
                error_msg: row.get(8)?,
            })
        })
        .map(|rows| rows.filter_map(|r| r.ok()).collect())
        .unwrap_or_default()
    }

    pub fn clear_mcp_audit(&self) {
        let _ = self.tx.send(DbWrite::ClearMcpAudit);
    }

    pub fn request_compact(&self) {
        let _ = self.tx.send(DbWrite::Checkpoint);
        let _ = self.tx.send(DbWrite::Compact);
    }

    pub fn db_file_sizes(&self) -> (u64, u64, u64) {
        let size_of = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        let mut wal_os = self.db_path.as_os_str().to_os_string();
        wal_os.push("-wal");
        let wal_path = PathBuf::from(wal_os);

        let mut shm_os = self.db_path.as_os_str().to_os_string();
        shm_os.push("-shm");
        let shm_path = PathBuf::from(shm_os);

        (size_of(&self.db_path), size_of(&wal_path), size_of(&shm_path))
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

async fn instance_controller_creds(state: &AppState, instance_id: &str) -> Option<(u16, String)> {
    let s = state.store.read().await;
    if let Some(inst) = s.instances.iter().find(|i| i.id == instance_id) {
        return Some((inst.controller_port, inst.controller_secret.clone()));
    }
    if instance_id == "default" {
        return Some((
            s.settings.controller_port,
            s.settings.controller_secret.clone(),
        ));
    }
    None
}

pub fn spawn_prune_task(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
        let mut ticks: u64 = 0;
        loop {
            ticker.tick().await;
            let _ = state.telemetry.tx.send(DbWrite::Prune { now: now_ts() });
            if ticks > 0 && ticks % 12 == 0 {
                let _ = state.telemetry.tx.send(DbWrite::Checkpoint);
            }
            ticks = ticks.wrapping_add(1);
        }
    });
}

pub async fn stop_instance_collectors(state: &AppState, instance_id: &str) {
    let handles = state.collector_handles.lock().await.remove(instance_id);
    if let Some(list) = handles {
        for h in list {
            h.abort();
        }
    }
    if let Some(live) = state.telemetry.live.write().await.get_mut(instance_id) {
        live.ws_connected = false;
        live.current_up = 0;
        live.current_down = 0;
    }
}

pub async fn spawn_instance_collectors(state: AppState, instance_id: String) {
    stop_instance_collectors(&state, &instance_id).await;

    let mut handles = Vec::with_capacity(4);

    // 1. Traffic WS collector -> SQLite
    {
        let st = state.clone();
        let iid = instance_id.clone();
        handles.push(tokio::spawn(async move {
            loop {
                let Some((port, secret)) = instance_controller_creds(&st, &iid).await else {
                    break;
                };
                let url = format!(
                    "ws://127.0.0.1:{}/traffic?token={}",
                    port,
                    urlencoding::encode(&secret)
                );
                if let Ok(req) = url.into_client_request() {
                    if let Ok((ws, _)) = connect_async(req).await {
                        {
                            let mut map = st.telemetry.live.write().await;
                            map.entry(iid.clone()).or_default().ws_connected = true;
                        }
                        let (_, mut rx) = ws.split();
                        while let Some(Ok(msg)) = rx.next().await {
                            if let Message::Text(txt) = msg {
                                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) {
                                    let up = v["up"].as_u64().unwrap_or(0);
                                    let down = v["down"].as_u64().unwrap_or(0);
                                    {
                                        let mut map = st.telemetry.live.write().await;
                                        let e = map.entry(iid.clone()).or_default();
                                        e.current_up = up;
                                        e.current_down = down;
                                    }
                                    let _ = st.telemetry.tx.send(DbWrite::Traffic {
                                        instance_id: iid.clone(),
                                        ts: now_ts(),
                                        up,
                                        down,
                                        date: today_key(),
                                    });
                                }
                            }
                        }
                        if let Some(e) = st.telemetry.live.write().await.get_mut(&iid) {
                            e.ws_connected = false;
                        }
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        }));
    }

    // 2. Connections WS collector (top-12 snapshot only in RAM)
    {
        let st = state.clone();
        let iid = instance_id.clone();
        handles.push(tokio::spawn(async move {
            loop {
                let Some((port, secret)) = instance_controller_creds(&st, &iid).await else {
                    break;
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
                                    let mut hosts: HashMap<String, (u64, u64, usize)> =
                                        HashMap::new();
                                    let mut nodes: HashMap<String, (u64, u64, usize)> =
                                        HashMap::new();
                                    let mut rules: HashMap<String, (u64, u64, usize)> =
                                        HashMap::new();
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
                                                if let Some(node) =
                                                    chains.first().and_then(|x| x.as_str())
                                                {
                                                    let ne =
                                                        nodes.entry(node.to_string()).or_default();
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
                                    let mut map = st.telemetry.live.write().await;
                                    let live = map.entry(iid.clone()).or_default();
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
        }));
    }

    // 3. Memory WS collector
    {
        let st = state.clone();
        let iid = instance_id.clone();
        handles.push(tokio::spawn(async move {
            loop {
                let Some((port, secret)) = instance_controller_creds(&st, &iid).await else {
                    break;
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
                                        let mut map = st.telemetry.live.write().await;
                                        map.entry(iid.clone()).or_default().memory_inuse = inuse;
                                    }
                                }
                            }
                        }
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        }));
    }

    // 4. Logs WS collector -> SQLite
    {
        let st = state.clone();
        let iid = instance_id.clone();
        handles.push(tokio::spawn(async move {
            loop {
                let Some((port, secret)) = instance_controller_creds(&st, &iid).await else {
                    break;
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
                                        let _ = st.telemetry.tx.send(DbWrite::Log {
                                            instance_id: iid.clone(),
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
        }));
    }

    state.collector_handles.lock().await.insert(instance_id, handles);
}
