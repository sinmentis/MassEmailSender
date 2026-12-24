//! Reading recipient lists (text, CSV, JSON) and account files of version 2.

use crate::{Error, Result, address, model::*};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Default)]
pub struct Parsed {
    pub recipients: Vec<NewRecipient>,
    pub rejected: Vec<Rejected>,
    pub duplicates: u32,
}

const EMAIL_HEADERS: &[&str] = &[
    "email",
    "e-mail",
    "email_address",
    "emailaddress",
    "email address",
    "mail",
    "邮箱",
    "邮件",
    "邮箱地址",
    "电子邮件",
    "电子邮箱",
];
const NAME_HEADERS: &[&str] = &["name", "full name", "full_name", "姓名", "名字", "名称", "联系人"];

/// Files saved by Chinese editions of Windows are often GB18030 or UTF-16 rather than UTF-8.
pub fn decode(bytes: &[u8]) -> String {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return encoding.decode(bytes).0.into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GB18030.decode(bytes).0.into_owned(),
    }
}

/// The format is recognised from the content, so a wrong file extension does no harm.
pub fn recipients(bytes: &[u8]) -> Result<Parsed> {
    let text = decode(bytes);
    let mut out = Collector::default();
    match text.trim_start().chars().next() {
        Some('{' | '[') => from_json(&serde_json::from_str(&text)?, &mut out)?,
        _ => match csv_layout(&text) {
            Some((delimiter, email, name)) => from_csv(&text, delimiter, email, name, &mut out)?,
            None => from_lines(&text, &mut out),
        },
    }
    Ok(out.parsed)
}

#[derive(Default)]
struct Collector {
    parsed: Parsed,
    seen: HashSet<String>,
}

impl Collector {
    fn add(&mut self, line: usize, email: &str, name: &str, fields: BTreeMap<String, String>) {
        let Some(address) = address::parse(email) else {
            self.parsed.rejected.push(Rejected { line, value: email.chars().take(120).collect() });
            return;
        };
        let email = address.to_string();
        if self.seen.insert(address::key(&email)) {
            self.parsed.recipients.push(NewRecipient { email, name: name.trim().to_string(), fields });
        } else {
            self.parsed.duplicates += 1;
        }
    }
}

fn from_lines(text: &str, out: &mut Collector) {
    for (index, line) in text.lines().enumerate() {
        // Several addresses may share a line, as when copied from a mail client.
        for item in split_outside_quotes(line) {
            let item = item.trim();
            if item.is_empty() || item.starts_with('#') {
                continue;
            }
            let (email, name) = address::split_mailbox(item);
            out.add(index + 1, email, name, BTreeMap::new());
        }
    }
}

fn split_outside_quotes(line: &str) -> Vec<&str> {
    let mut quoted = false;
    line.split(|c| {
        quoted ^= c == '"';
        !quoted && matches!(c, ',' | ';' | '，' | '；' | '\t')
    })
    .collect()
}

/// Delimiter and the columns of address and name, when the first line is a header.
fn csv_layout(text: &str) -> Option<(u8, usize, Option<usize>)> {
    let first = text.lines().next()?;
    (*b",;\t").into_iter().find_map(|delimiter| {
        let headers: Vec<String> =
            first.split(delimiter as char).map(|h| h.trim().trim_matches('"').trim().to_lowercase()).collect();
        let find = |names: &[&str]| headers.iter().position(|h| names.contains(&h.as_str()));
        Some((delimiter, find(EMAIL_HEADERS)?, find(NAME_HEADERS)))
    })
}

fn from_csv(text: &str, delimiter: u8, email: usize, name: Option<usize>, out: &mut Collector) -> Result<()> {
    let mut reader =
        csv::ReaderBuilder::new().delimiter(delimiter).flexible(true).trim(csv::Trim::All).from_reader(text.as_bytes());
    let headers = reader.headers().map_err(|e| Error::new("bad_csv", e))?.clone();
    for record in reader.records() {
        let record = record.map_err(|e| Error::new("bad_csv", e))?;
        if record.iter().all(str::is_empty) {
            continue;
        }
        let line = record.position().map_or(0, |p| p.line() as usize);
        let fields = headers
            .iter()
            .zip(&record)
            .enumerate()
            .filter(|(i, (header, value))| *i != email && Some(*i) != name && !header.is_empty() && !value.is_empty())
            .map(|(_, (header, value))| (header.to_string(), value.to_string()))
            .collect();
        let name = name.and_then(|i| record.get(i)).unwrap_or_default();
        out.add(line, record.get(email).unwrap_or_default(), name, fields);
    }
    Ok(())
}

/// `{"email_list": [{"email_address": …}]}` as written by version 2, a plain array of such
/// objects, or an array of strings.
fn from_json(json: &Value, out: &mut Collector) -> Result<()> {
    let list = json.get("email_list").unwrap_or(json).as_array().ok_or(Error::new("bad_json", "email_list"))?;
    for (index, item) in list.iter().enumerate() {
        match item {
            Value::String(s) => {
                let (email, name) = address::split_mailbox(s);
                out.add(index + 1, email, name, BTreeMap::new());
            }
            Value::Object(map) => {
                let text = |key: &str| map.get(key).and_then(Value::as_str);
                let email = text("email_address").or(text("email")).unwrap_or_default();
                let fields = map
                    .iter()
                    .filter(|(key, _)| !matches!(key.as_str(), "email" | "email_address" | "name" | "already_sent"))
                    .filter_map(|(key, value)| match value {
                        Value::String(s) if !s.is_empty() => Some((key.clone(), s.clone())),
                        Value::Number(n) => Some((key.clone(), n.to_string())),
                        _ => None,
                    })
                    .collect();
                out.add(index + 1, email, text("name").unwrap_or_default(), fields);
            }
            other => out
                .parsed
                .rejected
                .push(Rejected { line: index + 1, value: other.to_string().chars().take(120).collect() }),
        }
    }
    Ok(())
}

/// The `sender.json` of version 2, passwords included.
pub fn legacy_accounts(bytes: &[u8]) -> Result<Vec<AccountInput>> {
    let json: Value = serde_json::from_str(&decode(bytes))?;
    let list =
        json.get("email_sender_list").and_then(Value::as_array).ok_or(Error::new("bad_json", "email_sender_list"))?;
    let number = |v: Option<&Value>| v.and_then(|v| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()));
    list.iter()
        .map(|a| {
            let text = |key: &str| a.get(key).and_then(Value::as_str).unwrap_or_default().trim().to_string();
            let port =
                number(a.get("port")).and_then(|p| u16::try_from(p).ok()).ok_or(Error::new("invalid", "port"))?;
            Ok(AccountInput {
                id: None,
                label: text("description"),
                host: text("host"),
                port,
                security: if port == 465 { Security::Tls } else { Security::StartTls },
                username: text("username"),
                from_name: String::new(),
                from_address: text("username"),
                reply_to: String::new(),
                daily_limit: number(a.get("daily_send_limit"))
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|n| *n > 0)
                    .unwrap_or(500),
                password: Some(text("password")),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emails(p: &Parsed) -> Vec<&str> {
        p.recipients.iter().map(|r| r.email.as_str()).collect()
    }

    #[test]
    fn text_lists() {
        let p = recipients(
            "a@x.com\n\n  \nB@X.com \nnot-an-address\na@X.COM\n\"Lee, Ann\" <ann@x.com>; c@x.com\n".as_bytes(),
        )
        .unwrap();
        assert_eq!(emails(&p), ["a@x.com", "B@x.com", "ann@x.com", "c@x.com"]);
        assert_eq!(p.recipients[2].name, "Lee, Ann");
        assert_eq!(p.duplicates, 1);
        assert_eq!(p.rejected, [Rejected { line: 5, value: "not-an-address".into() }]);
    }

    #[test]
    fn csv_with_extra_columns_and_any_delimiter() {
        for d in [",", ";", "\t"] {
            let text = ["姓名{d}邮箱{d}公司", "\"李{d}雷\"{d}li@x.com{d}示例", "{d}{d}", "韩梅梅{d}bad{d}x"]
                .join("\n")
                .replace("{d}", d);
            let p = recipients(text.as_bytes()).unwrap();
            assert_eq!(emails(&p), ["li@x.com"]);
            assert_eq!(p.recipients[0].name, format!("李{d}雷"));
            assert_eq!(p.recipients[0].fields["公司"], "示例");
            assert_eq!(p.rejected, [Rejected { line: 4, value: "bad".into() }]);
        }
    }

    #[test]
    fn chinese_windows_encodings() {
        let text = "email,name\na@x.com,张三\n";
        let gbk = encoding_rs::GB18030.encode(text).0.into_owned();
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let bom = format!("\u{feff}{text}").into_bytes();
        for bytes in [gbk, utf16, bom] {
            assert_eq!(recipients(&bytes).unwrap().recipients[0].name, "张三");
        }
    }

    #[test]
    fn version_2_files() {
        let p = recipients(include_bytes!("../../../examples/recipients.json")).unwrap();
        assert_eq!(p.recipients.len(), 3);
        assert_eq!(p.recipients[0].fields["phone"], "555-1234");
        assert_eq!(recipients(include_bytes!("../../../examples/recipients.txt")).unwrap().recipients.len(), 10);
        assert_eq!(recipients(include_bytes!("../../../examples/recipients.csv")).unwrap().recipients[1].name, "李雷");
        let accounts = legacy_accounts(include_bytes!("../../../examples/legacy-sender.json")).unwrap();
        assert_eq!((accounts[0].security, accounts[0].daily_limit), (Security::StartTls, 500));
    }

    #[test]
    fn broken_files_are_errors() {
        assert_eq!(recipients(b"{\"email_list\": [").unwrap_err().code, "bad_json");
        assert_eq!(recipients(b"{\"other\": []}").unwrap_err().code, "bad_json");
        assert_eq!(legacy_accounts(b"[]").unwrap_err().code, "bad_json");
    }
}
