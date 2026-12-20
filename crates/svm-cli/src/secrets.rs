//! `read`, `run` and `inject`: hand secrets to other programs without writing them down.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use svm_domain::{env_field_kind, parse_dotenv, FieldKind, SecretRef, SECRET_REF_SCHEME};
use svm_storage::atomic_write_file;
use svm_vault::ResolvedVar;

use crate::args::{extract_positionals, find_flag_value, find_flag_values, has_flag};
use crate::backend::Backend;
use crate::mask::Masker;

/// Writes a file that only the user can read; refuses to replace one without `force`.
pub fn write_private(path: &str, content: &[u8], force: bool) -> Result<(), String> {
    let target = Path::new(path);
    if !force && target.symlink_metadata().is_ok() {
        return Err(format!("{path} already exists; add --force to replace it"));
    }
    atomic_write_file(target, content).map_err(|e| format!("{path}: {}", e.message()))
}

pub fn read(args: &[String]) -> Result<String, String> {
    let positionals = extract_positionals(args);
    let reference = positionals
        .get(1)
        .ok_or("Missing reference, for example svm://Personal/GitHub/password")?;
    let reference = SecretRef::parse(reference)?;
    let value = Backend::open(args)?.resolve(&[reference])?.remove(0);
    if let Some(path) = find_flag_value(args, "--out") {
        write_private(&path, value.as_bytes(), has_flag(args, "--force"))?;
        return Ok(String::new());
    }
    if has_flag(args, "--no-newline") {
        let mut stdout = std::io::stdout();
        let written = stdout.write_all(value.as_bytes());
        written
            .and_then(|()| stdout.flush())
            .map_err(|e| e.to_string())?;
        return Ok(String::new());
    }
    Ok(value)
}

/// Replaces every `{{ svm://… }}` of `template`. Other braces stay as they are.
fn fill_template(
    template: &str,
    resolve: impl FnOnce(&[SecretRef]) -> Result<Vec<String>, String>,
) -> Result<String, String> {
    let mut parts = Vec::new();
    let mut refs = Vec::new();
    let (mut copied, mut search) = (0, 0);
    while let Some(found) = template[search..].find("{{") {
        let start = search + found;
        let inner = &template[start + 2..];
        // One brace on: in `{{{svm://…}}}` the reference has the inner two.
        search = start + 1;
        if !inner.trim_start().starts_with(SECRET_REF_SCHEME) {
            continue;
        }
        let line = template[..start].lines().count().max(1);
        let end = inner
            .find("}}")
            .ok_or_else(|| format!("Line {line}: {{{{ has no matching }}}}"))?;
        let reference = SecretRef::parse(inner[..end].trim());
        refs.push(reference.map_err(|e| format!("Line {line}: {e}"))?);
        parts.push(&template[copied..start]);
        search = start + end + 4;
        copied = search;
    }
    let values = resolve(&refs)?;
    let mut out = String::new();
    for (part, value) in parts.iter().zip(&values) {
        out.push_str(part);
        out.push_str(value);
    }
    out.push_str(&template[copied..]);
    Ok(out)
}

pub fn inject(args: &[String]) -> Result<String, String> {
    let template = match find_flag_value(args, "--in") {
        Some(path) => std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?,
        None if has_flag(args, "--password-stdin") => {
            return Err("--password-stdin needs --in <FILE>".to_string())
        }
        None => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            text
        }
    };
    let filled = fill_template(&template, |refs| Backend::open(args)?.resolve(refs))?;
    match find_flag_value(args, "--out") {
        Some(path) => {
            write_private(&path, filled.as_bytes(), has_flag(args, "--force"))?;
            Ok(String::new())
        }
        None => {
            let written = std::io::stdout().write_all(filled.as_bytes());
            written.map_err(|e| e.to_string())?;
            Ok(String::new())
        }
    }
}

/// Every variable to add for `run`. Later sources win: references in the inherited
/// environment, then `--env`, then `--env-file`.
fn collect_vars(args: &[String]) -> Result<Vec<ResolvedVar>, String> {
    let is_ref = |value: &str| value.starts_with(SECRET_REF_SCHEME);
    let mut files = Vec::new();
    for path in find_flag_values(args, "--env-file") {
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
        files.extend(parse_dotenv(&text).map_err(|e| format!("{path}: {e}"))?);
    }
    let mut plain: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(_, value)| is_ref(value))
        .collect();
    let inherited = plain.len();
    plain.extend(files.into_iter().map(|var| (var.name, var.value)));

    let environments = find_flag_values(args, "--env");
    let mut refs = Vec::new();
    for (name, value) in plain.iter().filter(|(_, value)| is_ref(value)) {
        refs.push(SecretRef::parse(value).map_err(|e| format!("{name}: {e}"))?);
    }
    let mut vars = Vec::new();
    let mut values = Vec::new();
    if !refs.is_empty() || !environments.is_empty() {
        let mut backend = Backend::open(args)?;
        for name in &environments {
            vars.extend(backend.resolve_environment(name)?);
        }
        values = backend.resolve(&refs)?;
    }
    let mut values = values.into_iter();
    let mut filled = Vec::new();
    for (name, value) in plain {
        filled.push(if is_ref(&value) {
            ResolvedVar {
                value: values.next().unwrap_or_default(),
                secret: true,
                name,
            }
        } else {
            let secret = env_field_kind(&name, &value) == FieldKind::Concealed;
            ResolvedVar {
                name,
                value,
                secret,
            }
        });
    }
    let files = filled.split_off(inherited);
    filled.extend(vars);
    filled.extend(files);
    Ok(filled)
}

/// Runs `command` with the secrets in its environment. On Unix it takes the place of
/// this process, so signals, the terminal and the exit code are its own.
pub fn run(args: &[String], command: &[String]) -> Result<String, String> {
    let (program, rest) = command
        .split_first()
        .ok_or("Missing command, for example: svm-cli run --env Staging -- npm start")?;
    let vars = collect_vars(args)?;
    let mut child = Command::new(program);
    child.args(rest);
    set_environment(&mut child, &vars)?;
    if has_flag(args, "--mask") {
        let status = run_masked(child, &vars).map_err(|e| start_error(program, &e))?;
        std::process::exit(status);
    }
    start(child, program)
}

/// Adds `vars`, and keeps the master password away from the program.
pub fn set_environment(child: &mut Command, vars: &[ResolvedVar]) -> Result<(), String> {
    for var in vars {
        if var.value.contains('\0') {
            return Err(format!("{}: the value holds a NUL byte", var.name));
        }
        child.env(&var.name, &var.value);
    }
    child.env_remove("SVM_MASTER_PASSWORD");
    Ok(())
}

fn start_error(program: &str, error: &std::io::Error) -> String {
    format!("Cannot run {program}: {error}")
}

#[cfg(unix)]
fn start(mut child: Command, program: &str) -> Result<String, String> {
    use std::os::unix::process::CommandExt;
    Err(start_error(program, &child.exec()))
}

#[cfg(not(unix))]
fn start(mut child: Command, program: &str) -> Result<String, String> {
    let status = child.status().map_err(|e| start_error(program, &e))?;
    std::process::exit(status.code().unwrap_or(1));
}

/// The exit code a shell reports: 128 + n for a program ended by signal n.
pub fn exit_code(status: std::process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128 + signal;
        }
    }
    status.code().unwrap_or(1)
}

fn run_masked(mut child: Command, vars: &[ResolvedVar]) -> std::io::Result<i32> {
    child.stdout(Stdio::piped()).stderr(Stdio::piped());
    signals::forward();
    let mut child = child.spawn()?;
    signals::set_target(child.id());
    let secrets: Vec<&str> = vars
        .iter()
        .filter(|v| v.secret)
        .map(|v| v.value.as_str())
        .collect();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    std::thread::scope(|scope| {
        scope.spawn(|| copy_masked(stdout, &mut std::io::stdout(), &secrets));
        scope.spawn(|| copy_masked(stderr, &mut std::io::stderr(), &secrets));
    });
    Ok(exit_code(child.wait()?))
}

fn copy_masked(from: Option<impl Read>, to: &mut impl Write, secrets: &[&str]) {
    let Some(mut from) = from else { return };
    let mut masker = Masker::new(secrets.iter().copied());
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        let shown = masker.push(&buffer[..read]);
        if to.write_all(&shown).and_then(|()| to.flush()).is_err() {
            return;
        }
    }
    let _ = to.write_all(&masker.finish()).and_then(|()| to.flush());
}

/// While the output is masked this process stays in between: it must outlive the
/// program, and pass on the signals that were meant for it.
#[cfg(unix)]
mod signals {
    use std::sync::atomic::{AtomicI32, Ordering};

    static TARGET: AtomicI32 = AtomicI32::new(0);

    extern "C" fn pass_on(signal: libc::c_int) {
        let target = TARGET.load(Ordering::Relaxed);
        if target > 0 {
            // SAFETY: `kill` is async-signal-safe.
            unsafe { libc::kill(target, signal) };
        }
    }

    /// Ctrl-C and Ctrl-\ already reach the program through the terminal.
    extern "C" fn ignore(_: libc::c_int) {}

    /// Handlers, unlike ignored signals, are not inherited by the started program.
    pub fn forward() {
        let pass_on = pass_on as *const () as libc::sighandler_t;
        let ignore = ignore as *const () as libc::sighandler_t;
        // SAFETY: both handlers only use async-signal-safe operations.
        unsafe {
            libc::signal(libc::SIGTERM, pass_on);
            libc::signal(libc::SIGHUP, pass_on);
            libc::signal(libc::SIGINT, ignore);
            libc::signal(libc::SIGQUIT, ignore);
        }
    }

    pub fn set_target(pid: u32) {
        TARGET.store(pid as i32, Ordering::Relaxed);
    }
}

#[cfg(not(unix))]
mod signals {
    pub fn forward() {}
    pub fn set_target(_pid: u32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_keep_everything_but_references() {
        let resolve = |refs: &[SecretRef]| Ok(refs.iter().map(|r| r.field.clone()).collect());
        let filled = fill_template(
            "a: {{ svm://V/I/user }}\nb: {{ .Other }} {{{svm://V/I/pass}}}\n{{",
            resolve,
        );
        assert_eq!(filled.unwrap(), "a: user\nb: {{ .Other }} {pass}\n{{");
        assert_eq!(fill_template("{a}", resolve).unwrap(), "{a}");
        let error = fill_template("\n{{ svm://V }}", resolve).unwrap_err();
        assert!(error.starts_with("Line "), "{error}");
        assert!(fill_template("{{svm://V/I/pass", resolve).is_err());
    }
}
