//! A minimal HTTP/1.1 layer for the MCP endpoint: one POST route, JSON bodies, one
//! request per connection. It checks the things that matter for a server on
//! localhost: the bearer token, the Host and Origin headers (so a web page cannot
//! reach it through a browser), and the size of the request.

use std::io::{BufRead, Read, Write};

/// Largest request body accepted, in bytes.
pub const MAX_BODY: usize = 16 * 1024 * 1024;
const MAX_LINE: usize = 8 * 1024;
const MAX_HEADERS: usize = 100;

/// A parsed request. Header names keep their case; look them up with [`Request::header`].
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// The value of the first header called `name`, ignoring case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The body is larger than [`MAX_BODY`]. It is not read.
    TooLarge,
    /// The request is not valid HTTP/1.x.
    Malformed,
}

/// Reads one request from `reader`. The body length comes from `Content-Length`.
pub fn read_request(reader: &mut impl BufRead) -> Result<Request, ReadError> {
    let line = read_line(reader)?;
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(ReadError::Malformed);
    };
    if !version.starts_with("HTTP/1.") {
        return Err(ReadError::Malformed);
    }
    let mut headers = Vec::new();
    loop {
        let line = read_line(reader)?;
        if line.is_empty() {
            break;
        }
        if headers.len() >= MAX_HEADERS {
            return Err(ReadError::Malformed);
        }
        let (name, value) = line.split_once(':').ok_or(ReadError::Malformed)?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    let mut request = Request {
        method: method.to_string(),
        target: target.to_string(),
        headers,
        body: Vec::new(),
    };
    let length = match request.header("content-length") {
        None => 0,
        Some(value) => value.parse::<usize>().map_err(|_| ReadError::Malformed)?,
    };
    if length > MAX_BODY {
        return Err(ReadError::TooLarge);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).map_err(|_| ReadError::Malformed)?;
    request.body = body;
    Ok(request)
}

/// One line without its line ending. A line longer than [`MAX_LINE`] is malformed.
fn read_line(reader: &mut impl BufRead) -> Result<String, ReadError> {
    let mut buf = Vec::new();
    let read = reader
        .by_ref()
        .take(MAX_LINE as u64)
        .read_until(b'\n', &mut buf)
        .map_err(|_| ReadError::Malformed)?;
    if read == 0 || !buf.ends_with(b"\n") {
        return Err(ReadError::Malformed);
    }
    let text = String::from_utf8(buf).map_err(|_| ReadError::Malformed)?;
    Ok(text.trim_end_matches(['\r', '\n']).to_string())
}

/// What the server sends back.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

impl Response {
    pub fn json(status: u16, body: String) -> Response {
        Response { status, content_type: "application/json", headers: Vec::new(), body }
    }

    pub fn text(status: u16, body: &str) -> Response {
        Response { status, content_type: "text/plain; charset=utf-8", headers: Vec::new(), body: body.to_string() }
    }

    pub fn empty(status: u16) -> Response {
        Response { status, content_type: "text/plain; charset=utf-8", headers: Vec::new(), body: String::new() }
    }

    /// Writes the status line, headers and body. Every response closes the connection.
    pub fn write_to(&self, out: &mut impl Write) -> std::io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            self.status,
            reason(self.status),
            self.content_type,
            self.body.len()
        );
        for (name, value) in &self.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        out.write_all(head.as_bytes())?;
        out.write_all(self.body.as_bytes())?;
        out.flush()
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Internal Server Error",
    }
}

/// The path the MCP endpoint lives at.
pub const ENDPOINT: &str = "/mcp";

/// Decides the answer to one request. `rpc` takes the body of a request that
/// passed the checks and returns the JSON reply, or `None` for a notification
/// (which gets `202 Accepted` with no body).
pub fn route(req: &Request, port: u16, token: &str, rpc: &dyn Fn(&str) -> Option<String>) -> Response {
    let path = req.target.split('?').next().unwrap_or("");
    if path != ENDPOINT {
        return Response::text(404, "Not found. The MCP endpoint is /mcp.");
    }
    match req.header("host") {
        None => return Response::text(400, "A Host header is required."),
        Some(host) if !host_allowed(host, port) => return Response::text(403, "Host not allowed."),
        Some(_) => {}
    }
    if let Some(origin) = req.header("origin") {
        if !origin_allowed(origin) {
            return Response::text(403, "Origin not allowed.");
        }
    }
    if req.method != "POST" {
        let mut response = Response::text(405, "Only POST is supported.");
        response.headers.push(("Allow", "POST".to_string()));
        return response;
    }
    if !authorized(req.header("authorization"), token) {
        let mut response = Response::text(401, "A valid bearer token is required.");
        response.headers.push(("WWW-Authenticate", "Bearer".to_string()));
        return response;
    }
    match rpc(&String::from_utf8_lossy(&req.body)) {
        Some(body) => Response::json(200, body),
        None => Response::empty(202),
    }
}

/// Whether a Host header names this server on localhost, with the right port.
pub fn host_allowed(host: &str, port: u16) -> bool {
    ["127.0.0.1", "localhost"].iter().any(|name| {
        let with_port = port.to_string();
        host == *name || host.strip_prefix(name).and_then(|rest| rest.strip_prefix(':')) == Some(with_port.as_str())
    })
}

/// Whether an Origin header is a plain `http://` localhost origin. Browser pages on
/// other sites send their own origin, which is refused.
pub fn origin_allowed(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://") else {
        return false;
    };
    let host = rest.split(':').next().unwrap_or("");
    if !matches!(host, "localhost" | "127.0.0.1") {
        return false;
    }
    let tail = &rest[host.len()..];
    tail.is_empty()
        || tail
            .strip_prefix(':')
            .is_some_and(|port| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether an Authorization header carries the token: `Bearer <token>`.
pub fn authorized(header: Option<&str>, token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    let given = header
        .and_then(|h| h.get(..7).filter(|scheme| scheme.eq_ignore_ascii_case("Bearer ")).map(|_| &h[7..]));
    match given {
        Some(given) => constant_time_eq(given.as_bytes(), token.as_bytes()),
        None => false,
    }
}

/// Compares two byte strings without stopping at the first difference.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const TOKEN: &str = "secret-token";

    fn request(text: &str) -> Request {
        read_request(&mut Cursor::new(text.as_bytes().to_vec())).expect("parses")
    }

    fn post(extra: &str, body: &str) -> String {
        format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:7842\r\nAuthorization: Bearer {TOKEN}\r\n{extra}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn echo(body: &str) -> Option<String> {
        Some(format!("{{\"echo\":{}}}", body.len()))
    }

    #[test]
    fn reads_headers_and_body() {
        let req = request(&post("", "{}"));
        assert_eq!(req.method, "POST");
        assert_eq!(req.target, "/mcp");
        assert_eq!(req.header("HOST"), Some("127.0.0.1:7842"));
        assert_eq!(req.body, b"{}");
    }

    #[test]
    fn a_body_over_the_limit_is_refused_before_it_is_read() {
        let text = format!("POST /mcp HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1);
        let result = read_request(&mut Cursor::new(text.into_bytes()));
        assert_eq!(result, Err(ReadError::TooLarge));
    }

    #[test]
    fn garbage_is_malformed() {
        assert_eq!(read_request(&mut Cursor::new(b"hello\r\n\r\n".to_vec())), Err(ReadError::Malformed));
        assert_eq!(read_request(&mut Cursor::new(Vec::new())), Err(ReadError::Malformed));
    }

    #[test]
    fn a_good_post_gets_the_rpc_reply() {
        let resp = route(&request(&post("", "{}")), 7842, TOKEN, &echo);
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, "{\"echo\":2}");
    }

    #[test]
    fn a_notification_gets_202_with_no_body() {
        let resp = route(&request(&post("", "{}")), 7842, TOKEN, &|_| None);
        assert_eq!(resp.status, 202);
        assert!(resp.body.is_empty());
    }

    #[test]
    fn missing_or_wrong_token_is_401() {
        let no_auth = "POST /mcp HTTP/1.1\r\nHost: localhost:7842\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(route(&request(no_auth), 7842, TOKEN, &echo).status, 401);
        let wrong = "POST /mcp HTTP/1.1\r\nHost: localhost:7842\r\nAuthorization: Bearer nope\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(route(&request(wrong), 7842, TOKEN, &echo).status, 401);
    }

    #[test]
    fn the_token_scheme_is_case_insensitive_but_the_token_is_exact() {
        assert!(authorized(Some("bearer secret-token"), TOKEN));
        assert!(!authorized(Some("Bearer secret-toke"), TOKEN));
        assert!(!authorized(Some("Basic secret-token"), TOKEN));
        assert!(!authorized(Some("Bearer "), ""));
    }

    #[test]
    fn other_hosts_and_origins_are_403() {
        let evil_host = post("", "{}").replace("127.0.0.1:7842", "evil.example");
        assert_eq!(route(&request(&evil_host), 7842, TOKEN, &echo).status, 403);
        let web_origin = post("Origin: https://evil.example\r\n", "{}");
        assert_eq!(route(&request(&web_origin), 7842, TOKEN, &echo).status, 403);
        let local_origin = post("Origin: http://localhost:5173\r\n", "{}");
        assert_eq!(route(&request(&local_origin), 7842, TOKEN, &echo).status, 200);
    }

    #[test]
    fn host_must_name_localhost_on_this_port() {
        assert!(host_allowed("127.0.0.1:7842", 7842));
        assert!(host_allowed("localhost", 7842));
        assert!(!host_allowed("127.0.0.1:9999", 7842));
        assert!(!host_allowed("localhost.evil.example", 7842));
    }

    #[test]
    fn get_is_405_and_other_paths_are_404() {
        let get = "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:7842\r\n\r\n";
        assert_eq!(route(&request(get), 7842, TOKEN, &echo).status, 405);
        let other = post("", "{}").replace("POST /mcp", "POST /other");
        assert_eq!(route(&request(&other), 7842, TOKEN, &echo).status, 404);
    }

    #[test]
    fn responses_are_written_with_length_and_close() {
        let mut out = Vec::new();
        Response::json(200, "{}".into()).write_to(&mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("Content-Length: 2\r\n"));
        assert!(text.contains("Connection: close\r\n"));
        assert!(text.ends_with("\r\n\r\n{}"));
    }
}
