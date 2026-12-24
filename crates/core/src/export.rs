use crate::{Error, Result, message::field_names, model::Recipient};
use serde_json::{Map, Value, json};

/// For spreadsheets. Starts with a byte order mark, without which Excel garbles Chinese.
pub fn csv(recipients: &[Recipient]) -> Result<Vec<u8>> {
    let extra = field_names(recipients.iter().map(|r| &r.fields));
    let mut writer = csv::Writer::from_writer(b"\xEF\xBB\xBF".to_vec());
    let bad = |e: csv::Error| Error::new("file", e);
    let headers = ["email", "name", "status", "sent_from", "error"].into_iter().chain(extra.iter().map(String::as_str));
    writer.write_record(headers.map(inert)).map_err(bad)?;
    for r in recipients {
        let fixed = [r.email.as_str(), &r.name, r.status.as_str(), &r.via, &r.error];
        let fields = extra.iter().map(|name| r.fields.get(name).map_or("", String::as_str));
        writer.write_record(fixed.into_iter().chain(fields).map(inert)).map_err(bad)?;
    }
    writer.into_inner().map_err(|e| Error::new("file", e))
}

/// The list format of version 2, with the status added.
pub fn json(recipients: &[Recipient]) -> Result<Vec<u8>> {
    let list: Vec<Value> = recipients
        .iter()
        .map(|r| {
            let mut map: Map<String, Value> = r.fields.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            map.insert("email_address".into(), json!(r.email));
            map.insert("name".into(), json!(r.name));
            map.insert("status".into(), json!(r.status));
            Value::Object(map)
        })
        .collect();
    Ok(serde_json::to_vec_pretty(&json!({ "email_list": list }))?)
}

/// Spreadsheets run cells that start with these characters as formulas.
/// Phone numbers such as `+64 21 123` are harmless and stay readable.
fn inert(value: &str) -> String {
    let number = value.chars().all(|c| c.is_ascii_digit() || "+-() .".contains(c));
    if value.starts_with(['=', '+', '-', '@', '\t', '\r']) && !number { format!("'{value}") } else { value.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{import, model::Status};

    fn person(name: &str, phone: &str) -> Recipient {
        Recipient {
            id: 1,
            email: "a@x.com".into(),
            name: name.into(),
            fields: [("phone".to_string(), phone.to_string())].into(),
            status: Status::Sent,
            attempts: 1,
            via: "me".into(),
            error: String::new(),
            finished_at: None,
            next_attempt_at: 0,
        }
    }

    #[test]
    fn round_trips() {
        let list = [person("张三, \"三\"", "+64 21 1")];
        for bytes in [csv(&list).unwrap(), json(&list).unwrap()] {
            let back = import::recipients(&bytes).unwrap().recipients;
            assert_eq!(back[0].name, list[0].name);
            assert_eq!(back[0].fields["phone"], "+64 21 1");
        }
    }

    #[test]
    fn formulas_are_defused() {
        let text = String::from_utf8(csv(&[person("=HYPERLINK(1)", "")]).unwrap()).unwrap();
        assert!(text.contains(",'=HYPERLINK(1),"));
    }
}
