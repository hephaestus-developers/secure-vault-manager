//! The encrypted channel, and the messages of a sync.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use snow::{Builder, HandshakeState, TransportState};
use svm_crypto::{hex_encode, hmac_sha256, random_bytes, sha256, zeroize_slice, zeroize_string};

use crate::{LanError, Stopper};

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
/// Mixed into the handshake: a device that speaks another version cannot finish it.
const PROLOGUE: &[u8] = b"svm-lan-sync/1";

/// Limits of Noise.
const MAX_FRAME: usize = 65535;
const TAG: usize = 16;
const MAX_CHUNK: usize = MAX_FRAME - TAG;

/// Far above any real vault; keeps a broken length from filling the memory.
const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_NAME: usize = 64;

/// For each step of the handshake.
const HANDSHAKE_TIME: Duration = Duration::from_secs(5);
/// How long a transfer may stand still.
const STALL_TIME: Duration = Duration::from_secs(20);
/// How often waiting looks whether it was stopped.
const TICK: Duration = Duration::from_millis(200);

const KIND_FILE: u8 = 1;
const KIND_REFUSED: u8 = 2;
const KIND_FAILED: u8 = 3;
const KIND_DONE: u8 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// A sync file, encrypted with [`Peer::file_password`].
    File(Vec<u8>),
    /// The user of the computer said no.
    Refused,
    /// The other device could not do its part.
    Failed,
    /// What was sent is saved.
    Done,
}

/// The device at the other end of a finished handshake.
pub struct Peer {
    stream: TcpStream,
    noise: TransportState,
    stop: Stopper,
    name: String,
    code: String,
    password: String,
}

impl Drop for Peer {
    fn drop(&mut self) {
        zeroize_string(&mut self.password);
    }
}

fn broken(_: snow::Error) -> LanError {
    LanError::Closed
}

fn read_full(
    stream: &mut TcpStream,
    buf: &mut [u8],
    patience: Duration,
    stop: &Stopper,
) -> Result<(), LanError> {
    let deadline = Instant::now() + patience;
    let mut filled = 0;
    while filled < buf.len() {
        if stop.is_stopped() {
            return Err(LanError::Stopped);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(LanError::Closed);
        }
        let wait = left.min(TICK).max(Duration::from_millis(1));
        stream
            .set_read_timeout(Some(wait))
            .map_err(|_| LanError::Closed)?;
        match stream.read(&mut buf[filled..]) {
            Ok(0) => return Err(LanError::Closed),
            Ok(n) => filled += n,
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(_) => return Err(LanError::Closed),
        }
    }
    Ok(())
}

/// Reads one frame: two bytes for its length, then as many.
fn read_frame(
    stream: &mut TcpStream,
    patience: Duration,
    stop: &Stopper,
) -> Result<Vec<u8>, LanError> {
    let mut length = [0u8; 2];
    read_full(stream, &mut length, patience, stop)?;
    let mut frame = vec![0u8; usize::from(u16::from_be_bytes(length))];
    read_full(stream, &mut frame, patience.min(STALL_TIME), stop)?;
    Ok(frame)
}

fn write_frame(stream: &mut TcpStream, frame: &[u8]) -> Result<(), LanError> {
    let length = u16::try_from(frame.len()).map_err(|_| LanError::TooLarge)?;
    let mut bytes = Vec::with_capacity(2 + frame.len());
    bytes.extend_from_slice(&length.to_be_bytes());
    bytes.extend_from_slice(frame);
    stream.write_all(&bytes).map_err(|_| LanError::Closed)
}

/// Six digits that are equal on both sides only without somebody in between.
fn code_of(session: &[u8], joiner: &[u8; 32], host: &[u8; 32]) -> String {
    let mut text = b"svm-lan-sync code".to_vec();
    text.extend_from_slice(session);
    text.extend_from_slice(joiner);
    text.extend_from_slice(host);
    let hash = sha256(&text);
    let number = hash[..8].iter().fold(0u64, |n, b| n << 8 | u64::from(*b));
    format!("{:06}", number % 1_000_000)
}

/// A name from another device, fit to be shown.
fn clean_name(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let shown = text.chars().filter(|c| !c.is_control());
    shown.take(MAX_NAME).collect::<String>().trim().to_string()
}

fn handshake(key: &[u8; 32], is_host: bool) -> Result<HandshakeState, snow::Error> {
    let builder = Builder::new(PATTERN.parse()?)
        .prologue(PROLOGUE)?
        .psk(0, key)?;
    if is_host {
        builder.build_responder()
    } else {
        builder.build_initiator()
    }
}

impl Peer {
    /// The phone's half of the handshake.
    pub(crate) fn join(
        mut stream: TcpStream,
        key: &[u8; 32],
        name: &str,
        stop: Stopper,
    ) -> Result<Self, LanError> {
        prepare(&stream)?;
        let mut noise = handshake(key, false).map_err(broken)?;
        let mut buf = vec![0u8; MAX_FRAME];
        let length = noise.write_message(&[], &mut buf).map_err(broken)?;
        write_frame(&mut stream, &buf[..length])?;
        let answer = read_frame(&mut stream, HANDSHAKE_TIME, &stop)?;
        noise.read_message(&answer, &mut buf).map_err(broken)?;

        let mut peer = Self::new(stream, noise, key, stop)?;
        // The host commits to its number before it sees ours, so that somebody in between
        // cannot try numbers until the codes on both sides are equal.
        let commitment = peer.receive_frame(HANDSHAKE_TIME)?;
        let mut mine = [0u8; 32];
        random_bytes(&mut mine);
        let mut hello = mine.to_vec();
        hello.extend(name.chars().take(MAX_NAME).collect::<String>().bytes());
        peer.send_frame(&hello)?;
        let theirs: [u8; 32] = peer
            .receive_frame(HANDSHAKE_TIME)?
            .try_into()
            .map_err(|_| LanError::Closed)?;
        if commitment != sha256(&theirs) {
            return Err(LanError::Closed);
        }
        peer.code = code_of(peer.code.as_bytes(), &mine, &theirs);
        Ok(peer)
    }

    /// The computer's half of the handshake.
    pub(crate) fn welcome(
        mut stream: TcpStream,
        key: &[u8; 32],
        stop: Stopper,
    ) -> Result<Self, LanError> {
        prepare(&stream)?;
        let mut noise = handshake(key, true).map_err(broken)?;
        let mut buf = vec![0u8; MAX_FRAME];
        let hello = read_frame(&mut stream, HANDSHAKE_TIME, &stop)?;
        noise.read_message(&hello, &mut buf).map_err(broken)?;
        let length = noise.write_message(&[], &mut buf).map_err(broken)?;
        write_frame(&mut stream, &buf[..length])?;

        let mut peer = Self::new(stream, noise, key, stop)?;
        let mut mine = [0u8; 32];
        random_bytes(&mut mine);
        peer.send_frame(&sha256(&mine))?;
        // The first thing that only a device with the key can send: before this, the
        // greeting may have been one recorded earlier.
        let hello = peer.receive_frame(HANDSHAKE_TIME)?;
        let (theirs, name) = hello.split_first_chunk::<32>().ok_or(LanError::Closed)?;
        peer.send_frame(&mine)?;
        peer.name = clean_name(name);
        peer.code = code_of(peer.code.as_bytes(), theirs, &mine);
        Ok(peer)
    }

    /// `code` holds the hash of the handshake until the numbers are exchanged.
    fn new(
        stream: TcpStream,
        noise: HandshakeState,
        key: &[u8; 32],
        stop: Stopper,
    ) -> Result<Self, LanError> {
        let session = noise.get_handshake_hash().to_vec();
        let mut salted = b"svm-lan-sync file".to_vec();
        salted.extend_from_slice(&session);
        let mut password = hmac_sha256(key, &salted);
        let peer = Self {
            stream,
            noise: noise.into_transport_mode().map_err(broken)?,
            stop,
            name: String::new(),
            code: hex_encode(&session),
            password: hex_encode(&password),
        };
        zeroize_slice(&mut password);
        Ok(peer)
    }

    /// What the other device calls itself; only the computer is told.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Six digits for the user to compare.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Of the sync files in this session. Derived from the key in the QR code, so that a
    /// flaw in the channel alone does not reveal what they hold.
    pub fn file_password(&self) -> &str {
        &self.password
    }

    pub fn stopper(&self) -> Stopper {
        self.stop.clone()
    }

    fn send_frame(&mut self, plain: &[u8]) -> Result<(), LanError> {
        let mut frame = vec![0u8; plain.len() + TAG];
        let length = self
            .noise
            .write_message(plain, &mut frame)
            .map_err(broken)?;
        write_frame(&mut self.stream, &frame[..length])
    }

    fn receive_frame(&mut self, patience: Duration) -> Result<Vec<u8>, LanError> {
        let frame = read_frame(&mut self.stream, patience, &self.stop)?;
        let mut plain = vec![0u8; frame.len()];
        let length = self
            .noise
            .read_message(&frame, &mut plain)
            .map_err(broken)?;
        plain.truncate(length);
        Ok(plain)
    }

    pub fn send(&mut self, message: &Message) -> Result<(), LanError> {
        let (kind, file): (u8, &[u8]) = match message {
            Message::File(file) => (KIND_FILE, file),
            Message::Refused => (KIND_REFUSED, &[]),
            Message::Failed => (KIND_FAILED, &[]),
            Message::Done => (KIND_DONE, &[]),
        };
        let length = file.len() as u64;
        if length > MAX_FILE {
            return Err(LanError::TooLarge);
        }
        let mut head = vec![kind];
        head.extend_from_slice(&length.to_be_bytes());
        self.send_frame(&head)?;
        for chunk in file.chunks(MAX_CHUNK) {
            if self.stop.is_stopped() {
                return Err(LanError::Stopped);
            }
            self.send_frame(chunk)?;
        }
        Ok(())
    }

    /// Waits for the next message for up to `patience`.
    pub fn receive(&mut self, patience: Duration) -> Result<Message, LanError> {
        let head = self.receive_frame(patience)?;
        let (kind, length) = head.split_first().ok_or(LanError::Closed)?;
        let length = <[u8; 8]>::try_from(length).map_err(|_| LanError::Closed)?;
        let length = u64::from_be_bytes(length);
        match (*kind, length) {
            (KIND_REFUSED, 0) => Ok(Message::Refused),
            (KIND_FAILED, 0) => Ok(Message::Failed),
            (KIND_DONE, 0) => Ok(Message::Done),
            (KIND_FILE, 1..=MAX_FILE) => {
                let length = length as usize;
                let mut file = Vec::new();
                while file.len() < length {
                    let chunk = self.receive_frame(STALL_TIME)?;
                    if chunk.is_empty() || file.len() + chunk.len() > length {
                        return Err(LanError::Closed);
                    }
                    file.extend_from_slice(&chunk);
                }
                Ok(Message::File(file))
            }
            _ => Err(LanError::Closed),
        }
    }

    /// Whether the other device is still there, as far as this one knows.
    pub fn is_open(&self) -> bool {
        if self.stop.is_stopped() || self.stream.set_nonblocking(true).is_err() {
            return false;
        }
        let peeked = self.stream.peek(&mut [0u8]);
        let restored = self.stream.set_nonblocking(false).is_ok();
        restored
            && match peeked {
                Ok(length) => length > 0,
                Err(e) => matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted),
            }
    }
}

fn prepare(stream: &TcpStream) -> Result<(), LanError> {
    let set = || {
        // On some systems it comes from the listener without this.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(STALL_TIME))
    };
    set().map_err(|_| LanError::Closed)
}
