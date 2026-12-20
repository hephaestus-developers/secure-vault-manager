//! `env`: environments kept in the vault.

use std::io::Read;

use svm_domain::{
    format_dotenv, is_env_name, parse_dotenv, Category, EnvVar, FieldKind, JsonValue, SecretRef,
    VaultItem, SECRET_REF_SCHEME,
};

use crate::args::{extract_positionals, find_flag_value, has_flag};
use crate::backend::{ask_hidden, object, Backend};
use crate::secrets::write_private;

fn new_id() -> String {
    format!("cf-{}", svm_crypto::generate_uuid_v4())
}

/// The variables of a `.env` file; `-` is standard input.
fn read_dotenv(path: &str) -> Result<Vec<EnvVar>, String> {
    let text = if path == "-" {
        let mut text = String::new();
        std::io::stdin()
            .read_to_string(&mut text)
            .map(|_| text)
            .map_err(|e| e.to_string())
    } else {
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    };
    let vars = text.and_then(|text| parse_dotenv(&text));
    vars.map_err(|e| format!("{path}: {e}"))
}

/// Sets variables, checking references now rather than when a program needs them.
fn set_vars(
    item: &mut VaultItem,
    vars: Vec<EnvVar>,
    kind: Option<FieldKind>,
) -> Result<(), String> {
    for var in vars {
        if !is_env_name(&var.name) {
            return Err(format!("\"{}\" is not a valid variable name", var.name));
        }
        if var.value.starts_with(SECRET_REF_SCHEME) {
            SecretRef::parse(&var.value).map_err(|e| format!("{}: {e}", var.name))?;
        }
        item.set_env_var(new_id(), &var.name, &var.value, kind);
    }
    Ok(())
}

fn summary(item: &VaultItem, id: &str) -> String {
    let mut out = object("id", id);
    out.insert("name", JsonValue::String(item.title.clone()));
    let count = item.custom_fields.len() as f64;
    out.insert("variables", JsonValue::Number(count));
    out.to_json_string()
}

fn save(backend: &mut Backend, item: VaultItem) -> Result<String, String> {
    let copy = VaultItem {
        title: item.title.clone(),
        custom_fields: item.custom_fields.clone(),
        ..Default::default()
    };
    let id = backend.save_item(item)?;
    Ok(summary(&copy, &id))
}

pub fn execute(args: &[String]) -> Result<String, String> {
    let positionals = extract_positionals(args);
    let sub = positionals.get(1).map_or("list", String::as_str);
    if sub == "list" {
        return list(args);
    }
    let known = [
        "show", "create", "set", "unset", "import", "export", "delete",
    ];
    if !known.contains(&sub) {
        return Err(format!("Unknown env subcommand: {sub}"));
    }
    let name = positionals.get(2).ok_or("Missing environment name")?;
    let rest = positionals.get(3..).unwrap_or_default();
    match sub {
        "create" => {
            let mut item = VaultItem {
                title: name.clone(),
                category: Category::Environment,
                ..Default::default()
            };
            if let Some(path) = find_flag_value(args, "--from") {
                set_vars(&mut item, read_dotenv(&path)?, None)?;
            }
            let mut backend = Backend::open(args)?;
            if backend.environment_id(name).is_ok() {
                return Err(format!("There is already an environment named {name}"));
            }
            item.vault_id = backend.vault_id(find_flag_value(args, "--vault").as_deref())?;
            save(&mut backend, item)
        }
        "set" => {
            if rest.is_empty() {
                return Err("Missing NAME=VALUE, or NAME to type the value".to_string());
            }
            let mut vars = Vec::new();
            for pair in rest {
                let (name, value) = match pair.split_once('=') {
                    Some((name, value)) => (name, value.to_string()),
                    None => (pair.as_str(), typed_value(args, pair)?),
                };
                vars.push(EnvVar {
                    name: name.to_string(),
                    value,
                });
            }
            let kind = if has_flag(args, "--plain") {
                Some(FieldKind::Text)
            } else if has_flag(args, "--secret") {
                Some(FieldKind::Concealed)
            } else {
                None
            };
            change(args, name, |item| set_vars(item, vars, kind))
        }
        "unset" => change(args, name, |item| {
            for variable in rest {
                let before = item.custom_fields.len();
                item.custom_fields.retain(|f| &f.label != variable);
                if item.custom_fields.len() == before {
                    return Err(format!("{variable} is not in this environment"));
                }
            }
            if rest.is_empty() {
                return Err("Missing variable name".to_string());
            }
            Ok(())
        }),
        "import" => {
            let path = rest.first().ok_or("Missing .env file")?;
            let vars = read_dotenv(path)?;
            change(args, name, |item| {
                if has_flag(args, "--replace") {
                    item.custom_fields.clear();
                }
                set_vars(item, vars, None)
            })
        }
        "export" => export(args, name),
        "show" => {
            let mut backend = Backend::open(args)?;
            let id = backend.environment_id(name)?;
            let item = backend.item_json(&id, has_flag(args, "--reveal"))?;
            let mut vars = JsonValue::new_object();
            let fields = item.get("customFields").and_then(JsonValue::as_array);
            for field in fields.unwrap_or_default() {
                let value = field.get_str_or("value", "").to_string();
                vars.insert(field.get_str_or("label", ""), JsonValue::String(value));
            }
            let mut out = object("id", &id);
            out.insert(
                "name",
                JsonValue::String(item.get_str_or("title", "").into()),
            );
            out.insert("variables", vars);
            Ok(out.to_json_string())
        }
        _ => {
            let mut backend = Backend::open(args)?;
            let id = backend.environment_id(name)?;
            backend.act("trash_item", &id)?;
            Ok(format!(r#"{{"trashed":true,"id":"{id}"}}"#))
        }
    }
}

/// A value that does not end up in the shell history: typed, or piped in.
fn typed_value(args: &[String], name: &str) -> Result<String, String> {
    if let Some(value) = ask_hidden(&format!("{name}: ")) {
        return Ok(value);
    }
    if has_flag(args, "--password-stdin") {
        return Err(format!("{name} has no value; use {name}=VALUE"));
    }
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let value = line.trim_end_matches(['\r', '\n']);
    if value.is_empty() {
        return Err(format!("{name} has no value"));
    }
    Ok(value.to_string())
}

fn change(
    args: &[String],
    name: &str,
    edit: impl FnOnce(&mut VaultItem) -> Result<(), String>,
) -> Result<String, String> {
    let mut backend = Backend::open(args)?;
    let id = backend.environment_id(name)?;
    let mut item = backend.load_item(&id)?;
    edit(&mut item)?;
    save(&mut backend, item)
}

fn list(args: &[String]) -> Result<String, String> {
    let mut filter = object("category", Category::Environment.as_str());
    filter.insert("includeTrashed", JsonValue::Bool(false));
    Ok(Backend::open(args)?.list_items(filter)?.to_json_string())
}

/// Writes a `.env` file: real values, or `--references` that are safe to share.
fn export(args: &[String], name: &str) -> Result<String, String> {
    let mut backend = Backend::open(args)?;
    let vars: Vec<EnvVar> = if has_flag(args, "--references") {
        let id = backend.environment_id(name)?;
        let item = backend.item_json(&id, false)?;
        let vault_id = item.get_str_or("vaultId", "").to_string();
        let item = VaultItem::from_json(&item).ok_or("Invalid item")?;
        let names = item.env_vars();
        names
            .into_iter()
            .map(|var| {
                // IDs, so that renaming the environment does not break the file.
                let reference = SecretRef {
                    vault: vault_id.clone(),
                    item: id.clone(),
                    field: var.name.clone(),
                    totp: false,
                };
                EnvVar {
                    name: var.name,
                    value: reference.to_string(),
                }
            })
            .collect()
    } else {
        let vars = backend.resolve_environment(name)?;
        vars.into_iter()
            .map(|v| EnvVar {
                name: v.name,
                value: v.value,
            })
            .collect()
    };
    let text = format_dotenv(&vars);
    match find_flag_value(args, "--out") {
        Some(path) => {
            write_private(&path, text.as_bytes(), has_flag(args, "--force"))?;
            Ok(String::new())
        }
        None => Ok(text.trim_end().to_string()),
    }
}
