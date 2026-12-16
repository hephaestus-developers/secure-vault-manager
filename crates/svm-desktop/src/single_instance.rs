//! One running app per user. A second launch hands its request to the first
//! instance over a local socket and exits, as the Qt build did with
//! `QLocalServer`: otherwise two copies would fight over the browser-bridge
//! and SSH-agent sockets.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::Duration;

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};

/// What a later launch asks the running instance to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// Show the main window.
    Activate,
    /// Show the main window and start a new item (`--new-item`).
    NewItem,
}

impl Request {
    fn as_line(self) -> &'static str {
        match self {
            Self::Activate => "ACTIVATE\n",
            Self::NewItem => "NEW_ITEM\n",
        }
    }

    fn parse(line: &str) -> Option<Self> {
        match line.trim() {
            "ACTIVATE" => Some(Self::Activate),
            "NEW_ITEM" => Some(Self::NewItem),
            _ => None,
        }
    }
}

/// Becomes the primary instance (returning the requests later launches
/// send), or forwards `request` to the running one and returns `None`.
pub fn acquire(request: Request) -> Option<UnboundedReceiver<Request>> {
    let (tx, rx) = unbounded();
    match imp::acquire(request, tx) {
        Ok(true) => Some(rx),
        Ok(false) => None,
        Err(err) => {
            // Never refuse to start because the lock is unusable.
            eprintln!("[single-instance] disabled: {err}");
            Some(rx)
        }
    }
}

/// Reads one request per connection and forwards it.
fn serve<S: std::io::Read>(stream: S, tx: &UnboundedSender<Request>) {
    let mut line = String::new();
    if BufReader::new(stream.take(64)).read_line(&mut line).is_ok() {
        if let Some(request) = Request::parse(&line) {
            let _ = tx.unbounded_send(request);
        }
    }
}

fn send<S: Write>(mut stream: S, request: Request) -> std::io::Result<()> {
    stream.write_all(request.as_line().as_bytes())?;
    stream.flush()
}

/// Per-user runtime directory, like the bridge and SSH-agent sockets.
fn runtime_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir).join("svm");
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join(".svm")
}

#[cfg(unix)]
mod imp {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};

    use super::*;

    pub fn acquire(request: Request, tx: UnboundedSender<Request>) -> std::io::Result<bool> {
        let dir = runtime_dir();
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)?;
        let path = dir.join("instance.sock");

        if let Ok(stream) = UnixStream::connect(&path) {
            stream.set_write_timeout(Some(Duration::from_millis(500)))?;
            send(stream, request)?;
            return Ok(false);
        }
        // Nobody answered: the socket file, if any, is stale.
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new()
            .name("svm-single-instance".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    serve(stream, &tx);
                }
            })?;
        Ok(true)
    }
}

#[cfg(windows)]
mod imp {
    //! Loopback TCP: the port is kept in the per-user runtime directory.
    use std::net::{Ipv4Addr, TcpListener, TcpStream};

    use super::*;

    pub fn acquire(request: Request, tx: UnboundedSender<Request>) -> std::io::Result<bool> {
        let dir = runtime_dir();
        std::fs::create_dir_all(&dir)?;
        let port_file = dir.join("instance.port");

        if let Some(port) = std::fs::read_to_string(&port_file)
            .ok()
            .and_then(|p| p.trim().parse::<u16>().ok())
        {
            let addr = (Ipv4Addr::LOCALHOST, port).into();
            if let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
                stream.set_write_timeout(Some(Duration::from_millis(500)))?;
                send(stream, request)?;
                return Ok(false);
            }
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        std::fs::write(&port_file, listener.local_addr()?.port().to_string())?;
        std::thread::Builder::new()
            .name("svm-single-instance".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                    serve(stream, &tx);
                }
            })?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip() {
        for request in [Request::Activate, Request::NewItem] {
            assert_eq!(Request::parse(request.as_line()), Some(request));
        }
        assert_eq!(Request::parse("QUIT\n"), None);
    }
}
