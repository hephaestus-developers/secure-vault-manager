//! # svm-ssh-agent
//!
//! Mô-đun trình phục vụ giao thức OpenSSH Agent qua Unix Domain Socket.
//!
//! Đọc khóa riêng Ed25519 và RSA (kể cả khóa có passphrase), ký yêu cầu của client,
//! và sinh cặp khóa mới kèm dấu vân tay `SHA256:...`.

pub mod key;
pub mod server;

pub use key::{
    complete_ssh_item, generate_ssh_keypair, inspect_private_key, GeneratedSshKey, SshKeyAlgorithm,
    SshKeyError, SshKeyInfo, SshPrivateKey,
};
pub use server::{handle_agent_message, SshAgentServer, StoppingConnections};
