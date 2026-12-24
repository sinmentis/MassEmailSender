//! What to tell the person before a campaign starts.

use crate::{Db, Result, message, model::*, secrets::Secrets};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub code: &'static str,
    /// Blocks sending. The others are advice.
    pub blocking: bool,
    pub detail: String,
}

const UNSUBSCRIBE_WORDS: &[&str] = &["unsubscribe", "opt out", "opt-out", "退订", "取消订阅", "不再接收"];
const LARGE: u64 = 18 * 1024 * 1024; // Base64 adds a third; most servers stop at 25 MB.

pub fn check(db: &Db, secrets: &Secrets, campaign_id: i64) -> Result<Vec<Issue>> {
    let campaign = db.campaign(campaign_id)?;
    // Without the attachments themselves, which may be large.
    let content = Content {
        subject: campaign.subject.clone(),
        text: campaign.text.clone(),
        html: campaign.html.clone(),
        attachments: vec![],
    };
    let accounts: Vec<Account> =
        db.accounts(secrets)?.into_iter().filter(|a| campaign.account_ids.contains(&a.id)).collect();
    let mut issues = vec![];
    let mut add = |blocking, code, detail: String| issues.push(Issue { code, blocking, detail });

    let suppressed = db.suppressed_pending(campaign_id)?;
    let pending = campaign.summary.counts.pending - suppressed;
    if pending == 0 {
        add(true, "no_recipients", String::new());
    }
    if content.text.trim().is_empty() && content.html.trim().is_empty() {
        add(true, "empty_message", String::new());
    }
    if accounts.is_empty() {
        add(true, "no_accounts", String::new());
    }
    for a in &accounts {
        if !a.username.is_empty() && a.password_state == PasswordState::Missing {
            add(true, "missing_password", a.label.clone());
        }
    }

    if content.subject.trim().is_empty() {
        add(false, "no_subject", String::new());
    }
    let remaining: u32 = accounts.iter().map(Account::remaining).sum();
    if !accounts.is_empty() && pending > remaining {
        add(false, "over_limit", format!("{remaining}/{pending}"));
    }
    if suppressed > 0 {
        add(false, "suppressed", suppressed.to_string());
    }
    let body = format!("{}{}", content.text, content.html).to_lowercase();
    if !body.is_empty() && !UNSUBSCRIBE_WORDS.iter().any(|w| body.contains(w)) {
        add(false, "no_unsubscribe_text", String::new());
    }
    if campaign.attachments.iter().map(|a| a.size).sum::<u64>() > LARGE {
        add(false, "large_attachments", String::new());
    }
    let unprotected: Vec<String> =
        message::placeholders(&content).into_iter().filter(|(_, has_fallback)| !has_fallback).map(|(f, _)| f).collect();
    if !unprotected.is_empty() {
        let recipients = db.all_recipients(campaign_id)?;
        for field in unprotected {
            let missing = recipients
                .iter()
                .filter(|r| r.status == Status::Pending)
                .filter(|r| {
                    message::To { email: &r.email, name: &r.name, fields: Some(&r.fields) }.value(&field).is_none()
                })
                .count();
            if missing > 0 {
                add(false, "empty_placeholder", format!("{field}: {missing}"));
            }
        }
    }
    Ok(issues)
}
