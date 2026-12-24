//! A small mail server that speaks real SMTP over TCP and misbehaves on demand.
#![allow(dead_code)] // not every test file uses everything

use mes_core::{Db, Engine, engine::Options, model::*, secrets::Secrets, smtp::Timeouts};
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpListener,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, pki_types::PrivateKeyDer},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    pub login: String,
    pub to: Vec<String>,
    pub data: String,
}

#[derive(Debug, Clone, Default)]
pub struct Behaviour {
    /// Password every login must use. Empty accepts any.
    pub password: String,
    /// (address starts with, reply, how many times)
    pub rcpt: Vec<(String, String, usize)>,
    /// (address starts with, reply, how many times) after the message was transferred
    pub data: Vec<(String, String, usize)>,
    /// Hang up on receiving RCPT for this address, this many times.
    pub drop_at_rcpt: Option<(String, usize)>,
    /// Take the whole message for this address, then hang up without confirming.
    pub drop_after_data: Option<String>,
    pub starttls: bool,
    pub delay: Duration,
    /// How long the answer to RSET takes.
    pub rset_delay: Duration,
}

#[derive(Clone)]
pub struct Server {
    pub port: u16,
    pub root: Vec<u8>,
    pub mails: Arc<Mutex<Vec<Mail>>>,
    pub connections: Arc<Mutex<usize>>,
    behaviour: Arc<Mutex<Behaviour>>,
    tls: TlsAcceptor,
}

impl Server {
    pub async fn start(behaviour: Behaviour) -> Self {
        mes_core::init_tls();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cert = rcgen::generate_simple_self_signed(["localhost".to_string()]).unwrap();
        let key = PrivateKeyDer::Pkcs8(cert.signing_key.serialize_der().into());
        #[allow(deprecated)] // see mes_core::init_tls
        let config =
            ServerConfig::builder().with_no_client_auth().with_single_cert(vec![cert.cert.der().clone()], key).unwrap();
        let server = Self {
            port: listener.local_addr().unwrap().port(),
            root: cert.cert.der().to_vec(),
            mails: Arc::default(),
            connections: Arc::default(),
            behaviour: Arc::new(Mutex::new(behaviour)),
            tls: TlsAcceptor::from(Arc::new(config)),
        };
        let accepting = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let server = accepting.clone();
                tokio::spawn(async move {
                    *server.connections.lock().unwrap() += 1;
                    let mut stream = BufReader::new(stream);
                    stream.write_all(b"220 test\r\n").await.ok();
                    if server.talk(&mut stream, false).await == Some(Next::StartTls)
                        && let Ok(tls) = server.tls.accept(stream.into_inner()).await
                    {
                        server.talk(&mut BufReader::new(tls), true).await;
                    }
                });
            }
        });
        server
    }

    pub fn change(&self, f: impl FnOnce(&mut Behaviour)) {
        f(&mut self.behaviour.lock().unwrap());
    }

    /// Everyone who was sent a message, in order.
    pub fn received(&self) -> Vec<String> {
        self.mails.lock().unwrap().iter().flat_map(|m| m.to.clone()).collect()
    }

    fn reply(
        &self,
        pick: impl FnOnce(&mut Behaviour) -> &mut Vec<(String, String, usize)>,
        to: &str,
    ) -> Option<String> {
        let mut behaviour = self.behaviour.lock().unwrap();
        let rule = pick(&mut behaviour).iter_mut().find(|(prefix, _, n)| to.starts_with(prefix.as_str()) && *n > 0)?;
        rule.2 -= 1;
        Some(rule.1.clone())
    }

    async fn talk<S: AsyncRead + AsyncWrite + Unpin>(
        &self,
        stream: &mut BufReader<S>,
        encrypted: bool,
    ) -> Option<Next> {
        let (mut login, mut to) = (String::new(), vec![]);
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.ok()? == 0 {
                return None;
            }
            let line = line.trim_end();
            let upper = line.to_uppercase();
            let b = self.behaviour.lock().unwrap().clone();
            let reply = if upper.starts_with("EHLO") {
                if b.starttls && !encrypted {
                    "250-test\r\n250 STARTTLS".into()
                } else {
                    "250-test\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN".into()
                }
            } else if upper == "STARTTLS" {
                stream.write_all(b"220 go\r\n").await.ok()?;
                return Some(Next::StartTls);
            } else if let Some(token) = line.strip_prefix("AUTH PLAIN ") {
                let decoded = base64(token);
                let mut parts = decoded.split('\0').skip(1);
                login = parts.next()?.to_string();
                if b.password.is_empty() || parts.next() == Some(&b.password) {
                    "235 ok".to_string()
                } else {
                    "535 5.7.8 bad credentials".to_string()
                }
            } else if upper.starts_with("MAIL FROM") || upper == "RSET" {
                to.clear();
                if upper == "RSET" {
                    tokio::time::sleep(b.rset_delay).await;
                }
                "250 ok".into()
            } else if upper.starts_with("RCPT TO:") {
                let address = line[8..].trim_matches(['<', '>']).to_string();
                let drop = {
                    let mut b = self.behaviour.lock().unwrap();
                    b.drop_at_rcpt.as_mut().is_some_and(|(a, n)| {
                        *a == address && *n > 0 && {
                            *n -= 1;
                            true
                        }
                    })
                };
                if drop {
                    return None;
                }
                match self.reply(|b| &mut b.rcpt, &address) {
                    Some(reply) => reply,
                    None => {
                        to.push(address);
                        "250 ok".into()
                    }
                }
            } else if upper == "DATA" {
                stream.write_all(b"354 go\r\n").await.ok()?;
                let mut data = String::new();
                while !data.ends_with("\r\n.\r\n") {
                    if stream.read_line(&mut data).await.ok()? == 0 {
                        return None;
                    }
                }
                tokio::time::sleep(b.delay).await;
                let first = to.first().cloned().unwrap_or_default();
                match self.reply(|b| &mut b.data, &first) {
                    Some(reply) => reply,
                    None => {
                        self.mails.lock().unwrap().push(Mail { login: login.clone(), to: to.clone(), data });
                        if b.drop_after_data.as_deref() == Some(&first) {
                            return None;
                        }
                        "250 ok".into()
                    }
                }
            } else if upper == "QUIT" {
                stream.write_all(b"221 bye\r\n").await.ok();
                return None;
            } else {
                "250 ok".into()
            };
            stream.write_all(format!("{reply}\r\n").as_bytes()).await.ok()?;
        }
    }
}

#[derive(PartialEq, Eq)]
enum Next {
    StartTls,
}

fn base64(text: &str) -> String {
    let (mut bits, mut n, mut out) = (0u32, 0, vec![]);
    for c in text.bytes().filter(|c| *c != b'=') {
        let value =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|b| *b == c).unwrap();
        bits = (bits << 6) | value as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    String::from_utf8(out).unwrap()
}

pub struct World {
    pub db: Arc<Db>,
    pub secrets: Arc<Secrets>,
    pub engine: Arc<Engine>,
    pub campaign: i64,
}

pub fn options() -> Options {
    Options {
        timeouts: Timeouts {
            connect: Duration::from_secs(5),
            command: Duration::from_secs(5),
            confirm: Duration::from_secs(5),
        },
        reconnect: [Duration::from_millis(5); 2],
        retry: [Duration::from_millis(20); 2],
        extra_root: None,
    }
}

pub fn account(name: &str, port: u16) -> AccountInput {
    AccountInput {
        id: None,
        label: name.into(),
        host: "localhost".into(),
        port,
        security: Security::None,
        username: name.into(),
        from_name: "Sender 发件人".into(),
        from_address: format!("{name}@from.com"),
        reply_to: String::new(),
        daily_limit: 500,
        password: Some("pw".into()),
    }
}

impl World {
    pub fn new(accounts: &[AccountInput], recipients: &[&str]) -> Self {
        Self::with(options(), accounts, recipients)
    }

    pub fn with(options: Options, accounts: &[AccountInput], recipients: &[&str]) -> Self {
        let db = Arc::new(Db::in_memory().unwrap());
        let secrets = Arc::new(Secrets::memory());
        for a in accounts {
            db.save_account(a, &secrets).unwrap();
        }
        let campaign = db.create_campaign("test").unwrap();
        let recipients: Vec<_> =
            recipients.iter().map(|e| NewRecipient { email: (*e).into(), ..Default::default() }).collect();
        db.add_recipients(campaign, &recipients).unwrap();
        let account_ids = db.campaign(campaign).unwrap().account_ids;
        let edit = CampaignEdit {
            name: "test".into(),
            subject: "Hi {{name|there}}".into(),
            text: "你好 {{email}}\n.dot".into(),
            html: String::new(),
            delay_ms: 0,
            unsubscribe: true,
            account_ids,
        };
        db.save_campaign(campaign, &edit).unwrap();
        let engine = Engine::new(db.clone(), secrets.clone(), options, Arc::new(|_| {}));
        Self { db, secrets, engine, campaign }
    }

    pub async fn run(&self) -> CampaignSummary {
        self.engine.start(self.campaign).unwrap().await.unwrap();
        self.summary()
    }

    pub fn summary(&self) -> CampaignSummary {
        self.db.campaign(self.campaign).unwrap().summary
    }

    pub fn statuses(&self) -> Vec<(String, Status)> {
        self.db.all_recipients(self.campaign).unwrap().into_iter().map(|r| (r.email, r.status)).collect()
    }

    pub fn logged(&self, code: &str) -> bool {
        self.db.log_entries(self.campaign).unwrap().iter().any(|e| e.code == code)
    }
}
