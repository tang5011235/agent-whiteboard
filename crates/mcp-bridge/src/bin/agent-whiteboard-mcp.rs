use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use serde_json::Value;

const PARSE_ERROR: &str =
    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}"#;

fn main() {
    let socket_path = std::env::var_os("AGENT_WHITEBOARD_SOCKET")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(mcp_bridge::transport::default_socket_path);

    let stream = match UnixStream::connect(&socket_path) {
        Ok(stream) => stream,
        Err(err) => {
            eprintln!(
                "agent-whiteboard-mcp: cannot connect to the Agent Whiteboard app at {}: {}. Start the app first (it hosts the bridge).",
                socket_path.display(),
                err
            );
            std::process::exit(1);
        }
    };

    let mut socket_writer = match stream.try_clone() {
        Ok(clone) => clone,
        Err(err) => {
            eprintln!("agent-whiteboard-mcp: failed to clone socket handle: {err}");
            std::process::exit(1);
        }
    };
    let mut socket_reader = BufReader::new(stream);

    let stdin = io::stdin();
    let mut stdin_reader = BufReader::new(stdin.lock());
    let stdout = io::stdout();
    let mut stdout_writer = stdout.lock();

    let mut line = String::new();
    loop {
        line.clear();
        match stdin_reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err) => {
                eprintln!("agent-whiteboard-mcp: failed to read stdin: {err}");
                std::process::exit(1);
            }
        }

        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let message: Value = match serde_json::from_str(trimmed) {
            Ok(message) => message,
            Err(_) => {
                if write_stdout_line(&mut stdout_writer, PARSE_ERROR).is_err() {
                    std::process::exit(1);
                }
                continue;
            }
        };

        let expects_response = message_needs_response(&message);

        let write_result = socket_writer
            .write_all(trimmed.as_bytes())
            .and_then(|()| socket_writer.write_all(b"\n"))
            .and_then(|()| socket_writer.flush());
        if let Err(err) = write_result {
            eprintln!(
                "agent-whiteboard-mcp: cannot write to the Agent Whiteboard app at {}: {err}",
                socket_path.display()
            );
            std::process::exit(1);
        }

        if !expects_response {
            continue;
        }

        let mut response = String::new();
        match socket_reader.read_line(&mut response) {
            Ok(0) => {
                eprintln!(
                    "agent-whiteboard-mcp: connection to the Agent Whiteboard app at {} closed unexpectedly",
                    socket_path.display()
                );
                std::process::exit(1);
            }
            Ok(_) => {}
            Err(err) => {
                eprintln!(
                    "agent-whiteboard-mcp: cannot read response from the Agent Whiteboard app at {}: {err}",
                    socket_path.display()
                );
                std::process::exit(1);
            }
        }

        let response = response.trim_end_matches(['\r', '\n']);
        if write_stdout_line(&mut stdout_writer, response).is_err() {
            std::process::exit(1);
        }
    }
}

fn message_needs_response(message: &Value) -> bool {
    match message {
        Value::Object(object) => object
            .get("id")
            .map(|id| !id.is_null())
            .unwrap_or(false),
        Value::Array(items) => items.iter().any(message_needs_response),
        _ => true,
    }
}

fn write_stdout_line(writer: &mut impl Write, line: &str) -> io::Result<()> {
    writer.write_all(line.as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}
