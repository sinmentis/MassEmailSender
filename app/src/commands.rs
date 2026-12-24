//! What the interface can ask for. Each command is a thin layer over `mes_core`.

use crate::State;
use mes_core::{
    Error, Result, export, finder, import,
    message::{self, To},
    model::*,
    preflight::{self, Issue},
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{State as Managed, ipc::Invoke};

const HUNTER_KEY: &str = "hunter.io";
const MAX_FILE: u64 = 25 * 1024 * 1024;

type App<'a> = Managed<'a, State>;

pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        accounts,
        save_account,
        delete_account,
        check_account,
        import_accounts,
        campaigns,
        campaign,
        create_campaign,
        duplicate_campaign,
        save_campaign,
        delete_campaign,
        open_message,
        add_attachments,
        remove_attachment,
        preview,
        preflight_check,
        send_test,
        recipients,
        add_recipients,
        add_found,
        import_recipients,
        remove_recipients,
        requeue,
        export_recipients,
        recipient_fields,
        start,
        pause,
        log_entries,
        suppressions,
        suppress,
        import_suppressions,
        unsuppress,
        has_hunter_key,
        set_hunter_key,
        find_hunter,
        find_site,
    ]
}

/// Runs work that touches the disk or the keychain away from the thread that draws the window.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| Error::new("internal", e))?
}

fn read(path: &Path) -> Result<Vec<u8>> {
    let name = || path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let size = std::fs::metadata(path).map_err(|e| Error::new("file", format!("{}: {e}", name())))?.len();
    if size > MAX_FILE {
        return Err(Error::new("file_too_large", name()));
    }
    std::fs::read(path).map_err(|e| Error::new("file", format!("{}: {e}", name())))
}

// ---- Accounts ----

#[tauri::command(async)]
fn accounts(app: App) -> Result<Vec<Account>> {
    app.db.accounts(&app.secrets)
}

#[tauri::command]
async fn save_account(app: App<'_>, input: AccountInput) -> Result<i64> {
    let (db, secrets) = (app.db.clone(), app.secrets.clone());
    blocking(move || db.save_account(&input, &secrets)).await
}

#[tauri::command]
async fn delete_account(app: App<'_>, id: i64) -> Result<()> {
    let (db, secrets) = (app.db.clone(), app.secrets.clone());
    blocking(move || db.delete_account(id, &secrets)).await
}

#[tauri::command]
async fn check_account(app: App<'_>, id: i64) -> Result<()> {
    app.engine.check_account(id).await
}

#[tauri::command]
async fn import_accounts(app: App<'_>, path: PathBuf) -> Result<u32> {
    let (db, secrets) = (app.db.clone(), app.secrets.clone());
    blocking(move || {
        let known = db.accounts(&secrets)?;
        let mut added = 0;
        for input in import::legacy_accounts(&read(&path)?)? {
            if !known.iter().any(|a| a.host == input.host && a.username == input.username) {
                db.save_account(&input, &secrets)?;
                added += 1;
            }
        }
        Ok(added)
    })
    .await
}

// ---- Campaigns ----

#[tauri::command(async)]
fn campaigns(app: App) -> Result<Vec<CampaignSummary>> {
    app.db.campaigns()
}

#[tauri::command(async)]
fn campaign(app: App, id: i64) -> Result<Campaign> {
    app.db.campaign(id)
}

#[tauri::command(async)]
fn create_campaign(app: App, name: String) -> Result<i64> {
    app.db.create_campaign(&name)
}

#[tauri::command(async)]
fn duplicate_campaign(app: App, id: i64, name: String) -> Result<i64> {
    app.db.duplicate_campaign(id, &name)
}

#[tauri::command(async)]
fn save_campaign(app: App, id: i64, edit: CampaignEdit) -> Result<()> {
    app.db.save_campaign(id, &edit)
}

#[tauri::command(async)]
fn delete_campaign(app: App, id: i64) -> Result<()> {
    app.db.delete_campaign(id)
}

// ---- Message ----

#[tauri::command(async)]
fn open_message(app: App, id: i64, path: PathBuf) -> Result<()> {
    app.db.set_content(id, &message::parse_eml(&read(&path)?)?)
}

#[tauri::command(async)]
fn add_attachments(app: App, id: i64, paths: Vec<PathBuf>) -> Result<()> {
    let attachments = paths
        .iter()
        .map(|path| {
            Ok(Attachment {
                filename: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                mime: mime_of(path).into(),
                content_id: None,
                data: read(path)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    app.db.add_attachments(id, &attachments)
}

/// Mail programs mostly go by the file name; the type only has to be right for common files.
fn mime_of(path: &Path) -> &'static str {
    match path.extension().unwrap_or_default().to_string_lossy().to_lowercase().as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "ics" => "text/calendar",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

#[tauri::command(async)]
fn remove_attachment(app: App, id: i64, attachment_id: i64) -> Result<()> {
    app.db.remove_attachment(id, attachment_id)
}

#[derive(Serialize)]
struct Preview {
    /// Empty when the campaign has no recipients yet.
    to: String,
    subject: String,
    text: String,
    html: String,
}

/// The message as the recipient at `index` will see it.
#[tauri::command(async)]
fn preview(app: App, id: i64, index: u32) -> Result<Preview> {
    let content = app.db.content(id)?;
    let recipient = app.db.recipients(id, None, "", index, 1)?.rows.pop();
    let to =
        recipient.as_ref().map_or(To::default(), |r| To { email: &r.email, name: &r.name, fields: Some(&r.fields) });
    let mut html = message::fill(&content.html, &to, true);
    for a in &content.attachments {
        if let Some(cid) = &a.content_id {
            html = html.replace(&format!("cid:{cid}"), &message::data_url(a));
        }
    }
    Ok(Preview {
        to: to.email.into(),
        subject: message::fill(&content.subject, &to, false),
        text: message::fill(&content.text, &to, false),
        html,
    })
}

#[tauri::command(async)]
fn preflight_check(app: App, id: i64) -> Result<Vec<Issue>> {
    preflight::check(&app.db, &app.secrets, id)
}

#[tauri::command]
async fn send_test(app: App<'_>, id: i64, account_id: i64, to: String) -> Result<()> {
    let sample = app.db.recipients(id, None, "", 0, 1)?.rows.pop();
    app.engine.send_test(id, account_id, &to, sample.as_ref()).await
}

// ---- Recipients ----

#[tauri::command(async)]
fn recipients(
    app: App,
    id: i64,
    status: Option<Status>,
    search: String,
    offset: u32,
    limit: u32,
) -> Result<Page<Recipient>> {
    app.db.recipients(id, status, &search, offset, limit.min(500))
}

#[tauri::command(async)]
fn recipient_fields(app: App, id: i64) -> Result<Vec<String>> {
    Ok(message::field_names(app.db.all_recipients(id)?.iter().map(|r| &r.fields)))
}

fn store(app: &State, id: i64, parsed: import::Parsed) -> Result<ImportReport> {
    let mut report = app.db.add_recipients(id, &parsed.recipients)?;
    report.duplicates += parsed.duplicates;
    report.rejected = parsed.rejected;
    Ok(report)
}

/// Text that was typed or pasted, in any of the formats a file may have.
#[tauri::command(async)]
fn add_recipients(app: App, id: i64, text: String) -> Result<ImportReport> {
    store(&app, id, import::recipients(text.as_bytes())?)
}

/// People chosen from the results of a search.
#[tauri::command(async)]
fn add_found(app: App, id: i64, people: Vec<NewRecipient>) -> Result<ImportReport> {
    app.db.add_recipients(id, &people)
}

#[tauri::command(async)]
fn import_recipients(app: App, id: i64, paths: Vec<PathBuf>) -> Result<ImportReport> {
    // Read everything first, so that a broken file does not leave a half-finished import.
    let mut all = import::Parsed::default();
    for path in &paths {
        let parsed = import::recipients(&read(path)?)?;
        all.recipients.extend(parsed.recipients);
        all.rejected.extend(parsed.rejected);
        all.duplicates += parsed.duplicates;
    }
    store(&app, id, all)
}

/// `ids: null` removes everyone.
#[tauri::command(async)]
fn remove_recipients(app: App, id: i64, ids: Option<Vec<i64>>) -> Result<()> {
    app.db.remove_recipients(id, ids.as_deref())
}

#[tauri::command(async)]
fn requeue(app: App, id: i64, status: Status) -> Result<u32> {
    app.db.requeue(id, status)
}

#[tauri::command(async)]
fn export_recipients(app: App, id: i64, path: PathBuf) -> Result<()> {
    let recipients = app.db.all_recipients(id)?;
    let json = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json"));
    Ok(std::fs::write(path, if json { export::json(&recipients)? } else { export::csv(&recipients)? })?)
}

// ---- Sending ----

/// Asynchronous because the engine needs the runtime to spawn on.
#[tauri::command]
async fn start(app: App<'_>, id: i64) -> Result<()> {
    app.engine.start(id).map(|_| ())
}

#[tauri::command(async)]
fn pause(app: App, id: i64) {
    app.engine.pause(id);
}

#[tauri::command(async)]
fn log_entries(app: App, id: i64) -> Result<Vec<LogEntry>> {
    app.db.log_entries(id)
}

// ---- Do-not-contact list ----

#[tauri::command(async)]
fn suppressions(app: App, search: String) -> Result<Page<Suppression>> {
    app.db.suppressions(&search)
}

fn suppress_all(app: &State, parsed: import::Parsed) -> Result<ImportReport> {
    let emails: Vec<String> = parsed.recipients.into_iter().map(|r| r.email).collect();
    let mut report = app.db.suppress(&emails)?;
    report.duplicates += parsed.duplicates;
    report.rejected = parsed.rejected;
    Ok(report)
}

#[tauri::command(async)]
fn suppress(app: App, text: String) -> Result<ImportReport> {
    suppress_all(&app, import::recipients(text.as_bytes())?)
}

#[tauri::command(async)]
fn import_suppressions(app: App, path: PathBuf) -> Result<ImportReport> {
    suppress_all(&app, import::recipients(&read(&path)?)?)
}

#[tauri::command(async)]
fn unsuppress(app: App, email: String) -> Result<()> {
    app.db.unsuppress(&email)
}

// ---- Finding addresses ----

#[tauri::command]
async fn has_hunter_key(app: App<'_>) -> Result<bool> {
    let secrets = app.secrets.clone();
    blocking(move || Ok(secrets.get(HUNTER_KEY).ok().flatten().is_some())).await
}

/// Returns whether the key will be remembered. An empty key removes it.
#[tauri::command]
async fn set_hunter_key(app: App<'_>, key: String) -> Result<bool> {
    let secrets = app.secrets.clone();
    blocking(move || match key.trim() {
        "" => secrets.delete(HUNTER_KEY).map(|()| true),
        key => secrets.set(HUNTER_KEY, key),
    })
    .await
}

#[tauri::command]
async fn find_hunter(app: App<'_>, domain: String) -> Result<Vec<NewRecipient>> {
    let domain = finder::domain(&domain)?;
    let secrets = app.secrets.clone();
    let key = blocking(move || secrets.get(HUNTER_KEY)).await?.ok_or(Error::new("hunter_key", ""))?;
    finder::hunter(&domain, &key).await
}

#[tauri::command]
async fn find_site(domain: String) -> Result<Vec<NewRecipient>> {
    finder::site(&finder::domain(&domain)?).await
}
