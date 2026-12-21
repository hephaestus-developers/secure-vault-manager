//! Its own program, because it uses up every file descriptor of the process.
#![cfg(target_os = "linux")]

use std::fs::File;
use std::os::unix::net::UnixStream;
use std::time::Duration;

use svm_ipc::{read_frame, write_frame, LocalServer};

#[test]
fn a_server_outlives_a_shortage_of_file_descriptors() {
    let limit = libc::rlimit {
        rlim_cur: 64,
        rlim_max: 64,
    };
    // SAFETY: `limit` is valid for the call.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);
    let dir = std::env::temp_dir().join(format!("svmfd{}", std::process::id()));
    let address = dir.join("s.sock").to_string_lossy().into_owned();
    let mut server = LocalServer::default();
    server
        .start(&address, |stream, _| {
            while let Ok(text) = read_frame(stream) {
                let _ = write_frame(stream, &text);
            }
        })
        .unwrap();

    let mut taken = Vec::new();
    while let Ok(file) = File::open("/dev/null") {
        taken.push(file);
    }
    // Room for this side of the connection only: the server cannot accept it.
    taken.pop();
    let mut client = UnixStream::connect(&address).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    drop(taken);

    client
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write_frame(&mut client, "hello").unwrap();
    assert_eq!(read_frame(&mut client).unwrap(), "hello");
    server.stop();
    let _ = std::fs::remove_dir_all(dir);
}
