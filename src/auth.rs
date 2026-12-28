use crate::config::{now_ts, AuthStore, DataPaths, SessionRecord};
use crate::state::AppState;
use anyhow::{anyhow, Result};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use rand::{distributions::Alphanumeric, Rng};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use uuid::Uuid;

pub const SESSION_COOKIE: &str = "cvw_session";
pub const SESSION_TTL_SECS: i64 = 30 * 24 * 3600;

pub fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut rand::rngs::OsRng);
    let argon2 = Argon2::default();
    let hash = argon2
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!("hash password failed: {}", e))?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    let parsed = match PasswordHash::new(hash) {
        Ok(p) => p,
        Err(_) => return false,
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn generate_token() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

pub fn load_or_init_auth(paths: &DataPaths) -> Result<AuthStore> {
    let p = paths.auth_file();
    if p.exists() {
        let raw = fs::read_to_string(&p)?;
        let mut auth: AuthStore = serde_json::from_str(&raw)?;
        let now = now_ts();
        auth.sessions.retain(|s| s.expires_at > now);
        paths.save_auth(&auth)?;
        return Ok(auth);
    }

    let username = std::env::var("CVW_ADMIN_USER").unwrap_or_else(|_| "admin".to_string());
    let password = std::env::var("CVW_ADMIN_PASSWORD").unwrap_or_else(|_| {
        rand::thread_rng()
            .sample_iter(&Alphanumeric)
            .take(16)
            .map(char::from)
            .collect()
    });
    let auth = AuthStore {
        username: username.clone(),
        password_hash: hash_password(&password)?,
        sessions: Vec::new(),
    };
    paths.save_auth(&auth)?;

    let creds_file = paths.init_creds_file();
    let creds_text = format!(
        "username={}\npassword={}\ncreated_at={}\n",
        username,
        password,
        chrono::Local::now().to_rfc3339()
    );
    fs::write(&creds_file, creds_text)?;
    let _ = fs::set_permissions(&creds_file, fs::Permissions::from_mode(0o600));
    tracing::info!("Initialized admin credentials in {:?}", creds_file);
    Ok(auth)
}

pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        if let Ok(s) = val.to_str() {
            for part in s.split(';') {
                let part = part.trim();
                if let Some((k, v)) = part.split_once('=') {
                    if k.trim() == name && !v.trim().is_empty() {
                        return Some(v.trim().to_string());
                    }
                }
            }
        }
    }
    None
}

pub fn extract_session_token(headers: &HeaderMap) -> Option<String> {
    if let Some(c) = extract_cookie(headers, SESSION_COOKIE) {
        return Some(c);
    }
    if let Some(auth) = headers.get(header::AUTHORIZATION) {
        if let Ok(s) = auth.to_str() {
            if let Some(tok) = s.strip_prefix("Bearer ") {
                if !tok.trim().is_empty() {
                    return Some(tok.trim().to_string());
                }
            }
        }
    }
    None
}

pub fn make_session_cookie(token: &str) -> String {
    format!(
        "{}={}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax",
        SESSION_COOKIE, token, SESSION_TTL_SECS
    )
}

pub fn clear_session_cookie() -> String {
    format!(
        "{}=; Path=/; Max-Age=0; HttpOnly; SameSite=Lax",
        SESSION_COOKIE
    )
}

pub async fn create_session(
    state: &AppState,
    user_agent: String,
    remote_ip: String,
) -> Result<(String, SessionRecord)> {
    let token = generate_token();
    let now = now_ts();
    let rec = SessionRecord {
        id: Uuid::new_v4().to_string(),
        token_hash: hash_token(&token),
        created_at: now,
        expires_at: now + SESSION_TTL_SECS,
        last_seen_at: now,
        user_agent,
        remote_ip,
    };
    let mut auth = state.auth.write().await;
    auth.sessions.retain(|s| s.expires_at > now);
    auth.sessions.push(rec.clone());
    if auth.sessions.len() > 25 {
        let drop_count = auth.sessions.len() - 25;
        auth.sessions.drain(0..drop_count);
    }
    state.paths.save_auth(&auth)?;
    Ok((token, rec))
}

pub async fn validate_token(state: &AppState, token: &str) -> Option<String> {
    let target_hash = hash_token(token);
    let now = now_ts();
    let mut auth = state.auth.write().await;
    if let Some(sess) = auth
        .sessions
        .iter_mut()
        .find(|s| s.token_hash == target_hash && s.expires_at > now)
    {
        sess.last_seen_at = now;
        let sid = sess.id.clone();
        // Save occasionally (avoid disk write on every WS/API ping)
        return Some(sid);
    }
    None
}

pub async fn require_auth(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    if matches!(
        path.as_str(),
        "/health"
            | "/auth/login"
            | "/auth/status"
            | "/auth/logout"
            | "/api/health"
            | "/api/auth/login"
            | "/api/auth/status"
            | "/api/auth/logout"
    ) {
        return next.run(req).await;
    }

    if let Some(token) = extract_session_token(req.headers()) {
        if let Some(sid) = validate_token(&state, &token).await {
            req.extensions_mut().insert(sid);
            return next.run(req).await;
        }
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "unauthorized" })),
    )
        .into_response()
}
