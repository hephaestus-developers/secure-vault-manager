//! # svm-lan
//!
//! A direct, encrypted connection between two devices on one local network, for syncing.
//!
//! The computer opens a [`Host`] and shows its [`Ticket`] as a QR code; the phone reads the
//! code and [`connect`]s. The ticket holds a fresh random key that never crosses the network,
//! and only a device that knows it gets through the handshake (Noise `NNpsk0`). Both sides
//! then show a short [`Peer::code`]: when they are equal, nobody who photographed the QR code
//! is in between.
//!
//! What travels is a sync file that is encrypted by itself, with [`Peer::file_password`].
//! See `docs/17`.

mod channel;
mod host;
mod ticket;

use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

pub use channel::{Message, Peer};
pub use host::Host;
pub use ticket::Ticket;

/// Why a connection failed. The texts are shown to the user, translated by the apps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LanError {
    /// The QR code is for something else.
    NotATicket,
    /// The QR code is of another version of the app.
    OtherVersion,
    /// This computer is on no local network.
    NoNetwork,
    /// No device answered in time, or none that has the key.
    Unreachable,
    /// Nobody scanned the code in time.
    Expired,
    /// The other device closed the connection, or it broke.
    Closed,
    /// This side stopped it.
    Stopped,
    TooLarge,
    Io(String),
}

impl LanError {
    pub fn message(&self) -> &str {
        match self {
            Self::NotATicket => "This is not a sync code of Secure Vault Manager.",
            Self::OtherVersion => {
                "This code is from another version of Secure Vault Manager. Update both devices."
            }
            Self::NoNetwork => "This computer is not connected to a local network.",
            Self::Unreachable => "The other device could not be reached.",
            Self::Expired => "The code has expired.",
            Self::Closed => "The connection to the other device was lost.",
            Self::Stopped => "The sync was cancelled.",
            Self::TooLarge => "The vault is too large to sync over the network.",
            Self::Io(text) => text,
        }
    }
}

impl std::fmt::Display for LanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for LanError {}

/// Ends whatever is waiting on the network, from any thread.
#[derive(Debug, Clone, Default)]
pub struct Stopper(Arc<AtomicBool>);

impl Stopper {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

const CONNECT_TIME: Duration = Duration::from_secs(4);

/// Connects to the computer that shows `ticket`. `name` is what it calls this device.
pub fn connect(ticket: &Ticket, name: &str, stop: &Stopper) -> Result<Peer, LanError> {
    let (found, streams) = mpsc::channel();
    for address in ticket.addresses() {
        let (found, address) = (found.clone(), SocketAddr::from((*address, ticket.port())));
        std::thread::spawn(move || {
            if let Ok(stream) = TcpStream::connect_timeout(&address, CONNECT_TIME) {
                let _ = found.send(stream);
            }
        });
    }
    drop(found);
    // Another device may have one of these addresses here, so the first to answer is not
    // always the right one.
    for stream in streams {
        if stop.is_stopped() {
            return Err(LanError::Stopped);
        }
        match Peer::join(stream, ticket.key(), name, stop.clone()) {
            Err(LanError::Stopped) => return Err(LanError::Stopped),
            Err(_) => continue,
            joined => return joined,
        }
    }
    Err(LanError::Unreachable)
}

#[cfg(test)]
mod tests;
