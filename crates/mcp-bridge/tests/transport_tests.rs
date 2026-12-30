use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use canvas_ir::{demo_canvas, Workspace};
use mcp_bridge::transport::{start_bridge, BridgeConfig, BridgeEndpoints};
use serde_json::{json, Value};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

struct TempSocket {
    path: PathBuf,
}

impl TempSocket {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time after epoch")
            .as_nanos();
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "agent-whiteboard-test-{}-{nanos}-{id}.sock",
            std::process::id()
        ));
        Self { path }
    }
}

impl Drop for TempSocket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn start_test_bridge() -> (
    TempSocket,
    BridgeEndpoints,
    Arc<RwLock<Workspace>>,
    Arc<AtomicUsize>,
) {
    let temp = TempSocket::new();
    let workspace = Workspace::new_with_default_project(
        canvas_ir::DEFAULT_PROJECT_NAME,
        "/tmp/aw-test-project",
        demo_canvas(),
    );
    let state = Arc::new(RwLock::new(workspace));
    let counter = Arc::new(AtomicUsize::new(0));
    let counter_clone = Arc::clone(&counter);
    let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        counter_clone.fetch_add(1, Ordering::SeqCst);
    });
    let endpoints = start_bridge(
        Arc::clone(&state),
        notify,
        BridgeConfig {
            socket_path: Some(temp.path.clone()),
            http_port: Some(0),
        },
    )
    .expect("bridge should start");
    (temp, endpoints, state, counter)
}

fn connect_unix(path: &Path) -> (UnixStream, BufReader<UnixStream>) {
    let writer = UnixStream::connect(path).expect("connect unix socket");
    writer
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    writer
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let reader_stream = writer.try_clone().unwrap();
    reader_stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    (writer, BufReader::new(reader_stream))
}

fn unix_request(
    writer: &mut UnixStream,
    reader: &mut BufReader<UnixStream>,
    request: &Value,
) -> Value {
    writer.write_all(request.to_string().as_bytes()).unwrap();
    writer.write_all(b"\n").unwrap();
    writer.flush().unwrap();

    let mut line = String::new();
    let read = reader.read_line(&mut line).expect("read unix socket line");
    assert!(read > 0, "unix socket closed before responding");
    serde_json::from_str(&line).expect("response is valid JSON")
}

struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl HttpResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|err| panic!("invalid JSON body {:?}: {err}", self.body))
    }
}

fn parse_http_response(raw: &[u8]) -> HttpResponse {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .expect("HTTP response contains header terminator");
    let mut lines = head.split("\r\n");
    let status_line = lines.next().expect("HTTP response has status line");
    let mut status_parts = status_line.split_whitespace();
    let version = status_parts.next().expect("HTTP version");
    assert!(version.starts_with("HTTP/1."), "unexpected status line: {status_line}");
    let status: u16 = status_parts
        .next()
        .expect("HTTP status code")
        .parse()
        .expect("numeric HTTP status code");
    let headers = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    HttpResponse {
        status,
        headers,
        body: body.to_string(),
    }
}

fn http_request(addr: SocketAddr, method: &str, path: &str, body: Option<&str>) -> HttpResponse {
    let mut stream = TcpStream::connect(addr).expect("connect HTTP bridge");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let body_bytes = body.unwrap_or("").as_bytes();
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\n");
    if body.is_some() {
        request.push_str("Content-Type: application/json\r\n");
    }
    request.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body_bytes.len()
    ));
    stream.write_all(request.as_bytes()).unwrap();
    stream.write_all(body_bytes).unwrap();
    stream.flush().unwrap();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    parse_http_response(&raw)
}

#[test]
fn start_bridge_returns_endpoints_with_ephemeral_http_port() {
    let (_temp, endpoints, _state, _counter) = start_test_bridge();

    assert!(endpoints.socket_path.exists());
    assert_eq!(endpoints.http_addr.ip().to_string(), "127.0.0.1");
    assert_ne!(endpoints.http_addr.port(), 0);
}

#[test]
fn unix_socket_round_trip_initializes_lists_tools_and_applies_patch() {
    let (_temp, endpoints, state, counter) = start_test_bridge();
    let (mut writer, mut reader) = connect_unix(&endpoints.socket_path);

    let initialize = unix_request(
        &mut writer,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        }),
    );
    assert_eq!(initialize["id"], 1);
    assert_eq!(initialize["result"]["serverInfo"]["name"], "agent-whiteboard");

    writer
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .unwrap();
    writer.flush().unwrap();

    let ping = unix_request(
        &mut writer,
        &mut reader,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }),
    );
    assert_eq!(ping["id"], 2);

    let tools_list = unix_request(
        &mut writer,
        &mut reader,
        &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
    );
    let tools = tools_list["result"]["tools"]
        .as_array()
        .expect("tools/list returns an array");
    assert_eq!(tools.len(), 9);

    let patch = unix_request(
        &mut writer,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "apply_flowchart_patch",
                "arguments": {
                    "add_nodes": [{ "kind": "Task", "label": "Transport node" }]
                }
            }
        }),
    );
    assert!(patch.get("error").is_none(), "unexpected error: {patch}");
    assert_eq!(patch["result"]["isError"], false);
    let outcome_text = patch["result"]["content"][0]["text"]
        .as_str()
        .expect("tool result text");
    let outcome: Value = serde_json::from_str(outcome_text).expect("outcome is JSON");
    let new_id = outcome["added_nodes"][0]
        .as_str()
        .expect("added node id")
        .to_string();

    {
        let guard = state.read().unwrap();
        let canvas = guard.active_canvas().expect("active canvas");
        assert!(canvas.flowchart.nodes.iter().any(|node| node.id == new_id));
    }
    assert_eq!(counter.load(Ordering::SeqCst), 1);
}

#[test]
fn http_round_trip_handles_mcp_and_health() {
    let (_temp, endpoints, _state, _counter) = start_test_bridge();

    let init_response = http_request(
        endpoints.http_addr,
        "POST",
        "/mcp",
        Some(
            &json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {}
            })
            .to_string(),
        ),
    );
    assert_eq!(init_response.status, 200);
    assert_eq!(init_response.header("Content-Type"), Some("application/json"));
    assert_eq!(init_response.header("Connection"), Some("close"));
    assert!(init_response.header("Content-Length").is_some());
    let init_json = init_response.json();
    assert_eq!(init_json["id"], 1);
    assert_eq!(init_json["result"]["serverInfo"]["name"], "agent-whiteboard");

    let state_response = http_request(
        endpoints.http_addr,
        "POST",
        "/mcp",
        Some(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": { "name": "get_canvas_state", "arguments": {} }
            })
            .to_string(),
        ),
    );
    assert_eq!(state_response.status, 200);
    let state_json = state_response.json();
    assert_eq!(state_json["result"]["isError"], false);
    let canvas_text = state_json["result"]["content"][0]["text"]
        .as_str()
        .expect("canvas state text");
    let canvas: Value = serde_json::from_str(canvas_text).expect("canvas state is JSON");
    assert!(canvas.get("flowchart").is_some());
    assert!(canvas.get("sequence").is_some());

    let health = http_request(endpoints.http_addr, "GET", "/health", None);
    assert_eq!(health.status, 200);
    assert_eq!(health.header("Content-Type"), Some("text/plain"));
    assert_eq!(health.header("Connection"), Some("close"));
    assert_eq!(health.body, "ok");
}

#[test]
fn http_handles_notifications_batches_parse_errors_options_and_unknown_routes() {
    let (_temp, endpoints, _state, _counter) = start_test_bridge();

    let notification = http_request(
        endpoints.http_addr,
        "POST",
        "/mcp",
        Some(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
    );
    assert_eq!(notification.status, 202);
    assert!(notification.body.is_empty());
    assert_eq!(notification.header("Content-Length"), Some("0"));

    let batch = http_request(
        endpoints.http_addr,
        "POST",
        "/mcp",
        Some(
            &json!([
                { "jsonrpc": "2.0", "id": "a", "method": "ping" },
                { "jsonrpc": "2.0", "method": "notifications/initialized" },
                { "jsonrpc": "2.0", "id": "b", "method": "tools/list" }
            ])
            .to_string(),
        ),
    );
    assert_eq!(batch.status, 200);
    let batch_json = batch.json();
    let responses = batch_json.as_array().expect("batch response array");
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["id"], "a");
    assert_eq!(responses[1]["id"], "b");
    assert_eq!(responses[1]["result"]["tools"].as_array().unwrap().len(), 9);

    let notifications_only = http_request(
        endpoints.http_addr,
        "POST",
        "/mcp",
        Some(
            &json!([{ "jsonrpc": "2.0", "method": "notifications/initialized" }]).to_string(),
        ),
    );
    assert_eq!(notifications_only.status, 202);
    assert!(notifications_only.body.is_empty());

    let parse_error = http_request(endpoints.http_addr, "POST", "/mcp", Some("{ not json"));
    assert_eq!(parse_error.status, 400);
    let parse_json = parse_error.json();
    assert_eq!(parse_json["id"], Value::Null);
    assert_eq!(parse_json["error"]["code"], -32700);

    let options = http_request(endpoints.http_addr, "OPTIONS", "/anything", None);
    assert_eq!(options.status, 204);
    assert_eq!(options.header("Access-Control-Allow-Origin"), Some("*"));
    assert_eq!(
        options.header("Access-Control-Allow-Headers"),
        Some("content-type, mcp-session-id")
    );
    assert_eq!(
        options.header("Access-Control-Allow-Methods"),
        Some("POST, GET, OPTIONS")
    );
    assert_eq!(options.header("Content-Length"), Some("0"));

    let not_found = http_request(endpoints.http_addr, "GET", "/nope", None);
    assert_eq!(not_found.status, 404);
    assert_eq!(not_found.header("Connection"), Some("close"));
}

#[test]
fn stdio_bridge_relays_requests_and_skips_notification_response() {
    let (_temp, endpoints, _state, _counter) = start_test_bridge();

    let mut child = Command::new(env!("CARGO_BIN_EXE_agent-whiteboard-mcp"))
        .env("AGENT_WHITEBOARD_SOCKET", &endpoints.socket_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn agent-whiteboard-mcp");

    let mut stdin = child.stdin.take().expect("child stdin");
    let stdout = child.stdout.take().expect("child stdout");

    let initialize_line =
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }).to_string();
    let tools_line = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string();
    let input = format!(
        "{initialize_line}\n{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}\n\n{tools_line}\n"
    );
    stdin.write_all(input.as_bytes()).unwrap();
    stdin.flush().unwrap();

    let (tx, rx) = mpsc::channel::<String>();
    let reader_handle = std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let first_response = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("first stdio response");
    let second_response = rx
        .recv_timeout(Duration::from_secs(10))
        .expect("second stdio response");

    let first_json: Value =
        serde_json::from_str(first_response.trim()).expect("first stdio response is JSON");
    let second_json: Value =
        serde_json::from_str(second_response.trim()).expect("second stdio response is JSON");

    assert_eq!(first_json["id"], 1);
    assert_eq!(
        first_json["result"]["serverInfo"]["name"],
        "agent-whiteboard"
    );
    assert_eq!(second_json["id"], 2);
    assert_eq!(
        second_json["result"]["tools"].as_array().unwrap().len(),
        9
    );

    let _ = child.kill();
    let _ = child.wait();
    drop(stdin);
    let _ = reader_handle.join();
}
