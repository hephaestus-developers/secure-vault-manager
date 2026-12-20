//! Phía khách của kênh cục bộ.

use crate::endpoint::{read_frame, write_frame};

/// Một kết nối tới [`crate::LocalServer`].
pub struct LocalClient {
    #[cfg(unix)]
    stream: std::os::unix::net::UnixStream,
    #[cfg(windows)]
    stream: std::fs::File,
}

impl LocalClient {
    /// Nối tới địa chỉ do [`crate::channel_address`] trả về.
    #[cfg(unix)]
    pub fn connect(address: &str) -> std::io::Result<Self> {
        let stream = std::os::unix::net::UnixStream::connect(address)?;
        Ok(Self { stream })
    }

    /// Nối tới địa chỉ do [`crate::channel_address`] trả về.
    #[cfg(windows)]
    pub fn connect(address: &str) -> std::io::Result<Self> {
        const ERROR_PIPE_BUSY: i32 = 231;
        let mut attempts = 0;
        loop {
            let opened = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(address);
            match opened {
                Ok(stream) => return Ok(Self { stream }),
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < 20 => {
                    attempts += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Gửi một bản tin và chờ bản tin trả lời.
    pub fn call(&mut self, request: &str) -> std::io::Result<String> {
        write_frame(&mut self.stream, request)?;
        read_frame(&mut self.stream)
    }
}
