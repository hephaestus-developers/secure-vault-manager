//! Where commands find the vault: in the running desktop app, or in the vault file
//! opened with the master password.

use std::env;
use std::io::{BufRead, IsTerminal};
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::Duration;

use svm_domain::{Category, JsonValue, SecretRef, VaultItem};
use svm_ipc::{channel_address, LocalClient, CLI_CHANNEL};
use svm_storage::VaultStorage;
use svm_vault::{mask_item_secrets, zeroize_vault_item, ResolvedVar, VaultService};

use crate::args::{describe_command, find_flag_value, has_flag, master_scope};

/// The channel protocol this build speaks.
const PROTOCOL: i64 = 1;

/// The vault, unlocked.
pub enum Backend {
    Local(Box<VaultService>),
    App(AppClient),
}

/// A connection to the desktop app, which asks the user before it answers.
pub struct AppClient {
    stream: LocalClient,
    /// Shown to the user; secret values are left out.
    command: String,
    client: &'static str,
    pub unlocked: bool,
    pub data_dir: String,
}

impl AppClient {
    /// Connects to the app if it is running, lets command line tools in, and has the
    /// vault in `data_dir` open.
    pub fn connect(
        data_dir: &str,
        client: &'static str,
        command: String,
    ) -> Result<Option<Self>, String> {
        let Ok(stream) = LocalClient::connect(&channel_address(CLI_CHANNEL)) else {
            return Ok(None);
        };
        let mut app = Self {
            stream,
            command,
            client,
            unlocked: false,
            data_dir: String::new(),
        };
        let hello = app.call("hello", JsonValue::new_object())?;
        app.data_dir = hello.get_str_or("dataDir", "").to_string();
        if !same_dir(&app.data_dir, data_dir) || !hello.get_bool_or("configured", false) {
            return Ok(None);
        }
        if hello.get_i64_or("protocol", 0) != PROTOCOL {
            return Err(format!(
                "Secure Vault Manager {} and this svm-cli do not match; update both to the same version",
                hello.get_str_or("version", "")
            ));
        }
        app.unlocked = hello.get_bool_or("unlocked", false);
        Ok(Some(app))
    }

    /// Sends one request and waits for the answer, however long the user takes.
    pub fn call(&mut self, action: &str, payload: JsonValue) -> Result<JsonValue, String> {
        let mut request = JsonValue::new_object();
        request.insert("action", JsonValue::String(action.to_string()));
        request.insert("client", JsonValue::String(self.client.to_string()));
        request.insert("command", JsonValue::String(self.command.clone()));
        request.insert("payload", payload);
        let mut text = request.to_json_string();

        // Say why nothing happens, but only if the answer does not come at once.
        let (_answered, answer) = channel::<()>();
        std::thread::spawn(move || {
            if answer.recv_timeout(Duration::from_secs(1)) == Err(RecvTimeoutError::Timeout) {
                eprintln!("Waiting for you in Secure Vault Manager…");
            }
        });
        let reply = self.stream.call(&text);
        svm_crypto::zeroize_string(&mut text);
        let mut reply =
            reply.map_err(|_| "Secure Vault Manager closed the connection".to_string())?;
        let parsed = JsonValue::parse(&reply);
        svm_crypto::zeroize_string(&mut reply);
        let parsed = parsed.map_err(|_| "Invalid answer from Secure Vault Manager".to_string())?;
        if parsed.get_bool_or("ok", false) {
            return Ok(parsed.get("payload").cloned().unwrap_or(JsonValue::Null));
        }
        Err(parsed
            .get_str_or("message", "The request failed")
            .to_string())
    }
}

fn same_dir(a: &str, b: &str) -> bool {
    match (Path::new(a).canonicalize(), Path::new(b).canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// An object with one text member.
pub fn object(key: &str, value: &str) -> JsonValue {
    let mut out = JsonValue::new_object();
    out.insert(key, JsonValue::String(value.to_string()));
    out
}

pub fn storage(args: &[String]) -> VaultStorage {
    let data_dir = find_flag_value(args, "--data-dir")
        .or_else(|| env::var("SVM_DATA_DIR").ok())
        .unwrap_or_default();
    VaultStorage::new(data_dir)
}

/// The master password from the arguments, standard input or the environment; `None`
/// when there is none.
pub fn given_password(args: &[String]) -> Result<Option<String>, String> {
    let flag = find_flag_value(args, "--master-password")
        .or_else(|| find_flag_value(master_scope(args), "--password"));
    if let Some(password) = flag.filter(|p| !p.is_empty()) {
        eprintln!(
            "warning: a password on the command line is visible to other programs and stays in \
             the shell history; use --password-stdin or type it when asked"
        );
        return Ok(Some(password));
    }
    if has_flag(args, "--password-stdin") {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| format!("Cannot read the password: {e}"))?;
        let password = line.trim_end_matches(['\r', '\n']).to_string();
        svm_crypto::zeroize_string(&mut line);
        if password.is_empty() {
            return Err("No password on standard input".to_string());
        }
        return Ok(Some(password));
    }
    Ok(env::var("SVM_MASTER_PASSWORD")
        .ok()
        .filter(|p| !p.is_empty()))
}

/// Asks on the terminal without showing what is typed; `None` without a terminal.
pub fn ask_hidden(prompt: &str) -> Option<String> {
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return None;
    }
    rpassword::prompt_password(prompt)
        .ok()
        .filter(|p| !p.is_empty())
}

/// Opens the vault file. For what the app does not do on behalf of others: export,
/// import, and the vault's own key.
pub fn open_local(args: &[String]) -> Result<VaultService, String> {
    let password = given_password(args)?;
    open_file(args, password)
}

fn open_file(args: &[String], password: Option<String>) -> Result<VaultService, String> {
    let mut svc = VaultService::with_storage(storage(args)).allow_read_only();
    if !svc.is_configured() {
        return Err("There is no vault here yet; create one with: svm-cli init".to_string());
    }
    if password.is_none() && svc.unlock_biometric().is_ok() {
        return Ok(svc);
    }
    let Some(mut password) = password.or_else(|| ask_hidden("Master password: ")) else {
        return Err(
            "The vault is locked. Open Secure Vault Manager and turn on Settings → Developer → \
             command line access, or pass the master password with --password-stdin or \
             SVM_MASTER_PASSWORD"
                .to_string(),
        );
    };
    let unlocked = svc.unlock_with_credentials("personal", &password);
    svm_crypto::zeroize_string(&mut password);
    unlocked.map_err(|e| e.message().to_string())?;
    Ok(svc)
}

impl Backend {
    /// Uses the app when no master password was given and it is running; otherwise
    /// opens the vault file.
    pub fn open(args: &[String]) -> Result<Self, String> {
        let password = given_password(args)?;
        if password.is_none() {
            let data_dir = storage(args).base_path;
            if let Some(app) = AppClient::connect(&data_dir, "cli", describe_command(args))? {
                return Ok(Self::App(app));
            }
        }
        Ok(Self::Local(Box::new(open_file(args, password)?)))
    }

    pub fn list_vaults(&mut self) -> Result<JsonValue, String> {
        match self {
            Self::Local(svc) => JsonValue::parse(&svc.list_vaults_json()),
            Self::App(app) => app.call("list_vaults", JsonValue::new_object()),
        }
    }

    pub fn list_items(&mut self, filter: JsonValue) -> Result<JsonValue, String> {
        match self {
            Self::Local(svc) => {
                let items = svc.list_items_json(Some(&filter.to_json_string()));
                JsonValue::parse(&items.map_err(|e| e.message().to_string())?)
            }
            Self::App(app) => {
                let mut payload = JsonValue::new_object();
                payload.insert("filter", filter);
                app.call("list_items", payload)
            }
        }
    }

    /// The item for showing; its secrets are masked unless `reveal`.
    pub fn item_json(&mut self, id: &str, reveal: bool) -> Result<JsonValue, String> {
        match self {
            Self::Local(svc) => {
                let mut item = local_item(svc, id)?;
                if !reveal {
                    mask_item_secrets(&mut item);
                }
                // Passkey private keys never leave the vault, masked or not.
                let out = item.to_client_json();
                zeroize_vault_item(&mut item);
                Ok(out)
            }
            Self::App(app) => {
                let action = if reveal { "reveal_item" } else { "get_item" };
                app.call(action, object("id", id))
            }
        }
    }

    /// A copy of the item for changing it (the caller saves or zeroizes it).
    pub fn load_item(&mut self, id: &str) -> Result<VaultItem, String> {
        match self {
            Self::Local(svc) => local_item(svc, id),
            Self::App(app) => {
                let item = app.call("reveal_item", object("id", id))?;
                VaultItem::from_json(&item).ok_or_else(|| "Invalid item".to_string())
            }
        }
    }

    pub fn save_item(&mut self, mut item: VaultItem) -> Result<String, String> {
        match self {
            Self::Local(svc) => svc.upsert_item(item).map_err(|e| e.message().to_string()),
            Self::App(app) => {
                let mut payload = JsonValue::new_object();
                payload.insert("item", item.to_client_json());
                zeroize_vault_item(&mut item);
                id_of(&app.call("upsert_item", payload)?)
            }
        }
    }

    pub fn create_vault(&mut self, name: &str) -> Result<String, String> {
        match self {
            Self::Local(svc) => svc
                .create_vault(name, "")
                .map_err(|e| e.message().to_string()),
            Self::App(app) => id_of(&app.call("create_vault", object("name", name))?),
        }
    }

    /// `trash_item`, `restore_item`, `purge_item`, `delete_vault` or `set_default_vault`.
    pub fn act(&mut self, action: &str, id: &str) -> Result<(), String> {
        match self {
            Self::Local(svc) => match action {
                "trash_item" => svc.trash_item(id),
                "restore_item" => svc.restore_item(id),
                "purge_item" => svc.purge_item(id),
                "delete_vault" => svc.delete_vault(id, ""),
                "set_default_vault" => svc.set_default_vault(id),
                _ => return Err(format!("Unknown action: {action}")),
            }
            .map_err(|e| e.message().to_string()),
            Self::App(app) => app.call(action, object("id", id)).map(|_| ()),
        }
    }

    /// The vault with this ID or name, or the default vault.
    pub fn vault_id(&mut self, key: Option<&str>) -> Result<String, String> {
        let Some(key) = key else {
            // Saving with no vault puts an item into the default one.
            return Ok(match self {
                Self::Local(svc) => svc.default_vault_id(),
                Self::App(_) => String::new(),
            });
        };
        let listed = self.list_vaults()?;
        let vaults = listed
            .get("vaults")
            .and_then(JsonValue::as_array)
            .unwrap_or_default();
        pick(vaults, "name", key, "Vault")
    }

    /// The item of `category` with this ID or title.
    pub fn find_item_id(&mut self, key: &str, category: Category) -> Result<String, String> {
        let mut filter = object("category", category.as_str());
        filter.insert("includeTrashed", JsonValue::Bool(false));
        let listed = self.list_items(filter)?;
        let items = listed
            .as_array()
            .or_else(|| listed.get("items").and_then(JsonValue::as_array))
            .unwrap_or_default();
        pick(items, "title", key, "Item")
    }

    /// The values of `refs`, in the same order.
    pub fn resolve(&mut self, refs: &[SecretRef]) -> Result<Vec<String>, String> {
        if refs.is_empty() {
            return Ok(Vec::new());
        }
        match self {
            Self::Local(svc) => refs.iter().map(|r| svc.resolve_ref(r)).collect(),
            Self::App(app) => {
                let mut list = JsonValue::new_array();
                for reference in refs {
                    list.push(JsonValue::String(reference.to_string()));
                }
                let mut payload = JsonValue::new_object();
                payload.insert("refs", list);
                let reply = app.call("resolve", payload)?;
                let values: Vec<String> = reply
                    .get("values")
                    .and_then(JsonValue::as_array)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect();
                if values.len() != refs.len() {
                    return Err("Invalid answer from Secure Vault Manager".to_string());
                }
                Ok(values)
            }
        }
    }

    pub fn environment_id(&mut self, name: &str) -> Result<String, String> {
        match self {
            Self::Local(svc) => svc.find_environment(name).map(|it| it.id.clone()),
            Self::App(app) => id_of(&app.call("find_environment", object("name", name))?),
        }
    }

    /// The variables of an environment with their real values.
    pub fn resolve_environment(&mut self, name: &str) -> Result<Vec<ResolvedVar>, String> {
        match self {
            Self::Local(svc) => {
                let item = svc.find_environment(name)?;
                svc.resolve_environment(item)
            }
            Self::App(app) => parse_vars(&app.call("resolve_environment", object("name", name))?),
        }
    }
}

fn local_item(svc: &VaultService, id: &str) -> Result<VaultItem, String> {
    svc.items()
        .iter()
        .find(|it| it.id == id)
        .cloned()
        .ok_or_else(|| format!("Item {id} not found"))
}

fn id_of(reply: &JsonValue) -> Result<String, String> {
    reply
        .get_string("id")
        .ok_or_else(|| "Invalid answer from Secure Vault Manager".to_string())
}

/// Reads the `vars` of an answer.
pub fn parse_vars(reply: &JsonValue) -> Result<Vec<ResolvedVar>, String> {
    let vars = reply.get("vars").and_then(JsonValue::as_array);
    vars.ok_or_else(|| "Invalid answer from Secure Vault Manager".to_string())
        .map(|vars| {
            vars.iter()
                .map(|v| ResolvedVar {
                    name: v.get_str_or("name", "").to_string(),
                    value: v.get_str_or("value", "").to_string(),
                    secret: v.get_bool_or("secret", true),
                })
                .collect()
        })
}

/// The ID of the entry with this ID, or with this name (in any case) if only one has it.
fn pick(entries: &[JsonValue], name: &str, key: &str, kind: &str) -> Result<String, String> {
    let id = |entry: &JsonValue| entry.get_str_or("id", "").to_string();
    if entries.iter().any(|e| id(e) == key) {
        return Ok(key.to_string());
    }
    let wanted = key.trim().to_lowercase();
    let matches: Vec<String> = entries
        .iter()
        .filter(|e| e.get_str_or(name, "").trim().to_lowercase() == wanted)
        .map(id)
        .collect();
    match matches.as_slice() {
        [one] => Ok(one.clone()),
        [] => Err(format!("{kind} not found: {key}")),
        many => Err(format!(
            "{kind} name is ambiguous, use its ID: {}",
            many.join(", ")
        )),
    }
}
