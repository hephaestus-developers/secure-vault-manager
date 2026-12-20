//! `mcp`: a local Model Context Protocol server, so that AI assistants can work with the
//! vault without seeing what is in it.
//!
//! The server only talks to the running desktop app, which asks the user and never
//! gives it a secret except to run one approved command.

mod protocol;
mod runner;
mod tools;

use svm_domain::JsonValue;

use crate::args::{extract_positionals, find_flag_value};
use crate::backend::{object, storage};

pub fn execute(args: &[String]) -> Result<String, String> {
    let positionals = extract_positionals(args);
    match positionals.get(1).map_or("serve", String::as_str) {
        "serve" => {
            let data_dir = storage(args).base_path;
            protocol::serve(std::io::stdin().lock(), std::io::stdout(), data_dir);
            Ok(String::new())
        }
        "config" => config(args),
        other => Err(format!("Unknown mcp subcommand: {other}")),
    }
}

/// What to add to an AI application so that it starts this server.
fn config(args: &[String]) -> Result<String, String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let program = program.to_string_lossy().into_owned();
    let mut server_args = JsonValue::new_array();
    for word in ["mcp", "serve"] {
        server_args.push(JsonValue::String(word.to_string()));
    }
    let mut server = object("command", &program);
    server.insert("args", server_args);
    let named = |key: &str, server: JsonValue| {
        let mut servers = JsonValue::new_object();
        servers.insert("svm", server);
        let mut out = JsonValue::new_object();
        out.insert(key, servers);
        out.to_json_string()
    };
    let client = find_flag_value(args, "--client").unwrap_or_default();
    match client.as_str() {
        "" | "claude-desktop" | "cursor" => Ok(named("mcpServers", server)),
        "claude-code" => Ok(format!(
            "claude mcp add --scope user svm -- \"{program}\" mcp serve"
        )),
        "vscode" => {
            server.insert("type", JsonValue::String("stdio".to_string()));
            Ok(named("servers", server))
        }
        "codex" => Ok(format!(
            "[mcp_servers.svm]\ncommand = {}\nargs = [\"mcp\", \"serve\"]",
            JsonValue::String(program).to_json_string()
        )),
        _ => Err(
            "Unknown client; use claude-code, claude-desktop, cursor, vscode or codex".to_string(),
        ),
    }
}
