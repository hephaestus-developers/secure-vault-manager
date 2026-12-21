//! Máy chủ cục bộ: Unix Domain Socket, hoặc Named Pipe trên Windows.
//!
//! Mỗi kết nối có một luồng riêng, và được phục vụ cùng danh tính của tiến trình gọi.
//! Tiến trình của người dùng khác bị từ chối trước khi đọc byte nào.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};

use crate::peer::PeerInfo;

/// Luồng hai chiều của một kết nối.
pub trait LocalStream: Read + Write {}
impl<T: Read + Write> LocalStream for T {}

struct ActiveConn {
    handle: JoinHandle<()>,
    #[cfg(unix)]
    stream: UnixStream,
}

type ConnList = Arc<Mutex<Vec<ActiveConn>>>;

fn track(conns: &ConnList, conn: ActiveConn) {
    let mut list = conns.lock().unwrap_or_else(|e| e.into_inner());
    list.retain(|c| !c.handle.is_finished());
    list.push(conn);
}

/// Các luồng kết nối đã được yêu cầu đóng. Gọi `wait` khi KHÔNG giữ khóa runtime, vì
/// luồng kết nối có thể đang cần khóa đó để hoàn tất yêu cầu.
#[must_use]
pub struct StoppingConnections(Vec<ActiveConn>);

impl StoppingConnections {
    /// Chờ mọi luồng kết nối kết thúc hẳn.
    pub fn wait(self) {
        for conn in self.0 {
            #[cfg(windows)]
            {
                use std::os::windows::io::AsRawHandle;
                // Hủy thao tác đọc Named Pipe đang chặn cho tới khi luồng thoát.
                while !conn.handle.is_finished() {
                    unsafe {
                        windows_sys::Win32::System::IO::CancelSynchronousIo(
                            conn.handle.as_raw_handle() as _,
                        );
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            let _ = conn.handle.join();
        }
    }
}

/// Máy chủ lắng nghe tại một địa chỉ cục bộ.
#[derive(Default)]
pub struct LocalServer {
    address: Option<String>,
    shutdown: Arc<AtomicBool>,
    listener: Option<JoinHandle<()>>,
    conns: ConnList,
}

impl LocalServer {
    /// Máy chủ có đang lắng nghe hay không.
    pub fn is_running(&self) -> bool {
        self.listener.is_some()
    }

    /// Địa chỉ đang lắng nghe.
    pub fn address(&self) -> Option<&str> {
        self.address.as_deref()
    }

    /// Lắng nghe tại `address`; mỗi kết nối chạy `serve` trên luồng riêng cho tới khi
    /// hàm này trả về. Không làm gì nếu đã chạy.
    #[cfg(unix)]
    pub fn start<F>(&mut self, address: &str, serve: F) -> std::io::Result<()>
    where
        F: Fn(&mut dyn LocalStream, &PeerInfo) + Send + Sync + 'static,
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};

        if self.is_running() {
            return Ok(());
        }
        let private = |mode| std::fs::Permissions::from_mode(mode);
        if let Some(parent) = std::path::Path::new(address).parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(parent)?;
            std::fs::set_permissions(parent, private(0o700))?;
        }
        let _ = std::fs::remove_file(address);
        let listener = UnixListener::bind(address)?;
        std::fs::set_permissions(address, private(0o600))?;
        listener.set_nonblocking(true)?;

        self.shutdown = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::clone(&self.shutdown);
        let conns = Arc::clone(&self.conns);
        let serve = Arc::new(serve);
        self.address = Some(address.to_string());
        self.listener = Some(std::thread::spawn(move || {
            while !shutdown.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let Some(peer) = PeerInfo::of_unix_stream(&stream) else {
                            continue;
                        };
                        // Không có bản sao để đóng thì không phục vụ: luồng sẽ không thể dừng.
                        let Ok(closer) = stream.try_clone() else {
                            continue;
                        };
                        let serve = Arc::clone(&serve);
                        let spawned = std::thread::Builder::new().spawn(move || {
                            serve(&mut stream, &peer);
                            let _ = stream.shutdown(std::net::Shutdown::Both);
                        });
                        // Hệ thống hết luồng: bỏ kết nối này, vẫn nhận kết nối sau.
                        let Ok(handle) = spawned else {
                            continue;
                        };
                        track(
                            &conns,
                            ActiveConn {
                                handle,
                                stream: closer,
                            },
                        );
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(30));
                    }
                    // Lỗi tạm thời, như hết file descriptor: dừng hẳn sẽ làm kênh chết
                    // trong khi `is_running` vẫn báo đang chạy.
                    Err(_) => std::thread::sleep(Duration::from_millis(200)),
                }
            }
        }));
        Ok(())
    }

    /// Lắng nghe tại `address`; mỗi kết nối chạy `serve` trên luồng riêng cho tới khi
    /// hàm này trả về. Báo lỗi nếu tiến trình khác đã tạo pipe cùng tên.
    #[cfg(windows)]
    pub fn start<F>(&mut self, address: &str, serve: F) -> std::io::Result<()>
    where
        F: Fn(&mut dyn LocalStream, &PeerInfo) + Send + Sync + 'static,
    {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Foundation::{
            CloseHandle, GetLastError, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX,
        };
        use windows_sys::Win32::System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
            PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        };

        if self.is_running() {
            return Ok(());
        }
        let name: Vec<u16> = address.encode_utf16().chain(std::iter::once(0)).collect();
        let create = move |first: bool| -> std::io::Result<isize> {
            let first = if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
            // SAFETY: `name` is NUL-terminated and outlives the call.
            let pipe = unsafe {
                CreateNamedPipeW(
                    name.as_ptr(),
                    PIPE_ACCESS_DUPLEX | first,
                    PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    PIPE_UNLIMITED_INSTANCES,
                    65536,
                    65536,
                    0,
                    core::ptr::null(),
                )
            };
            if pipe == INVALID_HANDLE_VALUE {
                return Err(std::io::Error::last_os_error());
            }
            Ok(pipe as isize)
        };
        let mut next = Some(create(true)?);

        self.shutdown = Arc::new(AtomicBool::new(false));
        let shutdown = Arc::clone(&self.shutdown);
        let conns = Arc::clone(&self.conns);
        let serve = Arc::new(serve);
        self.address = Some(address.to_string());
        self.listener = Some(std::thread::spawn(move || {
            while !shutdown.load(Ordering::SeqCst) {
                let pipe = match next.take().map_or_else(|| create(false), Ok) {
                    Ok(pipe) => pipe,
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                };
                // SAFETY: `pipe` is an open handle owned by this loop.
                let connected = unsafe {
                    ConnectNamedPipe(pipe as _, core::ptr::null_mut()) != 0
                        || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if !connected || shutdown.load(Ordering::SeqCst) {
                    unsafe { CloseHandle(pipe as _) };
                    continue;
                }
                // SAFETY: ownership of the handle moves to the file.
                let mut file = unsafe { std::fs::File::from_raw_handle(pipe as _) };
                let Some(peer) = PeerInfo::of_pipe(&file) else {
                    continue;
                };
                let serve = Arc::clone(&serve);
                let spawned = std::thread::Builder::new().spawn(move || serve(&mut file, &peer));
                let Ok(handle) = spawned else {
                    continue;
                };
                track(&conns, ActiveConn { handle });
            }
            if let Some(pipe) = next.take() {
                unsafe { CloseHandle(pipe as _) };
            }
        }));
        Ok(())
    }

    /// Dừng lắng nghe và chờ mọi kết nối đóng.
    pub fn stop(&mut self) {
        self.begin_stop().wait();
    }

    /// Ngừng nhận kết nối mới và yêu cầu đóng các kết nối hiện có mà không chờ chúng.
    pub fn begin_stop(&mut self) -> StoppingConnections {
        let Some(listener) = self.listener.take() else {
            return StoppingConnections(Vec::new());
        };
        self.shutdown.store(true, Ordering::SeqCst);
        let address = self.address.take().unwrap_or_default();
        // Đánh thức ConnectNamedPipe đang chờ bằng một kết nối rỗng.
        #[cfg(windows)]
        let _ = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&address);
        let _ = listener.join();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&address);
        #[cfg(windows)]
        drop(address);
        let active = std::mem::take(&mut *self.conns.lock().unwrap_or_else(|e| e.into_inner()));
        #[cfg(unix)]
        for conn in &active {
            let _ = conn.stream.shutdown(std::net::Shutdown::Both);
        }
        StoppingConnections(active)
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.stop();
    }
}
