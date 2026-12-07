use std::time::Duration;

use super::*;

#[path = "../../tests/support/http_server.rs"]
mod server;

fn block<T>(future: impl std::future::Future<Output = T>) -> T {
    crate::tasks::async_runtime().block_on(future)
}

#[test]
fn get_returns_status_headers_and_body() {
    let server = server::start();
    let response = block(send(HttpRequest::new("get", server.url("/hello")))).unwrap();
    assert!(response.success());
    assert_eq!(response.status, 200);
    assert_eq!(response.status_message, "OK");
    assert_eq!(response.header("x-test"), Some("yes"));
    assert_eq!(response.body, b"hello");
}

#[test]
fn post_sends_body_and_custom_headers() {
    let server = server::start();
    let mut request = HttpRequest::new("POST", server.url("/echo"));
    request.headers.push((String::from("X-Custom"), String::from("abc")));
    request.headers.push((String::from("Content-Type"), String::from("text/plain")));
    request.body = Some(b"payload".to_vec());
    let response = block(send(request)).unwrap();
    assert_eq!(String::from_utf8(response.body).unwrap(), "POST|abc|text/plain|payload");
}

#[test]
fn not_found_is_a_response_not_an_error() {
    let server = server::start();
    let response = block(send(HttpRequest::new("GET", server.url("/missing")))).unwrap();
    assert!(!response.success());
    assert_eq!((response.status, response.status_message.as_str()), (404, "Not Found"));
    assert_eq!(response.body, b"nope");
}

#[test]
fn slow_servers_time_out() {
    let server = server::start();
    let mut request = HttpRequest::new("GET", server.url("/slow"));
    request.timeout = Duration::from_millis(300);
    let started = std::time::Instant::now();
    let error = block(send(request)).unwrap_err();
    assert!(error.contains("timed out"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn bodies_over_the_limit_fail() {
    let server = server::start();
    let mut request = HttpRequest::new("GET", server.url("/big/4096"));
    request.max_response = 1024;
    let error = block(send(request)).unwrap_err();
    assert!(error.contains("1024 byte limit"), "{error}");
    let mut within = HttpRequest::new("GET", server.url("/big/1024"));
    within.max_response = 1024;
    assert_eq!(block(send(within)).unwrap().body.len(), 1024);
}

#[test]
fn redirects_are_followed_up_to_the_cap() {
    let server = server::start();
    let response = block(send(HttpRequest::new("GET", server.url("/redirect/3")))).unwrap();
    assert_eq!(response.body, b"landed");
    let error = block(send(HttpRequest::new("GET", server.url(&format!("/redirect/{}", MAX_REDIRECTS + 3))))).unwrap_err();
    assert!(error.contains("redirected more than"), "{error}");
}

#[test]
fn gzip_bodies_round_trip() {
    let server = server::start();
    let mut request = HttpRequest::new("POST", server.url("/echo"));
    request.headers.push((String::from("Content-Encoding"), String::from("gzip")));
    request.body = Some(gzip(b"squeezed").unwrap());
    let response = block(send(request)).unwrap();
    assert!(String::from_utf8(response.body).unwrap().ends_with("|squeezed"));
}

#[test]
fn bad_requests_are_rejected_before_sending() {
    let checks = [
        (HttpRequest::new("GET", "ftp://example.com"), "http:// or https://"),
        (HttpRequest::new("BREW", "http://example.com"), "unsupported method"),
        (HttpRequest { body: Some(b"x".to_vec()), ..HttpRequest::new("GET", "http://example.com") }, "can't have a Body"),
        (HttpRequest { headers: vec![(String::from("Host"), String::from("x"))], ..HttpRequest::new("GET", "http://example.com") }, "set by the engine"),
        (HttpRequest { headers: vec![(String::from("Bad Name"), String::from("x"))], ..HttpRequest::new("GET", "http://example.com") }, "not a valid header name"),
        (HttpRequest::new("GET", "http://exa mple.com/"), "not a valid URL"),
    ];
    for (request, expected) in checks {
        let error = validate(&request).unwrap_err();
        assert!(error.contains(expected), "{expected}: {error}");
    }
    let refused = block(send(HttpRequest { timeout: Duration::from_secs(5), ..HttpRequest::new("GET", "http://127.0.0.1:1/") })).unwrap_err();
    assert!(refused.contains("127.0.0.1:1"), "{refused}");
}

#[test]
fn url_encoding_and_hosts() {
    assert_eq!(url_encode(b"a b&c=d/e~f.g_h-i"), "a%20b%26c%3Dd%2Fe~f.g_h-i");
    assert_eq!(url_encode("é".as_bytes()), "%C3%A9");
    assert_eq!(host("https://user:pw@api.example.com:8080/path?key=secret"), "api.example.com:8080");
    assert_eq!(clamp_timeout(-1.0), DEFAULT_TIMEOUT);
    assert_eq!(clamp_timeout(1.0e9), MAX_TIMEOUT);
}
