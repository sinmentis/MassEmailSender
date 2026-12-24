use mes_core::finder::{hunter_at, site_from};
use std::sync::{Arc, Mutex};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use url::Url;

type Requests = Arc<Mutex<Vec<String>>>;

/// Serves canned answers. `answer` gets the request path and returns status, headers and body.
async fn web(answer: fn(&str) -> (u16, &'static str, String)) -> (Url, Requests) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
    let requests = Requests::default();
    let seen = requests.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buffer = vec![0; 8192];
            let n = stream.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..n]).into_owned();
            let path = request.split(' ').nth(1).unwrap_or("/").to_string();
            seen.lock().unwrap().push(request);
            let (status, headers, body) = answer(&path);
            let reply = format!(
                "HTTP/1.1 {status} x\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes()).await.ok();
        }
    });
    (url, requests)
}

#[tokio::test]
async fn hunter_falls_back_to_what_free_plans_allow() {
    let (url, requests) = web(|path| {
        if path.contains("limit=100") {
            (400, "", r#"{"errors":[{"id":"pagination_error","code":400,"details":"too many"}]}"#.into())
        } else {
            (200, "", r#"{"data":{"emails":[{"value":"ann@example.com","first_name":"Ann","last_name":null,"position":"CEO"},{"value":"broken","first_name":null,"last_name":null,"position":null}]}}"#.into())
        }
    }).await;
    let found = hunter_at(url.as_str(), "example.com", "KEY123").await.unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].name.as_str(), found[0].fields["position"].as_str()), ("Ann", "CEO"));
    let requests = requests.lock().unwrap();
    assert!(
        requests
            .iter()
            .all(|r| r.to_lowercase().contains("x-api-key: key123") && !r.lines().next().unwrap().contains("KEY123"))
    );
}

#[tokio::test]
async fn hunter_errors() {
    let (url, _) =
        web(|_| (401, "", r#"{"errors":[{"id":"authentication_failed","code":401,"details":"No user"}]}"#.into()))
            .await;
    assert_eq!(hunter_at(url.as_str(), "example.com", "x").await.unwrap_err().code, "hunter_key");
    let (url, _) = web(|_| (502, "", "<html>".into())).await;
    assert_eq!(hunter_at(url.as_str(), "example.com", "x").await.unwrap_err().code, "hunter");
}

#[tokio::test]
async fn site_follows_links_but_not_out_of_bounds() {
    let (url, requests) = web(|path| match path {
        "/robots.txt" => (200, "Content-Type: text/plain\r\n", "User-agent: *\nDisallow: /secret".into()),
        "/" => (200, "Content-Type: text/html\r\n",
            r#"<a href="/contact">c</a><a class=x href='/secret'>s</a><a href="http://other.example/">o</a><a href="/away">a</a> other@else.com"#.into()),
        "/contact" => (200, "Content-Type: text/html\r\n", "<a href=\"mailto:info@example.com\">Info@example.com</a>".into()),
        "/away" => (302, "Location: http://other.example/\r\n", String::new()),
        _ => (404, "", String::new()),
    }).await;
    let found = site_from(url, "example.com").await.unwrap();
    assert_eq!(found.iter().map(|r| r.email.as_str()).collect::<Vec<_>>(), ["Info@example.com"]);
    assert!(found[0].fields["source"].ends_with("/contact"));
    assert!(!requests.lock().unwrap().iter().any(|r| r.contains("/secret")));
}

#[tokio::test]
async fn a_site_in_trouble_is_left_alone() {
    let (url, requests) = web(|_| (503, "", String::new())).await;
    assert_eq!(site_from(url, "example.com").await.unwrap_err().code, "site_unavailable");
    assert_eq!(requests.lock().unwrap().len(), 1);
}
