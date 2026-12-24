//! Sends a campaign, one recipient at a time.
//!
//! The rule everything here follows: a recipient is marked `sending` in the database
//! before the message leaves, and nobody who may have received it is ever sent it again
//! unless the person asks for that.

use crate::{
    Db, Error, Result, address,
    db::{Next, Outcome},
    message::{self, To},
    model::*,
    now_ms, preflight,
    secrets::Secrets,
    smtp::{Delivery, Session, Timeouts},
};
use lettre::transport::smtp::client::Certificate;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

/// Called whenever something about a campaign changed that an interface may want to show.
pub type Notify = Arc<dyn Fn(i64) + Send + Sync>;

#[derive(Clone)]
pub struct Options {
    pub timeouts: Timeouts,
    /// Waits before the second and third connection attempt.
    pub reconnect: [Duration; 2],
    /// Waits before the second and third attempt at an address that is refused for now.
    /// Many servers refuse strangers at first and accept them a few minutes later.
    pub retry: [Duration; 2],
    /// Trusted in addition to the certificates of the system.
    pub extra_root: Option<Certificate>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            timeouts: Timeouts::default(),
            reconnect: [Duration::from_secs(2), Duration::from_secs(8)],
            retry: [Duration::from_secs(5 * 60), Duration::from_secs(20 * 60)],
            extra_root: None,
        }
    }
}

/// A run of refusals means that all the others would be refused too, and that going on would
/// use up the list and harm the reputation of the account. A refused message counts double,
/// because an address can simply be out of date.
const MAX_REFUSALS_IN_A_ROW: u32 = 10;

/// So many "try again later" in a row are about the account, not about the recipients.
const MAX_DEFERRALS_IN_A_ROW: u32 = 10;

/// Servers hang up on clients that are silent for long, so longer pauses are spent offline.
const LONGEST_IDLE: Duration = Duration::from_secs(30);

pub struct Engine {
    db: Arc<Db>,
    secrets: Arc<Secrets>,
    options: Options,
    notify: Notify,
    running: Mutex<Option<(i64, CancellationToken)>>,
}

impl Engine {
    pub fn new(db: Arc<Db>, secrets: Arc<Secrets>, options: Options, notify: Notify) -> Arc<Self> {
        crate::init_tls();
        Arc::new(Self { db, secrets, options, notify, running: Mutex::default() })
    }

    /// Starts or resumes a campaign and returns at once.
    pub fn start(self: &Arc<Self>, id: i64) -> Result<tokio::task::JoinHandle<()>> {
        let cancel = self.claim(id)?;
        let engine = self.clone();
        let run = tokio::spawn(async move {
            let mut run = Run::new(&engine, id, cancel);
            let end = run.run().await;
            run.disconnect().await;
            end
        });
        let engine = self.clone();
        Ok(tokio::spawn(async move {
            // Even after a panic the campaign must not stay "sending" for ever.
            let end = run.await.unwrap_or_else(|e| Err(Error::new("internal", e)));
            engine.conclude(id, end);
        }))
    }

    /// Checks that sending can start and takes the only slot for it.
    fn claim(&self, id: i64) -> Result<CancellationToken> {
        let mut running = self.lock();
        if running.is_some() {
            return Err(Error::new("busy", ""));
        }
        if let Some(issue) = preflight::check(&self.db, &self.secrets, id)?.into_iter().find(|i| i.blocking) {
            return Err(Error::new(issue.code, issue.detail));
        }
        self.db.set_state(id, CampaignState::Sending, "", None)?;
        self.log(id, "info", "started", "");
        let cancel = CancellationToken::new();
        *running = Some((id, cancel.clone()));
        Ok(cancel)
    }

    fn conclude(&self, id: i64, end: Result<End>) {
        let (state, reason, resume_at, level, detail) = match end {
            Ok(End::Done) => (CampaignState::Done, "", None, "info", String::new()),
            Ok(End::Paused { reason, resume_at }) => (
                CampaignState::Paused,
                reason,
                resume_at,
                if reason == "user" { "info" } else { "warning" },
                String::new(),
            ),
            Err(e) => (CampaignState::Paused, "error", None, "error", e.to_string()),
        };
        let code = if state == CampaignState::Done { "done".into() } else { format!("paused_{reason}") };
        self.log(id, level, &code, &detail);
        if let Err(e) = self.db.settle(id) {
            eprintln!("could not settle campaign {id}: {e}");
        }
        if let Err(e) = self.db.set_state(id, state, reason, resume_at) {
            eprintln!("could not record the end of campaign {id}: {e}");
        }
        *self.lock() = None;
        (self.notify)(id);
    }

    /// Stops after the message that is being sent right now.
    pub fn pause(&self, id: i64) {
        if let Some((running, cancel)) = &*self.lock()
            && *running == id
        {
            cancel.cancel();
        }
    }

    pub fn pause_all(&self) {
        if let Some((_, cancel)) = &*self.lock() {
            cancel.cancel();
        }
    }

    pub fn is_running(&self) -> bool {
        self.lock().is_some()
    }

    /// Checks address, encryption and password of an account without sending anything.
    pub async fn check_account(&self, account_id: i64) -> Result<()> {
        let account = self.db.account(account_id, &self.secrets)?;
        self.open(&account).await?.close().await;
        Ok(())
    }

    /// Sends the campaign as `to` would get it, with the placeholders of the given recipient.
    pub async fn send_test(&self, id: i64, account_id: i64, to: &str, sample: Option<&Recipient>) -> Result<()> {
        let account = self.db.account(account_id, &self.secrets)?;
        if account.remaining() == 0 {
            return Err(Error::new("limit_reached", account.label));
        }
        let to = address::parse(to).ok_or(Error::new("invalid", "to"))?;
        let campaign = self.db.campaign(id)?;
        // Fill in as the sample, then address it to the tester.
        let mut content = self.db.content(id)?;
        if let Some(r) = sample {
            let person = To { email: &r.email, name: &r.name, fields: Some(&r.fields) };
            content.subject = message::fill(&content.subject, &person, false);
            content.text = message::fill(&content.text, &person, false);
            content.html = message::fill(&content.html, &person, true);
        }
        let email = to.to_string();
        let raw = message::build(&content, &account, &To { email: &email, ..To::default() }, campaign.unsubscribe)?;
        let mut session = self.open(&account).await?;
        let from = sender_address(&account)?;
        let delivery = session.send(&from, &to, &raw).await;
        session.close().await;
        match delivery {
            Delivery::Accepted => self.db.log_send(account_id),
            Delivery::Recipient { reply, .. } | Delivery::Content { reply, .. } | Delivery::Account { reply } => {
                Err(Error::new("refused", reply))
            }
            Delivery::Disconnected(e) | Delivery::Unconfirmed(e) => Err(Error::new("connect", e)),
        }
    }

    async fn open(&self, account: &Account) -> Result<Session> {
        let password = if account.username.is_empty() {
            None
        } else {
            let (secrets, key) = (self.secrets.clone(), account.secret_key.clone());
            // The keychain may block while it asks the person for permission.
            tokio::task::spawn_blocking(move || secrets.get(&key)).await.map_err(|e| Error::new("keychain", e))??
        };
        Session::open(account, password.as_deref(), &self.options.timeouts, self.options.extra_root.as_ref()).await
    }

    fn log(&self, id: i64, level: &str, code: &str, detail: &str) {
        if let Err(e) = self.db.log(id, level, code, detail) {
            eprintln!("could not write to the campaign log: {e}");
        }
        (self.notify)(id);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(i64, CancellationToken)>> {
        self.running.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

enum End {
    Done,
    Paused { reason: &'static str, resume_at: Option<i64> },
}

impl End {
    const USER: Self = Self::Paused { reason: "user", resume_at: None };
}

/// One run of a campaign, from start to pause or end.
struct Run<'a> {
    engine: &'a Engine,
    db: &'a Db,
    id: i64,
    cancel: CancellationToken,
    session: Option<(i64, Session)>,
    /// Accounts that failed. They are left alone until the next run.
    out: HashMap<i64, String>,
    /// Connection failures in a row, by account.
    failures: HashMap<i64, usize>,
    refusals_in_a_row: u32,
    deferrals_in_a_row: u32,
    /// The account the log mentioned last.
    announced: Option<i64>,
}

impl<'a> Run<'a> {
    fn new(engine: &'a Engine, id: i64, cancel: CancellationToken) -> Self {
        Self {
            engine,
            db: &engine.db,
            id,
            cancel,
            session: None,
            out: HashMap::new(),
            failures: HashMap::new(),
            refusals_in_a_row: 0,
            deferrals_in_a_row: 0,
            announced: None,
        }
    }

    async fn run(&mut self) -> Result<End> {
        let campaign = self.db.campaign(self.id)?;
        let content = self.db.content(self.id)?;
        let delay = Duration::from_millis(campaign.delay_ms.into());
        loop {
            if self.cancel.is_cancelled() {
                return Ok(End::USER);
            }
            let recipient = match self.db.next_pending(self.id)? {
                Next::Nobody => return Ok(End::Done),
                Next::Now(recipient) => recipient,
                Next::At(at) => {
                    // Do not hold a connection open while there is nothing to send.
                    self.disconnect().await;
                    let wait = u64::try_from(at - now_ms()).unwrap_or(0);
                    if !self.sleep(Duration::from_millis(wait)).await {
                        return Ok(End::USER);
                    }
                    continue;
                }
            };
            if self.db.is_suppressed(&recipient.email)? {
                self.db.finish(recipient.id, 0, &Outcome::Skipped)?;
                continue;
            }
            let account = match self.pick_account(&campaign.account_ids)? {
                Ok(account) => account,
                Err(end) => return Ok(end),
            };
            if !self.connect(&account).await? {
                continue;
            }
            let handed_over = self.deliver(&campaign, &content, &account, &recipient).await?;
            (self.engine.notify)(self.id);
            if self.refusals_in_a_row >= MAX_REFUSALS_IN_A_ROW {
                return Ok(End::Paused { reason: "rejected", resume_at: None });
            }
            if handed_over && matches!(self.db.next_pending(self.id)?, Next::Now(_)) {
                if delay > LONGEST_IDLE {
                    self.disconnect().await;
                }
                if !self.sleep(delay).await {
                    return Ok(End::USER);
                }
            }
        }
    }

    /// The first account that works and is below its limit.
    fn pick_account(&self, ids: &[i64]) -> Result<std::result::Result<Account, End>> {
        let accounts = self.db.accounts(&self.engine.secrets)?;
        let working: Vec<&Account> = ids
            .iter()
            .filter_map(|id| accounts.iter().find(|a| a.id == *id))
            .filter(|a| !self.out.contains_key(&a.id))
            .collect();
        if let Some(account) = working.iter().find(|a| a.remaining() > 0) {
            return Ok(Ok((*account).clone()));
        }
        if working.is_empty() {
            return Ok(Err(End::Paused { reason: "accounts", resume_at: None }));
        }
        let mut resume_at = None;
        for account in working {
            let at = self.db.next_quota_at(account.id)?;
            resume_at = resume_at.into_iter().chain(at).min();
        }
        Ok(Err(End::Paused { reason: "quota", resume_at }))
    }

    /// Makes sure there is a connection for the account. `false` means: look at the situation again.
    async fn connect(&mut self, account: &Account) -> Result<bool> {
        if self.session.as_ref().is_some_and(|(id, session)| *id == account.id && session.is_usable()) {
            return Ok(true);
        }
        self.disconnect().await;
        let cancel = self.cancel.clone();
        let opened = tokio::select! {
            opened = self.engine.open(account) => opened,
            () = cancel.cancelled() => return Ok(false),
        };
        match opened {
            Ok(session) => {
                if self.announced.replace(account.id) != Some(account.id) {
                    self.engine.log(self.id, "info", "account_in_use", &account.label);
                }
                self.session = Some((account.id, session));
                Ok(true)
            }
            Err(e) if e.code == "connect" => {
                self.connection_failed(account, &e.detail).await;
                Ok(false)
            }
            Err(e) => {
                self.give_up_on(account, e.code, &e.detail);
                Ok(false)
            }
        }
    }

    async fn connection_failed(&mut self, account: &Account, detail: &str) {
        self.session = None;
        let failures = self.failures.entry(account.id).or_default();
        *failures += 1;
        match self.engine.options.reconnect.get(*failures - 1).copied() {
            Some(wait) => {
                self.engine.log(self.id, "warning", "reconnecting", &format!("{}: {detail}", account.label));
                self.sleep(wait).await;
            }
            None => self.give_up_on(account, "connect", detail),
        }
    }

    fn give_up_on(&mut self, account: &Account, code: &str, detail: &str) {
        self.engine.log(self.id, "error", &format!("account_failed_{code}"), &format!("{}: {detail}", account.label));
        self.out.insert(account.id, detail.to_string());
    }

    /// Returns whether a message was handed to the server.
    async fn deliver(
        &mut self,
        campaign: &Campaign,
        content: &Content,
        account: &Account,
        recipient: &Recipient,
    ) -> Result<bool> {
        let to = To { email: &recipient.email, name: &recipient.name, fields: Some(&recipient.fields) };
        let prepared = address::parse(&recipient.email)
            .ok_or(Error::new("invalid", "email"))
            .and_then(|address| Ok((address, message::build(content, account, &to, campaign.unsubscribe)?)));
        let (address, raw) = match prepared {
            Ok(prepared) => prepared,
            Err(e) => {
                self.db.finish(recipient.id, account.id, &Outcome::Failed(e.to_string()))?;
                return Ok(false);
            }
        };
        let from = sender_address(account)?;
        let Some((_, session)) = self.session.as_mut() else { return Ok(false) };
        self.db.mark_sending(recipient.id, &account.label)?;
        let delivery = session.send(&from, &address, &raw).await;

        if !matches!(delivery, Delivery::Disconnected(_) | Delivery::Unconfirmed(_)) {
            self.failures.remove(&account.id);
        }
        match &delivery {
            Delivery::Content { permanent: true, .. } => self.refusals_in_a_row += 2,
            Delivery::Recipient { permanent: true, .. } => self.refusals_in_a_row += 1,
            Delivery::Content { .. } | Delivery::Recipient { .. } => self.deferrals_in_a_row += 1,
            Delivery::Accepted => (self.refusals_in_a_row, self.deferrals_in_a_row) = (0, 0),
            _ => {}
        }
        let first = Outcome::Requeue { at: 0, error: String::new(), attempted: false };
        // Behind the others, in case it is this very address that makes the server hang up.
        let last = |e: &String| Outcome::Requeue { at: now_ms(), error: e.clone(), attempted: false };
        let outcome = match &delivery {
            Delivery::Accepted => Outcome::Sent,
            Delivery::Unconfirmed(e) => Outcome::Unknown(e.clone()),
            Delivery::Account { .. } => first,
            Delivery::Disconnected(e) => last(e),
            Delivery::Recipient { permanent, reply } | Delivery::Content { permanent, reply } => {
                match self.engine.options.retry.get(recipient.attempts as usize) {
                    Some(wait) if !permanent => {
                        let at = now_ms() + i64::try_from(wait.as_millis()).unwrap_or(i64::MAX / 2);
                        Outcome::Requeue { at, error: reply.clone(), attempted: true }
                    }
                    _ => Outcome::Failed(reply.clone()),
                }
            }
        };
        self.db.finish(recipient.id, account.id, &outcome)?;
        match delivery {
            Delivery::Account { reply } => {
                self.give_up_on(account, "refused", &reply);
                self.disconnect().await;
            }
            Delivery::Disconnected(e) => self.connection_failed(account, &e).await,
            Delivery::Unconfirmed(e) => {
                self.engine.log(self.id, "warning", "unconfirmed", &format!("{}: {e}", recipient.email));
                self.connection_failed(account, &e).await;
            }
            Delivery::Recipient { reply, .. } | Delivery::Content { reply, .. }
                if self.deferrals_in_a_row >= MAX_DEFERRALS_IN_A_ROW =>
            {
                self.deferrals_in_a_row = 0;
                self.give_up_on(account, "refused", &reply);
                self.disconnect().await;
            }
            _ => {}
        }
        Ok(matches!(outcome, Outcome::Sent | Outcome::Unknown(_)))
    }

    async fn disconnect(&mut self) {
        if let Some((_, session)) = self.session.take() {
            session.close().await;
        }
    }

    /// `false` when interrupted by a pause.
    async fn sleep(&self, duration: Duration) -> bool {
        tokio::select! {
            () = tokio::time::sleep(duration) => true,
            () = self.cancel.cancelled() => false,
        }
    }
}

fn sender_address(account: &Account) -> Result<lettre::Address> {
    address::parse(&account.from_address).ok_or(Error::new("invalid", "fromAddress"))
}
