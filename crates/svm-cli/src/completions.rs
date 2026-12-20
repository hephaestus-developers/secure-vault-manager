//! `completions`: shell completion scripts.

/// Every command with its subcommands.
pub const COMMANDS: [(&str, &[&str]); 18] = [
    ("status", &[]),
    ("init", &[]),
    ("vault", &["list", "create", "delete", "default"]),
    (
        "item",
        &[
            "list", "get", "add", "edit", "move", "trash", "restore", "purge",
        ],
    ),
    (
        "env",
        &[
            "list", "show", "create", "set", "unset", "import", "export", "delete",
        ],
    ),
    ("read", &[]),
    ("run", &[]),
    ("inject", &[]),
    ("mcp", &["serve", "config"]),
    ("totp", &[]),
    ("password", &["generate", "strength"]),
    ("ssh", &["keygen", "git-setup", "doctor"]),
    ("identity", &[]),
    ("export", &[]),
    ("import", &[]),
    ("completions", &["bash", "zsh", "fish"]),
    ("version", &[]),
    ("help", &[]),
];

pub fn script(shell: &str) -> Result<String, String> {
    let names: Vec<&str> = COMMANDS.iter().map(|(name, _)| *name).collect();
    let names = names.join(" ");
    let with_subs = COMMANDS.iter().filter(|(_, subs)| !subs.is_empty());
    match shell {
        "bash" | "zsh" => {
            let cases: String = with_subs
                .map(|(name, subs)| format!("    {name}) words=\"{}\" ;;\n", subs.join(" ")))
                .collect();
            let bash = format!(
                r#"_svm_cli() {{
  local words="" cur="${{COMP_WORDS[COMP_CWORD]}}"
  COMPREPLY=()
  if [ "$COMP_CWORD" -eq 1 ]; then
    words="{names}"
  elif [ "$COMP_CWORD" -eq 2 ]; then
    case "${{COMP_WORDS[1]}}" in
{cases}    esac
  fi
  if [ -n "$words" ]; then
    COMPREPLY=($(compgen -W "$words" -- "$cur"))
  fi
}}
complete -o default -F _svm_cli svm-cli"#
            );
            Ok(if shell == "zsh" {
                // Works both when sourced and as a file in zsh's `fpath`.
                format!("#compdef svm-cli\nautoload -U +X bashcompinit && bashcompinit\n{bash}")
            } else {
                bash
            })
        }
        "fish" => {
            let mut out =
                format!("complete -c svm-cli -n __fish_use_subcommand -f -a \"{names}\"\n");
            for (name, subs) in with_subs {
                let subs = subs.join(" ");
                out.push_str(&format!(
                    "complete -c svm-cli -n \"__fish_seen_subcommand_from {name}; and not \
                     __fish_seen_subcommand_from {subs}\" -f -a \"{subs}\"\n"
                ));
            }
            Ok(out.trim_end().to_string())
        }
        _ => Err("Use: svm-cli completions <bash|zsh|fish>".to_string()),
    }
}
