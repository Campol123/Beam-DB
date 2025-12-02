use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

pub type Handler = fn(&Request) -> Response;

struct Route {
    method: &'static str,
    path: &'static str,
    handler: Handler,
}

pub struct WebApp {
    routes: Vec<Route>,
}

impl WebApp {
    fn new() -> Self {
        Self { routes: Vec::new() }
    }

    fn add_route(&mut self, method: &'static str, path: &'static str, handler: Handler) {
        self.routes.push(Route {
            method,
            path,
            handler,
        });
    }

    fn find_handler(&self, method: &str, path: &str) -> Option<Handler> {
        self.routes
            .iter()
            .find(|route| route.method == method && route.path == path)
            .map(|route| route.handler)
    }

    fn has_path(&self, path: &str) -> bool {
        self.routes.iter().any(|route| route.path == path)
    }

    fn run(self, addr: &str) -> std::io::Result<()> {
        let listener = TcpListener::bind(addr)?;
        println!("Server running on http://{addr}/");

        for stream in listener.incoming() {
            let mut stream = stream?;
            handle_connection(&mut stream, &self)?;
        }

        Ok(())
    }
}

pub fn create() -> WebApp {
    WebApp::new()
}

pub fn add_route(app: &mut WebApp, method: &'static str, path: &'static str, handler: Handler) {
    app.add_route(method, path, handler);
}

pub fn get(app: &mut WebApp, path: &'static str, handler: Handler) {
    add_route(app, "GET", path, handler);
}

pub fn post(app: &mut WebApp, path: &'static str, handler: Handler) {
    add_route(app, "POST", path, handler);
}

pub fn run(app: WebApp, addr: &str) -> std::io::Result<()> {
    app.run(addr)
}

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub body: String,
}

pub struct Response {
    status_line: &'static str,
    content_type: &'static str,
    body: String,
}

impl Response {
    pub fn text(body: impl Into<String>) -> Self {
        Self {
            status_line: "HTTP/1.1 200 OK",
            content_type: "text/plain",
            body: body.into(),
        }
    }

    pub fn not_found() -> Self {
        Self {
            status_line: "HTTP/1.1 404 NOT FOUND",
            content_type: "text/plain",
            body: "Route not found".to_string(),
        }
    }

    pub fn method_not_allowed() -> Self {
        Self {
            status_line: "HTTP/1.1 405 METHOD NOT ALLOWED",
            content_type: "text/plain",
            body: "Method not allowed".to_string(),
        }
    }

    pub fn into_http(self) -> Vec<u8> {
        let body_len = self.body.len();
        let http = format!(
            "{}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n{}",
            self.status_line, self.content_type, body_len, self.body
        );
        http.into_bytes()
    }
}

fn handle_connection(stream: &mut TcpStream, app: &WebApp) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut temp = [0; 1024];
    let mut header_end = None;
    let mut content_length = 0usize;

    loop {
        let bytes_read = stream.read(&mut temp)?;
        if bytes_read == 0 {
            if buffer.is_empty() {
                return Ok(());
            }
            break;
        }
        buffer.extend_from_slice(&temp[..bytes_read]);

        if header_end.is_none() {
            if let Some(idx) = find_header_end(&buffer) {
                header_end = Some(idx);
                let header_str =
                    String::from_utf8_lossy(&buffer[..idx]).into_owned();
                content_length = content_length_from_headers(&header_str);
            }
        }

        if let Some(idx) = header_end {
            let total_len = idx + content_length;
            if buffer.len() >= total_len {
                break;
            }
        }
    }

    let header_end = match header_end {
        Some(end) => end,
        None => return Ok(()),
    };

    let total_needed = header_end + content_length;
    if buffer.len() < total_needed {
        // read loop ended early but we don't have enough data; treat as empty.
        return Ok(());
    }

    let raw = String::from_utf8_lossy(&buffer[..total_needed]).into_owned();
    let mut sections = raw.splitn(2, "\r\n\r\n");
    let header_block = sections.next().unwrap_or_default();
    let body = sections.next().unwrap_or("").to_string();

    let first_line = header_block.lines().next().unwrap_or_default();
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();

    let (path, query) = split_path_query(&target);

    let request = Request {
        method: method.clone(),
        path: path.clone(),
        query,
        body,
    };

    println!(
        "Request: method={method} path={path} query={} body={}",
        format_payload_preview(&request.query),
        format_payload_preview(&request.body),
    );

    let response = app
        .find_handler(&request.method, &request.path)
        .map(|handler| handler(&request))
        .or_else(|| {
            if app.has_path(&request.path) {
                Some(Response::method_not_allowed())
            } else {
                Some(Response::not_found())
            }
        })
        .expect("response constructed");

    stream.write_all(&response.into_http())?;
    stream.flush()
}

fn split_path_query(target: &str) -> (String, String) {
    if let Some(idx) = target.find('?') {
        (
            target[..idx].to_string(),
            target[idx + 1..].to_string(),
        )
    } else {
        (target.to_string(), String::new())
    }
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|idx| idx + 4)
}

fn content_length_from_headers(headers: &str) -> usize {
    headers
        .lines()
        .skip(1)
        .find_map(|line| {
            let mut parts = line.splitn(2, ':');
            let name = parts.next()?.trim().to_ascii_lowercase();
            if name == "content-length" {
                let value = parts.next().unwrap_or("").trim();
                value.parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

fn format_payload_preview(data: &str) -> String {
    const MAX_PREVIEW: usize = 200;
    if data.is_empty() {
        return "(empty)".to_string();
    }

    if data.len() <= MAX_PREVIEW {
        data.to_string()
    } else {
        format!("{}… [truncated {} bytes]", &data[..MAX_PREVIEW], data.len())
    }
}

#[cfg(test)]
#[path = "tests/api_tests.rs"]
mod api_tests;

