//! Hỏi người dùng trước khi một chương trình khác dùng kho, và nhớ câu trả lời.
//!
//! Dùng chung cho SSH Agent, `svm-cli` và MCP. Mặc định luôn là từ chối: hết giờ, không
//! có giao diện, hay kho khóa trong lúc chờ đều là từ chối.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use svm_crypto::generate_uuid_v4;
use svm_domain::JsonValue;
use svm_ipc::PeerInfo;
use svm_ssh_agent::{SignPurpose, SignRequest};

use crate::context::{SvmContext, EVENT_ACCESS_CHANGED, EVENT_PROMPT, EVENT_PROMPT_CANCELLED};

/// Số lần từ chối liên tiếp trước khi một nguồn bị chặn tạm thời.
const MAX_DENIALS: u32 = 3;
const BLOCK_TIME: Duration = Duration::from_secs(60);
const MAX_ACTIVITY: usize = 50;

/// Câu trả lời của người dùng.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) approved: bool,
    /// Nhớ câu đồng ý này.
    pub(crate) remember: bool,
}

pub(crate) type PromptWaiter = Arc<(Mutex<Option<Answer>>, Condvar)>;

/// Phạm vi và thời hạn nhớ một lần đồng ý.
#[derive(Debug, Clone)]
pub(crate) struct Remember {
    /// Việc được phép, ví dụ `cli`, hoặc một khóa SSH với một máy chủ.
    pub(crate) key: String,
    pub(crate) expiry: Expiry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Expiry {
    /// Người dùng chọn có nhớ hay không, trong số phút đã cài đặt.
    Minutes,
    /// Luôn nhớ, tới khi khóa kho; phạm vi là một tiến trình nên hết khi nó kết thúc.
    UntilLocked,
}

struct Grant {
    id: String,
    scope: String,
    key: String,
    label: String,
    until: Option<Instant>,
}

struct Denials {
    scope: String,
    count: u32,
    last: Instant,
}

struct Activity {
    at_ms: i64,
    who: String,
    what: String,
    allowed: bool,
}

/// Các lần đồng ý đang còn hiệu lực và nhật ký gần đây. Chỉ nằm trong RAM.
#[derive(Default)]
pub(crate) struct Approvals {
    grants: Vec<Grant>,
    denials: Vec<Denials>,
    activity: VecDeque<Activity>,
    /// Tăng mỗi khi quyền đã cho bị thu lại.
    epoch: u64,
}

impl Approvals {
    /// Quyền cấp cho một kết nối chỉ còn hiệu lực khi số này chưa đổi.
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    fn granted(&mut self, scope: &str, key: &str) -> bool {
        let now = Instant::now();
        self.grants.retain(|g| g.until.is_none_or(|t| t > now));
        self.grants.iter().any(|g| g.scope == scope && g.key == key)
    }

    fn grant(&mut self, scope: &str, key: &str, label: &str, until: Option<Instant>) {
        self.grants.retain(|g| !(g.scope == scope && g.key == key));
        self.grants.push(Grant {
            id: generate_uuid_v4(),
            scope: scope.to_string(),
            key: key.to_string(),
            label: label.to_string(),
            until,
        });
    }

    /// Nguồn vừa bị từ chối nhiều lần: không hỏi nữa trong một lúc, để không ai bị hỏi
    /// dồn tới khi bấm nhầm đồng ý.
    fn blocked(&mut self, scope: &str) -> bool {
        self.denials.retain(|d| d.last.elapsed() < BLOCK_TIME);
        self.denials
            .iter()
            .any(|d| d.scope == scope && d.count >= MAX_DENIALS)
    }

    fn record_answer(&mut self, scope: &str, approved: bool) {
        if approved {
            self.denials.retain(|d| d.scope != scope);
            return;
        }
        match self.denials.iter_mut().find(|d| d.scope == scope) {
            Some(denials) => {
                denials.count += 1;
                denials.last = Instant::now();
            }
            None => self.denials.push(Denials {
                scope: scope.to_string(),
                count: 1,
                last: Instant::now(),
            }),
        }
    }

    fn log(&mut self, who: &str, what: &str, allowed: bool) {
        let at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        self.activity.push_front(Activity {
            at_ms,
            who: who.to_string(),
            what: what.to_string(),
            allowed,
        });
        self.activity.truncate(MAX_ACTIVITY);
    }

    /// Thu hồi một lần đồng ý, hoặc tất cả khi `id` rỗng.
    pub(crate) fn revoke(&mut self, id: &str) {
        self.grants.retain(|g| !id.is_empty() && g.id != id);
        self.epoch += 1;
    }

    /// Kho đã khóa: mọi đồng ý hết hiệu lực. Nhật ký có tên mục nên cũng bị xóa.
    pub(crate) fn clear(&mut self) {
        self.grants.clear();
        self.activity.clear();
        self.epoch += 1;
    }

    pub(crate) fn write_json(&mut self, out: &mut JsonValue) {
        let now = Instant::now();
        self.grants.retain(|g| g.until.is_none_or(|t| t > now));
        let mut grants = JsonValue::new_array();
        for grant in &self.grants {
            let mut obj = JsonValue::new_object();
            obj.insert("id", JsonValue::String(grant.id.clone()));
            obj.insert("label", JsonValue::String(grant.label.clone()));
            let minutes = grant.until.map_or(0, |t| {
                t.saturating_duration_since(now).as_secs().div_ceil(60)
            });
            obj.insert("minutesLeft", JsonValue::Number(minutes as f64));
            grants.push(obj);
        }
        out.insert("grants", grants);
        let mut activity = JsonValue::new_array();
        for entry in &self.activity {
            let mut obj = JsonValue::new_object();
            obj.insert("at", JsonValue::Number(entry.at_ms as f64));
            obj.insert("who", JsonValue::String(entry.who.clone()));
            obj.insert("what", JsonValue::String(entry.what.clone()));
            obj.insert("allowed", JsonValue::Bool(entry.allowed));
            activity.push(obj);
        }
        out.insert("activity", activity);
    }
}

/// Một câu hỏi cho người dùng.
pub(crate) struct Question<'a> {
    /// Loại hộp thoại: `ssh_sign`, `cli_access`, `mcp_access`, `mcp_run`...
    pub(crate) kind: &'a str,
    pub(crate) peer: &'a PeerInfo,
    /// Ai được nhớ.
    pub(crate) scope: &'a str,
    pub(crate) remember: Option<Remember>,
    /// Một dòng cho nhật ký.
    pub(crate) summary: &'a str,
    /// Các giá trị hiển thị thêm.
    pub(crate) details: Vec<(&'static str, String)>,
    pub(crate) timeout: Duration,
}

/// Bỏ ký tự điều khiển và ký tự đổi chiều chữ, để nội dung do chương trình khác gửi
/// không làm hộp thoại hiển thị khác với thực tế; cắt bớt có báo.
pub(crate) fn printable(text: &str, max_chars: usize) -> String {
    let hidden = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    let mut out = String::new();
    for (i, c) in text.chars().enumerate() {
        if i == max_chars {
            let left = text.chars().count() - max_chars;
            out.push_str(&format!(" […+{left}]"));
            break;
        }
        match c {
            '\n' => out.push('⏎'),
            '\t' => out.push(' '),
            c if c.is_control() || hidden(c) => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

fn program_label(peer: &PeerInfo) -> String {
    if peer.parent.is_empty() {
        peer.name.clone()
    } else {
        format!("{} ({})", peer.name, peer.parent)
    }
}

/// Hỏi người dùng và chờ trả lời. KHÔNG gọi khi đang giữ khóa runtime.
///
/// Con trỏ ngữ cảnh còn sống suốt lời gọi: ngữ cảnh chờ mọi luồng kết nối kết thúc
/// trước khi bị hủy.
pub(crate) fn ask(ctx_raw: usize, question: Question<'_>) -> bool {
    let ctx = ctx_raw as *const SvmContext;
    if ctx.is_null() {
        return false;
    }
    // SAFETY: see above.
    let ctx = unsafe { &*ctx };
    let who = program_label(question.peer);
    let waiter: PromptWaiter = Arc::default();
    let request_id = format!("prm-{}", generate_uuid_v4());
    let minutes = {
        let Ok(mut rt) = ctx.runtime.lock() else {
            return false;
        };
        if let Some(remember) = &question.remember {
            if rt.approvals.granted(question.scope, &remember.key) {
                rt.approvals.log(&who, question.summary, true);
                drop(rt);
                ctx.emit_event(EVENT_ACCESS_CHANGED, "{}");
                return true;
            }
        }
        // SSH Agent vừa dừng: không ai còn chờ chữ ký, và bên dừng đang chờ luồng này.
        let stopped = rt.stopping || (question.kind == "ssh_sign" && !rt.ssh_agent.is_running());
        if ctx.event_callback.is_none() || stopped || rt.approvals.blocked(question.scope) {
            return false;
        }
        rt.pending_prompts
            .push((request_id.clone(), Arc::clone(&waiter)));
        rt.vault_service.approval_minutes()
    };

    let asks_to_remember = question
        .remember
        .as_ref()
        .is_some_and(|r| r.expiry == Expiry::Minutes);
    let mut info = JsonValue::new_object();
    let mut put = |key: &str, value: String| info.insert(key, JsonValue::String(value));
    put("request_id", request_id.clone());
    put("kind", question.kind.to_string());
    put("program", printable(&question.peer.name, 80));
    put("program_path", printable(&question.peer.exe, 200));
    put("parent", printable(&question.peer.parent, 80));
    for (key, value) in question.details {
        put(key, value);
    }
    let offered = if asks_to_remember { minutes } else { 0 };
    info.insert("remember_minutes", JsonValue::Number(f64::from(offered)));
    ctx.emit_event(EVENT_PROMPT, &info.to_json_string());

    let (lock, answered) = &*waiter;
    let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    let (guard, _) = answered
        .wait_timeout_while(guard, question.timeout, |answer| answer.is_none())
        .unwrap_or_else(|e| e.into_inner());
    let answer = *guard;
    drop(guard);

    let Ok(mut rt) = ctx.runtime.lock() else {
        return false;
    };
    rt.pending_prompts.retain(|(id, _)| id != &request_id);
    // Kho có thể đã khóa trong lúc chờ.
    let approved = answer.is_some_and(|a| a.approved) && ctx.unlocked.load(Ordering::SeqCst);
    rt.approvals.record_answer(question.scope, approved);
    rt.approvals.log(&who, question.summary, approved);
    if let (true, Some(remember)) = (approved, question.remember) {
        let until = match remember.expiry {
            Expiry::UntilLocked => Some(None),
            Expiry::Minutes if answer.is_some_and(|a| a.remember) => Some(Some(
                Instant::now() + Duration::from_secs(u64::from(minutes) * 60),
            )),
            Expiry::Minutes => None,
        };
        if let Some(until) = until {
            rt.approvals
                .grant(question.scope, &remember.key, &who, until);
        }
    }
    drop(rt);
    // Đóng hộp thoại nếu người dùng chưa trả lời; nếu đã trả lời thì không có tác dụng.
    let mut cancelled = JsonValue::new_object();
    cancelled.insert("request_id", JsonValue::String(request_id));
    ctx.emit_event(EVENT_PROMPT_CANCELLED, &cancelled.to_json_string());
    ctx.emit_event(EVENT_ACCESS_CHANGED, "{}");
    approved
}

/// Hỏi trước khi ký bằng một khóa SSH.
pub(crate) fn ask_ssh_sign(ctx_raw: usize, request: &SignRequest) -> bool {
    let (purpose, detail) = match &request.purpose {
        SignPurpose::Login { user } => ("login", user.as_str()),
        SignPurpose::Git => ("git", ""),
        SignPurpose::Data { namespace } => ("data", namespace.as_str()),
        SignPurpose::Unknown => ("unknown", ""),
    };
    let host = request.host.as_ref();
    let host_name = host.map_or_else(String::new, |h| {
        if h.name.is_empty() {
            h.fingerprint.clone()
        } else {
            h.name.clone()
        }
    });
    let forwarded = request.forwarded;
    // Một lần đồng ý chỉ cho cùng khóa, cùng việc, cùng máy chủ và cùng chương trình.
    let remember = (!request.always_ask && !forwarded).then(|| Remember {
        key: format!(
            "ssh\0{}\0{purpose}\0{detail}\0{}\0{}",
            request.fingerprint,
            host.map_or("", |h| h.fingerprint.as_str()),
            request.peer.exe
        ),
        expiry: Expiry::Minutes,
    });
    ask(
        ctx_raw,
        Question {
            kind: "ssh_sign",
            peer: &request.peer,
            scope: &request.peer.scope,
            remember,
            summary: &format!("SSH: {}", request.key_title),
            details: vec![
                ("key", request.key_title.clone()),
                ("fingerprint", request.fingerprint.clone()),
                ("purpose", purpose.to_string()),
                ("purpose_detail", printable(detail, 80)),
                ("host", printable(&host_name, 120)),
                ("forwarded", if forwarded { "yes" } else { "" }.to_string()),
            ],
            timeout: Duration::from_secs(30),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_expire_and_belong_to_one_scope() {
        let mut approvals = Approvals::default();
        let later = Instant::now() + Duration::from_secs(60);
        approvals.grant("tty:1", "cli", "svm-cli", Some(later));
        assert!(approvals.granted("tty:1", "cli"));
        assert!(!approvals.granted("tty:2", "cli"));
        assert!(!approvals.granted("tty:1", "ssh"));
        approvals.grant("tty:1", "cli", "svm-cli", Some(Instant::now()));
        assert!(!approvals.granted("tty:1", "cli"));
        approvals.grant("tty:1", "cli", "svm-cli", None);
        approvals.grant("tty:2", "cli", "svm-cli", None);
        let id = approvals.grants[0].id.clone();
        approvals.revoke(&id);
        assert!(!approvals.granted("tty:1", "cli") && approvals.granted("tty:2", "cli"));
        approvals.revoke("");
        assert!(!approvals.granted("tty:2", "cli"));
    }

    #[test]
    fn repeated_denials_stop_the_questions() {
        let mut approvals = Approvals::default();
        for _ in 0..MAX_DENIALS {
            assert!(!approvals.blocked("a"));
            approvals.record_answer("a", false);
        }
        assert!(approvals.blocked("a") && !approvals.blocked("b"));
        approvals.record_answer("a", true);
        assert!(!approvals.blocked("a"));
    }

    #[test]
    fn shown_text_cannot_hide_anything() {
        assert_eq!(
            printable("a\nb\u{202e}c\u{1b}[0m", 99),
            "a⏎b\u{fffd}c\u{fffd}[0m"
        );
        assert_eq!(printable("abcdef", 4), "abcd […+2]");
    }
}
