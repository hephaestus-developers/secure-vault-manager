//! `ssh git-setup` and `ssh doctor`: make Git and SSH use the keys in the vault.

use std::path::PathBuf;
use std::process::Command;

use svm_domain::{Category, JsonValue};
use svm_ssh_agent::SshAgentServer;

use crate::args::{find_flag_value, has_flag};
use crate::backend::{object, Backend};

fn git(args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run git: {e}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
    }
    let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(if error.is_empty() {
        format!("git {} failed", args.join(" "))
    } else {
        error
    })
}

/// Points Git's signing at an SSH key in the vault: for the repository in the current
/// folder, or for all of them with `--global`.
pub fn git_setup(args: &[String]) -> Result<String, String> {
    let key = find_flag_value(args, "--key").ok_or("Missing --key <ITEM_ID|TITLE>")?;
    let scope = if has_flag(args, "--global") {
        "--global"
    } else {
        git(&["rev-parse", "--git-dir"])
            .map_err(|_| "This folder is not a Git repository; use --global for all of them")?;
        "--local"
    };
    let mut backend = Backend::open(args)?;
    let id = backend.find_item_id(&key, Category::SshKey)?;
    let item = backend.item_json(&id, false)?;
    let public = item.get_str_or("sshPublicKey", "").trim().to_string();
    let mut words = public.split_whitespace();
    let (Some(kind), Some(blob)) = (words.next(), words.next()) else {
        return Err("This item has no public key".to_string());
    };
    let public = format!("{kind} {blob}");
    let email = git(&["config", "user.email"])
        .map_err(|_| "Set your Git email first: git config --global user.email you@example.com")?;

    // Git checks signatures against this list.
    let signers = git(&["config", "--type=path", "gpg.ssh.allowedSignersFile"]).unwrap_or_default();
    let signers_file = if signers.is_empty() {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        let home = PathBuf::from(home.ok_or("No home folder")?);
        home.join(".ssh").join("allowed_signers")
    } else {
        PathBuf::from(&signers)
    };
    let known = match std::fs::read_to_string(&signers_file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("{}: {e}", signers_file.display())),
    };
    let signer = format!("{email} {public}");
    if !known.lines().any(|line| line.trim() == signer) {
        use std::io::Write;
        if let Some(folder) = signers_file.parent() {
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        }
        let separator = if known.is_empty() || known.ends_with('\n') {
            ""
        } else {
            "\n"
        };
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&signers_file)
            .and_then(|mut file| file.write_all(format!("{separator}{signer}\n").as_bytes()))
            .map_err(|e| format!("{}: {e}", signers_file.display()))?;
    }

    let signers_text = signers_file.to_string_lossy().into_owned();
    let signing_key = format!("key::{public}");
    let mut settings = vec![
        ("gpg.format", "ssh"),
        ("user.signingkey", signing_key.as_str()),
        ("commit.gpgsign", "true"),
        ("tag.gpgsign", "true"),
    ];
    if signers.is_empty() {
        settings.push(("gpg.ssh.allowedSignersFile", &signers_text));
    }
    let mut previous = JsonValue::new_object();
    for (name, value) in settings {
        let before = git(&["config", scope, "--get", name]).unwrap_or_default();
        if before != value {
            if !before.is_empty() {
                previous.insert(name, JsonValue::String(before));
            }
            git(&["config", scope, name, value])?;
        }
    }
    let mut out = object("signingKey", &public);
    out.insert("scope", JsonValue::String(scope[2..].to_string()));
    out.insert("allowedSigners", JsonValue::String(signers_text));
    // What was replaced, so that it can be put back.
    out.insert("previous", previous);
    Ok(out.to_json_string())
}

/// Says whether SSH and Git will use the vault's keys, and what to change if not.
pub fn doctor() -> Result<String, String> {
    let agent = SshAgentServer::new();
    let address = agent.socket_path();
    let mut lines = Vec::new();
    let mut check = |ok: bool, good: String, bad: String| {
        lines.push(if ok {
            format!("ok    {good}")
        } else {
            format!("FIX   {bad}")
        });
        ok
    };
    // Asks this agent by its address, whatever SSH_AUTH_SOCK says.
    let keys = Command::new("ssh-add")
        .arg("-l")
        .env("SSH_AUTH_SOCK", address)
        .output();
    match keys {
        Err(e) => {
            check(false, String::new(), format!("ssh-add cannot run: {e}"));
        }
        Ok(output) => {
            let code = output.status.code();
            let running = check(
                matches!(code, Some(0 | 1)),
                format!("The SSH agent answers at {address}"),
                "The SSH agent does not answer. Open Secure Vault Manager and turn it on in Settings."
                    .to_string(),
            );
            if running {
                let count = String::from_utf8_lossy(&output.stdout).lines().count();
                check(
                    code == Some(0),
                    format!("It offers {count} key(s)"),
                    "It offers no keys. Unlock the vault and add an SSH key to it.".to_string(),
                );
            }
        }
    }
    let uses_agent = if cfg!(windows) {
        // OpenSSH for Windows uses this pipe by itself.
        true
    } else {
        // What ssh would use for a host, which also covers IdentityAgent in ~/.ssh/config.
        let configured = Command::new("ssh").args(["-G", "example.com"]).output();
        let configured = configured.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let identity_agent = configured.unwrap_or_default();
        let identity_agent = identity_agent
            .lines()
            .find_map(|line| line.strip_prefix("identityagent "));
        match identity_agent {
            Some(path) if path != "SSH_AUTH_SOCK" => path == address,
            _ => std::env::var("SSH_AUTH_SOCK").is_ok_and(|sock| sock == address),
        }
    };
    check(
        uses_agent,
        "SSH uses this agent".to_string(),
        format!(
            "SSH uses another agent. Add to your shell profile: export SSH_AUTH_SOCK=\"{address}\""
        ),
    );
    let signs = git(&["config", "gpg.format"]).is_ok_and(|format| format == "ssh")
        && git(&["config", "--type=bool", "commit.gpgsign"]).is_ok_and(|on| on == "true");
    check(
        signs,
        "Git signs commits with SSH keys".to_string(),
        "Git does not sign commits with SSH keys. If you want that: svm-cli ssh git-setup --key <KEY>"
            .to_string(),
    );
    Ok(lines.join("\n"))
}
