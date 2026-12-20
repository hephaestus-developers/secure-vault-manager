//! Danh tính của tiến trình ở đầu kia một kết nối, lấy từ hệ điều hành chứ không từ
//! thông tin tự khai.

/// Tiến trình đang gọi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerInfo {
    /// Mã tiến trình lúc kết nối.
    pub pid: u32,
    /// Tên chương trình, ví dụ `svm-cli`.
    pub name: String,
    /// Đường dẫn chương trình; rỗng nếu không đọc được.
    pub exe: String,
    /// Tên chương trình đã chạy tiến trình này, ví dụ `bash`; rỗng nếu không rõ.
    pub parent: String,
    /// Chính tiến trình này: mã và thời điểm khởi động, vì mã tiến trình được dùng lại.
    pub process_key: String,
    /// Phạm vi của một lần phê duyệt: phiên terminal, hoặc tiến trình cha khi không
    /// có terminal. Các lệnh chạy lần lượt trong cùng một terminal có cùng giá trị.
    pub scope: String,
}

struct Process {
    parent: u32,
    started: u64,
    /// Tiến trình đầu phiên terminal; `None` khi không có terminal.
    session: Option<u32>,
    name: String,
    exe: String,
}

/// Tên tệp của một đường dẫn chương trình. Linux thêm ` (deleted)` khi tệp đã bị
/// thay, ví dụ sau khi cập nhật.
fn program_name(exe: &str) -> String {
    let exe = exe.strip_suffix(" (deleted)").unwrap_or(exe);
    exe.rsplit(['/', '\\']).next().unwrap_or(exe).to_string()
}

impl PeerInfo {
    fn of_process(pid: u32) -> Option<Self> {
        let process = inspect(pid)?;
        let key = |pid: u32, process: &Process| format!("{pid}:{}", process.started);
        let parent = inspect(process.parent);
        let leader = process
            .session
            .and_then(|sid| Some((sid, inspect(sid)?.started)));
        let process_key = key(pid, &process);
        let scope = match (leader, &parent) {
            (Some((sid, started)), _) => format!("tty:{sid}:{started}"),
            (None, Some(parent)) => format!("app:{}", key(process.parent, parent)),
            (None, None) => format!("pid:{process_key}"),
        };
        Some(Self {
            pid,
            name: process.name,
            exe: process.exe,
            parent: parent.map(|p| p.name).unwrap_or_default(),
            process_key,
            scope,
        })
    }

    /// Tiến trình đầu kia của `stream`; `None` nếu là của người dùng khác hoặc đã thoát.
    #[cfg(unix)]
    pub(crate) fn of_unix_stream(stream: &std::os::unix::net::UnixStream) -> Option<Self> {
        use std::os::fd::AsRawFd;
        let (pid, uid) = credentials(stream.as_raw_fd())?;
        // SAFETY: `geteuid` has no preconditions.
        if uid != unsafe { libc::geteuid() } {
            return None;
        }
        Self::of_process(pid)
    }

    /// Tiến trình khách của named pipe; `None` nếu đã thoát. Quyền mặc định của pipe
    /// chỉ cho chủ sở hữu và quản trị viên ghi.
    #[cfg(windows)]
    pub(crate) fn of_pipe(pipe: &std::fs::File) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        let mut pid = 0u32;
        // SAFETY: the handle is open and `pid` is a valid out pointer.
        let ok = unsafe {
            windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(
                pipe.as_raw_handle() as _,
                &mut pid,
            )
        };
        if ok == 0 {
            return None;
        }
        Self::of_process(pid)
    }
}

#[cfg(target_os = "linux")]
fn credentials(fd: std::os::fd::RawFd) -> Option<(u32, u32)> {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `cred` and `len` describe a valid buffer of the size SO_PEERCRED fills.
    let rc = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut cred).cast(),
            &mut len,
        )
    };
    (rc == 0 && cred.pid > 0).then_some((cred.pid as u32, cred.uid))
}

#[cfg(target_os = "macos")]
fn credentials(fd: std::os::fd::RawFd) -> Option<(u32, u32)> {
    let (mut uid, mut gid) = (0, 0);
    let mut pid: libc::pid_t = 0;
    let mut len = size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: every pointer refers to a live local of the expected size.
    let rc = unsafe {
        libc::getpeereid(fd, &mut uid, &mut gid)
            | libc::getsockopt(
                fd,
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&raw mut pid).cast(),
                &mut len,
            )
    };
    (rc == 0 && pid > 0).then_some((pid as u32, uid))
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn credentials(_fd: std::os::fd::RawFd) -> Option<(u32, u32)> {
    None
}

#[cfg(target_os = "linux")]
fn inspect(pid: u32) -> Option<Process> {
    if pid == 0 {
        return None;
    }
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (session, parent, started, comm) = parse_stat(&stat)?;
    let exe = std::fs::read_link(format!("/proc/{pid}/exe"))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = if exe.is_empty() {
        comm
    } else {
        program_name(&exe)
    };
    Some(Process {
        parent,
        started,
        session,
        name,
        exe,
    })
}

/// `(phiên terminal, tiến trình cha, thời điểm khởi động, tên)` từ `/proc/<pid>/stat`.
/// Tên nằm trong ngoặc và có thể chứa dấu cách hay ngoặc, nên tách từ dấu `)` cuối.
#[cfg(target_os = "linux")]
fn parse_stat(stat: &str) -> Option<(Option<u32>, u32, u64, String)> {
    let (head, rest) = stat.rsplit_once(')')?;
    let comm = head.split_once('(')?.1.to_string();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let has_terminal = *fields.get(4)? != "0";
    let session = fields.get(3)?.parse::<u32>().ok()?;
    Some((
        (has_terminal && session > 0).then_some(session),
        fields.get(1)?.parse().ok()?,
        fields.get(19)?.parse().ok()?,
        comm,
    ))
}

#[cfg(target_os = "macos")]
fn inspect(pid: u32) -> Option<Process> {
    if pid == 0 {
        return None;
    }
    // SAFETY: `proc_bsdinfo` is plain data, and the calls get its exact size.
    let info = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let read = libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut info).cast(),
            size,
        );
        (read == size).then_some(info)?
    };
    let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer is as long as stated.
    let len = unsafe {
        libc::proc_pidpath(
            pid as libc::c_int,
            path.as_mut_ptr().cast(),
            path.len() as u32,
        )
    };
    path.truncate(len.max(0) as usize);
    let exe = String::from_utf8_lossy(&path).into_owned();
    let name = if exe.is_empty() {
        let comm: Vec<u8> = info
            .pbi_comm
            .iter()
            .take_while(|c| **c != 0)
            .map(|c| *c as u8)
            .collect();
        String::from_utf8_lossy(&comm).into_owned()
    } else {
        program_name(&exe)
    };
    // SAFETY: `getsid` has no memory preconditions.
    let sid = unsafe { libc::getsid(pid as libc::pid_t) };
    Some(Process {
        parent: info.pbi_ppid,
        started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        // `e_tdev` is NODEV (all ones) without a controlling terminal.
        session: (sid > 0 && info.e_tdev != u32::MAX && info.e_tdev != 0).then_some(sid as u32),
        name,
        exe,
    })
}

#[cfg(windows)]
fn inspect(pid: u32) -> Option<Process> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return None;
    }
    // SAFETY: handles are checked and closed; buffers are passed with their length.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
        let timed = GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user);
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let named = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if timed == 0 {
            return None;
        }
        let exe = if named == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&path[..len as usize])
        };

        let mut parent = 0;
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot != INVALID_HANDLE_VALUE {
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot, &mut entry);
            while more != 0 {
                if entry.th32ProcessID == pid {
                    parent = entry.th32ParentProcessID;
                    break;
                }
                more = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
        }
        Some(Process {
            parent,
            started: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
            // Windows has no terminal sessions: the parent (the shell) is the scope.
            session: None,
            name: program_name(&exe),
            exe,
        })
    }
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn inspect(_pid: u32) -> Option<Process> {
    None
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn stat_is_read_past_odd_program_names() {
        let tail = "S 10 20 30 34816 20 4194304 1 0 0 0 1 2 3 4 20 0 1 0 987654 1 1";
        let parsed = super::parse_stat(&format!("42 (a) b (c) {tail}")).unwrap();
        assert_eq!(parsed, (Some(30), 10, 987_654, "a) b (c".to_string()));
        let no_terminal = tail.replace("34816", "0");
        let parsed = super::parse_stat(&format!("42 (x) {no_terminal}")).unwrap();
        assert_eq!(parsed.0, None);
    }

    #[test]
    fn program_names_come_from_the_path() {
        assert_eq!(super::program_name("/usr/bin/git (deleted)"), "git");
        assert_eq!(super::program_name(r"C:\Git\ssh.exe"), "ssh.exe");
    }
}
