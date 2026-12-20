//! The tools AI assistants may call.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use svm_domain::JsonValue;

use super::runner;
use crate::backend::{object, parse_vars, AppClient};

const DEFAULT_TIMEOUT: i64 = 120;
const MAX_TIMEOUT: i64 = 600;

struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    /// Name, JSON type, description, required.
    params: &'static [(&'static str, &'static str, &'static str, bool)],
    read_only: bool,
}

const TOOLS: [Tool; 5] = [
    Tool {
        name: "search_items",
        title: "Search vault items",
        description: "Find items in the vault by title, username or website. Returns names and \
                      IDs, never secret values.",
        params: &[(
            "query",
            "string",
            "Text to look for; leave out to list all items",
            false,
        )],
        read_only: true,
    },
    Tool {
        name: "get_item_info",
        title: "Show what an item holds",
        description: "Show which fields an item has, without their values.",
        params: &[("item", "string", "Item ID or title", true)],
        read_only: true,
    },
    Tool {
        name: "list_environments",
        title: "List environments",
        description: "List the environments the user shared with AI assistants and the names of \
                      their variables, without values.",
        params: &[],
        read_only: true,
    },
    Tool {
        name: "run_with_environment",
        title: "Run a command with secrets",
        description: "Run a command with the variables of an environment set. The user sees the \
                      command and approves it first. Secret values in the output are replaced. \
                      There is no shell: for pipes or variables use [\"sh\", \"-c\", \"…\"].",
        params: &[
            ("environment", "string", "Environment ID or name", true),
            (
                "command",
                "array",
                "The program and its arguments, one per entry",
                true,
            ),
            (
                "cwd",
                "string",
                "Absolute path of the folder to run it in",
                true,
            ),
            (
                "timeout_seconds",
                "integer",
                "Stop it after this long (1 to 600, default 120)",
                false,
            ),
        ],
        read_only: false,
    },
    Tool {
        name: "generate_and_save_login",
        title: "Create a login",
        description: "Save a new login with a strong generated password, after the user approves. \
                      Returns the item's ID, not the password.",
        params: &[
            ("title", "string", "Name of the login", true),
            ("username", "string", "Username or email", false),
            ("url", "string", "Website", false),
            (
                "vault",
                "string",
                "Vault ID or name; the default vault if left out",
                false,
            ),
        ],
        read_only: false,
    },
];

pub fn exists(name: &str) -> bool {
    TOOLS.iter().any(|tool| tool.name == name)
}

pub fn list() -> JsonValue {
    let text = |value: &str| JsonValue::String(value.to_string());
    let mut out = JsonValue::new_array();
    for tool in &TOOLS {
        let mut properties = JsonValue::new_object();
        let mut required = JsonValue::new_array();
        for (name, kind, description, needed) in tool.params {
            let mut property = object("type", kind);
            property.insert("description", text(description));
            if *kind == "array" {
                property.insert("items", object("type", "string"));
                property.insert("minItems", JsonValue::Number(1.0));
            }
            properties.insert(*name, property);
            if *needed {
                required.push(text(name));
            }
        }
        let mut schema = object("type", "object");
        schema.insert("properties", properties);
        schema.insert("required", required);
        schema.insert("additionalProperties", JsonValue::Bool(false));
        let mut annotations = JsonValue::new_object();
        annotations.insert("readOnlyHint", JsonValue::Bool(tool.read_only));
        let mut entry = object("name", tool.name);
        entry.insert("title", text(tool.title));
        entry.insert("description", text(tool.description));
        entry.insert("inputSchema", schema);
        entry.insert("annotations", annotations);
        out.push(entry);
    }
    out
}

fn result(text: String, is_error: bool) -> JsonValue {
    let mut block = object("type", "text");
    block.insert("text", JsonValue::String(text));
    let mut content = JsonValue::new_array();
    content.push(block);
    let mut out = JsonValue::new_object();
    out.insert("content", content);
    out.insert("isError", JsonValue::Bool(is_error));
    out
}

/// A failed call, with a reason the assistant can act on.
pub fn failure(message: &str) -> JsonValue {
    result(message.to_string(), true)
}

pub fn call(
    name: &str,
    arguments: &JsonValue,
    data_dir: &str,
    cancelled: &AtomicBool,
) -> JsonValue {
    match try_call(name, arguments, data_dir, cancelled) {
        Ok(text) => result(text, false),
        Err(message) => failure(&message),
    }
}

/// Refuses arguments the tool does not have or that have the wrong type.
fn check(tool: &Tool, arguments: &JsonValue) -> Result<(), String> {
    let given = arguments.as_object().ok_or("Arguments must be an object")?;
    for (key, value) in given {
        let param = tool.params.iter().find(|(name, ..)| name == key);
        let (_, kind, ..) = param.ok_or_else(|| format!("Unknown argument: {key}"))?;
        let fits = match *kind {
            "array" => value
                .as_array()
                .is_some_and(|a| a.iter().all(|v| v.as_str().is_some())),
            "integer" => matches!(value, JsonValue::Number(_)),
            _ => value.as_str().is_some(),
        };
        if !fits {
            return Err(format!("Argument {key} has the wrong type"));
        }
    }
    for (name, .., required) in tool.params {
        if *required && arguments.get(name).is_none() {
            return Err(format!("Missing argument: {name}"));
        }
    }
    Ok(())
}

fn try_call(
    name: &str,
    arguments: &JsonValue,
    data_dir: &str,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    let tool = TOOLS.iter().find(|tool| tool.name == name);
    check(tool.ok_or("Unknown tool")?, arguments)?;
    let text = |key: &str| arguments.get_str_or(key, "").to_string();

    let mut command = Vec::new();
    let mut payload = JsonValue::new_object();
    let mut put = |key: &str, value: String| payload.insert(key, JsonValue::String(value));
    let action = match name {
        "search_items" => {
            put("query", text("query"));
            "search_items"
        }
        "get_item_info" => {
            put("id", text("item"));
            "item_info"
        }
        "list_environments" => "list_environments",
        "run_with_environment" => {
            let words = arguments.get("command").and_then(JsonValue::as_array);
            command = words
                .unwrap_or_default()
                .iter()
                .filter_map(|w| w.as_str().map(str::to_string))
                .collect();
            if command.first().is_none_or(|program| program.is_empty()) {
                return Err("The command is empty".to_string());
            }
            let cwd = text("cwd");
            if !Path::new(&cwd).is_absolute() || !Path::new(&cwd).is_dir() {
                return Err(format!("cwd must be the absolute path of a folder: {cwd}"));
            }
            put("name", text("environment"));
            put("command", display(&command));
            put("cwd", cwd);
            "run_environment"
        }
        _ => {
            for key in ["title", "username", "url", "vault"] {
                put(key, text(key));
            }
            "save_login"
        }
    };

    let app = AppClient::connect(data_dir, "mcp", String::new())?;
    let mut app = app.ok_or(
        "Secure Vault Manager is not reachable. Ask the user to open it and turn on access for \
         AI assistants in Settings → Developer.",
    )?;
    let reply = app.call(action, payload)?;
    if name != "run_with_environment" {
        return Ok(reply.to_json_string());
    }
    if cancelled.load(Ordering::SeqCst) {
        return Err("Cancelled".to_string());
    }
    let vars = parse_vars(&reply)?;
    let timeout = arguments.get_i64_or("timeout_seconds", DEFAULT_TIMEOUT);
    let timeout = Duration::from_secs(timeout.clamp(1, MAX_TIMEOUT) as u64);
    let cwd = text("cwd");
    let outcome = runner::run(&command, Path::new(&cwd), &vars, timeout, cancelled)?;
    Ok(outcome.to_json_string())
}

/// The command as a shell would take it, so that the user sees where arguments end.
fn display(command: &[String]) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c);
    let words: Vec<String> = command
        .iter()
        .map(|word| {
            if !word.is_empty() && word.chars().all(plain) {
                word.clone()
            } else {
                format!("'{}'", word.replace('\'', r"'\''"))
            }
        })
        .collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_checked_before_anyone_is_asked() {
        let call = |name: &str, arguments: &str| {
            let arguments = JsonValue::parse(arguments).unwrap();
            let running = AtomicBool::new(false);
            try_call(name, &arguments, "/nonexistent/svm", &running).unwrap_err()
        };
        let run = "run_with_environment";
        assert!(call("get_item_info", "{}").contains("Missing argument: item"));
        assert!(call("search_items", r#"{"reveal":"yes"}"#).contains("Unknown argument"));
        let shell = r#"{"environment":"a","command":"ls","cwd":"/"}"#;
        assert!(call(run, shell).contains("wrong type"));
        let relative = r#"{"environment":"a","command":["ls"],"cwd":"."}"#;
        assert!(call(run, relative).contains("absolute"));
        assert!(call("search_items", "{}").contains("not reachable"));
    }

    #[test]
    fn shown_commands_are_unambiguous() {
        let command = ["echo", "a b", "", "it's"].map(str::to_string);
        assert_eq!(display(&command), r"echo 'a b' '' 'it'\''s'");
    }
}
