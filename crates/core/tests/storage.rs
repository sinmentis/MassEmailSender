mod support;

use mes_core::{Db, model::*, preflight, secrets::Secrets};
use support::account;

fn people(emails: &[&str]) -> Vec<NewRecipient> {
    emails.iter().map(|e| NewRecipient { email: (*e).into(), ..Default::default() }).collect()
}

#[test]
fn a_crash_leaves_no_message_in_doubt_unmarked() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Secrets::memory();
    let id = {
        let db = Db::open(dir.path()).unwrap();
        db.save_account(&account("s1", 25), &secrets).unwrap();
        let id = db.create_campaign("c").unwrap();
        db.add_recipients(id, &people(&["a@x.com", "b@x.com"])).unwrap();
        db.set_state(id, CampaignState::Sending, "", None).unwrap();
        db.mark_sending(db.all_recipients(id).unwrap()[0].id, "s1").unwrap();
        id
    };
    let c = Db::open(dir.path()).unwrap().campaign(id).unwrap().summary;
    assert_eq!((c.state, c.pause_reason.as_str()), (CampaignState::Paused, "interrupted"));
    assert_eq!((c.counts.unknown, c.counts.pending), (1, 1));
}

#[test]
fn a09_sent_messages_still_count_after_a_restart_and_after_deleting_the_campaign() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Secrets::memory();
    {
        let db = Db::open(dir.path()).unwrap();
        let account = db.save_account(&account("s1", 25), &secrets).unwrap();
        let id = db.create_campaign("c").unwrap();
        db.add_recipients(id, &people(&["a@x.com"])).unwrap();
        db.finish(db.all_recipients(id).unwrap()[0].id, account, &mes_core::db::Outcome::Sent).unwrap();
        db.delete_campaign(id).unwrap();
    }
    assert_eq!(Db::open(dir.path()).unwrap().accounts(&secrets).unwrap()[0].sent_24h, 1);
}

#[test]
fn only_one_copy_of_the_program_uses_the_data() {
    let dir = tempfile::tempdir().unwrap();
    let first = Db::open(dir.path()).unwrap();
    assert_eq!(Db::open(dir.path()).err().unwrap().code, "already_running");
    drop(first);
    Db::open(dir.path()).unwrap();
}

#[test]
fn a_database_from_a_newer_version_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    drop(Db::open(dir.path()).unwrap());
    let raw = rusqlite::Connection::open(dir.path().join("mass-email-sender.db")).unwrap();
    raw.pragma_update(None, "user_version", 99).unwrap();
    drop(raw);
    assert_eq!(Db::open(dir.path()).err().unwrap().code, "database_too_new");
}

#[test]
fn a05_no_password_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let input = AccountInput { password: Some("hunter2-secret".into()), ..account("s1", 25) };
    db.save_account(&input, &Secrets::memory()).unwrap();
    drop(db); // Windows does not let anyone read the files while they are locked.
    for file in std::fs::read_dir(dir.path()).unwrap().flatten() {
        let bytes = std::fs::read(file.path()).unwrap();
        assert!(!bytes.windows(14).any(|w| w == b"hunter2-secret"), "{:?}", file.path());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.path().join("mass-email-sender.db")).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
}

#[test]
fn adding_again_keeps_history_and_ignores_case() {
    let db = Db::in_memory().unwrap();
    let id = db.create_campaign("c").unwrap();
    db.add_recipients(id, &people(&["a@x.com"])).unwrap();
    let r = db.add_recipients(id, &people(&["A@x.com", "b@x.com"])).unwrap();
    assert_eq!((r.added, r.duplicates), (1, 1));
}

#[test]
fn a_copy_starts_fresh() {
    let db = Db::in_memory().unwrap();
    let id = db.create_campaign("c").unwrap();
    db.add_recipients(id, &people(&["a@x.com"])).unwrap();
    let r = db.all_recipients(id).unwrap()[0].id;
    db.mark_sending(r, "s1").unwrap();
    db.finish(r, 1, &mes_core::db::Outcome::Failed("x".into())).unwrap();
    db.add_attachments(
        id,
        &[Attachment { filename: "f".into(), mime: "text/plain".into(), content_id: None, data: vec![1] }],
    )
    .unwrap();
    let copy = db.campaign(db.duplicate_campaign(id, "c2").unwrap()).unwrap();
    assert_eq!((copy.summary.counts.pending, copy.summary.counts.failed, copy.attachments.len()), (1, 0, 1));
    db.delete_campaign(id).unwrap();
    assert_eq!(db.campaigns().unwrap().len(), 1);
}

#[test]
fn accounts_are_validated() {
    let db = Db::in_memory().unwrap();
    let save = |a: AccountInput| db.save_account(&a, &Secrets::memory()).map_err(|e| e.detail);
    let good = account("s", 465);
    assert_eq!(save(AccountInput { host: " ".into(), ..good.clone() }), Err("host".into()));
    assert_eq!(save(AccountInput { host: "smtp://x".into(), ..good.clone() }), Err("host".into()));
    assert_eq!(save(AccountInput { port: 0, ..good.clone() }), Err("port".into()));
    assert_eq!(save(AccountInput { daily_limit: 0, ..good.clone() }), Err("dailyLimit".into()));
    assert_eq!(save(AccountInput { from_address: "x".into(), ..good.clone() }), Err("fromAddress".into()));
    let id = save(AccountInput { label: String::new(), ..good }).unwrap();
    assert_eq!(db.account(id, &Secrets::memory()).unwrap().label, "s@from.com");
}

#[test]
fn preflight_finds_what_is_missing() {
    let db = Db::in_memory().unwrap();
    let secrets = Secrets::memory();
    let id = db.create_campaign("c").unwrap();
    let codes =
        || preflight::check(&db, &secrets, id).unwrap().into_iter().map(|i| (i.code, i.blocking)).collect::<Vec<_>>();
    assert_eq!(
        codes(),
        [("no_recipients", true), ("empty_message", true), ("no_accounts", true), ("no_subject", false)]
    );

    let account_id =
        db.save_account(&AccountInput { daily_limit: 1, password: None, ..account("s", 25) }, &secrets).unwrap();
    db.add_recipients(id, &people(&["a@x.com", "b@x.com"])).unwrap();
    db.save_campaign(
        id,
        &CampaignEdit {
            name: "c".into(),
            subject: "s".into(),
            text: "Hi {{name}} {{company|you}}".into(),
            html: String::new(),
            delay_ms: 0,
            unsubscribe: true,
            account_ids: vec![account_id],
        },
    )
    .unwrap();
    assert_eq!(
        codes(),
        [
            ("missing_password", true),
            ("over_limit", false),
            ("no_unsubscribe_text", false),
            ("empty_placeholder", false)
        ]
    );
}

#[test]
fn large_lists_stay_fast() {
    let db = Db::in_memory().unwrap();
    let id = db.create_campaign("c").unwrap();
    let list: Vec<_> =
        (0..100_000).map(|i| NewRecipient { email: format!("p{i}@x.com"), ..Default::default() }).collect();
    let start = std::time::Instant::now();
    db.add_recipients(id, &list).unwrap();
    let import = start.elapsed();
    let start = std::time::Instant::now();
    db.next_pending(id).unwrap();
    db.recipients(id, None, "", 99_900, 100).unwrap();
    db.campaigns().unwrap();
    let read = start.elapsed();
    println!("100,000 recipients: import {import:?}, one screen {read:?}");
    assert!(import.as_secs() < 30 && read.as_secs() < 3, "{import:?} {read:?}");
}
