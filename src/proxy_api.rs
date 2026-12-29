use crate::state::AppState;
use axum::{
    body::Body,
    extract::{
        ws::{Message as AxumMsg, WebSocket, WebSocketUpgrade},
        Path, Query, State,
    },
    http::{header, HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    Json,
};
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message as TungMsg},
};

async fn resolve_instance_controller(
    state: &AppState,
    instance_id: &str,
) -> Option<(u16, String)> {
    let store = state.store.read().await;
    if let Some(inst) = store.instances.iter().find(|i| i.id == instance_id) {
        return Some((inst.controller_port, inst.controller_secret.clone()));
    }
    if instance_id == "default" {
        return Some((
            store.settings.controller_port,
            store.settings.controller_secret.clone(),
        ));
    }
    None
}

fn split_instance_query(raw_query: Option<&str>) -> (String, String) {
    let mut instance_id = "default".to_string();
    let mut forwarded = Vec::new();
    if let Some(q) = raw_query {
        for part in q.split('&') {
            if part.is_empty() {
                continue;
            }
            if let Some((k, v)) = part.split_once('=') {
                if k == "instance" {
                    let decoded = urlencoding::decode(v).unwrap_or_else(|_| v.into());
                    if !decoded.trim().is_empty() {
                        instance_id = decoded.trim().to_string();
                    }
                    continue;
                }
            }
            forwarded.push(part);
        }
    }
    let qs = if forwarded.is_empty() {
        String::new()
    } else {
        format!("?{}", forwarded.join("&"))
    };
    (instance_id, qs)
}

pub async fn proxy_http(
    State(state): State<AppState>,
    Path(path): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let (instance_id, query) = split_instance_query(uri.query());
    let Some((port, secret)) = resolve_instance_controller(&state, &instance_id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": format!("instance not found: {}", instance_id) })),
        )
            .into_response();
    };

    let target_url = format!("http://127.0.0.1:{}/{}{}", port, path, query);

    let req_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return (StatusCode::BAD_REQUEST, "invalid method").into_response(),
    };

    let mut req = state
        .http_client
        .request(req_method, &target_url)
        .bearer_auth(&secret);

    if let Some(ct) = headers.get(header::CONTENT_TYPE) {
        if let Ok(s) = ct.to_str() {
            req = req.header("Content-Type", s);
        }
    }
    if !body.is_empty() {
        req = req.body(body.to_vec());
    }

    match req.send().await {
        Ok(resp) => {
            let status = StatusCode::from_u16(resp.status().as_u16())
                .unwrap_or(StatusCode::BAD_GATEWAY);
            let content_type = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/json")
                .to_string();
            match resp.bytes().await {
                Ok(bytes) => Response::builder()
                    .status(status)
                    .header(header::CONTENT_TYPE, content_type)
                    .body(Body::from(bytes))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
                Err(e) => (
                    StatusCode::BAD_GATEWAY,
                    Json(serde_json::json!({ "error": e.to_string() })),
                )
                    .into_response(),
            }
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": format!("controller unreachable ({}): {}", instance_id, e) })),
        )
            .into_response(),
    }
}

pub async fn proxy_ws(
    State(state): State<AppState>,
    Path(path): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    ws: WebSocketUpgrade,
) -> Response {
    let instance_id = query
        .get("instance")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "default".to_string());

    let Some((port, secret)) = resolve_instance_controller(&state, &instance_id).await else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": format!("instance not found: {}", instance_id) })),
        )
            .into_response();
    };

    let mut qs_parts: Vec<String> = query
        .iter()
        .filter(|(k, _)| k.as_str() != "token" && k.as_str() != "instance")
        .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
        .collect();
    qs_parts.push(format!("token={}", urlencoding::encode(&secret)));
    let target = format!("ws://127.0.0.1:{}/{}?{}", port, path, qs_parts.join("&"));
    ws.on_upgrade(move |socket| handle_ws_bridge(socket, target))
}

async fn handle_ws_bridge(client: WebSocket, target_url: String) {
    let req = match target_url.into_client_request() {
        Ok(r) => r,
        Err(_) => return,
    };
    let (upstream, _) = match connect_async(req).await {
        Ok(pair) => pair,
        Err(e) => {
            tracing::debug!("WS upstream connect failed: {}", e);
            return;
        }
    };

    let (mut c_tx, mut c_rx) = client.split();
    let (mut u_tx, mut u_rx) = upstream.split();

    let u_to_c = async move {
        while let Some(Ok(msg)) = u_rx.next().await {
            match msg {
                TungMsg::Text(t) => {
                    if c_tx.send(AxumMsg::Text(t)).await.is_err() {
                        break;
                    }
                }
                TungMsg::Binary(b) => {
                    if c_tx.send(AxumMsg::Binary(b)).await.is_err() {
                        break;
                    }
                }
                TungMsg::Close(_) => break,
                _ => {}
            }
        }
    };

    let c_to_u = async move {
        while let Some(Ok(msg)) = c_rx.next().await {
            match msg {
                AxumMsg::Text(t) => {
                    if u_tx.send(TungMsg::Text(t)).await.is_err() {
                        break;
                    }
                }
                AxumMsg::Close(_) => break,
                _ => {}
            }
        }
    };

    tokio::select! {
        _ = u_to_c => {},
        _ = c_to_u => {},
    }
}
