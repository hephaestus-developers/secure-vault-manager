//! # svm-ipc
//!
//! Kênh giao tiếp cục bộ giữa các tiến trình của Secure Vault Manager: khung bản tin
//! (4-byte Little-Endian Length-prefixed), máy chủ socket / named pipe dùng chung
//! ([`LocalServer`]), danh tính tiến trình gọi ([`PeerInfo`]) và phía khách ([`LocalClient`]).

pub mod client;
pub mod endpoint;
pub mod peer;
pub mod server;

pub use client::LocalClient;
pub use endpoint::{read_frame, write_frame, IpcEndpoint, MAX_FRAME_LEN};
pub use peer::PeerInfo;
pub use server::{LocalServer, LocalStream, StoppingConnections};

/// Tên kênh dành cho công cụ dòng lệnh (`svm-cli`) và máy chủ MCP.
pub const CLI_CHANNEL: &str = "cli";

/// Địa chỉ của kênh `name` cho người dùng hiện tại: đường dẫn socket, hoặc tên named
/// pipe trên Windows.
pub fn channel_address(name: &str) -> String {
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "default".to_string());
        let user: String = user
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        format!(r"\\.\pipe\hephaestus-svm-{name}-{user}")
    }
    #[cfg(not(windows))]
    {
        match std::env::var("XDG_RUNTIME_DIR") {
            Ok(dir) if !dir.is_empty() => format!("{dir}/svm/{name}.sock"),
            _ => {
                let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
                format!("{home}/.svm/{name}.sock")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn test_ipc_framing_roundtrip() {
        let msg = b"{\"cmd\":\"ping\"}";
        let frame = IpcEndpoint::encode_frame(msg).expect("encode");
        let decoded = IpcEndpoint::decode_frame(&frame).expect("decode");
        assert_eq!(decoded, msg);
    }

    #[test]
    fn frames_that_are_empty_or_too_long_are_refused() {
        assert!(read_frame(&mut &0u32.to_le_bytes()[..]).is_err());
        assert!(read_frame(&mut &u32::MAX.to_le_bytes()[..]).is_err());
        assert!(read_frame(&mut &[5, 0, 0, 0, b'a'][..]).is_err());
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn server_knows_its_peer_and_stops_with_idle_clients() {
        let dir = std::env::temp_dir().join(format!("svm-ipc-{}", std::process::id()));
        let address = dir.join("t.sock").to_string_lossy().into_owned();
        let (peers, seen) = mpsc::channel();
        let mut server = LocalServer::default();
        server
            .start(&address, move |stream, peer| {
                let _ = peers.send(peer.clone());
                while let Ok(request) = read_frame(stream) {
                    if write_frame(stream, &request).is_err() {
                        break;
                    }
                }
            })
            .expect("start");
        let mut client = LocalClient::connect(&address).expect("connect");
        assert_eq!(client.call("ping").expect("call"), "ping");
        let peer = seen.recv().expect("peer");
        assert_eq!(peer.pid, std::process::id());
        let exe = std::env::current_exe().expect("exe");
        assert_eq!(std::path::Path::new(&peer.exe), exe);
        assert!(!peer.name.is_empty() && !peer.scope.is_empty());
        assert!(peer.process_key.starts_with(&format!("{}:", peer.pid)));
        // The client is idle: stopping must not wait for it to speak.
        server.stop();
        assert!(client.call("late").is_err());
        assert!(LocalClient::connect(&address).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
