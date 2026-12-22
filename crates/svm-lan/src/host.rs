//! The computer's side: waiting for the one phone that scanned the code.

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use svm_crypto::random_bytes;

use crate::ticket::is_local;
use crate::{LanError, Peer, Stopper, Ticket};

/// More devices than this at once are not our phone.
const MAX_GUESTS: usize = 16;
const TICK: Duration = Duration::from_millis(50);

/// A port that is open while the code is shown.
pub struct Host {
    listener: TcpListener,
    pub(crate) ticket: Ticket,
    stop: Stopper,
}

impl Host {
    /// Opens a random port for every local network this computer is on.
    pub fn open() -> Result<Self, LanError> {
        Self::open_for(local_addresses())
    }

    /// Like [`Host::open`], but the ticket names these addresses.
    pub fn open_for(addresses: Vec<Ipv4Addr>) -> Result<Self, LanError> {
        if addresses.is_empty() {
            return Err(LanError::NoNetwork);
        }
        let open = || {
            let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0))?;
            listener.set_nonblocking(true)?;
            let port = listener.local_addr()?.port();
            Ok((listener, port))
        };
        let (listener, port) = open().map_err(|e: std::io::Error| LanError::Io(e.to_string()))?;
        let mut key = [0u8; 32];
        random_bytes(&mut key);
        Ok(Self {
            listener,
            ticket: Ticket::new(key, port, addresses),
            stop: Stopper::default(),
        })
    }

    pub fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    /// Ends [`Host::accept`] and everything the accepted peer waits for.
    pub fn stopper(&self) -> Stopper {
        self.stop.clone()
    }

    /// Waits up to `patience` for a device that knows the key, then closes the port. Others
    /// are ignored, and cannot keep the right one waiting.
    pub fn accept(self, patience: Duration) -> Result<Peer, LanError> {
        let deadline = Instant::now() + patience;
        let (welcomed, peers) = mpsc::channel();
        let guests = Arc::new(AtomicUsize::new(0));
        loop {
            if self.stop.is_stopped() {
                return Err(LanError::Stopped);
            }
            if let Ok(peer) = peers.try_recv() {
                return Ok(peer);
            }
            if Instant::now() >= deadline {
                return Err(LanError::Expired);
            }
            let stream = match self.listener.accept() {
                Ok((stream, SocketAddr::V4(from))) if is_local(*from.ip()) => stream,
                Ok(_) => continue,
                // Nobody yet, or somebody who left before being let in.
                Err(_) => {
                    std::thread::sleep(TICK);
                    continue;
                }
            };
            if guests.load(Ordering::Relaxed) >= MAX_GUESTS {
                continue;
            }
            guests.fetch_add(1, Ordering::Relaxed);
            let (welcomed, guests) = (welcomed.clone(), guests.clone());
            let (ticket, stop) = (self.ticket.clone(), self.stop.clone());
            std::thread::spawn(move || {
                if let Ok(peer) = Peer::welcome(stream, ticket.key(), stop) {
                    let _ = welcomed.send(peer);
                }
                guests.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }
}

/// Networks between programs of this computer, or to somewhere else, are tried last.
#[cfg(not(target_os = "android"))]
fn is_virtual(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "docker",
        "br-",
        "veth",
        "virbr",
        "vmnet",
        "vboxnet",
        "vethernet",
        "vmware",
        "virtualbox",
        "tun",
        "tap",
        "utun",
        "wg",
        "tailscale",
        "zt",
        "lxc",
        "lxd",
        "podman",
        "cni",
        "bridge",
    ]
    .iter()
    .any(|start| name.starts_with(start))
}

#[cfg(not(target_os = "android"))]
fn local_addresses() -> Vec<Ipv4Addr> {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    let found = interfaces.into_iter().filter_map(|i| match i.ip() {
        std::net::IpAddr::V4(address) => Some((i.name, address)),
        std::net::IpAddr::V6(_) => None,
    });
    choose(found.collect())
}

/// The phone never hosts.
#[cfg(target_os = "android")]
fn local_addresses() -> Vec<Ipv4Addr> {
    Vec::new()
}

/// The addresses worth trying, the likely ones first.
#[cfg(not(target_os = "android"))]
fn choose(mut found: Vec<(String, Ipv4Addr)>) -> Vec<Ipv4Addr> {
    found.retain(|(_, address)| is_local(*address) && !address.is_loopback());
    // An address the computer gave itself, as without a router, rarely leads anywhere.
    found.sort_by_key(|(name, address)| (is_virtual(name), address.is_link_local()));
    let mut addresses: Vec<_> = found.into_iter().map(|(_, address)| address).collect();
    addresses.dedup();
    addresses.truncate(crate::ticket::MAX_ADDRESSES);
    addresses
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_networks_come_first() {
        let on = |name: &str, address: [u8; 4]| (name.to_string(), Ipv4Addr::from(address));
        let chosen = choose(vec![
            on("lo", [127, 0, 0, 1]),
            on("docker0", [172, 17, 0, 1]),
            on("tun0", [10, 8, 0, 2]),
            on("eth1", [169, 254, 3, 4]),
            on("ppp0", [203, 0, 113, 7]),
            on("wlan0", [192, 168, 1, 20]),
            on("vethernet (WSL)", [172, 20, 0, 1]),
        ]);
        assert_eq!(chosen[0], Ipv4Addr::new(192, 168, 1, 20));
        assert_eq!(chosen[1], Ipv4Addr::new(169, 254, 3, 4));
        assert_eq!(chosen.len(), 4);
        assert!(!chosen.contains(&Ipv4Addr::new(203, 0, 113, 7)));
        assert!(choose(vec![on("lo", [127, 0, 0, 1])]).is_empty());
    }
}
