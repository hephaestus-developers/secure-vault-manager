//! # svm-ssh-agent
//!
//! Mô-đun trình phục vụ giao thức OpenSSH Agent qua Unix Domain Socket, hoặc Named Pipe trên Windows.
//!
//! Đọc khóa riêng Ed25519, ECDSA và RSA (kể cả khóa có passphrase), ký yêu cầu của client,
//! và sinh cặp khóa mới kèm dấu vân tay `SHA256:...`.

pub mod key;
pub mod request;
pub mod server;

pub use key::{
    complete_ssh_item, generate_ssh_keypair, inspect_private_key, GeneratedSshKey, SshKeyAlgorithm,
    SshKeyError, SshKeyInfo, SshPrivateKey,
};
pub use request::{AgentClient, BoundHost, SignPurpose, SignRequest};
pub use server::{handle_agent_message, SshAgentServer};
pub use svm_ipc::StoppingConnections;
