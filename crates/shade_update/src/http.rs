use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};
use ureq::http::Response;
use ureq::{Agent, Body};

use crate::error::{Context, Error, Result};

const CHUNK: usize = 64 * 1024;

pub(crate) fn agent() -> Agent {
    Agent::config_builder()
        .user_agent(crate::USER_AGENT)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into()
}

pub(crate) fn get(url: &str, headers: &[(&str, &str)]) -> Result<Response<Body>> {
    let mut request = agent().get(url);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    request.call().map_err(|error| Error::new(format!("Could not reach {}: {error}", host(url))))
}

pub(crate) fn header(response: &Response<Body>, name: &str) -> Option<String> {
    response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_string)
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    rest.split('/').next().unwrap_or(rest)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_secs()).unwrap_or_default()
}

pub(crate) fn status_error(url: &str, response: &mut Response<Body>) -> Error {
    let status = response.status().as_u16();
    if matches!(status, 403 | 429) && header(response, "x-ratelimit-remaining").as_deref() == Some("0") {
        let minutes = header(response, "x-ratelimit-reset").and_then(|reset| reset.parse::<u64>().ok()).map(|reset| reset.saturating_sub(now()) / 60 + 1);
        return Error::new(match minutes {
            Some(minutes) => format!("GitHub's request limit for this network was reached. Try again in {minutes} min."),
            None => String::from("GitHub's request limit for this network was reached. Try again later."),
        });
    }
    let message = response
        .body_mut()
        .read_to_string()
        .ok()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
        .and_then(|value| value.get("message").and_then(|message| message.as_str()).map(str::to_string));
    match (status, message) {
        (404, _) => Error::new(format!("Not found on {}: {url}", host(url))),
        (_, Some(message)) => Error::new(format!("{} answered HTTP {status}: {message}", host(url))),
        (_, None) => Error::new(format!("{} answered HTTP {status} for {url}", host(url))),
    }
}

pub(crate) enum Conditional {
    NotModified,
    Body { bytes: Vec<u8>, etag: Option<String> },
}

pub(crate) fn get_bytes(url: &str, etag: Option<&str>, limit: u64) -> Result<Conditional> {
    let headers: Vec<(&str, &str)> = etag.map(|etag| ("If-None-Match", etag)).into_iter().collect();
    let mut response = get(url, &headers)?;
    let status = response.status().as_u16();
    if status == 304 && etag.is_some() {
        return Ok(Conditional::NotModified);
    }
    if !response.status().is_success() {
        return Err(status_error(url, &mut response));
    }
    let etag = header(&response, "etag");
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|error| Error::new(format!("Could not read {url}: {error}")))?;
    Ok(Conditional::Body { bytes, etag })
}

pub(crate) fn get_text(url: &str) -> Result<String> {
    let mut response = get(url, &[])?;
    if !response.status().is_success() {
        return Err(status_error(url, &mut response));
    }
    response.body_mut().read_to_string().map_err(|error| Error::new(format!("Could not read {url}: {error}")))
}

pub fn download(url: &str, destination: &Path, progress: &mut dyn FnMut(u64, Option<u64>), cancel: &AtomicBool) -> Result<String> {
    let mut response = get(url, &[])?;
    if !response.status().is_success() {
        return Err(status_error(url, &mut response));
    }
    let total = response.body().content_length();
    let mut reader = response.into_body().into_reader();
    let file = File::create(destination).context(|| format!("Could not create {}", destination.display()))?;
    let mut writer = BufWriter::new(file);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK];
    let mut done = 0u64;
    progress(0, total);
    let result = loop {
        if cancel.load(Ordering::Relaxed) {
            break Err(Error::Cancelled);
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break Ok(()),
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => break Err(Error::new(format!("The download from {} stopped: {error}", host(url)))),
        };
        hasher.update(&buffer[..read]);
        if let Err(error) = writer.write_all(&buffer[..read]) {
            break Err(Error::new(format!("Could not write {}: {error}", destination.display())));
        }
        done += read as u64;
        progress(done, total);
    };
    let result = result.and_then(|()| {
        let file = writer.into_inner().map_err(|error| Error::new(format!("Could not write {}: {}", destination.display(), error.error())))?;
        file.sync_all().context(|| format!("Could not write {}", destination.display()))?;
        match total {
            Some(total) if total != done => Err(Error::new(format!("The download from {} ended early ({done} of {total} bytes).", host(url)))),
            _ => Ok(()),
        }
    });
    if let Err(error) = result {
        let _ = std::fs::remove_file(destination);
        return Err(error);
    }
    Ok(crate::checksum::hex(&hasher.finalize()))
}
