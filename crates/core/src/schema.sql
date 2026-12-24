-- Version 1. Released versions are never edited: add a new step in db.rs instead.
CREATE TABLE accounts (
    id           INTEGER PRIMARY KEY,
    secret_key   TEXT    NOT NULL UNIQUE,
    label        TEXT    NOT NULL,
    host         TEXT    NOT NULL,
    port         INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    security     TEXT    NOT NULL CHECK (security IN ('tls', 'starttls', 'none')),
    username     TEXT    NOT NULL,
    from_name    TEXT    NOT NULL,
    from_address TEXT    NOT NULL,
    reply_to     TEXT    NOT NULL,
    daily_limit  INTEGER NOT NULL CHECK (daily_limit > 0),
    has_password INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE campaigns (
    id           INTEGER PRIMARY KEY,
    name         TEXT    NOT NULL,
    state        TEXT    NOT NULL DEFAULT 'draft' CHECK (state IN ('draft', 'sending', 'paused', 'done')),
    pause_reason TEXT    NOT NULL DEFAULT '',
    resume_at    INTEGER,
    updated_at   INTEGER NOT NULL,
    subject      TEXT    NOT NULL DEFAULT '',
    text         TEXT    NOT NULL DEFAULT '',
    html         TEXT    NOT NULL DEFAULT '',
    delay_ms     INTEGER NOT NULL DEFAULT 1000,
    unsubscribe  INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE campaign_accounts (
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    account_id  INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    PRIMARY KEY (campaign_id, account_id)
) STRICT, WITHOUT ROWID;

CREATE TABLE attachments (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    filename    TEXT    NOT NULL,
    mime        TEXT    NOT NULL,
    content_id  TEXT,
    data        BLOB    NOT NULL
) STRICT;
CREATE INDEX attachments_campaign ON attachments(campaign_id);

CREATE TABLE recipients (
    id              INTEGER PRIMARY KEY,
    campaign_id     INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    email           TEXT    NOT NULL,
    email_key       TEXT    NOT NULL,
    name            TEXT    NOT NULL,
    fields          TEXT    NOT NULL,
    status          TEXT    NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'sending', 'sent', 'failed', 'unknown', 'skipped')),
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    via             TEXT    NOT NULL DEFAULT '',
    error           TEXT    NOT NULL DEFAULT '',
    finished_at     INTEGER,
    UNIQUE (campaign_id, email_key)
) STRICT;
CREATE INDEX recipients_status ON recipients(campaign_id, status, next_attempt_at, id);

-- One row per message handed to a server, for the 24-hour limit of each account.
-- Kept apart from recipients so that deleting a campaign does not reset the limit.
CREATE TABLE send_log (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    at         INTEGER NOT NULL
) STRICT;
CREATE INDEX send_log_account ON send_log(account_id, at);

CREATE TABLE suppressions (
    email_key TEXT    PRIMARY KEY,
    at        INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE log (
    id          INTEGER PRIMARY KEY,
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    at          INTEGER NOT NULL,
    level       TEXT    NOT NULL,
    code        TEXT    NOT NULL,
    detail      TEXT    NOT NULL
) STRICT;
CREATE INDEX log_campaign ON log(campaign_id, id);
