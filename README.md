# MassEmailSender

[中文说明](README.zh-CN.md)

A desktop program for Windows, macOS and Linux that sends one message to many people, each separately.
Nobody sees who else received it, and nobody receives it twice because the network dropped halfway.

![The message editor](docs/images/message.png)

## What it does

- **Personal messages.** `{{name}}` or any column of your list is filled in per recipient. `{{name|friend}}` uses "friend" where the value is missing.
- **Survives interruptions.** Pause, lose the network or crash, then resume with those still waiting. If it is unclear whether a message arrived, the recipient is marked *unconfirmed* and is only sent to again if you say so.
- **Several accounts.** They are used in order. When one reaches its 24-hour limit or can't log in, the next takes over.
- **Do-not-contact list**, unsubscribe header, checks before sending, and a test message to yourself.
- **Imports** recipients from CSV, TSV, TXT and JSON, and messages from `.eml` files. Lists and `sender.json` of version 2 still work.
- **Finds published addresses** of an organisation through hunter.io or its own website. Many countries, New Zealand among them, prohibit unsolicited commercial email to addresses collected this way. Make sure you have a reason to contact these people.
- English and Simplified Chinese, light and dark.

## Using it

1. **Add a sending account.** Gmail, iCloud and Yahoo need an *app password*, QQ and 163 an *authorisation code*, never your normal password. Outlook.com, Hotmail and Live no longer accept passwords from programs like this one and can't be used.
2. **Create a campaign** and import recipients. Files in [`examples`](examples) show the formats. A CSV needs a column called `email`; all other columns can be used as placeholders.
3. **Write the message** as plain text or HTML, or open an `.eml` file. The preview shows it as each recipient will see it.
4. **Send yourself a test**, look at the checks, and start.

The daily limits that are filled in for you are cautious starting values. The rules of your mail provider are what counts.

### Where things are stored

| | |
| --- | --- |
| Windows | `%APPDATA%\com.sinmentis.massemailsender` |
| macOS | `~/Library/Application Support/com.sinmentis.massemailsender` |
| Linux | `~/.local/share/com.sinmentis.massemailsender` |

Passwords and the hunter.io key are in the keychain of the system, not in this folder. On a Linux system without a keychain service they are kept until the program closes. Set `MES_DATA_DIR` to use a different folder.

### Good to know

- The packages are not signed, so Windows and macOS warn before the first start.
- Closing the window while sending asks first. Quitting with Cmd+Q on macOS may not; the campaign can be resumed either way.
- If you used version 2, import your old `sender.json` under *Sending accounts*, then delete the file: it holds your passwords in plain text.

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

## License

MIT, see [LICENSE](LICENSE).
