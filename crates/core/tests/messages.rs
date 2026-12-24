use mes_core::{
    message::{To, build, fill, parse_eml, placeholders},
    model::*,
};
use std::collections::BTreeMap;

fn from() -> Account {
    Account {
        id: 1,
        label: "l".into(),
        host: "h".into(),
        port: 25,
        security: Security::None,
        username: String::new(),
        from_name: "张三, Inc.".into(),
        from_address: "me@from.com".into(),
        reply_to: "reply@from.com".into(),
        daily_limit: 1,
        password_state: PasswordState::Saved,
        sent_24h: 0,
        secret_key: String::new(),
    }
}

fn file(name: &str, mime: &str, cid: Option<&str>, data: &[u8]) -> Attachment {
    Attachment { filename: name.into(), mime: mime.into(), content_id: cid.map(Into::into), data: data.into() }
}

fn round_trip(content: &Content) -> (String, Content) {
    let raw = build(content, &from(), &To { email: "a@x.com", name: "Ann", fields: None }, true).unwrap();
    (String::from_utf8(raw.clone()).unwrap(), parse_eml(&raw).unwrap())
}

#[test]
fn a02_non_ascii_files_in_any_encoding() {
    let utf8 = "Subject: 你好\nContent-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: 8bit\n\n正文 body\n";
    assert_eq!(parse_eml(utf8.as_bytes()).unwrap().text.trim(), "正文 body");
    let (gbk, ..) = encoding_rs::GB18030.encode("Subject: x\r\nContent-Type: text/plain; charset=gbk\r\n\r\n正文\r\n");
    assert_eq!(parse_eml(&gbk).unwrap().text.trim(), "正文");
}

#[test]
fn a04_the_bundled_example() {
    let content = parse_eml(include_bytes!("fixtures/version-2.eml")).unwrap();
    assert_eq!(content.subject, "Hello world测试 - 牛逼UI");
    assert!(content.html.contains("越过长城") && content.text.contains("越过长城"));
    let (raw, back) = round_trip(&content);
    assert!(!raw.contains("\nCc:") && raw.contains("To: Ann <a@x.com>"), "{raw}");
    assert_eq!(back.subject, content.subject);
}

#[test]
fn attachments_and_inline_images_survive() {
    let content = Content {
        subject: "s".into(),
        text: "plain".into(),
        html: "<p>hi <img src=\"cid:logo1\"></p>".into(),
        attachments: vec![
            file("报价 单.pdf", "application/pdf", None, b"%PDF \x00\xff"),
            file("logo.png", "image/png", Some("logo1"), b"\x89PNG"),
            file("笔记.txt", "text/plain; charset=utf-8", None, "内容".as_bytes()),
        ],
    };
    let (raw, back) = round_trip(&content);
    let find = |mime: &str| back.attachments.iter().find(|a| a.mime.starts_with(mime)).unwrap();
    assert_eq!(
        (find("application/pdf").filename.as_str(), &find("application/pdf").data),
        ("报价 单.pdf", &b"%PDF \x00\xff".to_vec())
    );
    assert_eq!(
        (find("image/png").content_id.as_deref(), &find("image/png").data),
        (Some("logo1"), &b"\x89PNG".to_vec())
    );
    assert_eq!(find("text/plain").data, "内容".as_bytes());
    assert!(raw.is_ascii());
    // An image whose reference was removed from the HTML is sent as an ordinary file, not lost.
    let (_, back) = round_trip(&Content { html: "<p>hi</p>".into(), ..content });
    assert_eq!(back.attachments.len(), 3);
}

#[test]
fn html_gets_a_text_version() {
    let (raw, back) = round_trip(&Content { html: "<p>Hello <b>you</b></p>".into(), ..Content::default() });
    assert!(raw.contains("multipart/alternative"));
    assert!(back.text.contains("Hello you"));
}

#[test]
fn headers() {
    let (raw, _) =
        round_trip(&Content { text: "x".into(), subject: "a\r\nBcc: evil@x.com".into(), ..Content::default() });
    assert!(!raw.contains("\nBcc:"), "{raw}");
    for header in [
        "Reply-To: reply@from.com",
        "List-Unsubscribe: <mailto:reply@from.com?subject=unsubscribe>",
        "Date: ",
        "MIME-Version: 1.0",
    ] {
        assert!(raw.contains(header), "{header} is missing in\n{raw}");
    }
}

#[test]
fn placeholders_are_filled_and_escaped() {
    let fields = BTreeMap::from([("公司".to_string(), "A & <B>".to_string()), ("empty".to_string(), " ".to_string())]);
    let to = To { email: "a@x.com", name: "Ann", fields: Some(&fields) };
    assert_eq!(
        fill("{{name}} {{ NAME }} {{公司}} {{empty|none}} {{x | you }} {{x}}.", &to, false),
        "Ann Ann A & <B> none you ."
    );
    assert_eq!(fill("{{公司}}", &to, true), "A &amp; &lt;B&gt;");
    assert_eq!(fill("{ {name} } {{}} a{{b", &to, false), "{ {name} } {{}} a{{b");
    // A value that looks like a placeholder is not filled in a second time.
    let tricky = To { name: "{{email}}", ..to.clone() };
    assert_eq!(fill("{{name}}", &tricky, false), "{{email}}");
    let used = placeholders(&Content {
        subject: "{{Name}}".into(),
        text: "{{name|x}} {{公司|y}}".into(),
        ..Content::default()
    });
    assert_eq!(used.into_iter().collect::<Vec<_>>(), [("name".to_string(), false), ("公司".to_string(), true)]);
}

#[test]
fn not_a_message() {
    for bad in [&b""[..], b"\x89PNG\r\n\x1a\n\x00\x00", b"just some words"] {
        assert_eq!(parse_eml(bad).unwrap_err().code, "bad_eml");
    }
}
