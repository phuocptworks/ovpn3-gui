use crate::model::SessionRef;
use std::collections::{HashMap, VecDeque};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEventCode {
    Connected,
    Ended,
    Waiting,
    Reconnecting,
    Denied,
    Unknown,
}
impl SessionEventCode {
    pub fn message(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Connected, false) => "Đã kết nối",
            (Self::Ended, false) => "Đã kết thúc",
            (Self::Waiting, false) => "Đang chờ xác thực",
            (Self::Reconnecting, false) => "Đang kết nối lại",
            (Self::Denied, false) => "Thao tác bị từ chối",
            (Self::Unknown, false) => "Chưa xác minh kết quả",
            (Self::Connected, true) => "Connected",
            (Self::Ended, true) => "Ended",
            (Self::Waiting, true) => "Waiting",
            (Self::Reconnecting, true) => "Reconnecting",
            (Self::Denied, true) => "Denied",
            (Self::Unknown, true) => "Unknown",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppNoticeCode {
    KeyringDuplicate,
    PlaintextLeft,
}
impl AppNoticeCode {
    pub fn message(self) -> &'static str {
        match self {
            Self::KeyringDuplicate => "Có bản ghi Keyring trùng",
            Self::PlaintextLeft => "Còn mật khẩu dạng văn bản",
        }
    }
}
#[derive(Debug, Clone)]
pub struct LogEvent {
    pub sequence: u64,
    pub session: SessionRef,
    pub timestamp: Option<u64>,
    pub alias: String,
    pub code: SessionEventCode,
}
pub struct ExportDetails<'a> {
    pub profile: &'a str,
    pub account: &'a str,
    pub device: &'a str,
    pub host: &'a str,
    pub ip: &'a str,
}
#[derive(Default)]
pub struct EventLog {
    events: VecDeque<LogEvent>,
    aliases: HashMap<SessionRef, String>,
    sequence: u64,
    next_alias: u64,
}
impl EventLog {
    pub fn append(&mut self, session: SessionRef, timestamp: Option<u64>, code: SessionEventCode) {
        let alias = self
            .aliases
            .entry(session.clone())
            .or_insert_with(|| {
                self.next_alias += 1;
                format!("VPN {}", self.next_alias)
            })
            .clone();
        self.sequence += 1;
        if self.events.iter().filter(|e| e.session == session).count() >= 200 {
            if let Some(i) = self.events.iter().position(|e| e.session == session) {
                self.events.remove(i);
            }
        }
        self.events.push_back(LogEvent {
            sequence: self.sequence,
            session,
            timestamp,
            alias,
            code,
        });
        while self.events.len() > 1000 {
            self.events.pop_front();
        }
    }
    pub fn events(&self) -> &VecDeque<LogEvent> {
        &self.events
    }
    pub fn clear(&mut self) {
        self.events.clear();
        self.aliases.clear();
    }
    pub fn remove(&mut self, s: &SessionRef) {
        self.events.retain(|e| &e.session != s);
        self.aliases.remove(s);
    }
    /// Cùng một kết quả dùng cho cả preview và clipboard.
    pub fn export(&self, redacted: bool, details: Option<&ExportDetails<'_>>) -> String {
        self.events
            .iter()
            .map(|e| {
                let time = e
                    .timestamp
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| "—".into());
                let base = format!("{} {} {}", time, e.alias, e.code.message(false));
                if !redacted {
                    if let Some(d) = details {
                        return format!(
                            "{} {} {} {} {} {}",
                            base, d.profile, d.account, d.device, d.host, d.ip
                        );
                    }
                }
                base
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
