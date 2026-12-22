//! What the QR code holds.

use std::net::Ipv4Addr;

use svm_crypto::{base64_decode, base64_encode, zeroize_slice, zeroize_string};

use crate::LanError;

const SCHEME: &str = "svm-sync:";
const PREFIX: &str = "svm-sync:1:";

/// Few, so that the code stays easy to scan.
pub(crate) const MAX_ADDRESSES: usize = 4;

/// How to reach a [`crate::Host`], and the key to prove that its code was seen.
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    key: [u8; 32],
    port: u16,
    addresses: Vec<Ipv4Addr>,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        zeroize_slice(&mut self.key);
    }
}

impl std::fmt::Debug for Ticket {
    // Never prints the key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ticket({:?}, port {})", self.addresses, self.port)
    }
}

/// Whether `address` is on a local network. A code cannot make the phone connect to
/// anything else.
pub(crate) fn is_local(address: Ipv4Addr) -> bool {
    address.is_private() || address.is_link_local() || address.is_loopback()
}

impl Ticket {
    pub(crate) fn new(key: [u8; 32], port: u16, addresses: Vec<Ipv4Addr>) -> Self {
        Self {
            key,
            port,
            addresses,
        }
    }

    /// Reads the text of a QR code.
    pub fn parse(text: &str) -> Result<Self, LanError> {
        let text = text.trim();
        let Some(body) = text.strip_prefix(PREFIX) else {
            return Err(if text.starts_with(SCHEME) {
                LanError::OtherVersion
            } else {
                LanError::NotATicket
            });
        };
        let mut bytes = base64_decode(body).map_err(|_| LanError::NotATicket)?;
        let ticket = Self::from_bytes(&bytes);
        zeroize_slice(&mut bytes);
        ticket.ok_or(LanError::NotATicket)
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (key, rest) = bytes.split_first_chunk::<32>()?;
        let (port, rest) = rest.split_first_chunk::<2>()?;
        let port = u16::from_be_bytes(*port);
        let (addresses, rest) = rest.as_chunks::<4>();
        if port == 0 || !rest.is_empty() || !(1..=MAX_ADDRESSES).contains(&addresses.len()) {
            return None;
        }
        let addresses: Vec<_> = addresses.iter().copied().map(Ipv4Addr::from).collect();
        let local = addresses.iter().all(|address| is_local(*address));
        local.then(|| Self::new(*key, port, addresses))
    }

    /// The text for the QR code. Whoever reads it can ask to sync, so wipe it after use.
    pub fn to_text(&self) -> String {
        let mut bytes = Vec::with_capacity(34 + 4 * self.addresses.len());
        bytes.extend_from_slice(&self.key);
        bytes.extend_from_slice(&self.port.to_be_bytes());
        for address in &self.addresses {
            bytes.extend_from_slice(&address.octets());
        }
        let mut body = base64_encode(&bytes);
        let text = format!("{PREFIX}{body}");
        zeroize_string(&mut body);
        zeroize_slice(&mut bytes);
        text
    }

    pub fn addresses(&self) -> &[Ipv4Addr] {
        &self.addresses
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn key(&self) -> &[u8; 32] {
        &self.key
    }
}
