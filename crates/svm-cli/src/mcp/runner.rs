//! Runs one approved command for an AI assistant and collects its masked output.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use svm_domain::JsonValue;
use svm_vault::ResolvedVar;

use crate::mask::Masker;
use crate::secrets::{exit_code, set_environment};

/// Output kept of each stream; enough for a test run, small enough for a conversation.
const MAX_OUTPUT: usize = 64 * 1024;

/// Ends the command and everything it started: those processes hold the secrets too.
fn kill_all(child: &mut Child) {
    #[cfg(unix)]
    // SAFETY: `kill` has no memory preconditions. The child leads its own process group,
    // named by its pid; this runs while it still exists or right after it ended.
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    let _ = child.kill();
}

/// Reads to the end, keeps the first part; returns it masked, and whether any was left out.
fn collect(stream: Option<impl Read>, secrets: &[&str]) -> (String, bool) {
    let mut masker = Masker::new(secrets.iter().copied());
    let mut out = Vec::new();
    let mut cut = false;
    if let Some(mut stream) = stream {
        let mut buffer = [0u8; 16 * 1024];
        while let Ok(read) = stream.read(&mut buffer) {
            if read == 0 {
                break;
            }
            let masked = masker.push(&buffer[..read]);
            if out.len() < MAX_OUTPUT {
                out.extend(masked);
            } else {
                cut |= !masked.is_empty();
            }
        }
    }
    out.extend(masker.finish());
    if out.len() > MAX_OUTPUT {
        out.truncate(MAX_OUTPUT);
        cut = true;
    }
    (String::from_utf8_lossy(&out).into_owned(), cut)
}

pub fn run(
    command: &[String],
    cwd: &Path,
    vars: &[ResolvedVar],
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<JsonValue, String> {
    let mut child = Command::new(&command[0]);
    child
        .args(&command[1..])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut child, 0);
    set_environment(&mut child, vars)?;
    let mut child = child
        .spawn()
        .map_err(|e| format!("Cannot run {}: {e}", command[0]))?;

    let secrets: Vec<&str> = vars
        .iter()
        .filter(|v| v.secret)
        .map(|v| v.value.as_str())
        .collect();
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let (status, stdout, stderr) = std::thread::scope(|scope| {
        let stdout = scope.spawn(|| collect(stdout, &secrets));
        let stderr = scope.spawn(|| collect(stderr, &secrets));
        let status = loop {
            match child.try_wait() {
                Ok(None) => {}
                // What it left running would keep the output open for ever.
                done => {
                    kill_all(&mut child);
                    break done;
                }
            }
            timed_out = Instant::now() >= deadline;
            if timed_out || cancelled.load(Ordering::SeqCst) {
                kill_all(&mut child);
                break child.wait().map(Some);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let empty = || (String::new(), false);
        (
            status,
            stdout.join().unwrap_or_else(|_| empty()),
            stderr.join().unwrap_or_else(|_| empty()),
        )
    });
    let status = status.map_err(|e| e.to_string())?;
    let mut out = JsonValue::new_object();
    let code = status.map_or(1, exit_code);
    out.insert("exitCode", JsonValue::Number(f64::from(code)));
    out.insert("stdout", JsonValue::String(stdout.0));
    out.insert("stderr", JsonValue::String(stderr.0));
    if timed_out {
        out.insert("timedOut", JsonValue::Bool(true));
    }
    if stdout.1 || stderr.1 {
        out.insert("outputCut", JsonValue::Bool(true));
    }
    Ok(out)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str, timeout: Duration) -> JsonValue {
        let command = ["sh", "-c", script].map(str::to_string);
        let vars = [ResolvedVar {
            name: "TOKEN".into(),
            value: "s3cret-value".into(),
            secret: true,
        }];
        let running = AtomicBool::new(false);
        run(&command, Path::new("/"), &vars, timeout, &running).unwrap()
    }

    #[test]
    fn output_is_masked_and_limited() {
        let long = Duration::from_secs(20);
        let out = sh("echo $TOKEN; echo err-$TOKEN >&2; exit 3", long);
        assert_eq!(out.get_str_or("stdout", ""), "<concealed by svm>\n");
        assert_eq!(out.get_str_or("stderr", ""), "err-<concealed by svm>\n");
        assert_eq!(out.get_i64_or("exitCode", 0), 3);
        let out = sh("head -c 200000 /dev/zero | tr '\\0' x", long);
        assert_eq!(out.get_str_or("stdout", "").len(), MAX_OUTPUT);
        assert!(out.get_bool_or("outputCut", false));
    }

    #[test]
    fn nothing_outlives_the_call() {
        let started = Instant::now();
        let out = sh("sleep 30 & sleep 30", Duration::from_millis(300));
        assert!(out.get_bool_or("timedOut", false));
        // A process left in the background does not keep the call waiting.
        let out = sh("sleep 30 & echo done", Duration::from_secs(20));
        assert_eq!(out.get_str_or("stdout", ""), "done\n");
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
