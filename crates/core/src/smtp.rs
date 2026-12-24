//! One authenticated connection to a mail server, and what its answers mean.
//!
//! lettre can send a message in one call, but then a rejected address, a used-up quota
//! and a broken connection look alike. They need different reactions, so the steps of
//! the protocol are taken one by one here.

use crate::{
    Error, Result,
    model::{Account, Security},
};
use lettre::{
    Address,
    transport::smtp::{
        Error as SmtpError,
        authentication::{Credentials, Mechanism},
        client::{AsyncSmtpConnection, Certificate, TlsParameters},
        commands::{Data, Mail, Rcpt, Rset},
        extension::ClientId,
    },
};
use std::{future::Future, time::Duration};
use tokio::time::timeout;

#[derive(Debug, Clone)]
pub struct Timeouts {
    pub connect: Duration,
    pub command: Duration,
    /// For the final confirmation. Generous, because giving up here leaves the outcome unknown.
    pub confirm: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self { connect: Duration::from_secs(20), command: Duration::from_secs(60), confirm: Duration::from_secs(300) }
    }
}

/// What happened to one message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    Accepted,
    /// This address was refused. The connection is fine.
    Recipient {
        permanent: bool,
        reply: String,
    },
    /// The message itself was refused, usually as spam.
    Content {
        permanent: bool,
        reply: String,
    },
    /// This account cannot send now, whoever the message is for.
    Account {
        reply: String,
    },
    /// The connection broke before the message was handed over. Nothing was sent.
    Disconnected(String),
    /// The connection broke while the server was taking the message. It may have been sent.
    Unconfirmed(String),
}

pub struct Session {
    conn: AsyncSmtpConnection,
    timeouts: Timeouts,
}

impl Session {
    /// Error codes: `connect` can be worth another try, `tls` and `login` are not.
    pub async fn open(
        account: &Account,
        password: Option<&str>,
        timeouts: &Timeouts,
        extra_root: Option<&Certificate>,
    ) -> Result<Self> {
        let hello = hello(account);
        let tls = || {
            let mut builder = TlsParameters::builder(account.host.clone());
            if let Some(root) = extra_root {
                builder = builder.add_root_certificate(root.clone());
            }
            builder.build_rustls().map_err(|e| Error::new("tls", describe(&e)))
        };
        let implicit = if account.security == Security::Tls { Some(tls()?) } else { None };
        let connect = AsyncSmtpConnection::connect_tokio1(
            (account.host.as_str(), account.port),
            Some(timeouts.connect),
            &hello,
            implicit,
            None,
        );
        let mut conn = step(timeouts.connect * 2, connect).await.map_err(|f| f.into_error("connect"))?;

        if account.security == Security::StartTls {
            if !conn.can_starttls() {
                conn.abort().await;
                return Err(Error::new("tls", "STARTTLS is not offered by the server"));
            }
            step(timeouts.connect, conn.starttls(tls()?, &hello)).await.map_err(|f| f.into_error("connect"))?;
        }
        if !account.username.is_empty() {
            let password = password.ok_or(Error::new("missing_password", &account.label))?;
            let credentials = Credentials::new(account.username.clone(), password.to_string());
            let auth = conn.auth(&[Mechanism::Plain, Mechanism::Login], &credentials);
            step(timeouts.command, auth).await.map_err(|f| match f {
                // 4xx is the server being busy; 5xx is a wrong password.
                Failure::Reply { code, text } if code < 500 => Error::new("connect", text),
                Failure::Reply { text, .. } | Failure::Refused(text) => Error::new("login", text),
                f @ Failure::Broken(_) => f.into_error("connect"),
            })?;
        }
        Ok(Self { conn, timeouts: timeouts.clone() })
    }

    pub async fn send(&mut self, from: &Address, to: &Address, message: &[u8]) -> Delivery {
        let command = self.timeouts.command;
        if let Err(failure) = step(command, self.conn.command(Mail::new(Some(from.clone()), vec![]))).await {
            return self.refused(failure, |_, reply| Delivery::Account { reply }).await;
        }
        if let Err(failure) = step(command, self.conn.command(Rcpt::new(to.clone(), vec![]))).await {
            return self.refused(failure, |permanent, reply| Delivery::Recipient { permanent, reply }).await;
        }
        if let Err(failure) = step(command, self.conn.command(Data)).await {
            return self.refused(failure, |permanent, reply| Delivery::Content { permanent, reply }).await;
        }
        match step(self.timeouts.confirm, self.conn.message(message)).await {
            Ok(_) => Delivery::Accepted,
            Err(Failure::Broken(e)) => Delivery::Unconfirmed(e),
            Err(failure) => self.refused(failure, |permanent, reply| Delivery::Content { permanent, reply }).await,
        }
    }

    async fn refused(&mut self, failure: Failure, otherwise: impl FnOnce(bool, String) -> Delivery) -> Delivery {
        let delivery = match failure {
            Failure::Broken(e) => return Delivery::Disconnected(e),
            Failure::Reply { code, text } if is_about_account(code, &text) => Delivery::Account { reply: text },
            // "Closing the connection": some servers do that after every so many messages.
            Failure::Reply { code: 421, text } => return Delivery::Disconnected(text),
            Failure::Reply { code, text } => otherwise(code >= 500, text),
            Failure::Refused(text) => otherwise(true, text),
        };
        self.reset(delivery).await
    }

    /// Clears the half-finished message, so that the connection can be used for the next one.
    async fn reset(&mut self, delivery: Delivery) -> Delivery {
        if step(self.timeouts.command, self.conn.command(Rset)).await.is_err() {
            // An answer that comes late would be taken for the answer to the next command,
            // and a refused message for a delivered one. `abort` makes the connection unusable.
            let _ = timeout(Duration::from_secs(1), self.conn.abort()).await;
        }
        delivery
    }

    /// Whether the connection can take another message.
    pub fn is_usable(&self) -> bool {
        !self.conn.has_broken()
    }

    pub async fn close(mut self) {
        let _ = timeout(Duration::from_secs(5), self.conn.quit()).await;
    }
}

enum Failure {
    /// The server said no.
    Reply {
        code: u16,
        text: String,
    },
    /// This side gave up without the server being at fault, for example for lack of a common login method.
    Refused(String),
    Broken(String),
}

impl Failure {
    fn into_error(self, code: &'static str) -> Error {
        match self {
            Self::Reply { text, .. } | Self::Broken(text) => Error::new(code, text),
            Self::Refused(text) => Error::new("tls", text),
        }
    }
}

async fn step<T>(
    limit: Duration,
    action: impl Future<Output = std::result::Result<T, SmtpError>>,
) -> std::result::Result<T, Failure> {
    match timeout(limit, action).await {
        Err(_) => Err(Failure::Broken(format!("no answer within {} s", limit.as_secs()))),
        Ok(Ok(value)) => Ok(value),
        Ok(Err(e)) => Err(match e.status() {
            Some(code) => Failure::Reply { code: u16::from(code), text: describe(&e) },
            None if e.is_client() || is_tls(&e) => Failure::Refused(describe(&e)),
            None => Failure::Broken(describe(&e)),
        }),
    }
}

/// The server's reply, or else the innermost cause: the layers around it only say "connection error".
fn describe(e: &SmtpError) -> String {
    if let Some(code) = e.status() {
        let text = e.to_string(); // "permanent error (550): …"
        return format!("{code} {}", text.split_once("): ").map_or(text.as_str(), |(_, reply)| reply));
    }
    causes(e).last().map_or_else(|| e.to_string(), ToString::to_string)
}

fn causes(e: &SmtpError) -> impl Iterator<Item = &(dyn std::error::Error + 'static)> {
    std::iter::successors(Some(e as &(dyn std::error::Error + 'static)), |e| {
        // `source` of an I/O error skips the error it wraps and goes to the cause of that one.
        match e.downcast_ref::<std::io::Error>().and_then(std::io::Error::get_ref) {
            Some(inner) => Some(inner as &(dyn std::error::Error + 'static)),
            None => e.source(),
        }
    })
}

/// lettre reports a failed handshake as a connection error, but trying again would not help.
fn is_tls(e: &SmtpError) -> bool {
    e.is_tls() || causes(e).any(|cause| cause.is::<rustls::Error>())
}

fn is_about_account(code: u16, text: &str) -> bool {
    let text = text.to_lowercase();
    matches!(code, 454 | 530 | 535 | 538)
        // Gmail: 550 5.4.5 Daily user sending limit exceeded
        || ["5.4.5", "sending limit", "sending quota", "sending rate", "too many messages", "rate limit",
            "发信频率", "发送频率", "发送限额", "超过限制"].iter().any(|sign| text.contains(sign))
}

fn hello(account: &Account) -> ClientId {
    // The name of the person's computer is nobody's business, and is rarely a valid host name anyway.
    let domain = account.from_address.rsplit('@').next().unwrap_or("localhost");
    ClientId::Domain(domain.to_string())
}
