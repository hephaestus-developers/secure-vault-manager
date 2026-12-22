use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::thread;
use std::time::{Duration, Instant};

use super::*;

const SOON: Duration = Duration::from_secs(10);

fn host() -> Host {
    Host::open_for(vec![Ipv4Addr::LOCALHOST]).unwrap()
}

fn pair(name: &str) -> (Peer, Peer) {
    let host = host();
    let ticket = Ticket::parse(&host.ticket().to_text()).unwrap();
    let computer = thread::spawn(move || host.accept(SOON).unwrap());
    let phone = connect(&ticket, name, &Stopper::default()).unwrap();
    (computer.join().unwrap(), phone)
}

#[test]
fn tickets_survive_the_qr_code_and_stay_local() {
    let ticket = Ticket::new([7; 32], 4242, vec![Ipv4Addr::new(192, 168, 1, 2)]);
    let text = ticket.to_text();
    assert_eq!(Ticket::parse(&format!(" {text}\n")).unwrap(), ticket);
    assert!(!format!("{ticket:?}").contains('7'));

    let error = |text: &str| Ticket::parse(text).unwrap_err();
    assert_eq!(error("otpauth://totp/x"), LanError::NotATicket);
    assert_eq!(error("svm-sync:2:AAAA"), LanError::OtherVersion);
    assert_eq!(error("svm-sync:1:AAAA"), LanError::NotATicket);
    assert_eq!(error("svm-sync:1:???"), LanError::NotATicket);
    // Nobody gets the phone to call a server.
    for address in [[8, 8, 8, 8], [0, 0, 0, 0], [100, 64, 0, 1]] {
        let away = Ticket::new([7; 32], 443, vec![address.into()]);
        assert_eq!(error(&away.to_text()), LanError::NotATicket);
    }
    let nowhere = Ticket::new([7; 32], 443, vec![]);
    assert_eq!(error(&nowhere.to_text()), LanError::NotATicket);
}

#[test]
fn both_sides_agree_and_exchange_files_of_any_size() {
    let (mut computer, mut phone) = pair("  Pixel\u{7}\n 7 ");
    assert_eq!(computer.name(), "Pixel 7");
    assert_eq!(computer.code().len(), 6);
    assert_eq!(computer.code(), phone.code());
    assert_eq!(computer.file_password(), phone.file_password());
    assert_eq!(computer.file_password().len(), 64);
    assert!(computer.is_open() && phone.is_open());

    // More than the buffers of the system hold, and exactly on the edge of a frame.
    for size in [1usize, 65519, 65520, 9_000_000] {
        let file: Vec<u8> = (0..size).map(|n| (n * 31 % 251) as u8).collect();
        let sent = Message::File(file);
        let copy = sent.clone();
        let sender = thread::spawn(move || {
            computer.send(&copy).unwrap();
            computer
        });
        assert_eq!(phone.receive(SOON).unwrap(), sent);
        computer = sender.join().unwrap();
    }
    phone.send(&Message::Done).unwrap();
    assert_eq!(computer.receive(SOON).unwrap(), Message::Done);

    drop(phone);
    thread::sleep(Duration::from_millis(100));
    assert!(!computer.is_open());
    assert_eq!(computer.receive(SOON), Err(LanError::Closed));
}

#[test]
fn every_session_has_its_own_code_and_password() {
    let ((a, _x), (b, _y)) = (pair("a"), pair("b"));
    assert_ne!(a.file_password(), b.file_password());
}

#[test]
fn strangers_neither_get_in_nor_keep_the_phone_out() {
    let host = host();
    let ticket = host.ticket().clone();
    let address = (Ipv4Addr::LOCALHOST, ticket.port());
    let computer = thread::spawn(move || host.accept(SOON));
    // One says nothing, one talks nonsense, one has another key.
    let _silent = TcpStream::connect(address).unwrap();
    let mut loud = TcpStream::connect(address).unwrap();
    loud.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    let wrong = Ticket::new([1; 32], ticket.port(), vec![Ipv4Addr::LOCALHOST]);
    assert_eq!(
        connect(&wrong, "x", &Stopper::default()).err(),
        Some(LanError::Unreachable)
    );
    let started = Instant::now();
    let phone = connect(&ticket, "phone", &Stopper::default()).unwrap();
    assert!(started.elapsed() < Duration::from_secs(3));
    let computer = computer.join().unwrap().unwrap();
    assert_eq!(computer.name(), "phone");
    assert_eq!(computer.code(), phone.code());
    // One code, one phone: the port is closed.
    assert!(connect(&ticket, "late", &Stopper::default()).is_err());
}

#[test]
fn a_recorded_greeting_is_not_a_phone() {
    // Between the devices, a listener passes the bytes on and keeps the first ones.
    let host = host();
    let (port, key) = (host.ticket().port(), *host.ticket().key());
    let spy = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let through = Ticket::new(
        key,
        spy.local_addr().unwrap().port(),
        vec![Ipv4Addr::LOCALHOST],
    );
    let phone = thread::spawn(move || connect(&through, "phone", &Stopper::default()));
    let (mut from_phone, _) = spy.accept().unwrap();
    let mut greeting = [0u8; 50];
    from_phone.read_exact(&mut greeting).unwrap();
    drop(from_phone);
    assert!(phone.join().unwrap().is_err());

    let computer = thread::spawn(move || host.accept(Duration::from_secs(1)));
    let mut replay = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    replay.write_all(&greeting).unwrap();
    // The answer comes, but it is of no use without the key.
    let mut answer = [0u8; 50];
    replay.read_exact(&mut answer).unwrap();
    replay.write_all(&[0, 60]).unwrap();
    replay.write_all(&[9; 60]).unwrap();
    assert_eq!(computer.join().unwrap().err(), Some(LanError::Expired));
}

#[test]
fn somebody_with_the_code_in_between_changes_the_digits() {
    let real = host();
    let ticket = real.ticket().clone();
    // The key was photographed, and the phone reaches the wrong computer.
    let fake = host();
    let trap = Ticket::new(
        *ticket.key(),
        fake.ticket().port(),
        vec![Ipv4Addr::LOCALHOST],
    );
    let mut fake = fake;
    fake.ticket = trap.clone();
    let real = thread::spawn(move || real.accept(SOON).unwrap());
    let fake = thread::spawn(move || fake.accept(SOON).unwrap());
    let phone = connect(&trap, "phone", &Stopper::default()).unwrap();
    let _thief = connect(&ticket, "phone", &Stopper::default()).unwrap();
    let computer = real.join().unwrap();
    assert_eq!(fake.join().unwrap().code(), phone.code());
    assert_ne!(computer.file_password(), phone.file_password());
    // Equal digits would be a coincidence of one in a million.
    assert_ne!(computer.code(), phone.code());
}

#[test]
fn waiting_ends_when_stopped_or_over() {
    assert_eq!(
        host().accept(Duration::from_millis(120)).err(),
        Some(LanError::Expired)
    );
    let host = host();
    let stop = host.stopper();
    let waiting = thread::spawn(move || host.accept(SOON).err());
    stop.stop();
    assert_eq!(waiting.join().unwrap(), Some(LanError::Stopped));

    let (_computer, mut phone) = pair("phone");
    let stop = phone.stopper();
    let started = Instant::now();
    let waiting = thread::spawn(move || phone.receive(Duration::from_secs(60)).err());
    thread::sleep(Duration::from_millis(50));
    stop.stop();
    assert_eq!(waiting.join().unwrap(), Some(LanError::Stopped));
    assert!(started.elapsed() < Duration::from_secs(2));
}
