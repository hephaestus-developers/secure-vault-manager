//! JSON-RPC over standard input and output, one message per line.
//!
//! Speaks both eras of the protocol: since 2026-07-28 every request says which version
//! it uses; before that, the client opened a session with `initialize`.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use svm_domain::JsonValue;

use super::tools;
use crate::backend::object;

const MODERN: [&str; 1] = ["2026-07-28"];
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2024-11-05"];
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";

const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const PARSE_ERROR: i32 = -32700;
const UNSUPPORTED_VERSION: i32 = -32022;

/// Requests answered at the same time; each may wait for the user.
const MAX_CALLS: usize = 8;

const INSTRUCTIONS: &str = "Secure Vault Manager keeps the user's secrets. These tools show \
what exists, never the values. To use secrets, run a command with an environment: it gets them \
as environment variables. The user approves each command in the desktop app, so keep commands \
short and easy to read, and expect calls to take up to a minute.";

struct RpcError {
    code: i32,
    message: String,
    data: Option<JsonValue>,
}

impl RpcError {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

fn strings(values: &[&str]) -> JsonValue {
    let mut arr = JsonValue::new_array();
    for value in values {
        arr.push(JsonValue::String((*value).to_string()));
    }
    arr
}

fn server_info() -> JsonValue {
    let mut info = object("name", "secure-vault-manager");
    let mut put = |key: &str, value: &str| info.insert(key, JsonValue::String(value.to_string()));
    put("title", "Secure Vault Manager");
    put("version", env!("CARGO_PKG_VERSION"));
    info
}

fn capabilities() -> JsonValue {
    let mut out = JsonValue::new_object();
    out.insert("tools", JsonValue::new_object());
    out
}

/// Whether the request uses the modern protocol; an error if it does so wrongly.
fn is_modern(method: &str, params: &JsonValue) -> Result<bool, RpcError> {
    let meta = params.get("_meta");
    let Some(version) = meta.and_then(|m| m.get(VERSION_KEY)) else {
        if method == "server/discover" {
            let message = format!("Missing _meta field: {VERSION_KEY}");
            return Err(RpcError::new(INVALID_PARAMS, message));
        }
        return Ok(false);
    };
    let version = version.as_str().unwrap_or_default();
    if !MODERN.contains(&version) {
        let mut data = object("requested", version);
        data.insert("supported", strings(&MODERN));
        return Err(RpcError {
            code: UNSUPPORTED_VERSION,
            message: "Unsupported protocol version".to_string(),
            data: Some(data),
        });
    }
    if meta
        .and_then(|m| m.get(CAPABILITIES_KEY))
        .and_then(JsonValue::as_object)
        .is_none()
    {
        let message = format!("Missing _meta field: {CAPABILITIES_KEY}");
        return Err(RpcError::new(INVALID_PARAMS, message));
    }
    Ok(true)
}

/// Answers everything but `tools/call`.
fn answer(method: &str, params: &JsonValue, modern: bool) -> Result<JsonValue, RpcError> {
    let mut out = JsonValue::new_object();
    match method {
        "server/discover" => {
            out.insert("supportedVersions", strings(&MODERN));
            out.insert("capabilities", capabilities());
            out.insert("instructions", JsonValue::String(INSTRUCTIONS.to_string()));
        }
        "initialize" if !modern => {
            let wanted = params.get_str_or("protocolVersion", "");
            // 2025-03-26 asks for batches of messages, which are not supported here; its
            // clients also know the version before it.
            let version = match LEGACY.iter().find(|v| **v == wanted) {
                Some(version) => version,
                None if wanted == "2025-03-26" => LEGACY[2],
                None => LEGACY[0],
            };
            out.insert("protocolVersion", JsonValue::String(version.to_string()));
            out.insert("capabilities", capabilities());
            out.insert("serverInfo", server_info());
            out.insert("instructions", JsonValue::String(INSTRUCTIONS.to_string()));
            return Ok(out);
        }
        "ping" if !modern => return Ok(out),
        "tools/list" => out.insert("tools", tools::list()),
        _ => {
            let message = format!("Method not found: {method}");
            return Err(RpcError::new(METHOD_NOT_FOUND, message));
        }
    }
    if modern {
        out.insert("ttlMs", JsonValue::Number(3_600_000.0));
        out.insert("cacheScope", JsonValue::String("public".to_string()));
    }
    Ok(out)
}

/// Marks a result the way the modern protocol wants it.
fn complete(mut result: JsonValue, modern: bool) -> JsonValue {
    if modern {
        result.insert("resultType", JsonValue::String("complete".to_string()));
        let mut meta = JsonValue::new_object();
        meta.insert("io.modelcontextprotocol/serverInfo", server_info());
        result.insert("_meta", meta);
    }
    result
}

fn write_reply(out: &Mutex<impl Write>, id: &JsonValue, reply: Result<JsonValue, RpcError>) {
    let mut message = object("jsonrpc", "2.0");
    message.insert("id", id.clone());
    match reply {
        Ok(result) => message.insert("result", result),
        Err(error) => {
            let mut body = JsonValue::new_object();
            body.insert("code", JsonValue::Number(f64::from(error.code)));
            body.insert("message", JsonValue::String(error.message));
            if let Some(data) = error.data {
                body.insert("data", data);
            }
            message.insert("error", body);
        }
    }
    let mut text = message.to_json_string();
    text.push('\n');
    let mut out = out.lock().unwrap_or_else(|e| e.into_inner());
    let _ = out.write_all(text.as_bytes()).and_then(|()| out.flush());
}

type Calls = Mutex<HashMap<String, Arc<AtomicBool>>>;

/// Serves until `input` ends. Calls still running then are cancelled.
pub fn serve(input: impl BufRead, output: impl Write + Send, data_dir: String) {
    let output = Mutex::new(output);
    let calls = Calls::default();
    std::thread::scope(|scope| {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let Ok(message) = JsonValue::parse(&line) else {
                let error = RpcError::new(PARSE_ERROR, "Invalid JSON");
                write_reply(&output, &JsonValue::Null, Err(error));
                continue;
            };
            let empty = JsonValue::new_object();
            let params = message.get("params").unwrap_or(&empty);
            let method = message.get("method").and_then(JsonValue::as_str);
            let id = match message.get("id") {
                Some(id @ (JsonValue::String(_) | JsonValue::Number(_))) => id.clone(),
                None if method.is_some() => {
                    if method == Some("notifications/cancelled") {
                        let id = params.get("requestId").map(JsonValue::to_json_string);
                        let calls = calls.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(cancelled) = id.and_then(|id| calls.get(&id)) {
                            cancelled.store(true, Ordering::SeqCst);
                        }
                    }
                    continue;
                }
                _ => {
                    let error = RpcError::new(INVALID_REQUEST, "Invalid request");
                    write_reply(&output, &JsonValue::Null, Err(error));
                    continue;
                }
            };
            let Some(method) = method else {
                let error = RpcError::new(INVALID_REQUEST, "Invalid request");
                write_reply(&output, &id, Err(error));
                continue;
            };
            let modern = match is_modern(method, params) {
                Ok(modern) => modern,
                Err(error) => {
                    write_reply(&output, &id, Err(error));
                    continue;
                }
            };
            if method != "tools/call" {
                let reply = answer(method, params, modern);
                write_reply(&output, &id, reply.map(|r| complete(r, modern)));
                continue;
            }
            let name = params.get_str_or("name", "").to_string();
            if !tools::exists(&name) {
                let error = RpcError::new(INVALID_PARAMS, format!("Unknown tool: {name}"));
                write_reply(&output, &id, Err(error));
                continue;
            }
            let key = id.to_json_string();
            let cancelled = Arc::new(AtomicBool::new(false));
            {
                let mut calls = calls.lock().unwrap_or_else(|e| e.into_inner());
                if calls.len() >= MAX_CALLS || calls.contains_key(&key) {
                    let busy = tools::failure("Too many calls at once; wait for one to finish");
                    write_reply(&output, &id, Ok(complete(busy, modern)));
                    continue;
                }
                calls.insert(key.clone(), Arc::clone(&cancelled));
            }
            let arguments = params.get("arguments").cloned().unwrap_or(empty);
            let (output, calls, data_dir) = (&output, &calls, &data_dir);
            scope.spawn(move || {
                let result = tools::call(&name, &arguments, data_dir, &cancelled);
                // Before the answer: the client may use the id again as soon as it reads it.
                calls.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
                // A cancelled request gets no answer.
                if !cancelled.load(Ordering::SeqCst) {
                    write_reply(output, &id, Ok(complete(result, modern)));
                }
            });
        }
        for cancelled in calls.lock().unwrap_or_else(|e| e.into_inner()).values() {
            cancelled.store(true, Ordering::SeqCst);
        }
        // Running commands stop at once, but a call that waits for the user does not.
        let deadline = Instant::now() + Duration::from_secs(1);
        while !calls.lock().unwrap_or_else(|e| e.into_inner()).is_empty() {
            if Instant::now() > deadline {
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn talk(lines: &[&str]) -> Vec<JsonValue> {
        let mut output = Vec::new();
        // A folder no app has open, so that no call reaches the user's own vault.
        let data_dir = "/nonexistent/svm".to_string();
        serve(lines.join("\n").as_bytes(), &mut output, data_dir);
        let text = String::from_utf8(output).unwrap();
        let parse = |line: &str| JsonValue::parse(line).unwrap();
        text.lines().map(parse).collect()
    }

    const META: &str = r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}"#;

    #[test]
    fn modern_clients_are_served() {
        let discover = format!(
            r#"{{"jsonrpc":"2.0","id":"d","method":"server/discover","params":{{{META}}}}}"#
        );
        let list =
            format!(r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{{META}}}}}"#);
        let replies = talk(&[&discover, &list]);
        let result = replies[0].get("result").unwrap();
        assert_eq!(result.get_str_or("resultType", ""), "complete");
        assert!(result
            .get("supportedVersions")
            .unwrap()
            .to_json_string()
            .contains("2026-07-28"));
        assert_eq!(replies[1].get_i64_or("id", 0), 2);
        let result = replies[1].get("result").unwrap();
        assert!(result.get_i64_or("ttlMs", -1) >= 0);
        assert_eq!(result.get("tools").unwrap().as_array().unwrap().len(), 5);
    }

    #[test]
    fn sessions_of_older_clients_are_served() {
        for (wanted, given) in [
            ("2025-06-18", "2025-06-18"),
            ("2025-03-26", "2024-11-05"),
            ("1999-01-01", "2025-11-25"),
        ] {
            let initialize = format!(
                r#"{{"jsonrpc":"2.0","id":0,"method":"initialize","params":{{"protocolVersion":"{wanted}","capabilities":{{}}}}}}"#
            );
            let replies = talk(&[
                &initialize,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            ]);
            assert_eq!(replies.len(), 3);
            let result = replies[0].get("result").unwrap();
            assert_eq!(result.get_str_or("protocolVersion", ""), given);
            assert!(replies[2].get("result").unwrap().get("tools").is_some());
        }
    }

    #[test]
    fn bad_requests_get_the_right_error() {
        let code = |line: &str| {
            let reply = talk(&[line]).remove(0);
            reply.get("error").unwrap().get_i64_or("code", 0)
        };
        assert_eq!(code("{"), -32700);
        assert_eq!(code("[]"), -32600);
        assert_eq!(code(r#"{"id":1}"#), -32600);
        assert_eq!(code(r#"{"id":1,"method":"nope"}"#), -32601);
        // Tells a client that tries both eras that this server knows the modern one.
        assert_eq!(code(r#"{"id":1,"method":"server/discover"}"#), -32602);
        let unknown = r#"{"id":1,"method":"tools/call","params":{"name":"reveal"}}"#;
        assert_eq!(code(unknown), -32602);
        let future = r#"{"id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2999-01-01"}}}"#;
        assert_eq!(code(future), -32022);
        let no_capabilities = r#"{"id":1,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}}"#;
        assert_eq!(code(no_capabilities), -32602);
    }
}
