//! Reading message files, filling in placeholders, and building what goes on the wire.

use crate::{
    Error, Result,
    model::{Account, Attachment, Content},
};
use base64::Engine as _;
use lettre::message::{
    Attachment as MimeAttachment, Mailbox, Message, MultiPart, SinglePart,
    header::{ContentType, Header, HeaderName, HeaderValue},
};
use mail_parser::{MessageParser, MimeHeaders, PartType, decoders::html::html_to_text};
use regex::{Captures, Regex};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

/// `{{ field }}` or `{{ field | used when the field is empty }}`
static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\{\{\s*([^{}|]+?)\s*(?:\|\s*([^{}]*?)\s*)?\}\}").expect("valid pattern"));

/// The person a message is made out to.
#[derive(Debug, Clone, Default)]
pub struct To<'a> {
    pub email: &'a str,
    pub name: &'a str,
    pub fields: Option<&'a BTreeMap<String, String>>,
}

impl To<'_> {
    /// `None` when this recipient has no value for the field. Field names ignore case.
    pub fn value(&self, field: &str) -> Option<&str> {
        let value = match field.to_lowercase().as_str() {
            "email" => self.email,
            "name" => self.name,
            field => self.fields?.iter().find(|(key, _)| key.to_lowercase() == field)?.1,
        };
        Some(value.trim()).filter(|v| !v.is_empty())
    }
}

/// The placeholders used, and whether each has a fallback everywhere it occurs.
pub fn placeholders(content: &Content) -> BTreeMap<String, bool> {
    let mut found = BTreeMap::new();
    for part in [&content.subject, &content.text, &content.html] {
        for c in PLACEHOLDER.captures_iter(part) {
            *found.entry(c[1].to_lowercase()).or_insert(true) &= c.get(2).is_some();
        }
    }
    found
}

pub fn fill(template: &str, to: &To, html: bool) -> String {
    PLACEHOLDER
        .replace_all(template, |c: &Captures| match to.value(&c[1]) {
            Some(value) if html => escape_html(value),
            Some(value) => value.to_string(),
            None => c.get(2).map_or(String::new(), |fallback| fallback.as_str().to_string()),
        })
        .into_owned()
}

pub fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// Reads an `.eml` file. Its sender, recipients, date and ID are left behind on purpose:
/// each copy sent gets its own.
pub fn parse_eml(raw: &[u8]) -> Result<Content> {
    let message = MessageParser::default()
        .parse(raw)
        .filter(|m| m.subject().is_some() || m.from().is_some() || m.header("Content-Type").is_some())
        .ok_or(Error::new("bad_eml", ""))?;
    let text = message.text_bodies().find_map(|part| match &part.body {
        PartType::Text(text) => Some(text.to_string()),
        _ => None,
    });
    let html = message.html_bodies().find_map(|part| match &part.body {
        PartType::Html(html) => Some(html.to_string()),
        _ => None,
    });
    let html = html.unwrap_or_default();
    let attachments = message
        .attachments()
        .enumerate()
        .map(|(index, part)| {
            // Text was decoded to UTF-8 while parsing, whatever it was before.
            let charset =
                if matches!(part.body, PartType::Text(_) | PartType::Html(_)) { "; charset=utf-8" } else { "" };
            let mime = part.content_type().map_or("application/octet-stream".to_string(), |ct| {
                format!("{}/{}{charset}", ct.ctype(), ct.subtype().unwrap_or("octet-stream"))
            });
            let content_id = part.content_id().filter(|cid| html.contains(&format!("cid:{cid}"))).map(str::to_string);
            Attachment {
                filename: part.attachment_name().map_or(format!("attachment-{}", index + 1), str::to_string),
                mime,
                content_id,
                data: part.contents().to_vec(),
            }
        })
        .collect();
    let content = Content {
        subject: message.subject().unwrap_or_default().to_string(),
        text: text.unwrap_or_default().replace("\r\n", "\n"),
        html,
        attachments,
    };
    if content.text.trim().is_empty() && content.html.trim().is_empty() && content.attachments.is_empty() {
        return Err(Error::new("bad_eml", "empty"));
    }
    Ok(content)
}

pub fn build(content: &Content, from: &Account, to: &To, unsubscribe: bool) -> Result<Vec<u8>> {
    let bad = |e: &dyn std::fmt::Display| Error::new("build_message", e);
    let mailbox = |name: &str, address: &str| -> Result<Mailbox> {
        let name = one_line(name);
        Ok(Mailbox::new((!name.is_empty()).then_some(name), address.parse().map_err(|e| bad(&e))?))
    };
    let domain = from.from_address.rsplit('@').next().unwrap_or("localhost");
    let mut builder = Message::builder()
        .from(mailbox(&from.from_name, &from.from_address)?)
        .to(mailbox(to.name, to.email)?)
        .subject(one_line(&fill(&content.subject, to, false)))
        .message_id(Some(format!("<{}@{domain}>", uuid::Uuid::new_v4())))
        .date_now();
    if !from.reply_to.is_empty() {
        builder = builder.reply_to(mailbox("", &from.reply_to)?);
    }
    if unsubscribe {
        let address = if from.reply_to.is_empty() { &from.from_address } else { &from.reply_to };
        builder = builder.header(ListUnsubscribe(format!("<mailto:{address}?subject=unsubscribe>")));
    }

    let html = fill(&content.html, to, true);
    let text = match fill(&content.text, to, false) {
        text if text.trim().is_empty() && !html.is_empty() => html_to_text(&html),
        text => text,
    };
    let mut inline = vec![];
    let mut attached = vec![];
    for a in &content.attachments {
        let mime = ContentType::parse(&a.mime)
            .or_else(|_| ContentType::parse("application/octet-stream"))
            .map_err(|e| bad(&e))?;
        match a.content_id.as_ref().filter(|cid| content.html.contains(&format!("cid:{cid}"))) {
            Some(cid) => inline.push(MimeAttachment::new_inline(cid.clone()).body(a.data.clone(), mime)),
            None => attached.push(MimeAttachment::new(one_line(&a.filename)).body(a.data.clone(), mime)),
        }
    }

    let body = if html.trim().is_empty() {
        Body::Single(SinglePart::plain(text))
    } else {
        let alternative = MultiPart::alternative().singlepart(SinglePart::plain(text));
        Body::Multi(if inline.is_empty() {
            alternative.singlepart(SinglePart::html(html))
        } else {
            let related = MultiPart::related().singlepart(SinglePart::html(html));
            alternative.multipart(inline.into_iter().fold(related, MultiPart::singlepart))
        })
    };
    let message = if attached.is_empty() {
        match body {
            Body::Single(part) => builder.singlepart(part),
            Body::Multi(part) => builder.multipart(part),
        }
    } else {
        let mixed = match body {
            Body::Single(part) => MultiPart::mixed().singlepart(part),
            Body::Multi(part) => MultiPart::mixed().multipart(part),
        };
        builder.multipart(attached.into_iter().fold(mixed, MultiPart::singlepart))
    };
    Ok(message.map_err(|e| bad(&e))?.formatted())
}

enum Body {
    Single(SinglePart),
    Multi(MultiPart),
}

/// Header values must not carry line breaks from user data.
fn one_line(text: &str) -> String {
    text.split(|c: char| c.is_control()).map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}

#[derive(Clone)]
struct ListUnsubscribe(String);

impl Header for ListUnsubscribe {
    fn name() -> HeaderName {
        HeaderName::new_from_ascii_str("List-Unsubscribe")
    }
    fn parse(s: &str) -> std::result::Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(Self(s.into()))
    }
    fn display(&self) -> HeaderValue {
        HeaderValue::new(Self::name(), self.0.clone())
    }
}

/// The attachment as something an `<img>` can show without a server.
pub fn data_url(a: &Attachment) -> String {
    format!("data:{};base64,{}", a.mime, base64::engine::general_purpose::STANDARD.encode(&a.data))
}

/// The names of columns that recipients of a list have, for the editor to offer.
pub fn field_names<'a>(fields: impl Iterator<Item = &'a BTreeMap<String, String>>) -> Vec<String> {
    let names: BTreeSet<&String> = fields.flat_map(BTreeMap::keys).collect();
    names.into_iter().cloned().collect()
}
