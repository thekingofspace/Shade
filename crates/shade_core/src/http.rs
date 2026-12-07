use std::io::Write;
use std::sync::LazyLock;
use std::time::Duration;

use tokio::sync::Semaphore;
use ureq::http;

pub const MAX_RESPONSE_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_REQUEST_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_REDIRECTS: u32 = 5;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
pub const MAX_TIMEOUT: Duration = Duration::from_secs(120);
pub const MAX_IN_FLIGHT: usize = 32;
pub const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

const USER_AGENT: &str = concat!("Shade/", env!("CARGO_PKG_VERSION"));
const MANAGED_HEADERS: [&str; 6] = ["host", "content-length", "transfer-encoding", "connection", "upgrade", "te"];

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
    pub max_response: u64,
}

impl HttpRequest {
    pub fn new(method: &str, url: impl Into<String>) -> Self {
        Self { url: url.into(), method: method.to_ascii_uppercase(), headers: Vec::new(), body: None, timeout: DEFAULT_TIMEOUT, max_response: MAX_RESPONSE_BYTES }
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.headers.iter().any(|(existing, _)| existing.eq_ignore_ascii_case(name))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub status_message: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(existing, _)| existing.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    authority.rsplit('@').next().unwrap_or(authority)
}

pub fn clamp_timeout(seconds: f64) -> Duration {
    if !seconds.is_finite() || seconds <= 0.0 {
        return DEFAULT_TIMEOUT;
    }
    Duration::from_secs_f64(seconds.min(MAX_TIMEOUT.as_secs_f64()))
}

pub fn validate(request: &HttpRequest) -> Result<(), String> {
    let lower = request.url.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(format!("the URL must start with http:// or https://, got \"{}\"", request.url.chars().take(64).collect::<String>()));
    }
    if host(&request.url).is_empty() {
        return Err(String::from("the URL has no host"));
    }
    if request.url.parse::<http::Uri>().is_err() {
        return Err(format!("\"{}\" is not a valid URL; encode spaces and special characters with HttpService:UrlEncode", request.url.chars().take(64).collect::<String>()));
    }
    if !METHODS.contains(&request.method.as_str()) {
        return Err(format!("unsupported method \"{}\"; use one of {}", request.method, METHODS.join(", ")));
    }
    if request.body.is_some() && matches!(request.method.as_str(), "GET" | "HEAD") {
        return Err(format!("{} requests can't have a Body", request.method));
    }
    if request.body.as_ref().is_some_and(|body| body.len() > MAX_REQUEST_BYTES) {
        return Err(format!("the request body is larger than the {} MB limit", MAX_REQUEST_BYTES / (1024 * 1024)));
    }
    for (name, value) in &request.headers {
        if http::HeaderName::from_bytes(name.as_bytes()).is_err() {
            return Err(format!("\"{name}\" is not a valid header name"));
        }
        if http::HeaderValue::from_str(value).is_err() {
            return Err(format!("the value of header \"{name}\" contains characters headers can't hold"));
        }
        if MANAGED_HEADERS.iter().any(|managed| managed.eq_ignore_ascii_case(name)) {
            return Err(format!("the {name} header is set by the engine and can't be overridden"));
        }
    }
    Ok(())
}

static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(MAX_REDIRECTS)
        .max_redirects_will_error(true)
        .user_agent(USER_AGENT)
        .timeout_global(Some(DEFAULT_TIMEOUT))
        .build()
        .into()
});

static IN_FLIGHT: Semaphore = Semaphore::const_new(MAX_IN_FLIGHT);

fn describe(error: ureq::Error, url: &str, timeout: Duration) -> String {
    let host = host(url);
    match error {
        ureq::Error::Timeout(_) => format!("the request to {host} timed out after {} s", timeout.as_secs_f64()),
        ureq::Error::TooManyRedirects => format!("{host} redirected more than {MAX_REDIRECTS} times"),
        ureq::Error::RedirectFailed => format!("{host} sent a redirect that could not be followed"),
        ureq::Error::BodyExceedsLimit(limit) => format!("the response from {host} is larger than the {limit} byte limit"),
        ureq::Error::HostNotFound => format!("{host} could not be found"),
        ureq::Error::ConnectionFailed => format!("could not connect to {host}"),
        ureq::Error::LargeResponseHeader(_, _) => format!("the response headers from {host} are too large"),
        ureq::Error::Io(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => format!("could not connect to {host}: connection refused"),
        other => format!("the request to {host} failed: {other}"),
    }
}

fn execute<S: ureq::AsSendBody>(request: http::Request<S>, timeout: Duration) -> Result<http::Response<ureq::Body>, ureq::Error> {
    let request = AGENT.configure_request(request).timeout_global(Some(timeout)).build();
    AGENT.run(request)
}

pub fn send_blocking(request: HttpRequest) -> Result<HttpResponse, String> {
    validate(&request)?;
    let mut builder = http::Request::builder().method(request.method.as_str()).uri(request.url.as_str());
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let result = match request.body {
        Some(body) => builder.body(body).map_err(|error| error.to_string()).map(|built| execute(built, request.timeout)),
        None => builder.body(()).map_err(|error| error.to_string()).map(|built| execute(built, request.timeout)),
    }?;
    let mut response = result.map_err(|error| describe(error, &request.url, request.timeout))?;
    let status = response.status();
    let mut headers: Vec<(String, String)> = Vec::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
        match headers.iter_mut().find(|(existing, _)| existing == name.as_str()) {
            Some((_, existing)) => {
                existing.push_str(", ");
                existing.push_str(&value);
            }
            None => headers.push((name.as_str().to_string(), value)),
        }
    }
    let body = if request.method == "HEAD" {
        Vec::new()
    } else {
        response.body_mut().with_config().limit(request.max_response).read_to_vec().map_err(|error| describe(error, &request.url, request.timeout))?
    };
    Ok(HttpResponse { status: status.as_u16(), status_message: status.canonical_reason().unwrap_or("").to_string(), headers, body })
}

pub async fn send(request: HttpRequest) -> Result<HttpResponse, String> {
    validate(&request)?;
    let _permit = IN_FLIGHT.acquire().await.map_err(|error| error.to_string())?;
    crate::tasks::spawn_blocking(move || send_blocking(request)).await.map_err(|error| format!("the request was dropped: {error}"))?
}

pub fn gzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).map_err(|error| error.to_string())?;
    encoder.finish().map_err(|error| error.to_string())
}

pub fn url_encode(text: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*byte as char),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests;
