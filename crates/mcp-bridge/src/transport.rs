use std::fs::Permissions;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use canvas_ir::Workspace;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UnixListener, UnixStream};

use crate::server::McpServer;

const DEFAULT_HTTP_PORT: u16 = 47653;
const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;

#[derive(Default)]
pub struct BridgeConfig {
    pub socket_path: Option<PathBuf>,
    pub http_port: Option<u16>,
}

pub struct BridgeEndpoints {
    pub socket_path: PathBuf,
    pub http_addr: SocketAddr,
}

pub fn default_socket_path() -> PathBuf {
    if let Some(override_path) =
        std::env::var_os("AGENT_WHITEBOARD_SOCKET").filter(|value| !value.is_empty())
    {
        return PathBuf::from(override_path);
    }

    if let Some(runtime_dir) =
        std::env::var_os("XDG_RUNTIME_DIR").filter(|value| !value.is_empty())
    {
        return PathBuf::from(runtime_dir).join("agent-whiteboard.sock");
    }

    std::env::temp_dir().join("agent-whiteboard.sock")
}

pub fn start_bridge(
    state: Arc<RwLock<Workspace>>,
    notify: Arc<dyn Fn() + Send + Sync>,
    config: BridgeConfig,
) -> Result<BridgeEndpoints, String> {
    let socket_path = config.socket_path.unwrap_or_else(default_socket_path);
    let http_port = config.http_port;

    match std::fs::symlink_metadata(&socket_path) {
        Ok(_) => {
            std::fs::remove_file(&socket_path).map_err(|err| {
                format!(
                    "failed to remove stale socket {}: {err}",
                    socket_path.display()
                )
            })?;
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            return Err(format!(
                "failed to inspect socket path {}: {err}",
                socket_path.display()
            ));
        }
    }

    let (tx, rx) = mpsc::channel::<Result<BridgeEndpoints, String>>();

    std::thread::Builder::new()
        .name("mcp-bridge".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Runtime::new() {
                Ok(runtime) => runtime,
                Err(err) => {
                    let _ = tx.send(Err(format!("failed to start tokio runtime: {err}")));
                    return;
                }
            };

            runtime.block_on(async move {
                let unix_listener = match UnixListener::bind(&socket_path) {
                    Ok(listener) => listener,
                    Err(err) => {
                        let _ = tx.send(Err(format!(
                            "failed to bind unix socket {}: {err}",
                            socket_path.display()
                        )));
                        return;
                    }
                };
                let _ = std::fs::set_permissions(&socket_path, Permissions::from_mode(0o600));

                let tcp_listener = match bind_http_listener(http_port).await {
                    Ok(listener) => listener,
                    Err(err) => {
                        let _ = std::fs::remove_file(&socket_path);
                        let _ = tx.send(Err(err));
                        return;
                    }
                };
                let http_addr = match tcp_listener.local_addr() {
                    Ok(addr) => addr,
                    Err(err) => {
                        let _ = std::fs::remove_file(&socket_path);
                        let _ = tx.send(Err(format!(
                            "failed to read HTTP listener address: {err}"
                        )));
                        return;
                    }
                };

                let _ = tx.send(Ok(BridgeEndpoints {
                    socket_path: socket_path.clone(),
                    http_addr,
                }));

                let server = Arc::new(McpServer::new(state, notify));
                tokio::join!(
                    run_unix_accept_loop(unix_listener, Arc::clone(&server)),
                    run_http_accept_loop(tcp_listener, server),
                );
            });
        })
        .map_err(|err| format!("failed to spawn mcp-bridge thread: {err}"))?;

    match rx.recv_timeout(STARTUP_TIMEOUT) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => {
            Err("timed out waiting for mcp-bridge to start".to_string())
        }
        Err(RecvTimeoutError::Disconnected) => {
            Err("mcp-bridge thread exited before binding listeners".to_string())
        }
    }
}

fn resolve_http_port(configured: Option<u16>) -> u16 {
    if let Some(port) = configured {
        return port;
    }
    std::env::var("AGENT_WHITEBOARD_HTTP_PORT")
        .ok()
        .and_then(|value| value.trim().parse::<u16>().ok())
        .unwrap_or(DEFAULT_HTTP_PORT)
}

async fn bind_http_listener(configured_port: Option<u16>) -> Result<TcpListener, String> {
    let port = resolve_http_port(configured_port);
    match TcpListener::bind(("127.0.0.1", port)).await {
        Ok(listener) => Ok(listener),
        Err(first_err) => TcpListener::bind(("127.0.0.1", 0u16))
            .await
            .map_err(|fallback_err| {
                format!(
                    "failed to bind HTTP listener on 127.0.0.1:{port} ({first_err}) or 127.0.0.1:0 ({fallback_err})"
                )
            }),
    }
}

async fn run_unix_accept_loop(listener: UnixListener, server: Arc<McpServer>) {
    loop {
        match listener.accept().await {
            Ok((stream, _addr)) => {
                let server = Arc::clone(&server);
                tokio::spawn(async move {
                    handle_unix_connection(stream, server).await;
                });
            }
            Err(err) => {
                eprintln!("mcp-bridge: unix socket accept failed: {err}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

async fn handle_unix_connection(stream: UnixStream, server: Arc<McpServer>) {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => {
                let Some(response) = server.handle_line(&line) else {
                    continue;
                };
                if writer.write_all(response.as_bytes()).await.is_err()
                    || writer.write_all(b"\n").await.is_err()
                    || writer.flush().await.is_err()
                {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => break,
        }
    }
}

async fn run_http_accept_loop(listener: TcpListener, server: Arc<McpServer>) {
    loop {
        match listener.accept().await {
            Ok((stream, _addr)) => {
                let server = Arc::clone(&server);
                tokio::spawn(async move {
                    handle_http_connection(stream, server).await;
                });
            }
            Err(err) => {
                eprintln!("mcp-bridge: HTTP accept failed: {err}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
}

struct HttpRequestHead {
    method: String,
    target: String,
    content_length: usize,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|window| window == b"\r\n\r\n")
}

fn parse_request_head(head: &str) -> Option<HttpRequestHead> {
    let mut lines = head.split("\r\n");
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let _version = parts.next()?;

    let mut content_length = 0usize;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().ok()?;
            }
        }
    }

    Some(HttpRequestHead {
        method,
        target,
        content_length,
    })
}

async fn handle_http_connection(mut stream: TcpStream, server: Arc<McpServer>) {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];

    let head_end = loop {
        if let Some(position) = find_header_end(&buf) {
            if position + 4 > MAX_HEAD_BYTES {
                send_http_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    Some("text/plain"),
                    &[],
                    b"request head too large",
                )
                .await;
                return;
            }
            break position;
        }
        if buf.len() > MAX_HEAD_BYTES {
            send_http_response(
                &mut stream,
                400,
                "Bad Request",
                Some("text/plain"),
                &[],
                b"request head too large",
            )
            .await;
            return;
        }
        match stream.read(&mut chunk).await {
            Ok(0) => return,
            Ok(read) => buf.extend_from_slice(&chunk[..read]),
            Err(_) => return,
        }
    };

    let head_text = String::from_utf8_lossy(&buf[..head_end]);
    let Some(head) = parse_request_head(&head_text) else {
        send_http_response(
            &mut stream,
            400,
            "Bad Request",
            Some("text/plain"),
            &[],
            b"malformed request",
        )
        .await;
        return;
    };

    if head.content_length > MAX_BODY_BYTES {
        send_http_response(
            &mut stream,
            413,
            "Payload Too Large",
            Some("text/plain"),
            &[],
            b"request body too large",
        )
        .await;
        return;
    }

    let leftover = &buf[head_end + 4..];
    let mut body = Vec::with_capacity(head.content_length);
    let initial = leftover.len().min(head.content_length);
    body.extend_from_slice(&leftover[..initial]);
    while body.len() < head.content_length {
        let remaining = head.content_length - body.len();
        let mut body_chunk = vec![0u8; remaining.min(64 * 1024)];
        match stream.read(&mut body_chunk).await {
            Ok(0) => {
                send_http_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    Some("text/plain"),
                    &[],
                    b"incomplete request body",
                )
                .await;
                return;
            }
            Ok(read) => body.extend_from_slice(&body_chunk[..read]),
            Err(_) => return,
        }
    }

    let path = head.target.split('?').next().unwrap_or(head.target.as_str());
    match (head.method.as_str(), path) {
        ("OPTIONS", _) => {
            send_http_response(
                &mut stream,
                204,
                "No Content",
                None,
                &[
                    ("Access-Control-Allow-Origin", "*"),
                    (
                        "Access-Control-Allow-Headers",
                        "content-type, mcp-session-id",
                    ),
                    ("Access-Control-Allow-Methods", "POST, GET, OPTIONS"),
                ],
                b"",
            )
            .await;
        }
        ("GET", "/health") => {
            send_http_response(&mut stream, 200, "OK", Some("text/plain"), &[], b"ok").await;
        }
        ("POST", "/mcp") => {
            handle_mcp_post(&mut stream, &server, &body).await;
        }
        _ => {
            send_http_response(
                &mut stream,
                404,
                "Not Found",
                Some("text/plain"),
                &[],
                b"not found",
            )
            .await;
        }
    }
}

async fn handle_mcp_post(stream: &mut TcpStream, server: &McpServer, body: &[u8]) {
    match serde_json::from_slice::<Value>(body) {
        Err(_) => {
            let error = json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": {
                    "code": -32700,
                    "message": "Parse error"
                }
            });
            let text = error.to_string();
            send_http_response(
                stream,
                400,
                "Bad Request",
                Some("application/json"),
                &[],
                text.as_bytes(),
            )
            .await;
        }
        Ok(Value::Array(messages)) => {
            let responses: Vec<Value> = messages
                .iter()
                .filter_map(|message| server.handle_message(message))
                .collect();
            if responses.is_empty() {
                send_http_response(stream, 202, "Accepted", None, &[], b"").await;
            } else {
                let text = Value::Array(responses).to_string();
                send_http_response(
                    stream,
                    200,
                    "OK",
                    Some("application/json"),
                    &[],
                    text.as_bytes(),
                )
                .await;
            }
        }
        Ok(message) => match server.handle_message(&message) {
            Some(response) => {
                let text = response.to_string();
                send_http_response(
                    stream,
                    200,
                    "OK",
                    Some("application/json"),
                    &[],
                    text.as_bytes(),
                )
                .await;
            }
            None => {
                send_http_response(stream, 202, "Accepted", None, &[], b"").await;
            }
        },
    }
}

async fn send_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: Option<&str>,
    headers: &[(&str, &str)],
    body: &[u8],
) {
    let mut response = format!("HTTP/1.1 {status} {reason}\r\n");
    if let Some(content_type) = content_type {
        response.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    for (name, value) in headers {
        response.push_str(&format!("{name}: {value}\r\n"));
    }
    response.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));

    let _ = stream.write_all(response.as_bytes()).await;
    if !body.is_empty() {
        let _ = stream.write_all(body).await;
    }
    let _ = stream.flush().await;
    let _ = stream.shutdown().await;
}
