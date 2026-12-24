//! The shapes that cross from the core to the interface. `ui/src/lib/types.ts` mirrors them.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

macro_rules! text_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $text)] $variant),+ }
        impl $name {
            pub fn as_str(self) -> &'static str { match self { $(Self::$variant => $text),+ } }
        }
        impl rusqlite::ToSql for $name {
            fn to_sql(&self, a: rusqlite::types::Assign) -> rusqlite::Result<()> { self.as_str().to_sql(a) }
        }
        impl rusqlite::types::FromSql for $name {
            fn column_result(v: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
                match v.as_str()? { $($text => Ok(Self::$variant),)+ _ => Err(rusqlite::types::FromSqlError::InvalidType) }
            }
        }
    };
}

text_enum!(
    /// How the connection to the mail server is protected.
    Security { Tls = "tls", StartTls = "starttls", None = "none" }
);
text_enum!(CampaignState { Draft = "draft", Sending = "sending", Paused = "paused", Done = "done" });
text_enum!(
    /// `Unknown` means the connection broke after the message was handed over but
    /// before the server confirmed it. It is never re-sent without being asked to.
    Status {
        Pending = "pending", Sending = "sending", Sent = "sent",
        Failed = "failed", Unknown = "unknown", Skipped = "skipped",
    }
);
text_enum!(PasswordState { Saved = "saved", Session = "session", Missing = "missing" });

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: i64,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
    pub from_name: String,
    pub from_address: String,
    pub reply_to: String,
    pub daily_limit: u32,
    pub password_state: PasswordState,
    /// Messages handed over in the last 24 hours.
    pub sent_24h: u32,
    #[serde(skip)]
    pub secret_key: String,
}

impl Account {
    pub fn remaining(&self) -> u32 {
        self.daily_limit.saturating_sub(self.sent_24h)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub id: Option<i64>,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub username: String,
    pub from_name: String,
    pub from_address: String,
    pub reply_to: String,
    pub daily_limit: u32,
    /// `None` keeps the stored password.
    pub password: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Counts {
    pub pending: u32,
    pub sending: u32,
    pub sent: u32,
    pub failed: u32,
    pub unknown: u32,
    pub skipped: u32,
}

impl Counts {
    pub fn total(&self) -> u32 {
        self.pending + self.sending + self.sent + self.failed + self.unknown + self.skipped
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignSummary {
    pub id: i64,
    pub name: String,
    pub state: CampaignState,
    /// Why a paused campaign stopped: `user`, `quota`, `accounts`, `rejected`, `interrupted`, `error`.
    pub pause_reason: String,
    /// When sending can go on after a `quota` pause.
    pub resume_at: Option<i64>,
    pub updated_at: i64,
    pub counts: Counts,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Campaign {
    #[serde(flatten)]
    pub summary: CampaignSummary,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub delay_ms: u32,
    pub unsubscribe: bool,
    pub account_ids: Vec<i64>,
    pub attachments: Vec<AttachmentInfo>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignEdit {
    pub name: String,
    pub subject: String,
    pub text: String,
    pub html: String,
    pub delay_ms: u32,
    pub unsubscribe: bool,
    /// In the order they are used.
    pub account_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentInfo {
    pub id: i64,
    pub filename: String,
    pub mime: String,
    pub size: u64,
    pub inline: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub filename: String,
    pub mime: String,
    /// Set for images the HTML refers to as `cid:…`.
    pub content_id: Option<String>,
    pub data: Vec<u8>,
}

/// The content of a message before it is addressed to anyone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Content {
    pub subject: String,
    pub text: String,
    pub html: String,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewRecipient {
    pub email: String,
    pub name: String,
    /// Any further columns, usable as `{{column}}` in the message.
    pub fields: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recipient {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub fields: BTreeMap<String, String>,
    pub status: Status,
    pub attempts: u32,
    /// The account that sent it.
    pub via: String,
    pub error: String,
    pub finished_at: Option<i64>,
    pub next_attempt_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Page<T> {
    pub total: u32,
    pub rows: Vec<T>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Rejected {
    pub line: usize,
    pub value: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ImportReport {
    pub added: u32,
    pub duplicates: u32,
    pub rejected: Vec<Rejected>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogEntry {
    pub at: i64,
    pub level: String,
    pub code: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Suppression {
    pub email: String,
    pub at: i64,
}
