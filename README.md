# MassEmailSender: open-source bulk email sender and mail merge for the desktop

[![CI](https://github.com/sinmentis/MassEmailSender/actions/workflows/ci.yml/badge.svg)](https://github.com/sinmentis/MassEmailSender/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**English** | [简体中文](README.zh-CN.md)

MassEmailSender is a free desktop app that sends personalised bulk email through your own SMTP account, such as Gmail, iCloud, Yahoo, QQ Mail or 163. Everyone on your list gets a separate message with their own name and details in it, and nobody sees who else received it. Your list, messages and passwords stay on your computer. It is built with Rust, Tauri and Svelte for Windows, macOS and Linux.

![Bulk email editor with mail merge placeholders on the left and a preview of one recipient's message on the right](docs/images/editor-en.png)

> **Status:** version 3 is a complete rewrite and is new. It is tested automatically against a local mail server, and has not yet been tried with a real mail provider or used by hand on Windows or macOS. Send yourself a test first and start with a small list.

## Features

- **Mail merge from CSV, TSV, TXT or JSON.** `{{name}}` or any other column of your list is filled in for each recipient. `{{name|friend}}` uses "friend" where the value is missing.
- **HTML and plain-text email** with attachments and a preview for each recipient. You can also open an `.eml` file.
- **Pause and resume.** Lose the network or close the app halfway, then carry on with those still waiting. If it is unclear whether a message arrived, that person is only sent it again if you say so.
- **Several SMTP accounts.** When one reaches its 24-hour limit or can't log in, the next takes over.
- **A result for every recipient.** See who was sent the message and why an address failed, and export the list.
- **Unsubscribe header, do-not-contact list and checks before sending.**
- **Private by design.** No server of ours, no tracking pixels. Passwords are kept in the keychain of your system and connections to mail servers must be encrypted.
- **Finds published addresses** of an organisation through hunter.io or its own website. Many countries, New Zealand among them, prohibit unsolicited commercial email to addresses collected this way.
- English and Simplified Chinese, light and dark.

| Progress of a campaign | Result for each recipient |
| --- | --- |
| ![Finished email campaign with 7 messages sent and 1 failed](docs/images/result-en.png) | ![Recipient list showing sent and failed emails with the reply of the mail server](docs/images/recipients-en.png) |

## Install

There is no packaged release of version 3 yet. Build it with [Rust](https://rustup.rs), Node.js 22 or later, and the [system packages Tauri needs](https://tauri.app/start/prerequisites/):

```sh
git clone https://github.com/sinmentis/MassEmailSender.git
cd MassEmailSender
npm ci
npm run build
```

The installer for your system is then in `target/release/bundle`. It is not signed, so Windows and macOS warn before the first start.

## How to send bulk email with Gmail or another account

1. **Add a sending account.** Gmail, iCloud and Yahoo need an *app password*, QQ and 163 an *authorisation code*, never your normal password.
2. **Create a campaign and import your list.** Files in [`examples`](examples) show the formats. A CSV needs a column called `email`; all other columns can be used as placeholders.
3. **Write the message** as plain text or HTML, or open an `.eml` file. Step through the preview to see what each person will get.
4. **Send yourself a test**, look at the checks, and start.

## Frequently asked questions

### How many emails can I send per day?

That is up to your mail provider. Personal Gmail accounts, for example, allow about 500 a day. MassEmailSender counts what each account sent in the last 24 hours and stops at the limit you set. The limits filled in for you are starting values, so check your provider's rules.

### Can recipients see each other's addresses?

No. Each person gets a separate message addressed only to them. There is no shared To, Cc or Bcc.

### Does it work with Outlook.com or Hotmail?

Not with personal Outlook.com, Hotmail and Live accounts, which no longer accept passwords from programs like this one. Any other SMTP server that accepts a user name and password over TLS or STARTTLS can be entered by hand.

### Will my messages end up in spam?

No program can rule that out. Write only to people who expect to hear from you, say how to unsubscribe, and keep a pause between messages. Laws on commercial email differ by country, and following them is up to you.

### What happened to the Python version?

Version 2 was written in Python and is still in the [history](https://github.com/sinmentis/MassEmailSender/tree/b718b89dfcf18ca8d7f2515689bc242e2313a885). Its lists and `sender.json` can be imported. Delete `sender.json` afterwards, because it holds your passwords in plain text. The [audit](docs/AUDIT_REPORT.md) (in Chinese) explains why it was replaced.

## Where things are stored

| | |
| --- | --- |
| Windows | `%APPDATA%\com.sinmentis.massemailsender` |
| macOS | `~/Library/Application Support/com.sinmentis.massemailsender` |
| Linux | `~/.local/share/com.sinmentis.massemailsender` |

Passwords and the hunter.io key are in the keychain of the system, not in this folder. On a Linux system without a keychain service they are kept until the program closes. Set `MES_DATA_DIR` to use a different folder.

## Development

You need [Rust](https://rustup.rs), Node.js 22 or later, and the [system packages Tauri needs](https://tauri.app/start/prerequisites/).

```sh
npm ci
npm run dev        # run with live reload
npm run build      # packages for the system you are on, in target/release/bundle
```

| Check | Command |
| --- | --- |
| Engine tests, against a mail server that misbehaves on demand | `cargo test -p mes-core` |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` |
| Interface types and unit tests | `npm run check` and `npm test` |
| The real program from end to end (Linux and Windows) | `cargo install tauri-driver`, `npm run build -- --debug --no-bundle`, then `npm run e2e` |

On Linux the last one also needs `webkit2gtk-driver`. It has only been run on Linux so far.

```
crates/core   the engine: storage, import, message building, SMTP, sending. Knows nothing of the interface.
app           the Tauri program: thin commands on top of the engine
ui            the interface, in Svelte and TypeScript
e2e           drives the real program and checks what a local mail server received
docs          audit of version 2 and report on the rewrite (in Chinese)
```

The rule the engine follows: a recipient is marked as *being sent* in the database before the message leaves. Whatever goes wrong afterwards, nobody who may have received the message is sent it again without being asked for.

## Contributing

Bug reports and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md), and [SECURITY.md](SECURITY.md) for security problems.

## License

MIT, see [LICENSE](LICENSE).
