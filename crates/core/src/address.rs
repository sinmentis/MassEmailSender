use lettre::Address;

/// Parses one address and normalises its domain to lower-case ASCII, so that
/// `a@例子.中国` can be sent to. Returns `None` when a server could never accept it.
pub fn parse(input: &str) -> Option<Address> {
    let (local, domain) = input.trim().rsplit_once('@')?;
    if !local.is_ascii() {
        return None; // would need SMTPUTF8, which few servers offer
    }
    let domain = domain_to_ascii(domain)?;
    Address::new(local, &domain).ok()
}

/// The host part of what a person types: a domain, a URL, or `@domain`.
pub fn domain_to_ascii(input: &str) -> Option<String> {
    let domain = idna::domain_to_ascii_strict(input.trim()).ok()?;
    let valid = domain.contains('.')
        && !domain.ends_with('.')
        && domain.split('.').all(|label| !label.is_empty())
        && domain.rsplit('.').next().is_some_and(|tld| tld.chars().any(|c| c.is_ascii_alphabetic()));
    valid.then_some(domain)
}

/// Two spellings with the same key are treated as the same person.
pub fn key(address: &str) -> String {
    address.trim().to_lowercase()
}

/// Splits `Ann Lee <ann@example.com>` into address and name.
pub fn split_mailbox(input: &str) -> (&str, &str) {
    let input = input.trim();
    match input.rfind('<') {
        Some(open) if input.ends_with('>') => {
            (input[open + 1..input.len() - 1].trim(), input[..open].trim().trim_matches(['"', '\'']).trim())
        }
        _ => (input, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_and_normalises() {
        assert_eq!(parse(" Ann@Example.COM ").unwrap().to_string(), "Ann@example.com");
        assert_eq!(parse("a@例子.中国").unwrap().to_string(), "a@xn--fsqu00a.xn--fiqs8s");
        assert_eq!(parse("first.last+tag@sub.example.co.nz").unwrap().domain(), "sub.example.co.nz");
    }

    #[test]
    fn rejects_what_cannot_be_delivered() {
        for bad in [
            "",
            "a",
            "a@",
            "@b.com",
            "a@b",
            "a b@c.com",
            "a@b..com",
            "a@b.com.",
            "李@example.com",
            "a@b.com\r\nRCPT TO:<x@y.com>",
            "a@1.2.3.4",
            "a@-b.com",
        ] {
            assert!(parse(bad).is_none(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn splits_mailboxes() {
        assert_eq!(split_mailbox("\"Ann Lee\" <a@b.com>"), ("a@b.com", "Ann Lee"));
        assert_eq!(split_mailbox("a@b.com"), ("a@b.com", ""));
        assert_eq!(split_mailbox("<a@b.com>"), ("a@b.com", ""));
    }
}
