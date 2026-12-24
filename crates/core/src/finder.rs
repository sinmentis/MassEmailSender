//! Looking up addresses that an organisation has published for its own domain.

use crate::{Error, Result, address, model::NewRecipient};
use regex::Regex;
use reqwest::{Client, StatusCode, redirect};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::LazyLock,
    time::Duration,
};
use url::Url;

const AGENT: &str = "MassEmailSender";
const MAX_PAGES: usize = 15;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const PAUSE: Duration = Duration::from_millis(400);

fn client() -> Result<Client> {
    crate::init_tls();
    Client::builder()
        .user_agent(concat!("MassEmailSender/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(20))
        // Followed by hand below, so that a site cannot send this program somewhere else.
        .redirect(redirect::Policy::none())
        .build()
        .map_err(|e| network(&e))
}

fn network(e: &reqwest::Error) -> Error {
    // The URL is left out because it is noise, and so that no secret in one is ever shown.
    let mut text = String::new();
    let mut source: Option<&dyn std::error::Error> = Some(e);
    while let Some(cause) = source {
        text = cause.to_string();
        source = cause.source();
    }
    Error::new("network", text)
}

pub fn domain(input: &str) -> Result<String> {
    let input = input.trim().trim_start_matches('@');
    let host = match Url::parse(input) {
        Ok(url) if url.has_host() => url.host_str().unwrap_or_default().to_string(),
        _ => input.split('/').next().unwrap_or_default().to_string(),
    };
    let host = address::domain_to_ascii(&host).ok_or(Error::new("invalid", "domain"))?;
    Ok(host.strip_prefix("www.").map(str::to_string).unwrap_or(host))
}

// ---- hunter.io ----

#[derive(Deserialize)]
struct HunterReply {
    data: Option<HunterData>,
    #[serde(default)]
    errors: Vec<HunterError>,
}
#[derive(Deserialize)]
struct HunterData {
    #[serde(default)]
    emails: Vec<HunterEmail>,
}
#[derive(Deserialize)]
struct HunterEmail {
    value: String,
    first_name: Option<String>,
    last_name: Option<String>,
    position: Option<String>,
}
#[derive(Deserialize)]
struct HunterError {
    id: Option<String>,
    details: Option<String>,
}

pub async fn hunter(domain: &str, key: &str) -> Result<Vec<NewRecipient>> {
    hunter_at("https://api.hunter.io/v2/domain-search", domain, key).await
}

pub async fn hunter_at(endpoint: &str, domain: &str, key: &str) -> Result<Vec<NewRecipient>> {
    let client = client()?;
    // Free plans may not ask for more than 10 at once and answer with a pagination error.
    for limit in ["100", "10"] {
        let mut url = Url::parse(endpoint).map_err(|e| Error::new("invalid", e))?;
        url.query_pairs_mut().append_pair("domain", domain).append_pair("limit", limit);
        let reply = client.get(url).header("X-API-KEY", key).send().await.map_err(|e| network(&e))?;
        let status = reply.status();
        let body: HunterReply = match reply.json().await {
            Ok(body) => body,
            Err(_) if !status.is_success() => return Err(Error::new("hunter", status)),
            Err(e) => return Err(network(&e)),
        };
        if status.is_success() {
            return Ok(body
                .data
                .map(|d| d.emails)
                .unwrap_or_default()
                .into_iter()
                .filter_map(hunter_recipient)
                .collect());
        }
        let error = body.errors.into_iter().next();
        if status == StatusCode::UNAUTHORIZED {
            return Err(Error::new("hunter_key", ""));
        }
        if error.as_ref().and_then(|e| e.id.as_deref()) != Some("pagination_error") {
            return Err(Error::new("hunter", error.and_then(|e| e.details).unwrap_or(status.to_string())));
        }
    }
    Err(Error::new("hunter", "pagination_error"))
}

fn hunter_recipient(e: HunterEmail) -> Option<NewRecipient> {
    let name = [e.first_name, e.last_name].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let mut fields = BTreeMap::from([("source".to_string(), "hunter.io".to_string())]);
    if let Some(position) = e.position.filter(|p| !p.is_empty()) {
        fields.insert("position".into(), position);
    }
    Some(NewRecipient { email: address::parse(&e.value)?.to_string(), name, fields })
}

// ---- The site itself ----

static ADDRESS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+").expect("valid pattern"));
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)<a\s[^>]*?href\s*=\s*["']([^"'#]+)"#).expect("valid pattern"));
const PROMISING: &[&str] =
    &["contact", "about", "team", "staff", "people", "impressum", "support", "lianxi", "guanyu", "联系", "关于"];

/// Reads a few pages of the site, as `robots.txt` allows, and returns addresses at that domain.
pub async fn site(domain: &str) -> Result<Vec<NewRecipient>> {
    let start = Url::parse(&format!("https://{domain}/")).map_err(|_| Error::new("invalid", "domain"))?;
    site_from(start, domain).await
}

pub async fn site_from(start: Url, domain: &str) -> Result<Vec<NewRecipient>> {
    let client = client()?;
    let robots = match fetch(&client, start.join("/robots.txt").map_err(|e| Error::new("invalid", e))?, &start).await? {
        Fetched::Page(_, text) => Robots::parse(&text),
        Fetched::Nothing => Robots::default(),
        // A server in trouble has not given permission.
        Fetched::ServerError => return Err(Error::new("site_unavailable", "robots.txt")),
    };
    let mut queue = VecDeque::from([start.clone()]);
    let mut seen = BTreeSet::from([start.path().to_string()]);
    let mut found: BTreeMap<String, NewRecipient> = BTreeMap::new();
    let mut visited = 0;
    while let Some(url) = queue.pop_front() {
        if visited == MAX_PAGES {
            break;
        }
        if !robots.allows(url.path()) {
            continue;
        }
        if visited > 0 {
            tokio::time::sleep(PAUSE).await;
        }
        visited += 1;
        let (url, html) = match fetch(&client, url, &start).await {
            Ok(Fetched::Page(url, html)) => (url, html),
            Ok(_) => continue,
            Err(e) if visited == 1 => return Err(e),
            Err(_) => continue, // one broken page does not spoil the others
        };
        for email in addresses(&html, domain) {
            found.entry(address::key(&email)).or_insert_with(|| NewRecipient {
                email,
                name: String::new(),
                fields: BTreeMap::from([("source".to_string(), url.to_string())]),
            });
        }
        for link in LINK.captures_iter(&html) {
            let Ok(mut link) = url.join(&unescape(&link[1])) else { continue };
            link.set_query(None);
            let promising = PROMISING
                .iter()
                .any(|w| link.path().to_lowercase().contains(w) || percent_decoded(link.path()).contains(w));
            if same_site(&link, &start) && seen.len() < 500 && seen.insert(link.path().to_string()) {
                if promising { queue.push_front(link) } else { queue.push_back(link) }
            }
        }
    }
    Ok(found.into_values().collect())
}

enum Fetched {
    Page(Url, String),
    Nothing,
    ServerError,
}

async fn fetch(client: &Client, mut url: Url, start: &Url) -> Result<Fetched> {
    for _ in 0..5 {
        let mut reply = client.get(url.clone()).send().await.map_err(|e| network(&e))?;
        if reply.status().is_redirection() {
            let target = reply.headers().get("location").and_then(|l| l.to_str().ok()).and_then(|l| url.join(l).ok());
            match target {
                Some(target) if same_site(&target, start) => url = target,
                _ => return Ok(Fetched::Nothing),
            }
            continue;
        }
        if reply.status().is_server_error() || reply.status() == StatusCode::TOO_MANY_REQUESTS {
            return Ok(Fetched::ServerError);
        }
        let is_text =
            reply.headers().get("content-type").and_then(|t| t.to_str().ok()).is_none_or(|t| t.starts_with("text/"));
        if !reply.status().is_success() || !is_text {
            return Ok(Fetched::Nothing);
        }
        let mut body = vec![];
        while let Some(chunk) = reply.chunk().await.map_err(|e| network(&e))? {
            body.extend_from_slice(&chunk);
            if body.len() > MAX_BYTES {
                break;
            }
        }
        return Ok(Fetched::Page(url, crate::import::decode(&body)));
    }
    Ok(Fetched::Nothing)
}

fn same_site(url: &Url, start: &Url) -> bool {
    let bare = |u: &Url| u.host_str().map(|h| h.trim_start_matches("www.").to_string());
    matches!(url.scheme(), "http" | "https") && bare(url) == bare(start) && url.port() == start.port()
}

fn addresses(html: &str, domain: &str) -> BTreeSet<String> {
    let text = percent_decoded(&unescape(html));
    let suffix = format!("@{domain}");
    ADDRESS
        .find_iter(&text)
        .filter_map(|m| address::parse(m.as_str().trim_start_matches(['.', '-', '%', '+'])))
        .map(|a| a.to_string())
        .filter(|a| address::key(a).ends_with(&suffix))
        .collect()
}

fn unescape(text: &str) -> String {
    text.replace("&#64;", "@").replace("&#x40;", "@").replace("&#46;", ".").replace("&amp;", "&")
}

fn percent_decoded(text: &str) -> String {
    // Only what is needed to recognise addresses and Chinese path names.
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (byte, ..) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The rules of a `robots.txt` that apply to this program.
#[derive(Default)]
struct Robots(Vec<(bool, String)>);

impl Robots {
    fn parse(text: &str) -> Self {
        let mut own = None;
        let mut general = vec![];
        let (mut for_own, mut for_all, mut in_agents) = (false, false, false);
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default();
            let Some((key, value)) = line.split_once(':') else { continue };
            let (key, value) = (key.trim().to_lowercase(), value.trim());
            if key == "user-agent" {
                if !in_agents {
                    (for_own, for_all) = (false, false);
                }
                in_agents = true;
                for_own |= value.eq_ignore_ascii_case(AGENT);
                for_all |= value == "*";
                if for_own {
                    own.get_or_insert_with(Vec::new);
                }
                continue;
            }
            in_agents = false;
            if !matches!(key.as_str(), "allow" | "disallow") || value.is_empty() {
                continue;
            }
            let rule = (key == "allow", value.to_string());
            if for_own && let Some(own) = &mut own {
                own.push(rule);
            } else if for_all {
                general.push(rule);
            }
        }
        Self(own.unwrap_or(general))
    }

    /// The longest matching rule wins, and `allow` wins a tie.
    fn allows(&self, path: &str) -> bool {
        self.0
            .iter()
            .filter(|(_, pattern)| matches(pattern, path))
            .max_by_key(|(allow, pattern)| (pattern.len(), *allow))
            .is_none_or(|(allow, _)| *allow)
    }
}

/// `*` stands for anything and a final `$` for the end of the path.
fn matches(pattern: &str, path: &str) -> bool {
    let (pattern, to_end) = pattern.strip_suffix('$').map_or((pattern, false), |p| (p, true));
    let mut parts = pattern.split('*');
    let Some(mut rest) = path.strip_prefix(parts.next().unwrap_or_default()) else { return false };
    let mut last = "";
    for part in parts {
        let Some(at) = rest.find(part) else { return false };
        rest = &rest[at + part.len()..];
        last = part;
    }
    !to_end || rest.is_empty() || (pattern.contains('*') && (last.is_empty() || path.ends_with(last)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains() {
        for input in ["example.com", "@example.com", "https://www.example.com/about?x=1", " www.Example.com/ "] {
            assert_eq!(domain(input).unwrap(), "example.com");
        }
        for bad in ["", "localhost", "127.0.0.1", "exa mple.com"] {
            assert!(domain(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn robots() {
        let r = Robots::parse(
            "User-agent: other\nDisallow: /\n\nUser-agent: *\nDisallow: /private\nAllow: /private/ok\nDisallow: /*.php$\n",
        );
        assert!(r.allows("/") && r.allows("/private/ok/1") && r.allows("/a.php/b"));
        assert!(!r.allows("/private/1") && !r.allows("/x/a.php"));
        let r = Robots::parse("User-agent: *\nDisallow:\n\nUser-agent: massemailsender\nDisallow: /");
        assert!(!r.allows("/about"));
        assert!(Robots::parse("User-agent: *\nDisallow:").allows("/about"));
    }

    #[test]
    fn finds_addresses_of_the_domain_only() {
        let html =
            r#"<a href="mailto:%73ales@example.com?subject=x">x</a> info&#64;example.com me@other.com logo@2x.png"#;
        assert_eq!(
            addresses(html, "example.com").into_iter().collect::<Vec<_>>(),
            ["info@example.com", "sales@example.com"]
        );
    }
}
