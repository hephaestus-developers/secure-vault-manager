//! Runs the real `svm-cli` program, alone and against the core of the desktop app.
#![cfg(unix)]

use std::ffi::{c_char, c_void, CStr};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use svm_core::bridge::{create_context, FfiContext};
use svm_domain::JsonValue;

const EVENT_PROMPT: i32 = 4;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        // Short: a socket path has room for about 100 characters.
        let name = format!("svm{}", &svm_crypto::generate_uuid_v4()[..8]);
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(dir.join("run")).unwrap();
        Self(dir)
    }

    /// `svm-cli` with nothing of the user's own setup.
    fn cli(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_svm-cli"));
        command
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::null())
            .env("HOME", &self.0)
            .env("XDG_RUNTIME_DIR", self.0.join("run"))
            .env("SVM_DATA_DIR", self.0.join("data"))
            .env("GIT_CONFIG_GLOBAL", self.0.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env_remove("SSH_AUTH_SOCK")
            .env_remove("SVM_MASTER_PASSWORD");
        command
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[track_caller]
fn ok(output: Output) -> String {
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{error}");
    text(&output)
}

fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().unwrap().permissions().mode() & 0o777
}

#[test]
fn commands_get_secrets_without_the_app() {
    let folder = Folder::new();
    let run = |args: &[&str]| {
        let mut command = folder.cli(args);
        command.env("SVM_MASTER_PASSWORD", "pw").output().unwrap()
    };
    ok(run(&["init", "--name", "Personal"]));
    ok(run(&[
        "item",
        "add",
        "--title",
        "DB",
        "--pass",
        "s3cret-pw",
    ]));
    std::fs::write(
        folder.0.join("vars"),
        "DB_PASSWORD=svm://Personal/DB/password\nPORT=80\n",
    )
    .unwrap();
    ok(run(&["env", "create", "Dev", "--from", "vars"]));
    ok(run(&[
        "env",
        "set",
        "Dev",
        "PORT=81",
        "API_TOKEN=t0ken-value",
    ]));
    assert!(!run(&["env", "create", "dev"]).status.success());
    let shown = ok(run(&["env", "show", "Dev"]));
    assert!(shown.contains("DB/password") && !shown.contains("t0ken-value"));

    let reference = "svm://personal/db/password";
    assert_eq!(ok(run(&["read", reference])), "s3cret-pw\n");
    assert_eq!(ok(run(&["read", "--no-newline", reference])), "s3cret-pw");

    // The program gets the values, its own arguments, and not the master password.
    let script = r#"echo "$DB_PASSWORD $PORT $API_TOKEN [$SVM_MASTER_PASSWORD] $1"; exit 7"#;
    let program = ["--", "sh", "-c", script, "sh", "--help"];
    let output = run(&[&["run", "--env", "Dev"], &program[..]].concat());
    assert_eq!(output.status.code(), Some(7));
    assert_eq!(text(&output), "s3cret-pw 81 t0ken-value [] --help\n");
    let output = run(&[&["run", "--mask", "--env", "Dev"], &program[..]].concat());
    assert_eq!(output.status.code(), Some(7));
    assert_eq!(
        text(&output),
        "<concealed by svm> 81 <concealed by svm> [] --help\n"
    );
    let killed = run(&["run", "--mask", "--", "sh", "-c", "kill -9 $$"]);
    assert_eq!(killed.status.code(), Some(137));
    // A missing secret means the program does not start.
    std::fs::write(folder.0.join("bad"), "X=svm://Personal/None/password\n").unwrap();
    let output = run(&["run", "--env-file", "bad", "--", "touch", "started"]);
    assert!(!output.status.success() && !folder.0.join("started").exists());

    std::fs::write(
        folder.0.join("tpl"),
        "pw: {{ svm://Personal/DB/password }}\n",
    )
    .unwrap();
    let inject = ["inject", "--in", "tpl", "--out", "conf"];
    ok(run(&inject));
    let conf = folder.0.join("conf");
    assert_eq!(std::fs::read_to_string(&conf).unwrap(), "pw: s3cret-pw\n");
    assert_eq!(mode(&conf), 0o600);
    assert!(!run(&inject).status.success());
    ok(run(&[&inject[..], &["--force"]].concat()));

    // A shared file with references gives the same values.
    let shared = ok(run(&["env", "export", "Dev", "--references"]));
    assert!(!shared.contains("s3cret-pw") && !shared.contains("t0ken-value"));
    std::fs::write(folder.0.join("shared"), shared).unwrap();
    let script = r#"echo "$DB_PASSWORD $API_TOKEN""#;
    let args = ["run", "--env-file", "shared", "--", "sh", "-c", script];
    assert_eq!(ok(run(&args)), "s3cret-pw t0ken-value\n");

    // Without a password or the app, say what to do; a password can be piped in.
    let output = folder.cli(&["item", "list"]).output().unwrap();
    assert!(String::from_utf8_lossy(&output.stderr).contains("--password-stdin"));
    let mut child = folder
        .cli(&["read", "--password-stdin", reference])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"pw\n").unwrap();
    assert_eq!(ok(child.wait_with_output().unwrap()), "s3cret-pw\n");
}

unsafe extern "C" fn on_event(kind: i32, payload: *const c_char, sender: *mut c_void) {
    if kind == EVENT_PROMPT {
        let sender = &*(sender as *const Sender<JsonValue>);
        let text = CStr::from_ptr(payload).to_string_lossy();
        let _ = sender.send(JsonValue::parse(&text).unwrap());
    }
}

/// Answers the next question in the app.
fn answer(core: &mut FfiContext, prompts: &Receiver<JsonValue>, approve: bool) -> JsonValue {
    let prompt = prompts.recv_timeout(Duration::from_secs(20)).unwrap();
    let id = prompt.get_str_or("request_id", "").to_string();
    core.prompt_respond(&id, approve, true);
    prompt
}

#[test]
fn the_app_answers_for_the_vault() {
    let folder = Folder::new();
    // Only this test uses the variable in this process.
    std::env::set_var("XDG_RUNTIME_DIR", folder.0.join("run"));
    let data = folder.0.join("data");
    let mut core = create_context(data.to_str().unwrap());
    let (sender, prompts) = channel::<JsonValue>();
    let sender = Box::new(sender);
    let pointer: *const Sender<JsonValue> = &*sender;
    core.set_event_callback(on_event as *const () as usize, pointer as usize);
    assert!(core.create_vault("Personal", "pw").success);
    assert!(core.save_settings(r#"{"mcp_enabled":true}"#).success);
    assert!(core.start_cli_channel().success);

    let args = ["item", "add", "--title", "DB", "--pass", "s3cret-pw"];
    let spawn = |args: &[&str]| {
        let mut command = folder.cli(args);
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        command.spawn().unwrap()
    };
    let child = spawn(&args);
    let prompt = answer(&mut core, &prompts, false);
    assert_eq!(
        prompt.get_str_or("command", ""),
        "svm-cli item add --title … --pass …"
    );
    assert_eq!(prompt.get_str_or("program", ""), "svm-cli");
    assert!(!child.wait_with_output().unwrap().status.success());

    let child = spawn(&args);
    answer(&mut core, &prompts, true);
    ok(child.wait_with_output().unwrap());
    // Approved for the next minutes, from here on.
    let run = |args: &[&str]| ok(folder.cli(args).output().unwrap());
    run(&["env", "create", "Dev"]);
    run(&[
        "env",
        "set",
        "Dev",
        "DB_PASSWORD=svm://Personal/DB/password",
    ]);
    let print = ["sh", "-c", "echo $DB_PASSWORD"];
    let shown = run(&[&["run", "--env", "Dev", "--"], &print[..]].concat());
    assert_eq!(shown, "s3cret-pw\n");
    assert!(run(&["env", "list"]).contains("Dev"));

    let mut server = folder
        .cli(&["mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    let mut output = BufReader::new(server.stdout.take().unwrap()).lines();
    let mut send = |name: &str, arguments: &str| {
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#
        );
        writeln!(input, "{request}").unwrap();
    };
    let command = format!(
        r#"{{"environment":"Dev","command":["sh","-c","echo $DB_PASSWORD"],"cwd":"{}"}}"#,
        folder.0.display()
    );
    send("run_with_environment", &command);
    let reply = output.next().unwrap().unwrap();
    assert!(reply.contains("not shared with AI"), "{reply}");

    // The user shares the environment.
    let listed = JsonValue::parse(&run(&["env", "show", "Dev"])).unwrap();
    let id = listed.get_string("id").unwrap();
    let item = core.get_item(&id).value;
    let mut item = JsonValue::parse(&item).unwrap();
    item.insert("aiAccess", JsonValue::Bool(true));
    assert!(core.upsert_item(&item.to_json_string()).success);

    send("run_with_environment", &command);
    let prompt = answer(&mut core, &prompts, true);
    assert_eq!(
        prompt.get_str_or("command", ""),
        "sh -c 'echo $DB_PASSWORD'"
    );
    assert_eq!(prompt.get_str_or("target", ""), "Dev");
    let reply = output.next().unwrap().unwrap();
    assert!(reply.contains("<concealed by svm>"), "{reply}");
    assert!(!reply.contains("s3cret-pw"));
    // Closing its input ends the server, even while it waits for an answer.
    send("run_with_environment", &command);
    prompts.recv_timeout(Duration::from_secs(20)).unwrap();
    drop(input);
    let started = std::time::Instant::now();
    assert!(server.wait().unwrap().success());
    assert!(started.elapsed() < Duration::from_secs(5));

    core.stop_cli_channel();
    drop(core);
    drop(sender);
}

/// Git signs a commit with a key that is only in the vault, and verifies it.
#[test]
fn git_signs_with_a_key_in_the_vault() {
    let folder = Folder::new();
    let run = |args: &[&str]| {
        let mut command = folder.cli(args);
        ok(command.env("SVM_MASTER_PASSWORD", "pw").output().unwrap())
    };
    run(&["init"]);
    let pair = JsonValue::parse(&run(&["ssh", "keygen", "--comment", "x"])).unwrap();
    let pem = pair.get_string("privateKeyPem").unwrap();
    std::fs::write(folder.0.join("key"), &pem).unwrap();
    let add = ["item", "add", "--category", "ssh_key", "--title", "Git key"];
    run(&[&add[..], &["--ssh-key", "key"]].concat());
    std::fs::remove_file(folder.0.join("key")).unwrap();

    let socket = folder.0.join("agent.sock");
    let mut agent = svm_ssh_agent::SshAgentServer::with_socket_path(socket.to_str().unwrap());
    let mut item = svm_domain::VaultItem {
        category: svm_domain::Category::SshKey,
        ssh_private_key: pem,
        ..Default::default()
    };
    svm_ssh_agent::complete_ssh_item(&mut item);
    let (sender, requests) = channel();
    let sender = std::sync::Mutex::new(sender);
    agent.set_approval_callback(move |request| {
        let _ = sender.lock().unwrap().send(request.purpose.clone());
        true
    });
    agent.sync_keys(true, &[item], true);
    assert!(agent.start());

    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        command
            .args(args)
            .current_dir(&folder.0)
            .env("HOME", &folder.0)
            .env("GIT_CONFIG_GLOBAL", folder.0.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("SSH_AUTH_SOCK", &socket);
        command.output().unwrap()
    };
    ok(git(&["init", "-q"]));
    ok(git(&["config", "user.email", "dev@example.com"]));
    ok(git(&["config", "user.name", "Dev"]));
    ok(git(&["config", "user.signingkey", "OLD"]));
    let setup = run(&["ssh", "git-setup", "--key", "git key"]);
    assert!(setup.contains(r#""user.signingkey":"OLD""#), "{setup}");
    run(&["ssh", "git-setup", "--key", "git key"]);
    let signers = std::fs::read_to_string(folder.0.join(".ssh/allowed_signers")).unwrap();
    assert_eq!(signers.lines().count(), 1);
    ok(git(&["commit", "-q", "--allow-empty", "-m", "signed"]));
    let verified = git(&["verify-commit", "HEAD"]);
    let report = String::from_utf8_lossy(&verified.stderr).into_owned();
    assert!(
        verified.status.success() && report.contains("Good"),
        "{report}"
    );
    let purpose = requests.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(purpose, svm_ssh_agent::SignPurpose::Git);
    agent.stop();
}

#[test]
fn init_does_not_replace_a_vault() {
    let folder = Folder::new();
    let run = |args: &[&str], password: &str| {
        let mut command = folder.cli(args);
        command.env("SVM_MASTER_PASSWORD", password);
        command.output().unwrap()
    };
    assert!(run(&["init"], "first-password").status.success());
    let file = folder.0.join("data").join("vault.svm");
    let vault = std::fs::read(&file).unwrap();
    let again = run(&["init"], "second-password");
    assert!(!again.status.success());
    assert!(String::from_utf8_lossy(&again.stderr).contains("already exists"));
    assert_eq!(std::fs::read(&file).unwrap(), vault);
    assert!(run(&["vault", "list"], "first-password").status.success());
}
