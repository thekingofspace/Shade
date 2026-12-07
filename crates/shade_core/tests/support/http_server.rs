use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

pub struct TestServer {
    pub base: String,
}

impl TestServer {
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

pub fn start() -> TestServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a local test port");
    let base = format!("http://{}", listener.local_addr().expect("local address"));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = serve(stream);
            });
        }
    });
    TestServer { base }
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> String {
        self.headers.iter().find(|(existing, _)| existing == name).map(|(_, value)| value.clone()).unwrap_or_default()
    }
}

fn read_request(stream: &TcpStream) -> std::io::Result<Request> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let mut headers = Vec::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 {
            break;
        }
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    let length = headers.iter().find(|(name, _)| name == "content-length").and_then(|(_, value)| value.parse::<usize>().ok()).unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Request { method, path, headers, body })
}

fn respond(mut stream: &TcpStream, status: &str, headers: &[(&str, String)], body: &[u8]) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn serve(stream: TcpStream) -> std::io::Result<()> {
    let request = read_request(&stream)?;
    let path = request.path.clone();
    match path.as_str() {
        "/hello" => respond(&stream, "200 OK", &[("X-Test", String::from("yes")), ("Content-Type", String::from("text/plain"))], b"hello"),
        "/echo" => {
            let mut body = request.body.clone();
            if request.header("content-encoding") == "gzip" {
                let mut decoded = Vec::new();
                flate2::read::GzDecoder::new(&request.body[..]).read_to_end(&mut decoded)?;
                body = decoded;
            }
            let reply = format!("{}|{}|{}|{}", request.method, request.header("x-custom"), request.header("content-type"), String::from_utf8_lossy(&body));
            respond(&stream, "200 OK", &[("Content-Type", String::from("text/plain"))], reply.as_bytes())
        }
        "/json" => respond(&stream, "200 OK", &[("Content-Type", String::from("application/json"))], br#"{"name":"shade","list":[1,2,3],"nested":{"ok":true}}"#),
        "/missing" => respond(&stream, "404 Not Found", &[], b"nope"),
        "/slow" => {
            std::thread::sleep(Duration::from_secs(3));
            respond(&stream, "200 OK", &[], b"late")
        }
        other if other.starts_with("/big/") => {
            let size = other.trim_start_matches("/big/").parse::<usize>().unwrap_or(0);
            respond(&stream, "200 OK", &[], &vec![b'x'; size])
        }
        other if other.starts_with("/redirect/") => {
            let remaining = other.trim_start_matches("/redirect/").parse::<u32>().unwrap_or(0);
            if remaining == 0 {
                respond(&stream, "200 OK", &[], b"landed")
            } else {
                respond(&stream, "302 Found", &[("Location", format!("/redirect/{}", remaining - 1))], b"")
            }
        }
        _ => respond(&stream, "404 Not Found", &[], b""),
    }
}
