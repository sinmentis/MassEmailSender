//! The only place that talks to SQLite, and the single source of truth.

use crate::{Error, Result, address, model::*, now_ms, secrets::Secrets};
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use std::{
    fs::File,
    path::Path,
    sync::{Mutex, MutexGuard},
};

pub const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const MIGRATIONS: &[&str] = &[include_str!("schema.sql")];

pub struct Db {
    conn: Mutex<Connection>,
    /// Held for as long as the database is open. A second process would otherwise
    /// take the messages being sent right now for the remains of a crash.
    _lock: Option<File>,
}

/// What happened to one recipient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Sent,
    Failed(String),
    Unknown(String),
    /// Goes back into the queue. `attempted` counts towards the retry limit.
    Requeue {
        at: i64,
        error: String,
        attempted: bool,
    },
    Skipped,
}

impl Db {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let lock = File::create(dir.join("app.lock"))?;
        if lock.try_lock().is_err() {
            return Err(Error::new("already_running", dir.display()));
        }
        let path = dir.join("mass-email-sender.db");
        let conn = Connection::open(&path)?;
        restrict_to_owner(&path)?;
        Self::init(conn, Some(lock))
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, None)
    }

    fn init(mut conn: Connection, lock: Option<File>) -> Result<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // A crash must not lose the note that a message was about to be sent.
        conn.pragma_update(None, "synchronous", "FULL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let version: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let version = version as usize;
        if version > MIGRATIONS.len() {
            return Err(Error::new("database_too_new", version));
        }
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", index as u32 + 1)?;
            tx.commit()?;
        }
        recover(&mut conn)?;
        Ok(Self { conn: Mutex::new(conn), _lock: lock })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        // A panic elsewhere rolled its transaction back, so the connection is still usable.
        self.conn.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write<T>(&self, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    // ---- Accounts ----

    pub fn accounts(&self, secrets: &Secrets) -> Result<Vec<Account>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT a.*, (SELECT count(*) FROM send_log s WHERE s.account_id = a.id AND s.at > ?1) AS sent_24h
             FROM accounts a ORDER BY a.id",
        )?;
        let rows = stmt.query_map([now_ms() - DAY_MS], |r| account(r, secrets))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn account(&self, id: i64, secrets: &Secrets) -> Result<Account> {
        self.accounts(secrets)?.into_iter().find(|a| a.id == id).ok_or(Error::new("not_found", "account"))
    }

    pub fn save_account(&self, input: &AccountInput, secrets: &Secrets) -> Result<i64> {
        let a = validate_account(input)?;
        let id = self.write(|tx| match a.id {
            Some(id) => {
                if account_in_use(tx, id)? {
                    return Err(Error::new("busy", ""));
                }
                let changed = tx.execute(
                    "UPDATE accounts SET label=?2, host=?3, port=?4, security=?5, username=?6, from_name=?7,
                         from_address=?8, reply_to=?9, daily_limit=?10 WHERE id=?1",
                    params![
                        id,
                        a.label,
                        a.host,
                        a.port,
                        a.security,
                        a.username,
                        a.from_name,
                        a.from_address,
                        a.reply_to,
                        a.daily_limit
                    ],
                )?;
                if changed == 0 { Err(Error::new("not_found", "account")) } else { Ok(id) }
            }
            None => {
                tx.execute(
                    "INSERT INTO accounts (secret_key, label, host, port, security, username, from_name,
                         from_address, reply_to, daily_limit) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                    params![
                        format!("account:{}", uuid::Uuid::new_v4()),
                        a.label,
                        a.host,
                        a.port,
                        a.security,
                        a.username,
                        a.from_name,
                        a.from_address,
                        a.reply_to,
                        a.daily_limit
                    ],
                )?;
                Ok(tx.last_insert_rowid())
            }
        })?;
        if let Some(password) = a.password.as_deref().filter(|p| !p.is_empty()) {
            let key: String =
                self.conn().query_row("SELECT secret_key FROM accounts WHERE id=?1", [id], |r| r.get(0))?;
            // Outside the transaction: the keychain may stop to ask the person for permission.
            let saved = secrets.set(&key, password)?;
            self.conn().execute("UPDATE accounts SET has_password=?2 WHERE id=?1", params![id, saved])?;
        }
        Ok(id)
    }

    pub fn delete_account(&self, id: i64, secrets: &Secrets) -> Result<()> {
        let key: String = self.write(|tx| {
            if account_in_use(tx, id)? {
                return Err(Error::new("busy", ""));
            }
            Ok(tx.query_row("DELETE FROM accounts WHERE id=?1 RETURNING secret_key", [id], |r| r.get(0))?)
        })?;
        secrets.delete(&key)
    }

    /// When the oldest message in the 24-hour window drops out of it.
    pub fn next_quota_at(&self, account_id: i64) -> Result<Option<i64>> {
        let oldest: Option<i64> = self.conn().query_row(
            "SELECT min(at) FROM send_log WHERE account_id=?1 AND at > ?2",
            [account_id, now_ms() - DAY_MS],
            |r| r.get(0),
        )?;
        Ok(oldest.map(|at| at + DAY_MS))
    }

    // ---- Campaigns ----

    pub fn campaigns(&self) -> Result<Vec<CampaignSummary>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT * FROM campaigns ORDER BY updated_at DESC, id DESC")?;
        let rows = stmt.query_map([], |r| summary(&conn, r))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_campaign(&self, name: &str) -> Result<i64> {
        self.write(|tx| {
            tx.execute("INSERT INTO campaigns (name, updated_at) VALUES (?1, ?2)", params![name.trim(), now_ms()])?;
            let id = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO campaign_accounts (campaign_id, account_id, position) SELECT ?1, id, id FROM accounts",
                [id],
            )?;
            Ok(id)
        })
    }

    /// Copies the message, accounts and recipients, with nobody marked as sent.
    pub fn duplicate_campaign(&self, id: i64, name: &str) -> Result<i64> {
        self.write(|tx| {
            let copied = tx.execute(
                "INSERT INTO campaigns (name, updated_at, subject, text, html, delay_ms, unsubscribe)
                 SELECT ?2, ?3, subject, text, html, delay_ms, unsubscribe FROM campaigns WHERE id=?1",
                params![id, name.trim(), now_ms()],
            )?;
            if copied == 0 {
                return Err(Error::new("not_found", "campaign"));
            }
            let new = tx.last_insert_rowid();
            for sql in [
                "INSERT INTO campaign_accounts SELECT ?2, account_id, position FROM campaign_accounts WHERE campaign_id=?1",
                "INSERT INTO attachments (campaign_id, filename, mime, content_id, data)
                 SELECT ?2, filename, mime, content_id, data FROM attachments WHERE campaign_id=?1 ORDER BY id",
                "INSERT INTO recipients (campaign_id, email, email_key, name, fields)
                 SELECT ?2, email, email_key, name, fields FROM recipients WHERE campaign_id=?1 ORDER BY id",
            ] {
                tx.execute(sql, [id, new])?;
            }
            Ok(new)
        })
    }

    pub fn campaign(&self, id: i64) -> Result<Campaign> {
        let conn = self.conn();
        let mut campaign = conn.query_row("SELECT * FROM campaigns WHERE id=?1", [id], |r| {
            Ok(Campaign {
                summary: summary(&conn, r)?,
                subject: r.get("subject")?,
                text: r.get("text")?,
                html: r.get("html")?,
                delay_ms: r.get("delay_ms")?,
                unsubscribe: r.get("unsubscribe")?,
                account_ids: vec![],
                attachments: vec![],
            })
        })?;
        campaign.account_ids = conn
            .prepare("SELECT account_id FROM campaign_accounts WHERE campaign_id=?1 ORDER BY position, account_id")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        campaign.attachments = conn
            .prepare(
                "SELECT id, filename, mime, length(data), content_id FROM attachments WHERE campaign_id=?1 ORDER BY id",
            )?
            .query_map([id], |r| {
                Ok(AttachmentInfo {
                    id: r.get(0)?,
                    filename: r.get(1)?,
                    mime: r.get(2)?,
                    size: r.get::<_, u32>(3)?.into(),
                    inline: r.get::<_, Option<String>>(4)?.is_some(),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(campaign)
    }

    pub fn content(&self, id: i64) -> Result<Content> {
        let conn = self.conn();
        let mut content = conn.query_row("SELECT subject, text, html FROM campaigns WHERE id=?1", [id], |r| {
            Ok(Content { subject: r.get(0)?, text: r.get(1)?, html: r.get(2)?, attachments: vec![] })
        })?;
        content.attachments = conn
            .prepare("SELECT filename, mime, content_id, data FROM attachments WHERE campaign_id=?1 ORDER BY id")?
            .query_map([id], |r| {
                Ok(Attachment { filename: r.get(0)?, mime: r.get(1)?, content_id: r.get(2)?, data: r.get(3)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(content)
    }

    pub fn save_campaign(&self, id: i64, edit: &CampaignEdit) -> Result<()> {
        self.edit(id, |tx| {
            tx.execute(
                "UPDATE campaigns SET name=?2, subject=?3, text=?4, html=?5, delay_ms=?6, unsubscribe=?7 WHERE id=?1",
                params![id, edit.name.trim(), edit.subject, edit.text, edit.html, edit.delay_ms, edit.unsubscribe],
            )?;
            tx.execute("DELETE FROM campaign_accounts WHERE campaign_id=?1", [id])?;
            for (position, account) in edit.account_ids.iter().enumerate() {
                // An account deleted in the meantime is dropped rather than failing the save.
                tx.execute(
                    "INSERT OR IGNORE INTO campaign_accounts SELECT ?1, id, ?3 FROM accounts WHERE id=?2",
                    params![id, account, position as u32],
                )?;
            }
            Ok(())
        })
    }

    /// Replaces subject, bodies and attachments, as when a message file is opened.
    pub fn set_content(&self, id: i64, content: &Content) -> Result<()> {
        self.edit(id, |tx| {
            tx.execute(
                "UPDATE campaigns SET subject=?2, text=?3, html=?4 WHERE id=?1",
                params![id, content.subject, content.text, content.html],
            )?;
            tx.execute("DELETE FROM attachments WHERE campaign_id=?1", [id])?;
            content.attachments.iter().try_for_each(|a| insert_attachment(tx, id, a))
        })
    }

    pub fn add_attachments(&self, id: i64, attachments: &[Attachment]) -> Result<()> {
        self.edit(id, |tx| attachments.iter().try_for_each(|a| insert_attachment(tx, id, a)))
    }

    pub fn remove_attachment(&self, id: i64, attachment_id: i64) -> Result<()> {
        self.edit(id, |tx| {
            tx.execute("DELETE FROM attachments WHERE campaign_id=?1 AND id=?2", [id, attachment_id])?;
            Ok(())
        })
    }

    pub fn delete_campaign(&self, id: i64) -> Result<()> {
        self.edit(id, |tx| {
            tx.execute("DELETE FROM campaigns WHERE id=?1", [id])?;
            Ok(())
        })
    }

    /// Runs a change that is not allowed while the campaign is being sent.
    fn edit<T>(&self, id: i64, f: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        self.write(|tx| {
            let state: CampaignState = tx.query_row("SELECT state FROM campaigns WHERE id=?1", [id], |r| r.get(0))?;
            if state == CampaignState::Sending {
                return Err(Error::new("busy", ""));
            }
            let value = f(tx)?;
            tx.execute("UPDATE campaigns SET updated_at=?2 WHERE id=?1", [id, now_ms()])?;
            Ok(value)
        })
    }

    pub fn set_state(&self, id: i64, state: CampaignState, reason: &str, resume_at: Option<i64>) -> Result<()> {
        self.conn().execute(
            "UPDATE campaigns SET state=?2, pause_reason=?3, resume_at=?4, updated_at=?5 WHERE id=?1",
            params![id, state, reason, resume_at, now_ms()],
        )?;
        Ok(())
    }

    // ---- Recipients ----

    /// Adds the new ones and leaves the ones already present as they are.
    pub fn add_recipients(&self, id: i64, recipients: &[NewRecipient]) -> Result<ImportReport> {
        self.edit(id, |tx| {
            let mut stmt = tx.prepare(
                "INSERT INTO recipients (campaign_id, email, email_key, name, fields) VALUES (?1,?2,?3,?4,?5)
                 ON CONFLICT DO NOTHING",
            )?;
            let mut report = ImportReport::default();
            for r in recipients {
                let fields = serde_json::to_string(&r.fields)?;
                match stmt.execute(params![id, r.email, address::key(&r.email), r.name, fields])? {
                    0 => report.duplicates += 1,
                    _ => report.added += 1,
                }
            }
            Ok(report)
        })
    }

    pub fn recipients(
        &self,
        id: i64,
        status: Option<Status>,
        search: &str,
        offset: u32,
        limit: u32,
    ) -> Result<Page<Recipient>> {
        let conn = self.conn();
        let filter = "campaign_id=?1 AND (?2 IS NULL OR status=?2)
             AND (?3='' OR instr(email_key, ?3) > 0 OR instr(lower(name), ?3) > 0)";
        let search = address::key(search);
        let total = conn.query_row(
            &format!("SELECT count(*) FROM recipients WHERE {filter}"),
            params![id, status, search],
            |r| r.get(0),
        )?;
        let rows = conn
            .prepare(&format!("SELECT * FROM recipients WHERE {filter} ORDER BY id LIMIT ?4 OFFSET ?5"))?
            .query_map(params![id, status, search, limit, offset], recipient)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Page { total, rows })
    }

    pub fn all_recipients(&self, id: i64) -> Result<Vec<Recipient>> {
        Ok(self.recipients(id, None, "", 0, u32::MAX)?.rows)
    }

    /// Removes the given recipients, or all of them.
    pub fn remove_recipients(&self, id: i64, ids: Option<&[i64]>) -> Result<()> {
        self.edit(id, |tx| {
            match ids {
                None => {
                    tx.execute("DELETE FROM recipients WHERE campaign_id=?1", [id])?;
                }
                Some(ids) => {
                    let mut stmt = tx.prepare("DELETE FROM recipients WHERE campaign_id=?1 AND id=?2")?;
                    for r in ids {
                        stmt.execute([id, *r])?;
                    }
                }
            }
            Ok(())
        })
    }

    /// Puts recipients with this status back into the queue. Only ever done on request.
    pub fn requeue(&self, id: i64, status: Status) -> Result<u32> {
        if !matches!(status, Status::Failed | Status::Unknown | Status::Skipped) {
            return Err(Error::new("invalid", "status"));
        }
        self.edit(id, |tx| {
            Ok(tx.execute(
                "UPDATE recipients SET status='pending', attempts=0, next_attempt_at=0, error='', via='', finished_at=NULL
                 WHERE campaign_id=?1 AND status=?2",
                params![id, status],
            )? as u32)
        })
    }

    // ---- Used by the engine ----

    /// The next recipient who is due, or when the next one will be.
    pub fn next_pending(&self, id: i64) -> Result<Next> {
        let conn = self.conn();
        let next = conn
            .query_row(
                "SELECT * FROM recipients WHERE campaign_id=?1 AND status='pending' ORDER BY next_attempt_at, id LIMIT 1",
                [id],
                recipient,
            )
            .optional()?;
        Ok(match next {
            None => Next::Nobody,
            Some(r) if r.next_attempt_at > now_ms() => Next::At(r.next_attempt_at),
            Some(r) => Next::Now(Box::new(r)),
        })
    }

    pub fn mark_sending(&self, recipient_id: i64, via: &str) -> Result<()> {
        let changed = self.conn().execute(
            "UPDATE recipients SET status='sending', via=?2 WHERE id=?1 AND status='pending'",
            params![recipient_id, via],
        )?;
        if changed == 1 { Ok(()) } else { Err(Error::new("not_found", "recipient")) }
    }

    pub fn finish(&self, recipient_id: i64, account_id: i64, outcome: &Outcome) -> Result<()> {
        let now = now_ms();
        self.write(|tx| {
            let (status, error, attempted, next, finished) = match outcome {
                Outcome::Sent => (Status::Sent, "", true, 0, Some(now)),
                Outcome::Failed(e) => (Status::Failed, e.as_str(), true, 0, Some(now)),
                Outcome::Unknown(e) => (Status::Unknown, e.as_str(), true, 0, Some(now)),
                Outcome::Skipped => (Status::Skipped, "", false, 0, Some(now)),
                Outcome::Requeue { at, error, attempted } => (Status::Pending, error.as_str(), *attempted, *at, None),
            };
            tx.execute(
                "UPDATE recipients SET status=?2, error=?3, attempts=attempts+?4, next_attempt_at=?5, finished_at=?6
                 WHERE id=?1",
                params![recipient_id, status, error, attempted, next, finished],
            )?;
            if matches!(outcome, Outcome::Sent | Outcome::Unknown(_)) {
                tx.execute("INSERT INTO send_log (account_id, at) VALUES (?1, ?2)", [account_id, now])?;
                tx.execute("DELETE FROM send_log WHERE at < ?1", [now - 2 * DAY_MS])?;
            }
            Ok(())
        })
    }

    /// Marks what an aborted run left in flight.
    pub fn settle(&self, id: i64) -> Result<()> {
        self.conn().execute(&format!("{IN_DOUBT} AND campaign_id=?2"), [now_ms(), id])?;
        Ok(())
    }

    /// A test message uses up the daily limit like any other.
    pub fn log_send(&self, account_id: i64) -> Result<()> {
        self.conn().execute("INSERT INTO send_log (account_id, at) VALUES (?1, ?2)", [account_id, now_ms()])?;
        Ok(())
    }

    // ---- Do-not-contact list ----

    /// The newest 1000 that match, and how many there are.
    pub fn suppressions(&self, search: &str) -> Result<Page<Suppression>> {
        let conn = self.conn();
        let filter = "?1='' OR instr(email_key, ?1) > 0";
        let search = address::key(search);
        let total =
            conn.query_row(&format!("SELECT count(*) FROM suppressions WHERE {filter}"), [&search], |r| r.get(0))?;
        let rows = conn
            .prepare(&format!(
                "SELECT email_key, at FROM suppressions WHERE {filter} ORDER BY at DESC, email_key LIMIT 1000"
            ))?
            .query_map([&search], |r| Ok(Suppression { email: r.get(0)?, at: r.get(1)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Page { total, rows })
    }

    pub fn suppress(&self, emails: &[String]) -> Result<ImportReport> {
        self.write(|tx| {
            let mut stmt =
                tx.prepare("INSERT INTO suppressions (email_key, at) VALUES (?1, ?2) ON CONFLICT DO NOTHING")?;
            let mut report = ImportReport::default();
            for email in emails {
                match stmt.execute(params![address::key(email), now_ms()])? {
                    0 => report.duplicates += 1,
                    _ => report.added += 1,
                }
            }
            Ok(report)
        })
    }

    pub fn unsuppress(&self, email: &str) -> Result<()> {
        self.conn().execute("DELETE FROM suppressions WHERE email_key=?1", [address::key(email)])?;
        Ok(())
    }

    pub fn is_suppressed(&self, email: &str) -> Result<bool> {
        Ok(self.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM suppressions WHERE email_key=?1)",
            [address::key(email)],
            |r| r.get(0),
        )?)
    }

    pub fn suppressed_pending(&self, id: i64) -> Result<u32> {
        Ok(self.conn().query_row(
            "SELECT count(*) FROM recipients WHERE campaign_id=?1 AND status='pending'
             AND email_key IN (SELECT email_key FROM suppressions)",
            [id],
            |r| r.get(0),
        )?)
    }

    // ---- Campaign log ----

    pub fn log(&self, id: i64, level: &str, code: &str, detail: &str) -> Result<()> {
        self.conn().execute(
            "INSERT INTO log (campaign_id, at, level, code, detail) VALUES (?1,?2,?3,?4,?5)",
            params![id, now_ms(), level, code, detail],
        )?;
        Ok(())
    }

    pub fn log_entries(&self, id: i64) -> Result<Vec<LogEntry>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT at, level, code, detail FROM log WHERE campaign_id=?1 ORDER BY id DESC LIMIT 200")?;
        let rows = stmt.query_map([id], |r| {
            Ok(LogEntry { at: r.get(0)?, level: r.get(1)?, code: r.get(2)?, detail: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

pub enum Next {
    Now(Box<Recipient>),
    At(i64),
    Nobody,
}

const IN_DOUBT: &str =
    "UPDATE recipients SET status='unknown', error='interrupted', finished_at=?1 WHERE status='sending'";

/// After a crash, what was in flight may or may not have been delivered. Say so, and do not guess.
fn recover(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction()?;
    tx.execute(IN_DOUBT, [now_ms()])?;
    tx.execute("UPDATE campaigns SET state='paused', pause_reason='interrupted' WHERE state='sending'", [])?;
    tx.commit()?;
    Ok(())
}

fn validate_account(input: &AccountInput) -> Result<AccountInput> {
    let mut a = input.clone();
    for field in [&mut a.label, &mut a.host, &mut a.username, &mut a.from_name, &mut a.from_address, &mut a.reply_to] {
        *field = field.trim().to_string();
    }
    let invalid = |field: &str| Err(Error::new("invalid", field));
    if a.host.is_empty() || a.host.contains(|c: char| c.is_whitespace() || c == '/' || c == ':') {
        return invalid("host");
    }
    if a.port == 0 {
        return invalid("port");
    }
    if a.daily_limit == 0 {
        return invalid("dailyLimit");
    }
    match address::parse(&a.from_address) {
        Some(address) => a.from_address = address.to_string(),
        None => return invalid("fromAddress"),
    }
    if !a.reply_to.is_empty() {
        match address::parse(&a.reply_to) {
            Some(address) => a.reply_to = address.to_string(),
            None => return invalid("replyTo"),
        }
    }
    // A password must never cross a network unencrypted.
    if a.security == Security::None && !a.username.is_empty() && !is_loopback(&a.host) {
        return invalid("security");
    }
    if a.label.is_empty() {
        a.label.clone_from(&a.from_address);
    }
    Ok(a)
}

pub fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn account_in_use(tx: &Transaction, id: i64) -> Result<bool> {
    Ok(tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM campaign_accounts ca JOIN campaigns c ON c.id = ca.campaign_id
         WHERE ca.account_id=?1 AND c.state='sending')",
        [id],
        |r| r.get(0),
    )?)
}

fn insert_attachment(tx: &Transaction, id: i64, a: &Attachment) -> Result<()> {
    tx.execute(
        "INSERT INTO attachments (campaign_id, filename, mime, content_id, data) VALUES (?1,?2,?3,?4,?5)",
        params![id, a.filename, a.mime, a.content_id, a.data],
    )?;
    Ok(())
}

fn account(r: &Row, secrets: &Secrets) -> rusqlite::Result<Account> {
    let secret_key: String = r.get("secret_key")?;
    let password_state = if secrets.in_session(&secret_key) {
        PasswordState::Session
    } else if r.get("has_password")? {
        PasswordState::Saved
    } else {
        PasswordState::Missing
    };
    Ok(Account {
        id: r.get("id")?,
        label: r.get("label")?,
        host: r.get("host")?,
        port: r.get("port")?,
        security: r.get("security")?,
        username: r.get("username")?,
        from_name: r.get("from_name")?,
        from_address: r.get("from_address")?,
        reply_to: r.get("reply_to")?,
        daily_limit: r.get("daily_limit")?,
        password_state,
        sent_24h: r.get("sent_24h")?,
        secret_key,
    })
}

fn summary(conn: &Connection, r: &Row) -> rusqlite::Result<CampaignSummary> {
    let id: i64 = r.get("id")?;
    let mut counts = Counts::default();
    let mut stmt =
        conn.prepare_cached("SELECT status, count(*) FROM recipients WHERE campaign_id=?1 GROUP BY status")?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        let n = row.get(1)?;
        match row.get(0)? {
            Status::Pending => counts.pending = n,
            Status::Sending => counts.sending = n,
            Status::Sent => counts.sent = n,
            Status::Failed => counts.failed = n,
            Status::Unknown => counts.unknown = n,
            Status::Skipped => counts.skipped = n,
        }
    }
    Ok(CampaignSummary {
        id,
        name: r.get("name")?,
        state: r.get("state")?,
        pause_reason: r.get("pause_reason")?,
        resume_at: r.get("resume_at")?,
        updated_at: r.get("updated_at")?,
        counts,
    })
}

fn recipient(r: &Row) -> rusqlite::Result<Recipient> {
    let fields: String = r.get("fields")?;
    Ok(Recipient {
        id: r.get("id")?,
        email: r.get("email")?,
        name: r.get("name")?,
        fields: serde_json::from_str(&fields).unwrap_or_default(),
        status: r.get("status")?,
        attempts: r.get("attempts")?,
        via: r.get("via")?,
        error: r.get("error")?,
        finished_at: r.get("finished_at")?,
        next_attempt_at: r.get("next_attempt_at")?,
    })
}

/// Recipient lists are personal data: other users of the computer have no business reading them.
#[cfg(unix)]
fn restrict_to_owner(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    Ok(std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?)
}

#[cfg(not(unix))]
fn restrict_to_owner(_: &Path) -> Result<()> {
    Ok(()) // the per-user data folder is already private on Windows
}
