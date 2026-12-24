//! The sending engine against a real SMTP conversation. Tests named after an audit
//! finding (A-01 …) are regressions of version 2; see docs/AUDIT_REPORT.md.

mod support;

use lettre::transport::smtp::client::Certificate;
use mes_core::model::*;
use std::time::Duration;
use support::*;

fn rule(prefix: &str, reply: &str, times: usize) -> Vec<(String, String, usize)> {
    vec![(prefix.into(), reply.into(), times)]
}

#[tokio::test]
async fn a01_one_bad_address_neither_stops_nor_repeats_the_others() {
    let server =
        Server::start(Behaviour { rcpt: rule("bad@", "550 5.1.1 no such user", 9), ..Default::default() }).await;
    let w = World::new(
        &[account("s1", server.port), account("s2", server.port)],
        &["a@x.com", "b@x.com", "bad@x.com", "d@x.com"],
    );
    let end = w.run().await;
    assert_eq!(server.received(), ["a@x.com", "b@x.com", "d@x.com"]);
    assert_eq!((end.state, end.counts.sent, end.counts.failed), (CampaignState::Done, 3, 1));
    let bad = &w.db.recipients(w.campaign, Some(Status::Failed), "", 0, 10).unwrap().rows[0];
    assert_eq!(bad.error, "550 5.1.1 no such user");
    assert_eq!(*server.connections.lock().unwrap(), 1, "one connection is enough");
}

#[tokio::test]
async fn a03_each_message_goes_to_one_person_and_is_its_own() {
    let server = Server::start(Behaviour::default()).await;
    let w = World::new(&[account("s1", server.port)], &["a@x.com", "b@x.com"]);
    let eml = b"Subject: hi\r\nMessage-ID: <fixed@x>\r\nTo: old@x.com\r\nCc: boss@x.com\r\nBcc: spy@x.com\r\n\r\nbody";
    w.db.set_content(w.campaign, &mes_core::message::parse_eml(eml).unwrap()).unwrap();
    w.run().await;
    let mails = server.mails.lock().unwrap().clone();
    assert_eq!(mails.iter().map(|m| m.to.len()).collect::<Vec<_>>(), [1, 1]);
    for word in ["boss@", "spy@", "old@", "fixed@x"] {
        assert!(mails.iter().all(|m| !m.data.contains(word)), "{word} leaked");
    }
    let id = |m: &Mail| m.data.lines().find(|l| l.starts_with("Message-ID:")).unwrap().to_string();
    assert_ne!(id(&mails[0]), id(&mails[1]));
}

#[tokio::test]
async fn a09_limits_switch_accounts_and_survive_editing() {
    let server = Server::start(Behaviour::default()).await;
    let limited = |name| AccountInput { daily_limit: 2, ..account(name, server.port) };
    let w = World::new(&[limited("s1"), limited("s2")], &["1@x.com", "2@x.com", "3@x.com", "4@x.com", "5@x.com"]);
    let end = w.run().await;
    let logins: Vec<_> = server.mails.lock().unwrap().iter().map(|m| m.login.clone()).collect();
    assert_eq!(logins, ["s1", "s1", "s2", "s2"]);
    assert_eq!((end.state, end.pause_reason.as_str(), end.counts.pending), (CampaignState::Paused, "quota", 1));
    let wait = end.resume_at.unwrap() - mes_core::now_ms();
    assert!((23 * 3_600_000..=24 * 3_600_000).contains(&wait));
    // Editing an account does not reset what it has sent.
    let id = w.db.accounts(&w.secrets).unwrap()[0].id;
    w.db.save_account(&AccountInput { id: Some(id), password: None, ..limited("s1") }, &w.secrets).unwrap();
    assert_eq!(w.db.accounts(&w.secrets).unwrap()[0].sent_24h, 2);
}

#[tokio::test]
async fn wrong_password_moves_on_to_the_next_account() {
    let server = Server::start(Behaviour { password: "right".into(), ..Default::default() }).await;
    let good = AccountInput { password: Some("right".into()), ..account("good", server.port) };
    let w = World::new(&[account("s1", server.port), good], &["a@x.com"]);
    assert_eq!(w.run().await.counts.sent, 1);
    assert_eq!(server.mails.lock().unwrap()[0].login, "good");
    assert!(w.logged("account_failed_login"));
}

#[tokio::test]
async fn nobody_is_lost_when_every_account_fails() {
    let server = Server::start(Behaviour { password: "right".into(), ..Default::default() }).await;
    let w = World::new(&[account("s1", server.port)], &["a@x.com", "b@x.com"]);
    let end = w.run().await;
    assert_eq!((end.pause_reason.as_str(), end.counts.pending), ("accounts", 2));
    // Correct the password and carry on.
    let id = w.db.accounts(&w.secrets).unwrap()[0].id;
    w.db.save_account(
        &AccountInput { id: Some(id), password: Some("right".into()), ..account("s1", server.port) },
        &w.secrets,
    )
    .unwrap();
    assert_eq!(w.run().await.state, CampaignState::Done);
}

#[tokio::test]
async fn provider_limit_moves_the_same_recipient_to_the_next_account() {
    let reply = "550 5.4.5 Daily user sending limit exceeded";
    for at_rcpt in [true, false] {
        let mut b = Behaviour::default();
        *(if at_rcpt { &mut b.rcpt } else { &mut b.data }) = rule("b@", reply, 1);
        let server = Server::start(b).await;
        let w =
            World::new(&[account("s1", server.port), account("s2", server.port)], &["a@x.com", "b@x.com", "c@x.com"]);
        assert_eq!(w.run().await.counts.sent, 3);
        let mails: Vec<_> = server.mails.lock().unwrap().iter().map(|m| (m.login.clone(), m.to[0].clone())).collect();
        assert_eq!(
            mails,
            [("s1", "a@x.com"), ("s2", "b@x.com"), ("s2", "c@x.com")].map(|(a, b)| (a.to_string(), b.to_string()))
        );
    }
}

#[tokio::test]
async fn a_full_mailbox_is_not_mistaken_for_the_senders_limit() {
    let server =
        Server::start(Behaviour { rcpt: rule("full@", "552 5.2.2 mailbox full, over quota", 9), ..Default::default() })
            .await;
    let w = World::new(&[account("s1", server.port)], &["full@x.com", "b@x.com"]);
    let end = w.run().await;
    assert_eq!((end.counts.sent, end.counts.failed), (1, 1));
}

#[tokio::test]
async fn temporary_refusals_are_retried_and_then_given_up() {
    let mut rules = rule("slow@", "451 4.7.1 greylisted", 2);
    rules.extend(rule("never@", "450 4.2.0 try later", 99));
    let server = Server::start(Behaviour { rcpt: rules, ..Default::default() }).await;
    let w = World::new(&[account("s1", server.port)], &["slow@x.com", "never@x.com", "b@x.com"]);
    w.run().await;
    assert_eq!(server.received(), ["b@x.com", "slow@x.com"], "others are not kept waiting");
    let rows = w.db.all_recipients(w.campaign).unwrap();
    assert_eq!((rows[0].status, rows[0].attempts), (Status::Sent, 3));
    assert_eq!((rows[1].status, rows[1].attempts), (Status::Failed, 3));
}

#[tokio::test]
async fn a_connection_lost_before_the_message_is_resumed() {
    let server = Server::start(Behaviour { drop_at_rcpt: Some(("b@x.com".into(), 2)), ..Default::default() }).await;
    let w = World::new(&[account("s1", server.port)], &["a@x.com", "b@x.com", "c@x.com"]);
    assert_eq!(w.run().await.counts.sent, 3);
    assert_eq!(server.received(), ["a@x.com", "c@x.com", "b@x.com"], "each once, the interrupted one last");
}

#[tokio::test]
async fn a_message_that_may_have_arrived_is_never_repeated_unasked() {
    let server = Server::start(Behaviour { drop_after_data: Some("b@x.com".into()), ..Default::default() }).await;
    let w = World::new(&[account("s1", server.port), account("s2", server.port)], &["a@x.com", "b@x.com", "c@x.com"]);
    let end = w.run().await;
    assert_eq!((end.counts.sent, end.counts.unknown), (2, 1));
    assert_eq!(server.received(), ["a@x.com", "b@x.com", "c@x.com"]);
    server.change(|b| b.drop_after_data = None);
    assert_eq!(w.db.requeue(w.campaign, Status::Unknown).unwrap(), 1);
    assert_eq!(w.run().await.counts.sent, 3);
}

#[tokio::test]
async fn stops_when_the_message_is_treated_as_spam() {
    let server =
        Server::start(Behaviour { data: rule("", "554 5.7.1 looks like spam", 99), ..Default::default() }).await;
    let people: Vec<String> = (0..20).map(|i| format!("p{i}@x.com")).collect();
    let w = World::new(&[account("s1", server.port)], &people.iter().map(String::as_str).collect::<Vec<_>>());
    let end = w.run().await;
    assert_eq!((end.pause_reason.as_str(), end.counts.failed, end.counts.pending), ("rejected", 5, 15));
}

#[tokio::test]
async fn pause_and_resume() {
    let server = Server::start(Behaviour { delay: Duration::from_millis(50), ..Default::default() }).await;
    let w = World::new(&[account("s1", server.port)], &["a@x.com", "b@x.com", "c@x.com", "d@x.com"]);
    let run = w.engine.start(w.campaign).unwrap();
    assert_eq!(w.engine.start(w.campaign).unwrap_err().code, "busy");
    assert_eq!(w.db.remove_recipients(w.campaign, None).unwrap_err().code, "busy", "not editable while sending");
    tokio::time::sleep(Duration::from_millis(80)).await;
    w.engine.pause(w.campaign);
    run.await.unwrap();
    let paused = w.summary();
    assert_eq!((paused.state, paused.pause_reason.as_str(), paused.counts.sending), (CampaignState::Paused, "user", 0));
    assert!(paused.counts.pending > 0);
    assert_eq!(w.run().await.state, CampaignState::Done);
    assert_eq!(server.received(), ["a@x.com", "b@x.com", "c@x.com", "d@x.com"]);
}

#[tokio::test]
async fn pausing_does_not_wait_for_a_retry_or_a_delay() {
    let server = Server::start(Behaviour { rcpt: rule("slow@", "451 later", 9), ..Default::default() }).await;
    let options = mes_core::engine::Options { retry: [Duration::from_secs(600); 2], ..options() };
    let w = World::with(options, &[account("s1", server.port)], &["slow@x.com"]);
    let run = w.engine.start(w.campaign).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    w.engine.pause(w.campaign);
    tokio::time::timeout(Duration::from_secs(1), run).await.expect("stops at once").unwrap();
}

#[tokio::test]
async fn do_not_contact_list_is_respected_even_while_running() {
    let server = Server::start(Behaviour::default()).await;
    let w = World::new(&[account("s1", server.port)], &["a@x.com", "Gone@x.com"]);
    w.db.suppress(&["GONE@x.com".into()]).unwrap();
    let end = w.run().await;
    assert_eq!((end.counts.sent, end.counts.skipped), (1, 1));
    assert_eq!(server.received(), ["a@x.com"]);
}

#[tokio::test]
async fn a06_certificates_are_checked() {
    let server = Server::start(Behaviour { starttls: true, ..Default::default() }).await;
    let secure = AccountInput { security: Security::StartTls, ..account("s1", server.port) };
    let w = World::new(std::slice::from_ref(&secure), &["a@x.com"]);
    let id = w.db.accounts(&w.secrets).unwrap()[0].id;
    let refused = w.engine.check_account(id).await.unwrap_err();
    assert_eq!(refused.code, "tls");
    assert!(refused.detail.to_lowercase().contains("cert"), "{refused}");
    assert_eq!(w.run().await.counts.pending, 1, "nothing is sent to an impostor");

    let trusted = mes_core::engine::Options {
        extra_root: Some(Certificate::from_der(server.root.clone()).unwrap()),
        ..options()
    };
    let w = World::with(trusted, &[secure], &["a@x.com"]);
    assert_eq!(w.run().await.counts.sent, 1);
}

#[tokio::test]
async fn a06_no_password_without_encryption() {
    let server = Server::start(Behaviour::default()).await; // does not offer STARTTLS
    let w = World::new(&[AccountInput { security: Security::StartTls, ..account("s1", server.port) }], &["a@x.com"]);
    let id = w.db.accounts(&w.secrets).unwrap()[0].id;
    assert_eq!(w.engine.check_account(id).await.unwrap_err().code, "tls");
    // The wrong kind of encryption is recognised as that, not as a network problem to retry.
    let w = World::new(&[AccountInput { security: Security::Tls, ..account("s1", server.port) }], &["a@x.com"]);
    let id = w.db.accounts(&w.secrets).unwrap()[0].id;
    assert_eq!(w.engine.check_account(id).await.unwrap_err().code, "tls");
    let plain = AccountInput { host: "smtp.example.com".into(), ..account("s2", 25) };
    assert_eq!(w.db.save_account(&plain, &w.secrets).unwrap_err().detail, "security");
}

#[tokio::test]
async fn test_message_is_filled_in_but_goes_to_the_tester() {
    let server = Server::start(Behaviour::default()).await;
    let w = World::new(&[account("s1", server.port)], &["ann@x.com"]);
    let sample = w.db.all_recipients(w.campaign).unwrap().remove(0);
    let id = w.db.accounts(&w.secrets).unwrap()[0].id;
    w.engine.send_test(w.campaign, id, "me@x.com", Some(&sample)).await.unwrap();
    let mail = server.mails.lock().unwrap()[0].clone();
    assert_eq!(mail.to, ["me@x.com"]);
    let content = mes_core::message::parse_eml(mail.data.as_bytes()).unwrap();
    assert!(content.text.contains("你好 ann@x.com") && content.subject == "Hi there", "{content:?}");
    assert_eq!(w.summary().counts.pending, 1, "the campaign itself is untouched");
    assert_eq!(w.db.accounts(&w.secrets).unwrap()[0].sent_24h, 1);
}

#[tokio::test]
async fn a_server_that_closes_after_some_messages_is_reconnected() {
    // 421 at any point means "come back later on a new connection", not that the address or account is bad.
    let server = Server::start(Behaviour { data: rule("c@", "421 closing", 1), ..Default::default() }).await;
    let w = World::new(&[account("s1", server.port)], &["a@x.com", "b@x.com", "c@x.com", "d@x.com"]);
    assert_eq!(w.run().await.counts.sent, 4);
    assert_eq!(server.received(), ["a@x.com", "b@x.com", "d@x.com", "c@x.com"], "each once, the interrupted one last");
}

#[tokio::test]
async fn an_unreachable_server_is_tried_three_times() {
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().port();
    let w = World::new(&[account("s1", port)], &["a@x.com"]);
    let end = w.run().await;
    assert_eq!((end.pause_reason.as_str(), end.counts.pending), ("accounts", 1));
    let log = w.db.log_entries(w.campaign).unwrap();
    assert_eq!(log.iter().filter(|e| e.code == "reconnecting").count(), 2);
    assert!(w.logged("account_failed_connect"));
}

#[tokio::test]
async fn a_server_that_refuses_everyone_does_not_use_up_the_list() {
    let people: Vec<String> = (0..30).map(|i| format!("p{i}@x.com")).collect();
    let people: Vec<&str> = people.iter().map(String::as_str).collect();
    let server =
        Server::start(Behaviour { rcpt: rule("", "550 5.7.1 relaying denied", 99), ..Default::default() }).await;
    let end = World::new(&[account("s1", server.port)], &people).run().await;
    assert_eq!((end.pause_reason.as_str(), end.counts.failed, end.counts.pending), ("rejected", 10, 20));

    let server = Server::start(Behaviour { rcpt: rule("", "450 4.2.1 slow down", 99), ..Default::default() }).await;
    let options = mes_core::engine::Options { retry: [Duration::from_secs(600); 2], ..options() };
    let w = World::with(options, &[account("s1", server.port)], &people);
    let end = w.run().await;
    assert_eq!((end.pause_reason.as_str(), end.counts.failed, end.counts.pending), ("accounts", 0, 30));
    assert!(w.db.all_recipients(w.campaign).unwrap().iter().filter(|r| r.attempts > 0).count() == 10);
}

/// Late answers must not be taken for the answers to the next message.
#[tokio::test]
async fn a_late_answer_is_not_mistaken_for_the_next_one() {
    let server = Server::start(Behaviour {
        rcpt: rule("bad@", "550 no such user", 9),
        data: rule("strict@", "554 looks like spam", 9),
        rset_delay: Duration::from_millis(300),
        ..Default::default()
    })
    .await;
    let mut options = options();
    options.timeouts.command = Duration::from_millis(200);
    let w = World::with(options, &[account("s1", server.port)], &["bad@x.com", "strict@x.com", "c@x.com"]);
    w.run().await;
    let expected = [("bad@x.com", Status::Failed), ("strict@x.com", Status::Failed), ("c@x.com", Status::Sent)];
    assert_eq!(w.statuses(), expected.map(|(email, status)| (email.to_string(), status)));
    assert_eq!(server.received(), ["c@x.com"]);
}

/// Some servers hang up over one address. The others must still get their message.
#[tokio::test]
async fn an_address_that_breaks_the_connection_does_not_block_the_others() {
    let behaviour = Behaviour { drop_at_rcpt: Some(("a@x.com".into(), 99)), ..Default::default() };
    let server = Server::start(behaviour).await;
    let w = World::new(&[account("s1", server.port)], &["a@x.com", "b@x.com", "c@x.com"]);
    let end = w.run().await;
    assert_eq!(server.received(), ["b@x.com", "c@x.com"]);
    assert_eq!((end.state, end.counts.pending), (CampaignState::Paused, 1));
}
