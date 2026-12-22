//! One sync with a phone on the local network, on a thread of its own.
//!
//! The phone merges and lets its user settle conflicts; this side hands out the vault once
//! the user allows it, and merges what comes back.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use svm_lan::{Host, LanError, Message, Peer, Stopper};

use crate::core::{Core, CoreResult, SyncCounts};

/// How long the code can be scanned.
pub const CODE_TIME: Duration = Duration::from_secs(120);
/// For the user of this computer to answer.
const ANSWER_TIME: Duration = Duration::from_secs(120);
/// For the user of the phone to look through the changes.
const REVIEW_TIME: Duration = Duration::from_secs(30 * 60);

const TICK: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub enum LanStep {
    /// A phone scanned the code, and waits for [`LanSync::answer`].
    Connected { name: String, code: String },
    /// The phone has the vault; its user looks at the changes.
    Sent,
    /// Always the last step.
    Finished(CoreResult<SyncCounts>),
}

/// Ends when dropped.
pub struct LanSync {
    /// For the QR code. Whoever reads it can ask to sync.
    pub ticket: String,
    answer: mpsc::Sender<bool>,
    stop: Stopper,
}

impl Drop for LanSync {
    fn drop(&mut self) {
        svm_crypto::zeroize_string(&mut self.ticket);
        self.stop.stop();
    }
}

impl LanSync {
    pub fn start(core: Core) -> CoreResult<(Self, UnboundedReceiver<LanStep>)> {
        Self::start_on(core, Host::open().map_err(text)?)
    }

    fn start_on(core: Core, host: Host) -> CoreResult<(Self, UnboundedReceiver<LanStep>)> {
        let (steps, received) = unbounded();
        let (answer, answers) = mpsc::channel();
        let sync = Self {
            ticket: host.ticket().to_text(),
            answer,
            stop: host.stopper(),
        };
        std::thread::Builder::new()
            .name("svm-lan-sync".into())
            .spawn(move || {
                let result = run(&core, host, &steps, &answers);
                let _ = steps.unbounded_send(LanStep::Finished(result));
            })
            .map_err(|e| e.to_string())?;
        Ok((sync, received))
    }

    /// Whether the phone gets the vault.
    pub fn answer(&self, allow: bool) {
        let _ = self.answer.send(allow);
    }
}

fn text(error: LanError) -> String {
    error.message().to_string()
}

fn run(
    core: &Core,
    host: Host,
    steps: &UnboundedSender<LanStep>,
    answers: &mpsc::Receiver<bool>,
) -> CoreResult<SyncCounts> {
    let mut peer = host.accept(CODE_TIME).map_err(text)?;
    let _ = steps.unbounded_send(LanStep::Connected {
        name: peer.name().to_string(),
        code: peer.code().to_string(),
    });
    if !wait_for_answer(&peer, answers).map_err(text)? {
        let _ = peer.send(&Message::Refused);
        return Err(text(LanError::Stopped));
    }
    let mut password = peer.file_password().to_string();
    let result = exchange(core, &mut peer, &password, steps);
    svm_crypto::zeroize_string(&mut password);
    result
}

fn wait_for_answer(peer: &Peer, answers: &mpsc::Receiver<bool>) -> Result<bool, LanError> {
    let deadline = Instant::now() + ANSWER_TIME;
    loop {
        match answers.recv_timeout(TICK) {
            Ok(answer) => return Ok(answer),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(LanError::Stopped),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if !peer.is_open() {
            return Err(LanError::Closed);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
    }
}

fn exchange(
    core: &Core,
    peer: &mut Peer,
    password: &str,
    steps: &UnboundedSender<LanStep>,
) -> CoreResult<SyncCounts> {
    let file = core.sync_export(password).inspect_err(|_| {
        let _ = peer.send(&Message::Failed);
    })?;
    peer.send(&Message::File(file)).map_err(text)?;
    let _ = steps.unbounded_send(LanStep::Sent);
    match peer.receive(REVIEW_TIME).map_err(text)? {
        Message::File(file) => {
            let result = core.sync_receive(&file, password);
            let _ = peer.send(&match result {
                Ok(_) => Message::Done,
                Err(_) => Message::Failed,
            });
            result
        }
        Message::Refused => Err("The sync was cancelled on the phone.".into()),
        _ => Err(text(LanError::Closed)),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use futures::StreamExt as _;
    use std::net::Ipv4Addr;
    use svm_domain::VaultItem;

    /// Starts a sync that only this computer can reach.
    pub fn start_here(core: Core) -> (LanSync, UnboundedReceiver<LanStep>) {
        let host = Host::open_for(vec![Ipv4Addr::LOCALHOST]).expect("host");
        LanSync::start_on(core, host).expect("sync")
    }

    pub fn phone(sync: &LanSync) -> Peer {
        let ticket = svm_lan::Ticket::parse(&sync.ticket).expect("ticket");
        svm_lan::connect(&ticket, "Pixel 7", &Stopper::default()).expect("phone")
    }

    fn next(steps: &mut UnboundedReceiver<LanStep>) -> LanStep {
        futures::executor::block_on(steps.next()).expect("step")
    }

    #[test]
    fn the_vault_leaves_only_when_allowed_and_comes_back_merged() {
        let dir = std::env::temp_dir().join(format!("svm-lan-{}", svm_crypto::generate_uuid_v4()));
        let open = |name: &str| {
            let dir = dir.join(name);
            std::fs::create_dir_all(&dir).expect("temp dir");
            let core = Core::open_at(&dir);
            core.create_initial_vault("Personal", "correct horse battery", "recovery-key")
                .expect("vault");
            let item = VaultItem {
                title: name.into(),
                vault_id: "personal".into(),
                ..Default::default()
            };
            core.upsert_item(&item).expect("item");
            core
        };
        let (computer, other) = (open("computer"), open("phone"));

        // Refused: nothing is sent.
        let (sync, mut steps) = start_here(computer.clone());
        let mut peer = phone(&sync);
        let LanStep::Connected { name, code } = next(&mut steps) else {
            panic!("not connected");
        };
        assert_eq!((name.as_str(), code.as_str()), ("Pixel 7", peer.code()));
        sync.answer(false);
        assert_eq!(peer.receive(CODE_TIME), Ok(Message::Refused));
        assert!(matches!(next(&mut steps), LanStep::Finished(Err(_))));

        // Allowed: both sides end with both items.
        let (sync, mut steps) = start_here(computer.clone());
        let mut peer = phone(&sync);
        next(&mut steps);
        sync.answer(true);
        let Ok(Message::File(file)) = peer.receive(CODE_TIME) else {
            panic!("no vault");
        };
        assert!(matches!(next(&mut steps), LanStep::Sent));
        let password = peer.file_password().to_string();
        other.sync_receive(&file, &password).expect("merge");
        let merged = other.sync_export(&password).expect("export");
        peer.send(&Message::File(merged)).expect("send");
        assert_eq!(peer.receive(CODE_TIME), Ok(Message::Done));
        let LanStep::Finished(Ok(counts)) = next(&mut steps) else {
            panic!("not finished");
        };
        assert_eq!((counts.received, counts.sent), (1, 0));
        for core in [&computer, &other] {
            assert_eq!(core.list_items("personal").expect("items").len(), 2);
        }

        // Locked in the meantime: nothing leaves, and the phone is told.
        let (sync, mut steps) = start_here(computer.clone());
        let mut peer = phone(&sync);
        next(&mut steps);
        computer.lock_vault().expect("lock");
        sync.answer(true);
        assert_eq!(peer.receive(CODE_TIME), Ok(Message::Failed));

        // The phone leaves while the user still thinks; closing the dialog ends the rest.
        let (sync, mut steps) = start_here(computer.clone());
        drop(phone(&sync));
        next(&mut steps);
        assert!(matches!(next(&mut steps), LanStep::Finished(Err(_))));
        let (sync, mut steps) = start_here(computer);
        drop(sync);
        assert!(matches!(next(&mut steps), LanStep::Finished(Err(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
